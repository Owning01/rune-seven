//! The 14-kind software rasterizer. Every primitive is culled by
//! `bbox ∩ clip ∩ dirty_rect` before a single pixel is touched.

use crate::clip::{NO_CLIP, clip_alpha, clip_bounds, sd_rounded};
use crate::lut::{
    SRGB_TO_LIN, STEM_CONTRAST_LUT, blend_linear_bgra, blend_over_bgra, blend_over_u32,
    coverage_gamma_lut, encode_covered_srgb, encode_solid, stem_contrast,
};
use crate::{DirtyRect, GlyphAtlasView, ImagePageView, PerfProfile, SoftInstance};

/// What a unit-mass Gaussian shadow sums to well inside the box: one.
///
/// Every path normalizes by the mass of the sampling window (see
/// [`shadow_weight_sum`]), so the far-inside early exit is exactly the limit of
/// the quadrature. Left at the unnormalized window sum, the exit met the
/// straight band with a hard step (0.777 to 0.9986 on Balanced).
const SHADOW_INSIDE: f32 = 1.0;

#[inline]
fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

#[inline]
fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
fn scale_col(c: [f32; 4], k: f32) -> [f32; 4] {
    [c[0] * k, c[1] * k, c[2] * k, c[3] * k]
}

/// Parameter of a vertical gradient at one device row centre.
///
/// The two stops land on the first and last fully covered row centres, so the
/// top row is exactly the authored top colour and the bottom row exactly the
/// bottom one. A box shorter than two pixels has no span between centres and
/// takes the middle, which is also the average of a sub-pixel box.
#[inline]
fn vertical_gradient_t(py: f32, y: f32, h: f32) -> f32 {
    if h >= 2.0 {
        clamp01((py - y - 0.5) / (h - 1.0))
    } else {
        0.5
    }
}

/// Per-instance glyph coverage curve.
///
/// `Linear` is the raw atlas byte divided by 255 (Retro at `exp == 1.0`).
/// `Stem` adds perceptual mid-tone weight at 1x DPI. `Gamma` borrows a
/// 256-entry table so a large glyph pays for `powf()` once per entry, not once
/// per pixel. `Pow` is the small-bbox fallback where building a table costs
/// more than a handful of per-pixel powers.
enum GlyphCurve<'a> {
    Linear,
    Stem,
    Gamma(&'a [f32; 256]),
    Pow(f32),
}

impl GlyphCurve<'_> {
    /// Coverage for one raw atlas byte. This is the common 1x-DPI path.
    #[inline]
    fn apply_byte(&self, byte: u8) -> f32 {
        match self {
            Self::Linear => f32::from(byte) * (1.0 / 255.0),
            Self::Stem => STEM_CONTRAST_LUT[byte as usize],
            Self::Gamma(t) => t[byte as usize],
            Self::Pow(e) => (f32::from(byte) * (1.0 / 255.0)).powf(*e),
        }
    }

    /// Coverage for a filtered (scaled or rotated) sample.
    #[inline]
    fn apply_coverage(&self, cov: f32) -> f32 {
        match self {
            Self::Linear => cov,
            Self::Stem => stem_contrast(cov),
            Self::Gamma(t) => {
                let f = (cov * 255.0).clamp(0.0, 255.0);
                let i = f as usize;
                let frac = f - i as f32;
                let lo = t[i];
                if frac == 0.0 {
                    lo
                } else {
                    let hi = t[(i + 1).min(255)];
                    lo + (hi - lo) * frac
                }
            }
            Self::Pow(e) => cov.powf(*e),
        }
    }
}

/// A rectangular output target. `ox/oy` map absolute device pixels to local ones.
pub(crate) struct Target<'a> {
    pub pixels: &'a mut [u32],
    pub width: u32,
    pub height: u32,
    pub ox: i32,
    pub oy: i32,
    /// In absolute device pixels, as everywhere else in Rune.
    pub dirty: Option<DirtyRect>,
}

impl Target<'_> {
    #[inline]
    fn blend(&mut self, lx: u32, ly: u32, col: [f32; 4], cov: f32, srgb_blend: bool) {
        if col[3] <= 0.0 || cov <= 0.0 {
            return;
        }
        let at = ly as usize * self.width as usize + lx as usize;
        let dst = self.pixels[at];
        let out = if srgb_blend {
            // Gamma frame: `col` is already premultiplied sRGB, so coverage
            // scales the encoded channels and no transfer function runs.
            let src = encode_covered_srgb(col, cov).to_le_bytes();
            blend_over_bgra(dst, src[0], src[1], src[2], src[3])
        } else {
            blend_linear_bgra(dst, scale_col(col, cov))
        };
        self.pixels[at] = out;
    }

    #[inline]
    pub(crate) fn set(&mut self, lx: u32, ly: u32, px: u32) {
        let at = ly as usize * self.width as usize + lx as usize;
        self.pixels[at] = px;
    }

    #[inline]
    pub(crate) fn get(&self, lx: u32, ly: u32) -> u32 {
        self.pixels[ly as usize * self.width as usize + lx as usize]
    }
}

/// Conservative absolute-pixel bounding box of one instance, unclamped.
///
/// Layer targets are windows onto the same absolute coordinate space: their
/// width and height are only the local buffer size, so clamping here would cull
/// every primitive whose absolute position sits past it. Bound to the local
/// window in [`local_bounds`] instead.
fn instance_bounds_abs(i: &SoftInstance) -> [i32; 4] {
    let kind = i.params[1] as i32;
    // Effect slots and layers do not rasterize as ordinary quads.
    if kind == 12 || kind == 8 || kind == 9 {
        return [0, 0, 0, 0];
    }
    let grow = match kind {
        1 => i.params[2] * 3.0 + 1.0,
        2 => 0.0,
        3 | 4 | 5 | 6 | 7 | 10 | 11 | 13 | 0 => 1.0 + i.params[2] * 2.0,
        _ => 1.0,
    };
    let [mut x0, mut y0, mut x1, mut y1] = if kind == 2 && i.params[0] != 0.0 {
        // A rotated glyph reaches outside its axis-aligned rect.
        let half = [i.rect[2] * 0.5, i.rect[3] * 0.5];
        let center = [i.rect[0] + half[0], i.rect[1] + half[1]];
        let c = i.params[0].cos();
        let s = i.params[0].sin();
        let mut lo = [f32::INFINITY; 2];
        let mut hi = [f32::NEG_INFINITY; 2];
        for cx in [0.0, i.rect[2]] {
            for cy in [0.0, i.rect[3]] {
                let q = [i.rect[0] + cx - center[0], i.rect[1] + cy - center[1]];
                let r = [center[0] + c * q[0] - s * q[1], center[1] + s * q[0] + c * q[1]];
                lo[0] = lo[0].min(r[0]);
                lo[1] = lo[1].min(r[1]);
                hi[0] = hi[0].max(r[0]);
                hi[1] = hi[1].max(r[1]);
            }
        }
        let _ = half;
        [lo[0] - 1.0, lo[1] - 1.0, hi[0] + 1.0, hi[1] + 1.0]
    } else {
        [
            i.rect[0] - grow,
            i.rect[1] - grow,
            i.rect[0] + i.rect[2] + grow,
            i.rect[1] + i.rect[3] + grow,
        ]
    };
    // Shadow bands carry a negative `uv.z` and cover only a window of the shadow.
    if kind <= 1 && i.uv[2] < 0.0 {
        x0 = x0.max(i.rect[0] + i.uv[0]);
        y0 = y0.max(i.rect[1] + i.uv[1]);
        x1 = x1.min(i.rect[0] - i.uv[2]);
        y1 = y1.min(i.rect[1] + i.uv[3]);
    }
    if i.clip != NO_CLIP {
        let c = clip_bounds(i.clip);
        x0 = x0.max(c[0]);
        y0 = y0.max(c[1]);
        x1 = x1.min(c[2]);
        y1 = y1.min(c[3]);
    }
    [
        x0.floor() as i32,
        y0.floor() as i32,
        x1.ceil() as i32,
        y1.ceil() as i32,
    ]
}

/// Absolute bounds of one instance clipped to a whole width by height surface.
/// Damage tracking works in surface coordinates, where this clamp is the frame.
pub(crate) fn instance_bounds(i: &SoftInstance, width: u32, height: u32) -> [i32; 4] {
    let b = instance_bounds_abs(i);
    let (w, h) = (width as i32, height as i32);
    [b[0].clamp(0, w), b[1].clamp(0, h), b[2].clamp(0, w), b[3].clamp(0, h)]
}

#[inline]
fn local_bounds(t: &Target<'_>, abs: [i32; 4]) -> Option<(u32, u32, u32, u32)> {
    // Wide math: an unclamped bound can sit at the i32 edge, and a layer's
    // origin is then subtracted from it.
    let ox = i64::from(t.ox);
    let oy = i64::from(t.oy);
    let mut x0 = (i64::from(abs[0]) - ox).max(0);
    let mut y0 = (i64::from(abs[1]) - oy).max(0);
    let mut x1 = (i64::from(abs[2]) - ox).min(i64::from(t.width));
    let mut y1 = (i64::from(abs[3]) - oy).min(i64::from(t.height));
    if let Some(d) = t.dirty {
        x0 = x0.max(i64::from(d.x) - ox);
        y0 = y0.max(i64::from(d.y) - oy);
        x1 = x1.min(i64::from(d.x) + i64::from(d.w) - ox);
        y1 = y1.min(i64::from(d.y) + i64::from(d.h) - oy);
    }
    if x0 >= x1 || y0 >= y1 {
        return None;
    }
    Some((x0 as u32, y0 as u32, x1 as u32, y1 as u32))
}

/// Rasterize one ordinary instance into `target`. `false` means it paints nothing.
pub(crate) fn raster_instance(
    inst: &SoftInstance,
    target: &mut Target<'_>,
    glyphs: &GlyphAtlasView<'_>,
    images: &[ImagePageView<'_>],
    profile: PerfProfile,
    srgb_blend: bool,
    scratch: &mut Vec<u32>,
) -> bool {
    let kind = inst.params[1] as i32;
    if kind == 8 || kind == 9 || kind == 12 {
        return false;
    }
    let abs = instance_bounds_abs(inst);
    let b = match local_bounds(target, abs) {
        Some(b) => b,
        None => return false,
    };
    if kind == 0
        && (rounded_rect_fast_path(inst, target, b, srgb_blend)
            || rect_fast_path(inst, target, b, srgb_blend))
    {
        return true;
    }
    if kind == 13 {
        return backdrop_blur(inst, target, profile, srgb_blend, scratch, b);
    }

    // The table lives in a stack slot only on the path that needs it. No heap
    // allocation and no 1 KB copy for the common `exp == 1.0` glyph path.
    let gamma_lut;
    let curve: GlyphCurve<'_> = if kind == 2 {
        let exp = inst.params[3];
        if exp == 1.0 {
            match profile {
                PerfProfile::Retro => GlyphCurve::Linear,
                PerfProfile::Full | PerfProfile::Balanced => GlyphCurve::Stem,
            }
        } else if (b.2 - b.0) as usize * (b.3 - b.1) as usize > 16 {
            gamma_lut = coverage_gamma_lut(exp);
            GlyphCurve::Gamma(&gamma_lut)
        } else {
            GlyphCurve::Pow(exp)
        }
    } else {
        GlyphCurve::Linear
    };
    if kind == 0 && bordered_rect_fast_path(inst, target, b, srgb_blend) {
        return true;
    }
    if kind == 2 && glyph_fast_path(inst, target, glyphs, b, &curve, srgb_blend) {
        return true;
    }
    if kind == 4 && gradient_fast_path(inst, target, b, srgb_blend) {
        return true;
    }
    general_loop(inst, target, glyphs, images, profile, srgb_blend, b, &curve)
}

/// The per-pixel loop shared by every kind. The fast paths skip it only where
/// they cannot prove a pixel both opaque and fully inside a hard clip.
#[allow(clippy::too_many_arguments)] // Same frame context as `raster_instance`.
fn general_loop(
    inst: &SoftInstance,
    target: &mut Target<'_>,
    glyphs: &GlyphAtlasView<'_>,
    images: &[ImagePageView<'_>],
    profile: PerfProfile,
    srgb_blend: bool,
    b: (u32, u32, u32, u32),
    curve: &GlyphCurve<'_>,
) -> bool {
    let kind = inst.params[1] as i32;
    let (bx0, by0, bx1, by1) = b;
    let half = [inst.rect[2] * 0.5, inst.rect[3] * 0.5];
    let center = [inst.rect[0] + half[0], inst.rect[1] + half[1]];
    let sigma = inst.params[2].max(0.01);
    let corner = inst.radii[0].abs().min(half[0].min(half[1]));
    let shadow_n = match profile {
        PerfProfile::Full => 4,
        PerfProfile::Balanced => 2,
        PerfProfile::Retro => 0,
    };
    // Total Gaussian weight of the unclamped quadrature window, so the straight
    // shadow band never pays for `n` `exp()` calls per pixel.
    let shadow_weight = shadow_weight_sum(shadow_n, sigma);
    let fill = inst.fill;
    let border = inst.border;
    let radii = inst.radii;
    let params = inst.params;
    let uv = inst.uv;
    let clip = inst.clip;
    let fade = inst.fade;

    for ly in by0..by1 {
        let sy = target.oy + ly as i32;
        let py = sy as f32 + 0.5;
        for lx in bx0..bx1 {
            let sx = target.ox + lx as i32;
            let px = sx as f32 + 0.5;
            let col = match kind {
                0 => rect_col(inst, [px, py], center, half),
                1 => {
                    // Under an opaque hole the final coverage is zero, so skip
                    // the `erf`/`exp` shadow integral entirely for those pixels.
                    let hole_cov = if uv[2] > 0.0 {
                        let hole = [uv[2] * 0.5, uv[3] * 0.5];
                        let q = [
                            px - (inst.rect[0] + uv[0] + hole[0]),
                            py - (inst.rect[1] + uv[1] + hole[1]),
                        ];
                        let c = clamp01(0.5 + sd_rounded(q, hole, [radii[3]; 4]));
                        if c <= 0.0 {
                            continue;
                        }
                        c
                    } else {
                        1.0
                    };
                    let cov = shadow_cov(
                        [px - center[0], py - center[1]],
                        half,
                        sigma,
                        corner,
                        shadow_n,
                        profile,
                        shadow_weight,
                    ) * hole_cov;
                    scale_col(fill, cov)
                }
                2 => {
                    let c = glyph_coverage(inst, glyphs, [px, py]);
                    scale_col(fill, curve.apply_coverage(c))
                }
                3 => {
                    let d = sd_rounded([px - center[0], py - center[1]], half, radii);
                    let cov = clamp01(0.5 - d);
                    let spread = params[0];
                    let ih = [max0(half[0] - spread), max0(half[1] - spread)];
                    let q = [px - center[0] - uv[0], py - center[1] - uv[1]];
                    let lit = if params[2] < 0.3 {
                        let sr = radii.map(|r| {
                            if r < 0.0 {
                                -(max0(-r - spread))
                            } else {
                                max0(r - spread)
                            }
                        });
                        clamp01(0.5 - sd_rounded(q, ih, sr))
                    } else {
                        let c = max0((radii[0].abs() - spread).min(ih[0].min(ih[1])));
                        shadow_cov(q, ih, params[2].max(0.01), c, shadow_n, profile, shadow_weight)
                    };
                    scale_col(fill, cov * (1.0 - clamp01(lit)))
                }
                4 => {
                    let d = sd_rounded([px - center[0], py - center[1]], half, radii);
                    let soft = params[2].max(0.5);
                    let cov = clamp01(0.5 - d / (soft * 2.0));
                    let t = vertical_gradient_t(py, inst.rect[1], inst.rect[3]);
                    let bottom = uv;
                    if params[0] > 0.0 {
                        let inner = clamp01(0.5 - (d + params[0]) / (soft * 2.0));
                        zip4(fill, inner, [mix(border[0], bottom[0], t), mix(border[1], bottom[1], t), mix(border[2], bottom[2], t), mix(border[3], bottom[3], t)], cov - inner)
                    } else {
                        let m = [mix(fill[0], bottom[0], t), mix(fill[1], bottom[1], t), mix(fill[2], bottom[2], t), mix(fill[3], bottom[3], t)];
                        scale_col(m, cov)
                    }
                }
                5 => {
                    let c = segment_cov(
                        [sx as f32 + 0.5, sy as f32 + 0.5],
                        [radii[0], radii[1]],
                        [radii[2], radii[3]],
                        params[0],
                        params[2] > 0.5,
                    );
                    scale_col(fill, c)
                }
                6 => {
                    let c = triangle_cov(
                        [sx as f32 + 0.5, sy as f32 + 0.5],
                        [radii[0], radii[1]],
                        [radii[2], radii[3]],
                        [uv[0], uv[1]],
                        params[0] as u32,
                    );
                    scale_col(fill, c)
                }
                7 => image_color(inst, images, [px, py], half, center, srgb_blend),
                10 => {
                    let d = sd_rounded([px - center[0], py - center[1]], half, radii);
                    let soft = params[2].max(0.5);
                    let ring = clamp01(0.5 - d / (soft * 2.0))
                        - clamp01(0.5 - (d + params[0]) / (soft * 2.0));
                    let t = clamp01((py - inst.rect[1]) / inst.rect[3].max(1.0));
                    let arc = ring_arc(
                        [sx as f32 + 0.5 - inst.rect[0], sy as f32 + 0.5 - inst.rect[1]],
                        [inst.rect[2], inst.rect[3]],
                        radii,
                        params[0],
                    );
                    let m = [mix(fill[0], border[0], t), mix(fill[1], border[1], t), mix(fill[2], border[2], t), mix(fill[3], border[3], t)];
                    scale_col(m, ring * dash_cov(arc[0], arc[1], [uv[0], uv[1], uv[2]]))
                }
                11 => {
                    let d = sd_rounded([px - center[0], py - center[1]], half, radii);
                    let soft = params[2].max(0.5);
                    let cov = clamp01(0.5 - d / (soft * 2.0));
                    let lower_open = params[0] >= 1.5;
                    let upper_open = params[3] >= 1.5;
                    let t0 = if lower_open { params[0] - 2.0 } else { params[0] };
                    let t1 = if upper_open { params[3] - 2.0 } else { params[3] };
                    let t = if uv[2] > 0.0 {
                        let dx = (px - inst.rect[0] - uv[0]) / uv[2];
                        let dy = (py - inst.rect[1] - uv[1]) / uv[3];
                        dx.hypot(dy)
                    } else {
                        0.5 + (px - center[0]) * uv[0] + (py - center[1]) * uv[1]
                    };
                    if (lower_open && t < t0) || (upper_open && t >= t1) {
                        [0.0; 4]
                    } else {
                        let u = if t1 <= t0 + 1e-6 {
                            if t >= t0 { 1.0 } else { 0.0 }
                        } else {
                            clamp01((t - t0) / (t1 - t0))
                        };
                        let m = [mix(fill[0], border[0], u), mix(fill[1], border[1], u), mix(fill[2], border[2], u), mix(fill[3], border[3], u)];
                        scale_col(m, cov)
                    }
                }
                _ => [0.0; 4],
            };
            if col[3] <= 0.0 {
                continue;
            }
            let a = clip_alpha([px, py], clip, fade);
            if a <= 0.0 {
                continue;
            }
            target.blend(lx, ly, col, a, srgb_blend);
        }
    }
    true
}

/// Test-only entry point that always takes the per-pixel loop, so a fast path
/// can be compared against the reference implementation of the same shader.
#[cfg(test)]
#[allow(clippy::too_many_arguments)] // Mirrors `raster_instance`.
pub(crate) fn render_general(
    inst: &SoftInstance,
    pixels: &mut [u32],
    width: u32,
    height: u32,
    glyphs: &GlyphAtlasView<'_>,
    images: &[ImagePageView<'_>],
    profile: PerfProfile,
    srgb_blend: bool,
) -> bool {
    let mut target = Target {
        pixels,
        width,
        height,
        ox: 0,
        oy: 0,
        dirty: None,
    };
    let abs = instance_bounds_abs(inst);
    let b = match local_bounds(&target, abs) {
        Some(b) => b,
        None => return false,
    };
    let gamma;
    let curve: GlyphCurve<'_> = if (inst.params[1] as i32) == 2 {
        if inst.params[3] == 1.0 {
            GlyphCurve::Stem
        } else {
            gamma = coverage_gamma_lut(inst.params[3]);
            GlyphCurve::Gamma(&gamma)
        }
    } else {
        GlyphCurve::Linear
    };
    general_loop(inst, &mut target, glyphs, images, profile, srgb_blend, b, &curve)
}

/// Reference shadow integral: the plain quadrature, with no straight-band
/// shortcut. Keeps the far-inside early exit, which is compared on its own.
/// Test-only.
#[cfg(test)]
pub(crate) fn shadow_cov_bruteforce(
    q: [f32; 2],
    half: [f32; 2],
    sigma: f32,
    corner: f32,
    n: usize,
) -> f32 {
    if q[0].abs() <= half[0] - 6.0 * sigma && q[1].abs() <= half[1] - corner - 6.0 * sigma {
        return SHADOW_INSIDE;
    }
    let norm = 1.0 / shadow_weight_sum(n, sigma);
    let scale = core::f32::consts::FRAC_1_SQRT_2 / sigma;
    let lo = q[1] - half[1];
    let hi = q[1] + half[1];
    let start = (-3.0 * sigma).clamp(lo, hi);
    let end = (3.0 * sigma).clamp(lo, hi);
    let step = (end - start) / n as f32;
    let mut cdf = 0.5 + 0.5 * gaussian_erf(start * scale);
    let mut v = 0.0;
    for k in 0..n {
        let g = start + step * (k as f32 + 0.5);
        let next = 0.5 + 0.5 * gaussian_erf((start + step * (k + 1) as f32) * scale);
        v += shadow_x(q[0], q[1] - g, sigma, corner, half) * (next - cdf);
        cdf = next;
    }
    v * norm
}

#[inline]
fn zip4(a: [f32; 4], ka: f32, b: [f32; 4], kb: f32) -> [f32; 4] {
    [a[0] * ka + b[0] * kb, a[1] * ka + b[1] * kb, a[2] * ka + b[2] * kb, a[3] * ka + b[3] * kb]
}

#[inline]
fn max0(v: f32) -> f32 {
    v.max(0.0)
}

/// Integer pixel range whose centres sit at least half a pixel inside a hard
/// rectangular clip, so every pixel there has `clip_alpha == 1`. Fast fills
/// stop at this range and the boundary band pays for the per-pixel ramp.
fn clip_core(inst: &SoftInstance, t: &Target<'_>, b: (u32, u32, u32, u32)) -> (u32, u32, u32, u32) {
    if inst.clip == NO_CLIP {
        return b;
    }
    let c = inst.clip;
    let x0 = ((c[0].ceil() as i32) - t.ox).max(b.0 as i32).max(0) as u32;
    let y0 = ((c[1].ceil() as i32) - t.oy).max(b.1 as i32).max(0) as u32;
    let x1 = ((((c[2] - 1.0).floor() as i32) - t.ox).min(b.2 as i32)).max(0) as u32;
    let y1 = ((((c[3] - 1.0).floor() as i32) - t.oy).min(b.3 as i32)).max(0) as u32;
    (x0, y0, x1, y1)
}

/// Exact `KIND_RECT` colour at one device pixel, border included. Shared by the
/// general loop and by the fringe of every rect fast path.
#[inline]
fn rect_col(inst: &SoftInstance, p: [f32; 2], center: [f32; 2], half: [f32; 2]) -> [f32; 4] {
    let d = sd_rounded([p[0] - center[0], p[1] - center[1]], half, inst.radii);
    let soft = inst.params[2].max(0.5);
    let cov = clamp01(0.5 - d / (soft * 2.0));
    if inst.params[0] > 0.0 {
        let inner = clamp01(0.5 - (d + inst.params[0]) / (soft * 2.0));
        zip4(inst.fill, inner, inst.border, cov - inner)
    } else {
        scale_col(inst.fill, cov)
    }
}

#[inline]
fn rect_pixel(
    inst: &SoftInstance,
    t: &mut Target<'_>,
    lx: u32,
    ly: u32,
    center: [f32; 2],
    half: [f32; 2],
    srgb_blend: bool,
) {
    let p = [(t.ox + lx as i32) as f32 + 0.5, (t.oy + ly as i32) as f32 + 0.5];
    let col = rect_col(inst, p, center, half);
    if col[3] <= 0.0 {
        return;
    }
    let a = clip_alpha(p, inst.clip, inst.fade);
    if a <= 0.0 {
        return;
    }
    t.blend(lx, ly, col, a, srgb_blend);
}

fn rect_row_pixels(
    inst: &SoftInstance,
    t: &mut Target<'_>,
    ly: u32,
    b: (u32, u32, u32, u32),
    center: [f32; 2],
    half: [f32; 2],
    srgb_blend: bool,
) {
    for lx in b.0..b.2 {
        rect_pixel(inst, t, lx, ly, center, half, srgb_blend);
    }
}

/// Opaque rectangles use `slice::fill()` over full rows and evaluate the SDF only
/// at the rounded corners and on the clip fringe.
fn rect_fast_path(inst: &SoftInstance, t: &mut Target<'_>, b: (u32, u32, u32, u32), srgb_blend: bool) -> bool {
    if inst.params[1] != 0.0
        || inst.params[0] != 0.0
        || inst.params[2] > 0.5
        || inst.fill[3] < 1.0
        || inst.fade != [0; 4]
        || inst.rect.iter().any(|v| v.fract() != 0.0)
        || inst.radii.iter().any(|v| v.fract() != 0.0)
    {
        return false;
    }
    let core = clip_core(inst, t, b);
    let px = encode_solid(inst.fill, srgb_blend);
    let [x, y, w, h] = inst.rect;
    let half = [w * 0.5, h * 0.5];
    let center = [x + half[0], y + half[1]];
    let r = inst.radii;
    let stride = t.width as usize;
    let ox = t.ox;
    for ly in b.1..b.3 {
        let py = (t.oy + ly as i32) as f32 + 0.5;
        // A row whose centre is closer than half a pixel to the top or bottom
        // edge is not uniformly covered, so every pixel of it is evaluated.
        if ly < core.1 || ly >= core.3 || (py - center[1]).abs() - half[1] > -0.5 + 1e-4 {
            rect_row_pixels(inst, t, ly, b, center, half, srgb_blend);
            continue;
        }
        let rlt = if py < y + r[0] { r[0] } else { 0.0 };
        let rlb = if py > y + h - r[3] { r[3] } else { 0.0 };
        let rrt = if py < y + r[1] { r[1] } else { 0.0 };
        let rrb = if py > y + h - r[2] { r[2] } else { 0.0 };
        let li = rlt.max(rlb);
        let ri = rrt.max(rrb);
        let mid0 = ((x + li).ceil() as i32 - ox).max(b.0 as i32).max(core.0 as i32) as u32;
        let mid1 = (((x + w - ri).floor() as i32 - ox).min(b.2 as i32))
            .min(core.2 as i32)
            .max(0) as u32;
        if mid0 < mid1 {
            let row = ly as usize * stride;
            t.pixels[row + mid0 as usize..row + mid1 as usize].fill(px);
        }
        // Corners and clip fringe: only the columns the fill above skipped.
        if mid0 >= mid1 {
            rect_row_pixels(inst, t, ly, b, center, half, srgb_blend);
        } else {
            for lx in b.0..mid0 {
                rect_pixel(inst, t, lx, ly, center, half, srgb_blend);
            }
            for lx in mid1..b.2 {
                rect_pixel(inst, t, lx, ly, center, half, srgb_blend);
            }
        }
    }
    true
}

/// Radius-free rectangles with a uniform opaque border paint each row with
/// two `slice::fill()` calls. No SDF runs on the straight body.
fn bordered_rect_fast_path(
    inst: &SoftInstance,
    t: &mut Target<'_>,
    b: (u32, u32, u32, u32),
    srgb_blend: bool,
) -> bool {
    let bw = inst.params[0];
    if inst.params[1] != 0.0
        || bw <= 0.0
        || inst.params[2] > 0.5
        || inst.fill[3] < 1.0
        || inst.border[3] < 1.0
        || inst.fade != [0; 4]
        || inst.radii != [0.0; 4]
        || bw.fract() != 0.0
    {
        return false;
    }
    let [x, y, w, h] = inst.rect.map(|v| v as i32);
    if x as f32 != inst.rect[0]
        || y as f32 != inst.rect[1]
        || w as f32 != inst.rect[2]
        || h as f32 != inst.rect[3]
    {
        return false;
    }
    let bw = bw as i32;
    if bw <= 0 || bw * 2 >= w || bw * 2 >= h {
        return false;
    }
    let core = clip_core(inst, t, b);
    let cx0 = core.0 as i32;
    let cx1 = core.2 as i32;
    let inner = encode_solid(inst.fill, srgb_blend);
    let edge = encode_solid(inst.border, srgb_blend);
    let half = [inst.rect[2] * 0.5, inst.rect[3] * 0.5];
    let center = [inst.rect[0] + half[0], inst.rect[1] + half[1]];
    let stride = t.width as usize;
    let ox = t.ox;
    let oy = t.oy;
    let x0 = (x - ox).max(b.0 as i32);
    let x1 = (x + w - ox).min(b.2 as i32);
    let ix0 = (x + bw - ox).max(b.0 as i32);
    let ix1 = (x + w - bw - ox).min(b.2 as i32);
    let iy0 = y + bw;
    let iy1 = y + h - bw;
    for ly in b.1..b.3 {
        let sy = oy + ly as i32;
        if sy < y || sy >= y + h {
            continue;
        }
        if ly < core.1 || ly >= core.3 {
            rect_row_pixels(inst, t, ly, b, center, half, srgb_blend);
            continue;
        }
        let row = ly as usize * stride;
        let ex0 = x0.max(cx0);
        let ex1 = x1.min(cx1);
        if ex0 < ex1 {
            t.pixels[row + ex0 as usize..row + ex1 as usize].fill(edge);
        }
        if sy >= iy0 && sy < iy1 {
            let fx0 = ix0.max(cx0);
            let fx1 = ix1.min(cx1);
            if fx0 < fx1 {
                t.pixels[row + fx0 as usize..row + fx1 as usize].fill(inner);
            }
        }
        // Clip fringe: the columns no fill above could reach. The inner span is
        // always inside the edge span, so only two side bands are left.
        if ex0 >= ex1 {
            rect_row_pixels(inst, t, ly, b, center, half, srgb_blend);
        } else {
            for lx in b.0..ex0 as u32 {
                rect_pixel(inst, t, lx, ly, center, half, srgb_blend);
            }
            for lx in ex1 as u32..b.2 {
                rect_pixel(inst, t, lx, ly, center, half, srgb_blend);
            }
        }
    }
    true
}

/// Fill a clipped absolute-x span of one row. All pixels are opaque and inside
/// the hard clip core, so a direct write is an exact over-blend of alpha 1.
#[inline]
fn fill_span(
    t: &mut Target<'_>,
    row: usize,
    x0: i32,
    x1: i32,
    b: (u32, u32, u32, u32),
    core: (i32, i32),
    px: u32,
) {
    let lo = x0.max(b.0 as i32).max(core.0);
    let hi = x1.min(b.2 as i32).min(core.1);
    if lo < hi {
        t.pixels[row + lo as usize..row + hi as usize].fill(px);
    }
}

/// Uniform-radius opaque cards with integer geometry. Straight rows use three
/// `slice::fill()` spans; only the four corner bands evaluate the SDF. With a
/// border the left/right spans are O(bw) writes, never per-pixel SDF calls.
fn rounded_rect_fast_path(
    inst: &SoftInstance,
    t: &mut Target<'_>,
    b: (u32, u32, u32, u32),
    srgb_blend: bool,
) -> bool {
    if inst.params[1] != 0.0
        || inst.params[2] > 0.5
        || inst.fill[3] < 1.0
        || inst.fade != [0; 4]
    {
        return false;
    }
    let bw = inst.params[0];
    if bw < 0.0 || (bw > 0.0 && (inst.border[3] < 1.0 || bw.fract() != 0.0)) {
        return false;
    }
    let radius = inst.radii[0];
    if radius <= 0.0 || inst.radii != [radius; 4] || radius.fract() != 0.0 {
        return false;
    }
    let [x, y, w, h] = inst.rect.map(|v| v as i32);
    if x as f32 != inst.rect[0]
        || y as f32 != inst.rect[1]
        || w as f32 != inst.rect[2]
        || h as f32 != inst.rect[3]
        || w <= 0
        || h <= 0
        || radius * 2.0 > (w as f32).min(h as f32)
    {
        return false;
    }
    let bw = bw as i32;
    if bw * 2 >= w || bw * 2 >= h {
        return false;
    }
    let r = radius as i32;
    let core = clip_core(inst, t, b);
    let cx = (core.0 as i32, core.2 as i32);
    let inner = encode_solid(inst.fill, srgb_blend);
    let edge = encode_solid(inst.border, srgb_blend);
    let stride = t.width as usize;
    let ox = t.ox;
    let oy = t.oy;
    let half = [inst.rect[2] * 0.5, inst.rect[3] * 0.5];
    let center = [inst.rect[0] + half[0], inst.rect[1] + half[1]];
    let lx = x - ox;
    let y0 = (y - oy).max(b.1 as i32);
    let y1 = (y + h - oy).min(b.3 as i32);
    for ly in y0 as u32..y1 as u32 {
        let sy = oy + ly as i32;
        let row = ly as usize * stride;
        if ly < core.1 || ly >= core.3 {
            rect_row_pixels(inst, t, ly, b, center, half, srgb_blend);
            continue;
        }
        if sy >= y + r && sy < y + h - r {
            // Straight vertical edges: the whole row is covered, so only the
            // fixed-width border spans and the inner span need a fill.
            fill_span(t, row, lx, lx + bw, b, cx, edge);
            fill_span(t, row, lx + bw, lx + w - bw, b, cx, inner);
            fill_span(t, row, lx + w - bw, lx + w, b, cx, edge);
        } else {
            // Corner rows: the span between the two corner bands is flat. Its
            // nearest edge is horizontal, so the whole span is border or fill.
            let flat = if sy < y + bw || sy >= y + h - bw { edge } else { inner };
            fill_span(t, row, lx + r, lx + w - r, b, cx, flat);
            for (lo, hi) in [(lx, lx + r), (lx + w - r, lx + w)] {
                let l0 = lo.max(b.0 as i32).max(cx.0);
                let l1 = hi.min(b.2 as i32).min(cx.1);
                for lxx in l0..l1 {
                    let p = [(ox + lxx) as f32 + 0.5, sy as f32 + 0.5];
                    let col = rect_col(inst, p, center, half);
                    t.blend(lxx as u32, ly, col, 1.0, srgb_blend);
                }
            }
        }
        // Clip fringe: the columns no span above could reach.
        let w0 = lx.max(cx.0).max(b.0 as i32).max(0) as u32;
        let w1 = ((lx + w).min(cx.1).min(b.2 as i32)).max(0) as u32;
        if w0 >= w1 {
            rect_row_pixels(inst, t, ly, b, center, half, srgb_blend);
        } else {
            for lxx in b.0..w0 {
                rect_pixel(inst, t, lxx, ly, center, half, srgb_blend);
            }
            for lxx in w1..b.2 {
                rect_pixel(inst, t, lxx, ly, center, half, srgb_blend);
            }
        }
    }
    true
}

/// `KIND_GRADIENT` with square corners, no border and no clip: the colour only
/// varies with `y`, so the interpolated word is computed once per row and the
/// straight part of it becomes one `slice::fill()` (opaque) or one blend span.
fn gradient_fast_path(
    inst: &SoftInstance,
    t: &mut Target<'_>,
    b: (u32, u32, u32, u32),
    srgb_blend: bool,
) -> bool {
    if inst.params[1] != 4.0
        || inst.params[0] != 0.0
        || inst.params[2] > 0.5
        || inst.clip != NO_CLIP
        || inst.fade != [0; 4]
        || inst.radii != [0.0; 4]
    {
        return false;
    }
    let [x, y, w, h] = inst.rect;
    if w <= 0.0 || h <= 0.0 {
        return false;
    }
    let half = [w * 0.5, h * 0.5];
    let center = [x + half[0], y + half[1]];
    let top = inst.fill;
    let bottom = inst.uv;
    let stride = t.width as usize;
    let ox = t.ox;
    for ly in b.1..b.3 {
        let py = (t.oy + ly as i32) as f32 + 0.5;
        let tt = vertical_gradient_t(py, y, h);
        let m = [
            mix(top[0], bottom[0], tt),
            mix(top[1], bottom[1], tt),
            mix(top[2], bottom[2], tt),
            mix(top[3], bottom[3], tt),
        ];
        if m[3] <= 0.0 {
            continue;
        }
        let mut s0 = 0u32;
        let mut s1 = 0u32;
        // Inside the row the coverage is exactly 1 for every pixel whose centre
        // is half a pixel away from the left and right edges.
        if (py - center[1]).abs() - half[1] <= -0.5 + 1e-4 {
            s0 = (x.ceil() as i32 - ox).max(b.0 as i32).max(0) as u32;
            s1 = (((x + w - 1.0).floor() as i32) + 1 - ox).min(b.2 as i32).max(0) as u32;
            if s0 < s1 {
                let row = ly as usize * stride;
                if m[3] >= 1.0 {
                    t.pixels[row + s0 as usize..row + s1 as usize].fill(encode_solid(m, srgb_blend));
                } else {
                    for lx in s0..s1 {
                        t.blend(lx, ly, m, 1.0, srgb_blend);
                    }
                }
            }
        }
        // Edge columns and edge rows keep the exact signed-distance ramp.
        for lx in b.0..b.2 {
            if lx >= s0 && lx < s1 {
                continue;
            }
            let px = (ox + lx as i32) as f32 + 0.5;
            let d = sd_rounded([px - center[0], py - center[1]], half, [0.0; 4]);
            let cov = clamp01(0.5 - d);
            if cov <= 0.0 {
                continue;
            }
            t.blend(lx, ly, m, cov, srgb_blend);
        }
    }
    true
}

/// Unscaled, unrotated glyphs read the atlas byte directly. The page and row
/// are resolved once; each pixel is a byte load plus one curve lookup.
fn glyph_fast_path(
    inst: &SoftInstance,
    t: &mut Target<'_>,
    glyphs: &GlyphAtlasView<'_>,
    b: (u32, u32, u32, u32),
    curve: &GlyphCurve,
    srgb_blend: bool,
) -> bool {
    if inst.clip != NO_CLIP
        || inst.fade != [0; 4]
        || inst.params[0] != 0.0
        || inst.uv[2] > 0.0
    {
        return false;
    }
    let size = glyphs.size as i32;
    let base_x = inst.uv[0] as i32;
    let base_y = inst.uv[1] as i32;
    if size <= 0 || base_y < 0 {
        return false;
    }
    let page = (base_y / size) as usize;
    let data = match glyphs.pages.get(page) {
        Some(d) => *d,
        None => return false,
    };
    let uy = base_y - (page * size as usize) as i32;
    let fill = inst.fill;
    // The four premultiplied linear channels are hoisted once, so the hot loop
    // never re-reads the instance record per pixel.
    let [fr, fg, fb, fa] = fill;
    // Premultiplied sRGB source, built on first use for each atlas byte: an
    // antialiased stem repeats its mid tones, so the encode runs a few dozen
    // times per glyph instead of once per pixel.
    let mut src_cache = [0u32; 256];
    let integer_origin = inst.rect[0].fract() == 0.0 && inst.rect[1].fract() == 0.0;
    let rx = inst.rect[0];
    let ry = inst.rect[1];
    let rxi = rx as i32;
    let ryi = ry as i32;
    let ox = t.ox;
    let oy = t.oy;
    let stride = t.width as usize;
    for ly in b.1..b.3 {
        let sy = oy + ly as i32;
        let dy = if integer_origin { sy - ryi } else { (sy as f32 + 0.5 - ry).floor() as i32 };
        let y = uy + dy;
        if y < 0 || y >= size {
            continue;
        }
        let row_at = y as usize * size as usize;
        for lx in b.0..b.2 {
            let sx = ox + lx as i32;
            let dx = if integer_origin { sx - rxi } else { (sx as f32 + 0.5 - rx).floor() as i32 };
            let x = base_x + dx;
            if x < 0 || x >= size {
                continue;
            }
            let byte = data[row_at + x as usize];
            let cov = curve.apply_byte(byte);
            if cov <= 0.0 {
                continue;
            }
            let at = ly as usize * stride + lx as usize;
            let dst = t.pixels[at];
            t.pixels[at] = if srgb_blend {
                let mut src = src_cache[byte as usize];
                if src == 0 {
                    src = encode_covered_srgb(fill, cov);
                    src_cache[byte as usize] = src;
                }
                blend_over_u32(dst, src)
            } else {
                blend_linear_bgra(dst, [fr * cov, fg * cov, fb * cov, fa * cov])
            };
        }
    }
    true
}

/// Abramowitz-Stegun 7.1.27, the same polynomial as `erf2` in `shader.wgsl`.
///
/// The approximation is `1 - 1/r^4`: squaring `r` only once leaves a CDF that
/// is far too shallow, which turns the Gaussian shadow into a long dark halo.
#[inline]
fn gaussian_erf(x: f32) -> f32 {
    let s = if x > 0.0 { 1.0 } else if x < 0.0 { -1.0 } else { 0.0 };
    let a = x.abs();
    let r = 1.0 + (0.278393 + (0.230389 + 0.078108 * (a * a)) * a) * a;
    let r2 = r * r;
    s - s / (r2 * r2)
}

#[inline]
fn shadow_x(x: f32, y: f32, sigma: f32, corner: f32, half: [f32; 2]) -> f32 {
    let delta = (half[1] - corner - y.abs()).min(0.0);
    let curved = half[0] - corner + (corner * corner - delta * delta).max(0.0).sqrt();
    let scale = core::f32::consts::FRAC_1_SQRT_2 / sigma;
    let lo = 0.5 + 0.5 * gaussian_erf((x - curved) * scale);
    let hi = 0.5 + 0.5 * gaussian_erf((x + curved) * scale);
    hi - lo
}

/// Total Gaussian mass of the `[-3σ, 3σ]` window every shadow profile samples.
///
/// One value per instance, so a straight shadow band never repeats the
/// quadrature. `n == 0` is the Retro profile, which draws a flat rim instead.
pub(crate) fn shadow_weight_sum(n: usize, sigma: f32) -> f32 {
    if n == 0 || sigma <= 0.0 {
        return 0.0;
    }
    let scale = core::f32::consts::FRAC_1_SQRT_2 / sigma;
    0.5 * (gaussian_erf(3.0 * sigma * scale) - gaussian_erf(-3.0 * sigma * scale))
}

pub(crate) fn shadow_cov(
    q: [f32; 2],
    half: [f32; 2],
    sigma: f32,
    corner: f32,
    n: usize,
    profile: PerfProfile,
    weight_sum: f32,
) -> f32 {
    if profile == PerfProfile::Retro {
        // Clean elevation rim: a 2 px linear falloff hugging the border, over a
        // flat interior. No `erf` or `exp`, so Retro stays the cheapest
        // profile. It must run before the far-inside early exit: that exit is a
        // full-strength shadow, while Retro's plate is deliberately lighter.
        let d = sd_rounded(q, half, [corner; 4]).max(0.0);
        return 0.28 * (1.0 - (d * 0.5).min(1.0));
    }
    if q[0].abs() <= half[0] - 6.0 * sigma && q[1].abs() <= half[1] - corner - 6.0 * sigma {
        return SHADOW_INSIDE;
    }
    let straight = half[1] - corner;
    // Straight horizontal band: the cross-section of the rounded rect does not
    // change over the whole quadrature window, so every sample shares the same
    // `shadow_x` and only its Gaussian weights differ. Two `erf` calls replace
    // `n` cell masses, which is most of a card or window shadow. The window is
    // full there, so the normalized weights make the band the closed-form x
    // integral.
    if weight_sum > 0.0 && straight >= 3.0 * sigma && q[1].abs() <= straight - 3.0 * sigma {
        let scale = core::f32::consts::FRAC_1_SQRT_2 / sigma;
        let lo = 0.5 + 0.5 * gaussian_erf((q[0] - half[0]) * scale);
        let hi = 0.5 + 0.5 * gaussian_erf((q[0] + half[0]) * scale);
        return hi - lo;
    }
    // Off the straight band the window may be cut by the box's own top or
    // bottom edge. Weight each slice by the Gaussian mass it actually covers:
    // a midpoint weight would lose 22% of the mass for the two-sample Balanced
    // window, and normalizing that guess stretches the shadow past its edge.
    let norm = if weight_sum > 0.0 { 1.0 / weight_sum } else { 0.0 };
    let scale = core::f32::consts::FRAC_1_SQRT_2 / sigma;
    let lo = q[1] - half[1];
    let hi = q[1] + half[1];
    let start = (-3.0 * sigma).clamp(lo, hi);
    let end = (3.0 * sigma).clamp(lo, hi);
    let step = (end - start) / n as f32;
    let mut cdf = 0.5 + 0.5 * gaussian_erf(start * scale);
    let mut v = 0.0;
    for k in 0..n {
        let g = start + step * (k as f32 + 0.5);
        let next = 0.5 + 0.5 * gaussian_erf((start + step * (k + 1) as f32) * scale);
        v += shadow_x(q[0], q[1] - g, sigma, corner, half) * (next - cdf);
        cdf = next;
    }
    v * norm
}

#[inline]
fn atlas_byte(glyphs: &GlyphAtlasView<'_>, base_x: i32, base_y: i32, dx: i32, dy: i32) -> f32 {
    let size = glyphs.size as i32;
    if size <= 0 || base_y < 0 {
        return 0.0;
    }
    let page = (base_y / size) as usize;
    let uy = base_y - (page * size as usize) as i32;
    let data = match glyphs.pages.get(page) {
        Some(d) => *d,
        None => return 0.0,
    };
    let x = base_x + dx;
    let y = uy + dy;
    if x < 0 || y < 0 || x >= size || y >= size {
        return 0.0;
    }
    let at = (y as usize) * size as usize + x as usize;
    f32::from(data.get(at).copied().unwrap_or(0)) * (1.0 / 255.0)
}

fn glyph_coverage(inst: &SoftInstance, glyphs: &GlyphAtlasView<'_>, screen: [f32; 2]) -> f32 {
    let uv = inst.uv;
    let rotated = inst.params[0] != 0.0;
    // Turned glyphs sample at the unturned screen point, filtered.
    let p = if rotated {
        let c = inst.params[0].cos();
        let s = inst.params[0].sin();
        let center = [inst.rect[0] + inst.rect[2] * 0.5, inst.rect[1] + inst.rect[3] * 0.5];
        let d = [screen[0] - center[0], screen[1] - center[1]];
        [center[0] + c * d[0] + s * d[1], center[1] + c * d[1] - s * d[0]]
    } else {
        screen
    };
    let span = if uv[2] > 0.0 { [uv[2], uv[3]] } else { [inst.rect[2], inst.rect[3]] };
    let scaled = uv[2] > 0.0 || rotated;
    if !scaled {
        let dx = (p[0] - inst.rect[0]).floor() as i32;
        let dy = (p[1] - inst.rect[1]).floor() as i32;
        return atlas_byte(glyphs, uv[0] as i32, uv[1] as i32, dx, dy);
    }
    let lx = (p[0] - inst.rect[0]) * span[0] / inst.rect[2].max(1e-6) - 0.5;
    let ly = (p[1] - inst.rect[1]) * span[1] / inst.rect[3].max(1e-6) - 0.5;
    let bx = lx.floor();
    let by = ly.floor();
    let fx = lx - bx;
    let fy = ly - by;
    let a = atlas_byte(glyphs, uv[0] as i32, uv[1] as i32, bx as i32, by as i32);
    let b = atlas_byte(glyphs, uv[0] as i32, uv[1] as i32, bx as i32 + 1, by as i32);
    let c = atlas_byte(glyphs, uv[0] as i32, uv[1] as i32, bx as i32, by as i32 + 1);
    let d = atlas_byte(glyphs, uv[0] as i32, uv[1] as i32, bx as i32 + 1, by as i32 + 1);
    mix(mix(a, b, fx), mix(c, d, fx), fy)
}

#[inline]
fn image_texel(images: &[ImagePageView<'_>], x: i32, y: i32, premultiplied: bool, srgb_blend: bool) -> [f32; 4] {
    let first = match images.first() {
        Some(p) => p,
        None => return [0.0; 4],
    };
    if first.height == 0 || y < 0 || x < 0 {
        return [0.0; 4];
    }
    let ph = first.height as i32;
    let page = (y / ph) as usize;
    let py = y - (page * ph as usize) as i32;
    let p = match images.get(page) {
        Some(p) => p,
        None => return [0.0; 4],
    };
    if py >= p.height as i32 || x >= p.width as i32 {
        return [0.0; 4];
    }
    let at = (py as usize * p.width as usize + x as usize) * 4;
    let b = match p.data.get(at..at + 4) {
        Some(b) => b,
        None => return [0.0; 4],
    };
    let a = f32::from(b[3]) / 255.0;
    let mut c = [
        f32::from(b[0]) / 255.0,
        f32::from(b[1]) / 255.0,
        f32::from(b[2]) / 255.0,
        a,
    ];
    if !srgb_blend {
        for v in c[..3].iter_mut() {
            *v = SRGB_TO_LIN[(v.clamp(0.0, 1.0) * 255.0 + 0.5) as usize];
        }
    }
    if !premultiplied {
        for v in c[..3].iter_mut() {
            *v *= a;
        }
    }
    c
}

#[allow(clippy::too_many_arguments)]
fn image_color(
    inst: &SoftInstance,
    images: &[ImagePageView<'_>],
    p: [f32; 2],
    half: [f32; 2],
    center: [f32; 2],
    srgb_blend: bool,
) -> [f32; 4] {
    let uv = inst.uv;
    let lo = [uv[0] as i32, uv[1] as i32];
    let hi = [lo[0] + uv[2] as i32 - 1, lo[1] + uv[3] as i32 - 1];
    let lx = (p[0] - inst.rect[0]) * uv[2] / inst.rect[2].max(1e-6) - 0.5;
    let ly = (p[1] - inst.rect[1]) * uv[3] / inst.rect[3].max(1e-6) - 0.5;
    let bx_f = lx.floor();
    let by_f = ly.floor();
    let fx = lx - bx_f;
    let fy = ly - by_f;
    let bx = bx_f as i32;
    let by = by_f as i32;
    let x0 = (lo[0] + bx).clamp(lo[0], hi[0]);
    let y0 = (lo[1] + by).clamp(lo[1], hi[1]);
    let x1 = (x0 + 1).clamp(lo[0], hi[0]);
    let y1 = (y0 + 1).clamp(lo[1], hi[1]);
    let premultiplied = inst.params[2] > 0.5;
    let a = image_texel(images, x0, y0, premultiplied, srgb_blend);
    let b = image_texel(images, x1, y0, premultiplied, srgb_blend);
    let c = image_texel(images, x0, y1, premultiplied, srgb_blend);
    let d = image_texel(images, x1, y1, premultiplied, srgb_blend);
    let top = [mix(a[0], b[0], fx), mix(a[1], b[1], fx), mix(a[2], b[2], fx), mix(a[3], b[3], fx)];
    let bottom = [mix(c[0], d[0], fx), mix(c[1], d[1], fx), mix(c[2], d[2], fx), mix(c[3], d[3], fx)];
    let tex = [
        mix(top[0], bottom[0], fy),
        mix(top[1], bottom[1], fy),
        mix(top[2], bottom[2], fy),
        mix(top[3], bottom[3], fy),
    ];
    let cov = clamp01(0.5 - sd_rounded([p[0] - center[0], p[1] - center[1]], half, inst.radii));
    scale_col(tex, inst.fill[3] * cov)
}

fn segment_cov(p: [f32; 2], a: [f32; 2], b: [f32; 2], hw: f32, round: bool) -> f32 {
    let w = hw.max(0.5);
    let weight = (hw * 2.0).min(1.0);
    let ab = [b[0] - a[0], b[1] - a[1]];
    let len = ab[0].hypot(ab[1]);
    let ap = [p[0] - a[0], p[1] - a[1]];
    let d = if len < 1e-4 {
        if !round {
            return 0.0;
        }
        ap[0].hypot(ap[1]) - w
    } else {
        let dir = [ab[0] / len, ab[1] / len];
        let along = ap[0] * dir[0] + ap[1] * dir[1];
        if round {
            let t = along.clamp(0.0, len);
            (ap[0] - dir[0] * t).hypot(ap[1] - dir[1] * t) - w
        } else {
            let across = (dir[0] * ap[1] - dir[1] * ap[0]).abs();
            let qx = (along - len * 0.5).abs() - len * 0.5;
            let qy = across - w;
            qx.max(qy).min(0.0) + (qx.max(0.0)).hypot(qy.max(0.0))
        }
    };
    clamp01(0.5 - d) * weight
}

#[inline]
fn edge(p: [f32; 2], a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> f32 {
    let e = [b[0] - a[0], b[1] - a[1]];
    let l = e[0].hypot(e[1]).max(1e-6);
    let n = [-e[1] / l, e[0] / l];
    let s = if (c[0] - a[0]) * n[0] + (c[1] - a[1]) * n[1] >= 0.0 { 1.0 } else { -1.0 };
    ((p[0] - a[0]) * n[0] + (p[1] - a[1]) * n[1]) * s
}

#[inline]
fn owns(p: [f32; 2], a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> bool {
    let swap = a[0] > b[0] || (a[0] == b[0] && a[1] > b[1]);
    let lo = if swap { b } else { a };
    let hi = if swap { a } else { b };
    let e = [hi[0] - lo[0], hi[1] - lo[1]];
    let side = e[0] * (c[1] - lo[1]) - e[1] * (c[0] - lo[0]);
    let v = e[0] * (p[1] - lo[1]) - e[1] * (p[0] - lo[0]);
    if side > 0.0 { v >= 0.0 } else { v < 0.0 }
}

#[inline]
fn soft_edge(p: [f32; 2], a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> f32 {
    let d = edge(p, a, b, c);
    let e = [b[0] - a[0], b[1] - a[1]];
    let t = ((p[0] - a[0]) * e[0] + (p[1] - a[1]) * e[1]) / (e[0] * e[0] + e[1] * e[1]).max(1e-6);
    if t < 0.0 || t > 1.0 {
        return if d >= 0.0 { 1.0 } else { 0.0 };
    }
    clamp01(d + 0.5)
}

fn triangle_cov(p: [f32; 2], a: [f32; 2], b: [f32; 2], c: [f32; 2], aa: u32) -> f32 {
    let mut cov = 1.0;
    if aa & 1 != 0 {
        cov *= soft_edge(p, a, b, c);
    } else if !owns(p, a, b, c) {
        return 0.0;
    }
    if aa & 2 != 0 {
        cov *= soft_edge(p, b, c, a);
    } else if !owns(p, b, c, a) {
        return 0.0;
    }
    if aa & 4 != 0 {
        cov *= soft_edge(p, c, a, b);
    } else if !owns(p, c, a, b) {
        return 0.0;
    }
    cov
}

fn ring_arc(p: [f32; 2], size: [f32; 2], radii: [f32; 4], bw: f32) -> [f32; 2] {
    let h = bw * 0.5;
    let half = [size[0] * 0.5, size[1] * 0.5];
    let m = half[0].min(half[1]);
    let rc = radii.map(|r| (r.abs().min(m) - h).max(0.0));
    let e = rc.map(|r| r + h);
    let arc = rc.map(|r| r * 1.5707964);
    let s_tr = (size[0] - bw - rc[0] - rc[1]).max(0.0);
    let s_right = s_tr + arc[1];
    let s_br = s_right + (size[1] - bw - rc[1] - rc[2]).max(0.0);
    let s_bottom = s_br + arc[2];
    let s_bl = s_bottom + (size[0] - bw - rc[2] - rc[3]).max(0.0);
    let s_left = s_bl + arc[3];
    let s_tl = s_left + (size[1] - bw - rc[3] - rc[0]).max(0.0);
    let top = p[0] - e[0];
    let right = s_right + p[1] - e[1];
    let bottom = s_bottom + size[0] - e[2] - p[0];
    let left = s_left + size[1] - e[3] - p[1];
    let s = if p[0] > half[0] {
        if p[1] > half[1] {
            let v = [p[0] - (size[0] - e[2]), p[1] - (size[1] - e[2])];
            if v[0] > 0.0 && v[1] > 0.0 {
                s_br + v[1].atan2(v[0]) * rc[2]
            } else if size[0] - p[0] < size[1] - p[1] { right } else { bottom }
        } else {
            let v = [p[0] - (size[0] - e[1]), p[1] - e[1]];
            if v[0] > 0.0 && v[1] < 0.0 {
                s_tr + v[0].atan2(-v[1]) * rc[1]
            } else if size[0] - p[0] < p[1] { right } else { top }
        }
    } else if p[1] > half[1] {
        let v = [p[0] - e[3], p[1] - (size[1] - e[3])];
        if v[0] < 0.0 && v[1] > 0.0 {
            s_bl + (-v[0]).atan2(v[1]) * rc[3]
        } else if p[0] < size[1] - p[1] { left } else { bottom }
    } else {
        let v = [p[0] - e[0], p[1] - e[0]];
        if v[0] < 0.0 && v[1] < 0.0 {
            s_tl + (-v[1]).atan2(-v[0]) * rc[0]
        } else if p[0] < p[1] { left } else { top }
    };
    [s, s_tl + arc[0]]
}

#[inline]
fn dash_cov(s: f32, total: f32, d: [f32; 3]) -> f32 {
    let nominal = d[0] + d[1];
    if nominal <= 0.0 {
        return 0.0;
    }
    let k = total.max(0.001) / ((total / nominal + 0.5).floor().max(1.0) * nominal);
    let period = nominal * k;
    let dash = d[0] * k;
    let a = s + d[2] * k - dash * 0.5;
    let m = a - period * (a / period + 0.5).floor();
    clamp01(dash * 0.5 - m.abs() + 0.5)
}

/// Backdrop blur. Full does a two-pass box blur at native resolution; Balanced
/// blurs a 2x-downsampled copy; Retro just tints the backdrop translucently.
fn backdrop_blur(
    inst: &SoftInstance,
    t: &mut Target<'_>,
    profile: PerfProfile,
    srgb_blend: bool,
    scratch: &mut Vec<u32>,
    b: (u32, u32, u32, u32),
) -> bool {
    let (x0, y0, x1, y1) = b;
    let bw = (x1 - x0) as usize;
    let bh = (y1 - y0) as usize;
    let sigma = inst.params[0].clamp(0.0, 64.0);
    let radius = match profile {
        PerfProfile::Full => (sigma * 0.6 + 0.5) as usize,
        PerfProfile::Balanced => (sigma * 0.3 + 0.5) as usize,
        PerfProfile::Retro => 0,
    };
    let half = [inst.rect[2] * 0.5, inst.rect[3] * 0.5];
    let center = [inst.rect[0] + half[0], inst.rect[1] + half[1]];
    if radius == 0 {
        // Clean translucent tint, cut by the same rounded clip as the shader.
        for ly in y0..y1 {
            let py = t.oy + ly as i32;
            for lx in x0..x1 {
                let sx = t.ox + lx as i32;
                let p = [sx as f32 + 0.5, py as f32 + 0.5];
                let cov = clamp01(0.5 - sd_rounded(
                    [p[0] - center[0], p[1] - center[1]],
                    half,
                    inst.radii,
                )) * inst.fill[3] * 0.35;
                let a = clip_alpha(p, inst.clip, inst.fade);
                if cov > 0.0 && a > 0.0 {
                    t.blend(lx, ly, inst.fill, cov * a, srgb_blend);
                }
            }
        }
        return true;
    }

    // Snapshot the region before writing anything back. One reusable scratch
    // vector holds the snapshot, the work buffer and the blur's second pass.
    let snapshot = bw * bh;
    let scale = if profile == PerfProfile::Balanced { 2 } else { 1 };
    let sw = bw.div_ceil(scale);
    let sh = bh.div_ceil(scale);
    let small_len = sw * sh;
    scratch.resize(snapshot + small_len * 2, 0);
    for y in 0..bh {
        let row = (y0 + y as u32) as usize * t.width as usize + x0 as usize;
        scratch[y * bw..y * bw + bw].copy_from_slice(&t.pixels[row..row + bw]);
    }
    let (region, rest) = scratch.split_at_mut(snapshot);
    let (small, tmp) = rest.split_at_mut(small_len);
    if scale == 1 {
        small.copy_from_slice(region);
    } else {
        for y in 0..sh {
            for x in 0..sw {
                let mut acc = [0u32; 4];
                for dy in 0..2 {
                    for dx in 0..2 {
                        let sx = (x * 2 + dx).min(bw - 1);
                        let sy = (y * 2 + dy).min(bh - 1);
                        let px = region[sy * bw + sx].to_le_bytes();
                        for c in 0..4 {
                            acc[c] += u32::from(px[c]);
                        }
                    }
                }
                small[y * sw + x] = u32::from_le_bytes(acc.map(|v| (v / 4) as u8));
            }
        }
    }
    let br = radius / scale;
    box_blur_rows(small, tmp, sw, sh, br);
    box_blur_cols(tmp, small, sw, sh, br);

    for ly in y0..y1 {
        let py = t.oy + ly as i32;
        for lx in x0..x1 {
            let sx = t.ox + lx as i32;
            let p = [sx as f32 + 0.5, py as f32 + 0.5];
            let cov = clamp01(0.5 - sd_rounded(
                [p[0] - center[0], p[1] - center[1]],
                half,
                inst.radii,
            )) * inst.fill[3] * clip_alpha(p, inst.clip, inst.fade);
            if cov <= 0.0 {
                continue;
            }
            let px = if scale == 1 {
                small[(ly - y0) as usize * bw + (lx - x0) as usize]
            } else {
                let fx = ((lx - x0) as f32 + 0.5) / scale as f32 - 0.5;
                let fy = ((ly - y0) as f32 + 0.5) / scale as f32 - 0.5;
                let bx = fx.floor() as i32;
                let by = fy.floor() as i32;
                let ax = fx - bx as f32;
                let ay = fy - by as f32;
                let tx = bx.clamp(0, sw as i32 - 1) as usize;
                let ty = by.clamp(0, sh as i32 - 1) as usize;
                let tx1 = (bx + 1).clamp(0, sw as i32 - 1) as usize;
                let ty1 = (by + 1).clamp(0, sh as i32 - 1) as usize;
                let a = small[ty * sw + tx].to_le_bytes();
                let bb = small[ty * sw + tx1].to_le_bytes();
                let c = small[ty1 * sw + tx].to_le_bytes();
                let d = small[ty1 * sw + tx1].to_le_bytes();
                let mut out = [0u8; 4];
                for k in 0..4 {
                    let top = f32::from(a[k]) * (1.0 - ax) + f32::from(bb[k]) * ax;
                    let bottom = f32::from(c[k]) * (1.0 - ax) + f32::from(d[k]) * ax;
                    out[k] = (top * (1.0 - ay) + bottom * ay) as u8;
                }
                u32::from_le_bytes(out)
            };
            // Gamma frames already hold encoded bytes, so they must not be
            // decoded: the blend would encode them a second time.
            let col = if srgb_blend {
                let [b, g, r, a] = px.to_le_bytes();
                [
                    f32::from(r) * (1.0 / 255.0),
                    f32::from(g) * (1.0 / 255.0),
                    f32::from(b) * (1.0 / 255.0),
                    f32::from(a) * (1.0 / 255.0),
                ]
            } else {
                crate::lut::decode_bgra_u32(px)
            };
            t.blend(lx, ly, col, cov, srgb_blend);
        }
    }
    true
}

/// Separable box blur, rows first. Each output pixel averages the clamped
/// `[x-r, x+r]` window with a running sum, so the cost is O(width).
fn box_blur_rows(src: &[u32], dst: &mut [u32], w: usize, h: usize, r: usize) {
    if w == 0 || h == 0 || src.len() < w * h || dst.len() < w * h {
        return;
    }
    let r = r.min(w / 2);
    for y in 0..h {
        let row = y * w;
        let mut acc = [0u64; 4];
        for x in 0..=r {
            let px = src[row + x].to_le_bytes();
            for k in 0..4 {
                acc[k] += u64::from(px[k]);
            }
        }
        for x in 0..w {
            let hi = (x + r).min(w - 1);
            let lo = x.saturating_sub(r);
            if x > 0 {
                let prev_hi = (x - 1 + r).min(w - 1);
                let prev_lo = (x - 1).saturating_sub(r);
                if hi > prev_hi {
                    let add = src[row + hi].to_le_bytes();
                    for k in 0..4 {
                        acc[k] += u64::from(add[k]);
                    }
                }
                if lo > prev_lo {
                    let sub = src[row + prev_lo].to_le_bytes();
                    for k in 0..4 {
                        acc[k] -= u64::from(sub[k]);
                    }
                }
            }
            let n = (hi - lo + 1) as u64;
            dst[row + x] = u32::from_le_bytes(acc.map(|v| (v / n) as u8));
        }
    }
}

/// Second pass of the separable box blur, over columns.
fn box_blur_cols(src: &[u32], dst: &mut [u32], w: usize, h: usize, r: usize) {
    if w == 0 || h == 0 || src.len() < w * h || dst.len() < w * h {
        return;
    }
    let r = r.min(h / 2);
    for x in 0..w {
        let mut acc = [0u64; 4];
        for y in 0..=r {
            let px = src[y * w + x].to_le_bytes();
            for k in 0..4 {
                acc[k] += u64::from(px[k]);
            }
        }
        for y in 0..h {
            let hi = (y + r).min(h - 1);
            let lo = y.saturating_sub(r);
            if y > 0 {
                let prev_hi = (y - 1 + r).min(h - 1);
                let prev_lo = (y - 1).saturating_sub(r);
                if hi > prev_hi {
                    let add = src[hi * w + x].to_le_bytes();
                    for k in 0..4 {
                        acc[k] += u64::from(add[k]);
                    }
                }
                if lo > prev_lo {
                    let sub = src[prev_lo * w + x].to_le_bytes();
                    for k in 0..4 {
                        acc[k] -= u64::from(sub[k]);
                    }
                }
            }
            let n = (hi - lo + 1) as u64;
            dst[y * w + x] = u32::from_le_bytes(acc.map(|v| (v / n) as u8));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lut::alpha_to_u8;

    fn target(w: u32, h: u32) -> Vec<u32> {
        vec![0; (w * h) as usize]
    }

    fn inst(kind: f32, rect: [f32; 4]) -> SoftInstance {
        SoftInstance {
            rect,
            fill: [1.0, 1.0, 1.0, 1.0],
            params: [0.0, kind, 0.0, 1.0],
            clip: NO_CLIP,
            ..bytemuck::Zeroable::zeroed()
        }
    }

    fn render_one(i: &SoftInstance, profile: PerfProfile) -> Vec<u32> {
        let mut px = target(64, 64);
        let mut t = Target { pixels: &mut px, width: 64, height: 64, ox: 0, oy: 0, dirty: None };
        let g = GlyphAtlasView { size: 16, pages: &[] };
        let mut scratch = Vec::new();
        raster_instance(i, &mut t, &g, &[], profile, false, &mut scratch);
        px
    }

    fn render_sized(i: &SoftInstance, w: u32, h: u32, srgb: bool, profile: PerfProfile) -> Vec<u32> {
        let mut px = vec![0u32; (w * h) as usize];
        let mut t = Target { pixels: &mut px, width: w, height: h, ox: 0, oy: 0, dirty: None };
        let g = GlyphAtlasView { size: 16, pages: &[] };
        let mut scratch = Vec::new();
        raster_instance(i, &mut t, &g, &[], profile, srgb, &mut scratch);
        px
    }

    fn render_one_srgb(i: &SoftInstance, srgb_blend: bool) -> Vec<u32> {
        let mut px = target(64, 64);
        let mut t = Target { pixels: &mut px, width: 64, height: 64, ox: 0, oy: 0, dirty: None };
        let g = GlyphAtlasView { size: 16, pages: &[] };
        let mut scratch = Vec::new();
        raster_instance(i, &mut t, &g, &[], PerfProfile::Full, srgb_blend, &mut scratch);
        px
    }

    fn render_rounded_fast(i: &SoftInstance, srgb_blend: bool) -> Vec<u32> {
        let mut px = target(64, 64);
        {
            let mut t = Target { pixels: &mut px, width: 64, height: 64, ox: 0, oy: 0, dirty: None };
            let b = match local_bounds(&t, instance_bounds(i, 64, 64)) {
                Some(b) => b,
                None => return px,
            };
            assert!(rounded_rect_fast_path(i, &mut t, b, srgb_blend));
        }
        px
    }

    fn render_glyph(i: &SoftInstance, g: &GlyphAtlasView<'_>, profile: PerfProfile) -> Vec<u32> {
        let mut px = target(64, 64);
        let mut t = Target { pixels: &mut px, width: 64, height: 64, ox: 0, oy: 0, dirty: None };
        let mut scratch = Vec::new();
        raster_instance(i, &mut t, g, &[], profile, false, &mut scratch);
        px
    }

    #[test]
    fn every_ordinary_kind_rasterizes_without_panic() {
        for kind in 0..=13 {
            let mut i = inst(kind as f32, [8.0, 8.0, 16.0, 16.0]);
            i.radii = [3.0; 4];
            i.border = [1.0, 1.0, 1.0, 1.0];
            i.uv = [1.0, 1.0, 8.0, 8.0];
            let px = render_one(&i, PerfProfile::Full);
            assert_eq!(px.len(), 64 * 64);
        }
    }

    #[test]
    fn rect_fast_path_fills_the_interior() {
        let px = render_one(&inst(0.0, [10.0, 10.0, 20.0, 20.0]), PerfProfile::Full);
        assert_eq!(px[15 * 64 + 15].to_le_bytes(), [255, 255, 255, 255]);
        assert_eq!(px[5 * 64 + 5], 0);
    }

    #[test]
    fn culling_respects_dirty_and_clip() {
        let i = inst(0.0, [10.0, 10.0, 20.0, 20.0]);
        let mut px = target(64, 64);
        let mut t = Target { pixels: &mut px, width: 64, height: 64, ox: 0, oy: 0, dirty: Some(DirtyRect { x: 15, y: 0, w: 2, h: 64 }) };
        let g = GlyphAtlasView { size: 16, pages: &[] };
        let mut scratch = Vec::new();
        raster_instance(&i, &mut t, &g, &[], PerfProfile::Full, false, &mut scratch);
        assert_eq!(px[15 * 64 + 12], 0);
        assert_ne!(px[15 * 64 + 15], 0);

        let mut clipped = i;
        clipped.clip = [0.0, 0.0, 12.0, 12.0];
        let px = render_one(&clipped, PerfProfile::Full);
        assert_eq!(px[15 * 64 + 15], 0);
    }

    #[test]
    fn all_profiles_draw_shadows() {
        for p in [PerfProfile::Full, PerfProfile::Balanced, PerfProfile::Retro] {
            let mut i = inst(1.0, [16.0, 16.0, 32.0, 32.0]);
            i.params[2] = 4.0;
            let px = render_one(&i, p);
            assert!(px.iter().any(|&v| v != 0), "{p:?} drew nothing");
        }
    }

    #[test]
    fn glyph_pages_and_missing_page_do_not_panic() {
        let data = vec![255u8; 16 * 16];
        let page1 = vec![128u8; 16 * 16];
        let g = GlyphAtlasView { size: 16, pages: &[&data, &page1] };
        let mut i = inst(2.0, [10.0, 10.0, 8.0, 8.0]);
        i.uv = [0.0, 16.0, 0.0, 0.0];
        let mut px = target(32, 32);
        let mut scratch = Vec::new();
        {
            let mut t = Target { pixels: &mut px, width: 32, height: 32, ox: 0, oy: 0, dirty: None };
            assert!(raster_instance(&i, &mut t, &g, &[], PerfProfile::Full, false, &mut scratch));
        }
        assert_ne!(px[12 * 32 + 12], 0);
        i.uv[1] = 160.0;
        px.fill(0);
        {
            let mut t = Target { pixels: &mut px, width: 32, height: 32, ox: 0, oy: 0, dirty: None };
            raster_instance(&i, &mut t, &g, &[], PerfProfile::Full, false, &mut scratch);
        }
        assert!(px.iter().all(|&v| v == 0));
    }

    #[test]
    fn math_helpers_match_the_wgsl_oracle() {
        assert_eq!(segment_cov([5.0, 0.0], [0.0, 0.0], [10.0, 0.0], 1.0, false), 1.0);
        assert_eq!(segment_cov([10.5, 0.0], [0.0, 0.0], [10.0, 0.0], 1.0, false), 0.0);
        assert_eq!(dash_cov(0.0, 100.0, [4.0, 3.0, 0.0]), 0.5);
        assert!((dash_cov(0.0, 100.0, [4.0, 3.0, 0.0]) - dash_cov(100.0, 100.0, [4.0, 3.0, 0.0])).abs() < 1e-4);
        assert_eq!(triangle_cov([5.0, 5.0], [0.0, 0.0], [10.0, 0.0], [5.0, 10.0], 7), 1.0);
    }


    #[test]
    fn inset_gradient_segment_triangle_dashed_and_radial_draw() {
        let cases: [(f32, f32, f32); 6] = [
            (3.0, 1.0, 0.0),  // inset
            (4.0, 1.0, 0.0),  // gradient
            (5.0, 1.0, 0.0),  // segment
            (6.0, 1.0, 0.0),  // triangle
            (10.0, 1.0, 0.0), // dashed
            (11.0, 1.0, 0.0), // radial
        ];
        for (kind, sigma, _) in cases {
            let mut i = inst(kind, [8.0, 8.0, 16.0, 16.0]);
            i.radii = [3.0, 3.0, 3.0, 3.0];
            i.border = [2.0, 0.5, 0.5, 1.0];
            i.params[2] = sigma;
            i.params[0] = 2.0;
            i.uv = [8.0, 8.0, 4.0, 4.0];
            if kind == 5.0 {
                i.radii = [9.0, 16.0, 23.0, 16.0];
            }
            if kind == 6.0 {
                i.radii = [8.0, 8.0, 24.0, 8.0];
                i.uv = [16.0, 22.0, 0.0, 0.0];
                i.params[0] = 7.0;
            }
            let px = render_one(&i, PerfProfile::Full);
            assert!(px.iter().any(|&v| v != 0), "kind {kind} drew nothing");
        }
    }

    #[test]
    fn segment_and_triangle_respect_geometry() {
        let mut seg = inst(5.0, [0.0, 0.0, 32.0, 32.0]);
        seg.radii = [4.0, 16.0, 28.0, 16.0];
        seg.params[0] = 2.0;
        let px = render_one(&seg, PerfProfile::Full);
        assert_ne!(px[16 * 64 + 16], 0);
        assert_eq!(px[4 * 64 + 16], 0);

        let mut tri = inst(6.0, [0.0, 0.0, 32.0, 32.0]);
        tri.radii = [4.0, 4.0, 28.0, 4.0];
        tri.uv = [16.0, 28.0, 0.0, 0.0];
        tri.params[0] = 7.0;
        let px = render_one(&tri, PerfProfile::Full);
        assert_ne!(px[8 * 64 + 16], 0);
        assert_eq!(px[28 * 64 + 16], 0);
    }

    #[test]
    fn image_pages_and_out_of_range_never_panic() {
        let red = [255u8, 0, 0, 255];
        let page = vec![red; 8 * 8].into_iter().flatten().collect::<Vec<u8>>();
        let images = [ImagePageView { width: 8, height: 8, data: &page }];
        let mut i = inst(7.0, [10.0, 10.0, 8.0, 8.0]);
        i.uv = [0.0, 0.0, 8.0, 8.0];
        let mut px = target(32, 32);
        {
            let mut t = Target { pixels: &mut px, width: 32, height: 32, ox: 0, oy: 0, dirty: None };
            let g = GlyphAtlasView { size: 16, pages: &[] };
            let mut scratch = Vec::new();
            raster_instance(&i, &mut t, &g, &images, PerfProfile::Full, false, &mut scratch);
        }
        assert_eq!(px[12 * 32 + 12].to_le_bytes()[2], 255);
        // Page 40 does not exist: no panic, no pixels.
        i.uv[1] = 40.0 * 8.0;
        px.fill(0);
        {
            let mut t = Target { pixels: &mut px, width: 32, height: 32, ox: 0, oy: 0, dirty: None };
            let g = GlyphAtlasView { size: 16, pages: &[] };
            let mut scratch = Vec::new();
            raster_instance(&i, &mut t, &g, &images, PerfProfile::Full, false, &mut scratch);
        }
        assert!(px.iter().all(|&v| v == 0));
    }

    #[test]
    fn backdrop_blur_profiles_all_composite() {
        for p in [PerfProfile::Full, PerfProfile::Balanced, PerfProfile::Retro] {
            let mut i = inst(13.0, [8.0, 8.0, 16.0, 16.0]);
            i.params[0] = 4.0;
            i.fill[3] = 0.8;
            // A blur needs something below it to sample.
            let mut px = vec![crate::lut::encode_bgra_u32([1.0, 1.0, 1.0, 1.0]); 64 * 64];
            let g = GlyphAtlasView { size: 16, pages: &[] };
            let mut scratch = Vec::new();
            {
                let mut t = Target { pixels: &mut px, width: 64, height: 64, ox: 0, oy: 0, dirty: None };
                raster_instance(&i, &mut t, &g, &[], p, false, &mut scratch);
            }
            assert!(px.iter().any(|&v| v != 0), "{p:?} blur drew nothing");
        }
    }

    #[test]
    fn glyph_curves_preserve_both_endpoints() {
        let gamma = coverage_gamma_lut(0.7);
        let curves: [GlyphCurve<'_>; 4] = [
            GlyphCurve::Linear,
            GlyphCurve::Stem,
            GlyphCurve::Gamma(&gamma),
            GlyphCurve::Pow(0.7),
        ];
        for curve in &curves {
            assert_eq!(curve.apply_byte(0), 0.0);
            assert_eq!(curve.apply_byte(255), 1.0);
            assert_eq!(curve.apply_coverage(0.0), 0.0);
            assert_eq!(curve.apply_coverage(1.0), 1.0);
        }
        assert!(curves[1].apply_byte(128) > curves[0].apply_byte(128));
    }

    #[test]
    fn glyph_gamma_curve_uses_the_byte_table() {
        let gamma = coverage_gamma_lut(0.7);
        let curve = GlyphCurve::Gamma(&gamma);
        assert!((curve.apply_byte(128) - (128.0f32 / 255.0).powf(0.7)).abs() < 1e-6);
        assert!((curve.apply_coverage(0.5) - 0.5f32.powf(0.7)).abs() < 0.01);
        let small = GlyphCurve::Pow(0.7);
        assert!((small.apply_byte(128) - (128.0f32 / 255.0).powf(0.7)).abs() < 1e-6);
    }

    #[test]
    fn glyph_fast_path_adds_stem_contrast_at_1x() {
        let atlas = vec![128u8; 16 * 16];
        let pages: &[&[u8]] = &[&atlas];
        let g = GlyphAtlasView { size: 16, pages };
        let mut i = inst(2.0, [8.0, 8.0, 8.0, 8.0]);
        i.uv = [0.0, 0.0, 0.0, 0.0];
        let full = render_glyph(&i, &g, PerfProfile::Full);
        let retro = render_glyph(&i, &g, PerfProfile::Retro);
        let a_full = full[12 * 64 + 12].to_le_bytes()[3];
        let a_retro = retro[12 * 64 + 12].to_le_bytes()[3];
        assert!(a_full > a_retro, "{a_full} vs {a_retro}");
        assert_eq!(a_retro, alpha_to_u8(128.0 / 255.0));
    }

    #[test]
    fn bordered_rect_fast_path_fills_edge_and_interior() {
        let mut i = inst(0.0, [10.0, 10.0, 20.0, 20.0]);
        i.params[0] = 2.0;
        i.fill = [1.0, 0.0, 0.0, 1.0];
        i.border = [0.0, 0.0, 1.0, 1.0];
        let px = render_one(&i, PerfProfile::Full);
        assert_eq!(px[15 * 64 + 15].to_le_bytes(), [0, 0, 255, 255]);
        assert_eq!(px[10 * 64 + 15].to_le_bytes(), [255, 0, 0, 255]);
        assert_eq!(px[11 * 64 + 15].to_le_bytes(), [255, 0, 0, 255]);
        assert_eq!(px[9 * 64 + 15], 0);
    }

    #[test]
    fn rounded_rect_fast_path_matches_general_sdf() {
        for srgb_blend in [false, true] {
            for radius in [4.0, 6.0, 8.0] {
                for bw in [0.0, 2.0] {
                    let mut i = inst(0.0, [10.0, 9.0, 44.0, 30.0]);
                    i.radii = [radius; 4];
                    i.fill = [0.18, 0.42, 0.71, 1.0];
                    i.border = [0.93, 0.27, 0.11, 1.0];
                    i.params = [bw, 0.0, 0.35, 1.0];
                    let fast = render_rounded_fast(&i, srgb_blend);
                    // A tiny fade width keeps clip_alpha at exactly 1 for
                    // NO_CLIP, while disabling every fast path in raster_instance.
                    let mut general = i;
                    general.fade[0] = 1;
                    let general = render_one_srgb(&general, srgb_blend);
                    let mut max_diff = 0u8;
                    for (a, b) in fast.iter().zip(general.iter()) {
                        let ca = a.to_le_bytes();
                        let cb = b.to_le_bytes();
                        for k in 0..4 {
                            max_diff = max_diff.max(ca[k].abs_diff(cb[k]));
                        }
                    }
                    assert!(
                        max_diff <= 1,
                        "r={radius} bw={bw} srgb={srgb_blend}: max channel diff {max_diff}"
                    );
                }
            }
        }
    }

    #[test]
    fn rounded_rect_fast_path_places_border_and_interior() {
        let mut i = inst(0.0, [10.0, 10.0, 48.0, 32.0]);
        i.radii = [6.0; 4];
        i.params[0] = 2.0;
        i.fill = [1.0, 0.0, 0.0, 1.0];
        i.border = [0.0, 0.0, 1.0, 1.0];
        let px = render_one(&i, PerfProfile::Full);
        let blue = px[26 * 64 + 10].to_le_bytes();
        let red = px[26 * 64 + 12].to_le_bytes();
        // Straight row: fixed-width left/right borders, solid fill between.
        assert_eq!(blue, [255, 0, 0, 255]);
        assert_eq!(px[26 * 64 + 11].to_le_bytes(), blue);
        assert_eq!(red, [0, 0, 255, 255]);
        assert_eq!(px[26 * 64 + 26].to_le_bytes(), red);
        assert_eq!(px[26 * 64 + 56].to_le_bytes(), blue);
        // Corner rows: flat span is border for the first `bw` rows, then fill.
        assert_eq!(px[11 * 64 + 26].to_le_bytes(), blue);
        assert_eq!(px[13 * 64 + 26].to_le_bytes(), red);
    }

    #[test]
    fn shadow_hole_early_exit_matches_full_shadow_cov() {
        let mut i = inst(1.0, [8.0, 8.0, 40.0, 32.0]);
        i.params[2] = 6.0;
        i.radii = [6.0; 4];
        i.uv = [2.0, 2.0, 24.0, 18.0];
        i.fill = [0.15, 0.25, 0.45, 1.0];
        let got = render_one(&i, PerfProfile::Full);
        // The hole centre must be untouched; the rim outside it must paint.
        assert_eq!(got[19 * 64 + 22], 0);
        assert!(got.iter().any(|&v| v != 0));

        // Reference: evaluate shadow_cov for every pixel, with no early exit.
        let mut want = target(64, 64);
        let half = [i.rect[2] * 0.5, i.rect[3] * 0.5];
        let center = [i.rect[0] + half[0], i.rect[1] + half[1]];
        let sigma = i.params[2].max(0.01);
        let corner = i.radii[0].abs().min(half[0].min(half[1]));
        let hole = [i.uv[2] * 0.5, i.uv[3] * 0.5];
        let mut t = Target { pixels: &mut want, width: 64, height: 64, ox: 0, oy: 0, dirty: None };
        for ly in 0..64u32 {
            let py = ly as f32 + 0.5;
            for lx in 0..64u32 {
                let px = lx as f32 + 0.5;
                let cov = shadow_cov(
                    [px - center[0], py - center[1]],
                    half,
                    sigma,
                    corner,
                    4,
                    PerfProfile::Full,
                    shadow_weight_sum(4, sigma),
                );
                let q = [
                    px - (i.rect[0] + i.uv[0] + hole[0]),
                    py - (i.rect[1] + i.uv[1] + hole[1]),
                ];
                let cov = cov * clamp01(0.5 + sd_rounded(q, hole, [i.radii[3]; 4]));
                t.blend(lx, ly, scale_col(i.fill, cov), 1.0, false);
            }
        }
        assert_eq!(got, want);
    }

    #[test]
    fn retro_shadow_rim_is_soft_and_bounded() {
        let half = [16.0, 16.0];
        let zero = shadow_weight_sum(0, 4.0);
        let edge = shadow_cov([16.0, 0.0], half, 4.0, 0.0, 0, PerfProfile::Retro, zero);
        let near = shadow_cov([17.0, 0.0], half, 4.0, 0.0, 0, PerfProfile::Retro, zero);
        let far = shadow_cov([18.5, 0.0], half, 4.0, 0.0, 0, PerfProfile::Retro, zero);
        assert!((edge - 0.28).abs() < 1e-6, "{edge}");
        assert!(near < edge && near > 0.0, "{near}");
        assert_eq!(far, 0.0);
    }

    #[test]
    fn straight_edges_get_exact_fractional_coverage() {
        // A hard edge at a fractional coordinate must split the partial pixel by
        // the exact length inside the shape, not snap to the nearest one.
        for frac in [0.0f32, 0.25, 0.5, 0.75] {
            let i = inst(0.0, [10.0 + frac, 8.0 + frac, 20.0, 16.0]);
            let px = render_sized(&i, 48, 32, false, PerfProfile::Full);
            let a = |x: usize, y: usize| px[y * 48 + x].to_le_bytes()[3];
            let left = alpha_to_u8(1.0 - frac);
            let right = alpha_to_u8(frac);
            assert_eq!(a(10, 14), left, "left edge, frac {frac}");
            assert_eq!(a(9, 14), 0, "before the left edge, frac {frac}");
            assert_eq!(a(11, 14), 255, "inside the left edge, frac {frac}");
            assert_eq!(a(29, 14), 255, "inside the right edge, frac {frac}");
            assert_eq!(a(30, 14), right, "right edge, frac {frac}");
            assert_eq!(a(31, 14), 0, "past the right edge, frac {frac}");
            assert_eq!(a(20, 8), left, "top edge, frac {frac}");
            assert_eq!(a(20, 7), 0, "above the top edge, frac {frac}");
            assert_eq!(a(20, 9), 255, "inside the top edge, frac {frac}");
            assert_eq!(a(20, 23), 255, "inside the bottom edge, frac {frac}");
            assert_eq!(a(20, 24), right, "bottom edge, frac {frac}");
            assert_eq!(a(20, 25), 0, "below the bottom edge, frac {frac}");

            // A rounded card's straight edge is the same SDF, so it keeps the
            // exact coverage too; only the corner bands use the radius.
            let mut rounded = inst(0.0, [10.0 + frac, 8.0, 20.0, 16.0]);
            rounded.radii = [4.0; 4];
            let px = render_sized(&rounded, 48, 32, false, PerfProfile::Full);
            let a = |x: usize, y: usize| px[y * 48 + x].to_le_bytes()[3];
            assert_eq!(a(10, 16), left, "rounded left edge, frac {frac}");
            assert_eq!(a(9, 16), 0, "outside the rounded edge, frac {frac}");
            assert_eq!(a(11, 16), 255, "inside the rounded edge, frac {frac}");
        }
    }

    #[test]
    fn one_pixel_border_stays_one_pixel() {
        let mut i = inst(0.0, [10.0, 10.0, 24.0, 18.0]);
        i.params[0] = 1.0;
        i.fill = [1.0, 0.0, 0.0, 1.0];
        i.border = [0.0, 0.0, 1.0, 1.0];
        let px = render_sized(&i, 48, 40, false, PerfProfile::Full);
        let p = |x: usize, y: usize| px[y * 48 + x].to_le_bytes();
        let blue = [255, 0, 0, 255];
        let red = [0, 0, 255, 255];
        assert_eq!(p(20, 10), blue, "top border row");
        assert_eq!(p(20, 11), red, "fill below the top border");
        assert_eq!(p(20, 9), [0, 0, 0, 0], "above the top border");
        assert_eq!(p(20, 27), blue, "bottom border row");
        assert_eq!(p(20, 26), red, "fill above the bottom border");
        assert_eq!(p(20, 28), [0, 0, 0, 0], "below the bottom border");
        assert_eq!(p(10, 20), blue, "left border column");
        assert_eq!(p(11, 20), red, "fill right of the left border");
        assert_eq!(p(33, 20), blue, "right border column");
        assert_eq!(p(32, 20), red, "fill left of the right border");

        // Fractional geometry: the border is still one pixel of total weight, split
        // across the two rows it straddles. No row is a second solid border row.
        let mut i = inst(0.0, [10.25, 10.25, 24.0, 18.0]);
        i.params[0] = 1.0;
        i.fill = [1.0, 0.0, 0.0, 1.0];
        i.border = [0.0, 0.0, 1.0, 1.0];
        let px = render_sized(&i, 48, 40, false, PerfProfile::Full);
        let p = |x: usize, y: usize| px[y * 48 + x].to_le_bytes();
        let lin = crate::lut::lin_to_srgb_byte;
        let top = p(20, 10);
        assert_eq!(top[3], alpha_to_u8(0.75), "partial border row");
        assert_eq!(top[0], lin(0.75), "partial border row is 3/4 border");
        assert!(top[3] < 255, "the border must not become two solid rows");
        let split = p(20, 11);
        assert_eq!(split[3], 255, "fully covered row");
        assert_eq!(split[0], lin(0.25), "1/4 border on the second row");
        assert_eq!(split[2], lin(0.75), "3/4 fill on the second row");
        assert_eq!(p(20, 12), [0, 0, 255, 255], "pure fill after the border");
        assert_eq!(p(20, 9), [0, 0, 0, 0], "nothing above the border");

        // Gamma frames split the same pixel without re-encoding: the channels
        // scale as authored bytes. A transfer function here would read ~0xBC.
        let mut i = inst(0.0, [10.25, 10.25, 24.0, 18.0]);
        i.params[0] = 1.0;
        i.fill = [0.1, 0.2, 0.3, 1.0];
        i.border = [0.75, 0.25, 0.5, 1.0];
        let px = render_sized(&i, 48, 40, true, PerfProfile::Full);
        let p = |x: usize, y: usize| px[y * 48 + x].to_le_bytes();
        let row10 = p(20, 10);
        assert_eq!(row10[3], alpha_to_u8(0.75), "gamma partial border row");
        assert_eq!(row10[0], alpha_to_u8(0.5 * 0.75), "gamma border blue");
        assert_eq!(row10[1], alpha_to_u8(0.25 * 0.75), "gamma border green");
        assert_eq!(row10[2], alpha_to_u8(0.75 * 0.75), "gamma border red");
        let row11 = p(20, 11);
        assert_eq!(row11[3], 255, "gamma full row");
        assert_eq!(row11[0], alpha_to_u8(0.3 * 0.75 + 0.5 * 0.25), "gamma split blue");
        assert_eq!(row11[1], alpha_to_u8(0.2 * 0.75 + 0.25 * 0.25), "gamma split green");
        assert_eq!(row11[2], alpha_to_u8(0.1 * 0.75 + 0.75 * 0.25), "gamma split red");
    }

    #[test]
    fn vertical_gradient_hits_both_stops_without_a_visible_jump() {
        let top = [0x10u8, 0x22, 0x36];
        let bottom = [0x30u8, 0x46, 0x58];
        let c = |v: [u8; 3]| [v[0] as f32 / 255.0, v[1] as f32 / 255.0, v[2] as f32 / 255.0, 1.0];
        let mut i = inst(4.0, [4.0, 4.0, 12.0, 200.0]);
        i.fill = c(top);
        i.uv = c(bottom);
        let px = render_sized(&i, 24, 216, true, PerfProfile::Full);
        let row = |y: usize| {
            let b = px[y * 24 + 10].to_le_bytes();
            [b[2], b[1], b[0]]
        };
        assert_eq!(row(4), top, "first gradient row is the authored top stop");
        assert_eq!(row(203), bottom, "last gradient row is the authored bottom stop");
        let mut prev = row(4);
        for y in 5..=203 {
            let next = row(y);
            for (k, (p, n)) in prev.iter().zip(next.iter()).enumerate() {
                let step = i32::from(*n) - i32::from(*p);
                assert!((0..=1).contains(&step), "row {y} channel {k}: {prev:?} -> {next:?}");
            }
            prev = next;
        }

        // A full black-to-white ramp over 200 rows cannot step by less than
        // ceil(255 / 199) = 2; the quantization bound is the banding guarantee.
        let mut full = inst(4.0, [4.0, 4.0, 12.0, 200.0]);
        full.fill = [0.0, 0.0, 0.0, 1.0];
        full.uv = [1.0, 1.0, 1.0, 1.0];
        let px = render_sized(&full, 24, 216, true, PerfProfile::Full);
        let row = |y: usize| {
            let b = px[y * 24 + 10].to_le_bytes();
            [b[2], b[1], b[0]]
        };
        assert_eq!(row(4), [0, 0, 0]);
        assert_eq!(row(203), [255, 255, 255]);
        let mut prev = row(4);
        for y in 5..=203 {
            let next = row(y);
            for (k, (p, n)) in prev.iter().zip(next.iter()).enumerate() {
                assert!(n.abs_diff(*p) <= 2, "row {y} channel {k}: {prev:?} -> {next:?}");
            }
            prev = next;
        }
    }

    #[test]
    fn plain_shapes_still_take_their_fast_paths() {
        let mut px = vec![0u32; 64 * 64];
        let mut t = Target { pixels: &mut px, width: 64, height: 64, ox: 0, oy: 0, dirty: None };
        let bounds = |i: &SoftInstance, t: &Target<'_>| {
            let Some(b) = local_bounds(t, instance_bounds_abs(i)) else { panic!("no bounds") };
            b
        };
        let flat = inst(0.0, [4.0, 4.0, 20.0, 16.0]);
        let b = bounds(&flat, &t);
        assert!(rect_fast_path(&flat, &mut t, b, false));
        let mut card = flat;
        card.radii = [4.0; 4];
        let b = bounds(&card, &t);
        assert!(rounded_rect_fast_path(&card, &mut t, b, false));
        let mut framed = flat;
        framed.params[0] = 1.0;
        framed.border = [0.0, 0.0, 1.0, 1.0];
        let b = bounds(&framed, &t);
        assert!(bordered_rect_fast_path(&framed, &mut t, b, false));
        let grad = inst(4.0, [4.0, 4.0, 20.0, 40.0]);
        let b = bounds(&grad, &t);
        assert!(gradient_fast_path(&grad, &mut t, b, true));
    }

    #[test]
    fn shadow_edge_is_continuous_and_full_strength() {
        let half = [100.0, 100.0];
        let sigma = 4.0;
        for (profile, n) in [(PerfProfile::Full, 4usize), (PerfProfile::Balanced, 2)] {
            let w = shadow_weight_sum(n, sigma);
            let inside = shadow_cov([0.0, 0.0], half, sigma, 0.0, n, profile, w);
            assert!((inside - 1.0).abs() < 1e-4, "{profile:?} interior {inside}");
            let edge = shadow_cov([half[0], 0.0], half, sigma, 0.0, n, profile, w);
            assert!((edge - 0.5).abs() < 0.01, "{profile:?} edge {edge}");
            // Cross the far-inside early-exit boundary: it must not step.
            let boundary = half[1] - 6.0 * sigma;
            let mut prev = shadow_cov([0.0, boundary - 1.0], half, sigma, 0.0, n, profile, w);
            assert!(prev > 0.99, "{profile:?} {prev}");
            for k in 1..=16 {
                let y = boundary - 1.0 + k as f32 * 0.25;
                let v = shadow_cov([0.0, y], half, sigma, 0.0, n, profile, w);
                assert!((v - prev).abs() < 1e-3, "{profile:?} step at y={y}: {prev} -> {v}");
                prev = v;
            }
        }
        // Retro draws a flat, deliberately lighter plate; it must not inherit the
        // full-strength far-inside exit.
        let retro = shadow_cov([0.0, 0.0], [100.0, 100.0], sigma, 0.0, 0, PerfProfile::Retro, 0.0);
        assert!((retro - 0.28).abs() < 1e-6, "retro plateau {retro}");
    }

    #[test]
    fn balanced_shadow_has_no_plateau_line() {
        let mut i = inst(1.0, [20.0, 20.0, 200.0, 200.0]);
        i.params[2] = 4.0;
        i.fill = [0.0, 0.0, 0.0, 0.5];
        let px = render_sized(&i, 240, 240, false, PerfProfile::Balanced);
        let a = |y: usize| px[y * 240 + 120].to_le_bytes()[3];
        // The edge sits between rows 19 and 20: their coverages are 0.55 and
        // 0.45 and must sum to the full fill alpha. A light window mass reads 99.
        let straddle = i32::from(a(19)) + i32::from(a(20));
        assert!((straddle - 128).abs() <= 2, "edge alpha pair {straddle}");
        // 6 sigma inside, the early exit used to jump from 99 to 127.
        let mut prev = a(35);
        for y in 36..=70 {
            let v = a(y);
            assert!(v.abs_diff(prev) <= 1, "plateau step at y={y}: {prev} -> {v}");
            prev = v;
        }
        assert!(prev >= 127, "interior alpha {prev}");
    }
}
