//! Isolated scopes (`KIND_LAYER` / `KIND_LAYER_END`) with reusable buffers.
//!
//! A layer is rasterized into a buffer bounded by its own bbox, then composited
//! with clip, opacity, optional rotation, blur and PlusLighter. Buffers come
//! from a pool owned by `SoftRenderer`, so a settled frame allocates nothing.

use crate::clip::{NO_CLIP, clip_alpha, rect_clip_bounds};
use crate::lut::blend_over_bgra;
use crate::raster::{Target, raster_instance};
use crate::{GlyphAtlasView, ImagePageView, PerfProfile, SoftInstance};

pub(crate) struct RenderCtx<'a> {
    pub glyphs: &'a GlyphAtlasView<'a>,
    pub images: &'a [ImagePageView<'a>],
    pub profile: PerfProfile,
    pub srgb_blend: bool,
    pub pool: &'a mut Vec<Vec<u32>>,
    pub scratch: &'a mut Vec<u32>,
}

#[inline]
fn take_buf(pool: &mut Vec<Vec<u32>>, len: usize) -> Vec<u32> {
    let mut v = pool.pop().unwrap_or_default();
    v.resize(len, 0);
    v.fill(0);
    v
}

#[inline]
fn give_buf(pool: &mut Vec<Vec<u32>>, v: Vec<u32>) {
    if pool.len() < 16 {
        pool.push(v);
    }
}

#[inline]
fn scale_px(px: u32, k: f32) -> u32 {
    let b = px.to_le_bytes();
    let mut out = [0u8; 4];
    for (v, o) in b.iter().zip(out.iter_mut()) {
        *o = (f32::from(*v) * k + 0.5).min(255.0) as u8;
    }
    u32::from_le_bytes(out)
}

#[inline]
fn scale_lin(c: [f32; 4], k: f32) -> [f32; 4] {
    [c[0] * k, c[1] * k, c[2] * k, c[3] * k]
}

/// Render `[start, end)`. Returns the number of culled ordinary instances.
pub(crate) fn render_range(
    instances: &[SoftInstance],
    start: usize,
    end: usize,
    target: &mut Target<'_>,
    ctx: &mut RenderCtx<'_>,
) -> usize {
    let mut culled = 0usize;
    let mut cursor = start;
    while cursor < end {
        let inst = &instances[cursor];
        let kind = inst.params[1] as i32;
        if kind == 9 || kind == 12 {
            cursor += 1;
            continue;
        }
        if kind == 8 {
            let close = matching_end(instances, cursor, end);
            let pass_through = inst.fill[3] >= 1.0
                && inst.params[0] != 1.0
                && inst.params[2] == 0.0
                && inst.clip == NO_CLIP
                && inst.fade == [0; 4]
                && inst.border == [0.0; 4]
                && inst.params[1] == 8.0;
            if pass_through {
                culled += render_range(instances, cursor + 1, close, target, ctx);
            } else {
                composite_layer(inst, instances, cursor + 1, close, target, ctx);
            }
            cursor = close + 1;
            continue;
        }
        let painted = raster_instance(inst, target, ctx.glyphs, ctx.images, ctx.profile, ctx.srgb_blend, ctx.scratch);
        if !painted {
            culled += 1;
        }
        cursor += 1;
    }
    culled
}

fn matching_end(instances: &[SoftInstance], start: usize, end: usize) -> usize {
    let mut depth = 1i32;
    let mut at = start + 1;
    while at < end {
        let k = instances[at].params[1] as i32;
        if k == 8 {
            depth += 1;
        } else if k == 9 {
            depth -= 1;
            if depth == 0 {
                return at;
            }
        }
        at += 1;
    }
    end.saturating_sub(1)
}

fn composite_layer(
    inst: &SoftInstance,
    instances: &[SoftInstance],
    start: usize,
    end: usize,
    parent: &mut Target<'_>,
    ctx: &mut RenderCtx<'_>,
) {
    let turned = inst.border[1] != 0.0;
    let grow = 1.0 + inst.params[2] * 2.0;
    // Turned contents can land anywhere in the parent window, so the composite
    // covers that window. It is a window on absolute coordinates, not the
    // local buffer size: nested layers keep absolute geometry.
    let mut abs = if turned {
        [
            parent.ox as f32,
            parent.oy as f32,
            (parent.ox + parent.width as i32) as f32,
            (parent.oy + parent.height as i32) as f32,
        ]
    } else {
        [
            inst.rect[0] - grow,
            inst.rect[1] - grow,
            inst.rect[0] + inst.rect[2] + grow,
            inst.rect[1] + inst.rect[3] + grow,
        ]
    };
    // Integer clip bounds keep the local target on whole pixels; a rounded
    // corner or soft edge stays inside the hard rectangle.
    if let Some(c) = rect_clip_bounds(inst.clip) {
        abs[0] = abs[0].max(c[0] as f32);
        abs[1] = abs[1].max(c[1] as f32);
        abs[2] = abs[2].min(c[2] as f32);
        abs[3] = abs[3].min(c[3] as f32);
    }
    if let Some(d) = parent.dirty {
        abs[0] = abs[0].max(d.x as f32);
        abs[1] = abs[1].max(d.y as f32);
        abs[2] = abs[2].min((d.x + d.w) as f32);
        abs[3] = abs[3].min((d.y + d.h) as f32);
    }
    let (wx0, wy0) = (parent.ox, parent.oy);
    let (wx1, wy1) = (parent.ox + parent.width as i32, parent.oy + parent.height as i32);
    let [x0, y0, x1, y1] = [
        (abs[0].floor() as i32).clamp(wx0, wx1),
        (abs[1].floor() as i32).clamp(wy0, wy1),
        (abs[2].ceil() as i32).clamp(wx0, wx1),
        (abs[3].ceil() as i32).clamp(wy0, wy1),
    ];
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let bw = (x1 - x0) as u32;
    let bh = (y1 - y0) as u32;
    let mut data = take_buf(ctx.pool, (bw * bh) as usize);
    {
        let mut local = Target {
            pixels: &mut data,
            width: bw,
            height: bh,
            ox: x0,
            oy: y0,
            dirty: Some(crate::DirtyRect { x: x0 as u32, y: y0 as u32, w: bw, h: bh }),
        };
        render_range(instances, start, end, &mut local, ctx);
    }

    let sigma = inst.params[2];
    if sigma > 0.0 {
        blur_layer(&mut data, bw as usize, bh as usize, (sigma * 0.5 + 0.5) as usize, ctx);
    }

    let opacity = inst.fill[3].clamp(0.0, 1.0);
    let plus = inst.params[0] == 1.0;
    let clip = inst.clip;
    let fade = inst.fade;
    if opacity <= 0.0 {
        give_buf(ctx.pool, data);
        return;
    }

    for ly in 0..bh {
        let sy = y0 + ly as i32;
        for lx in 0..bw {
            let sx = x0 + lx as i32;
            let p = [sx as f32 + 0.5, sy as f32 + 0.5];
            // The packed fade already carries the rounded clip (word 3); the
            // turn lives in `border` and must never be read as a corner radius.
            let cov = clip_alpha(p, clip, fade);
            if cov <= 0.0 {
                continue;
            }
            let src = if turned {
                sample_turned(&data, bw, bh, p, inst, x0, y0)
            } else {
                data[ly as usize * bw as usize + lx as usize]
            };
            if src == 0 {
                continue;
            }
            let k = cov * opacity;
            // One destination read feeds both blend paths.
            let dst = parent.get((sx - parent.ox) as u32, (sy - parent.oy) as u32);
            let px = if ctx.srgb_blend {
                // The layer buffer is already premultiplied sRGB, so coverage and
                // opacity scale the encoded channels, exactly like the shader.
                let src = scale_px(src, k);
                let s = src.to_le_bytes();
                if plus {
                    let d = dst.to_le_bytes();
                    u32::from_le_bytes([0, 1, 2, 3].map(|c| s[c].saturating_add(d[c])))
                } else {
                    blend_over_bgra(dst, s[0], s[1], s[2], s[3])
                }
            } else {
                // Linear frame: decode first, then scale. Scaling the encoded
                // bytes here would darken every translucent layer edge, because
                // the transfer curve is not linear.
                let s = crate::lut::decode_bgra_u32(src);
                let d = crate::lut::decode_bgra_u32(dst);
                let src_lin = scale_lin(s, k);
                let back = 1.0 - src_lin[3];
                crate::lut::encode_bgra_u32([0, 1, 2, 3].map(|c| {
                    if plus {
                        (src_lin[c] + d[c]).min(1.0)
                    } else {
                        src_lin[c] + d[c] * back
                    }
                }))
            };
            parent.set((sx - parent.ox) as u32, (sy - parent.oy) as u32, px);
        }
    }
    give_buf(ctx.pool, data);
}

#[inline]
fn sample_turned(
    data: &[u32],
    w: u32,
    h: u32,
    p: [f32; 2],
    inst: &SoftInstance,
    ox: i32,
    oy: i32,
) -> u32 {
    let q = [p[0] - inst.border[2], p[1] - inst.border[3]];
    let c = inst.border[1].cos();
    let s = inst.border[1].sin();
    let u = [
        inst.border[2] + c * q[0] + s * q[1] - 0.5,
        inst.border[3] + c * q[1] - s * q[0] - 0.5,
    ];
    let lx = u[0] - ox as f32;
    let ly = u[1] - oy as f32;
    let bx = lx.floor() as i32;
    let by = ly.floor() as i32;
    let fx = lx - bx as f32;
    let fy = ly - by as f32;
    let tx = bx.clamp(0, w as i32 - 1) as usize;
    let ty = by.clamp(0, h as i32 - 1) as usize;
    let tx1 = (bx + 1).clamp(0, w as i32 - 1) as usize;
    let ty1 = (by + 1).clamp(0, h as i32 - 1) as usize;
    let a = data[ty * w as usize + tx].to_le_bytes();
    let b = data[ty * w as usize + tx1].to_le_bytes();
    let c = data[ty1 * w as usize + tx].to_le_bytes();
    let d = data[ty1 * w as usize + tx1].to_le_bytes();
    let mut out = [0u8; 4];
    for k in 0..4 {
        let top = f32::from(a[k]) * (1.0 - fx) + f32::from(b[k]) * fx;
        let bottom = f32::from(c[k]) * (1.0 - fx) + f32::from(d[k]) * fx;
        out[k] = (top * (1.0 - fy) + bottom * fy) as u8;
    }
    u32::from_le_bytes(out)
}

/// Largest blur radius a layer uses. A window that wide already covers any
/// real layer, and it keeps the four lane sums exact in `u32`.
const MAX_BLUR_RADIUS: usize = 1 << 19;

/// Exact `sum / n` for `n >= 1` and `sum < 2^32` without a hardware division.
///
/// `recip` is `floor(2^32 / n)`, so the multiply lands at most one below the
/// quotient and a single compare corrects it. This is the hot inner arithmetic
/// of the blur: four of these per pixel, twice.
#[inline]
fn mean_u8(sum: u32, n: u32, recip: u64) -> u8 {
    let s = u64::from(sum);
    let d = u64::from(n);
    let mut q = (s * recip) >> 32;
    if s - q * d >= d {
        q += 1;
    }
    q as u8
}

/// Separable box blur over premultiplied BGRA words.
///
/// The sample walk is clamped to the buffer edge, so every output averages
/// exactly `2r + 1` samples: the divisor is constant, the running sum advances
/// by one add and one subtract per pixel, and the mean is a multiply-shift. No
/// allocation happens here beyond the one scratch buffer taken from and
/// returned to the pool, so a settled frame keeps its footprint flat.
fn blur_layer(data: &mut [u32], w: usize, h: usize, r: usize, ctx: &mut RenderCtx<'_>) {
    if w == 0 || h == 0 || r == 0 || data.len() < w * h {
        return;
    }
    let r = r.min(w.min(h) / 2).min(MAX_BLUR_RADIUS);
    if r == 0 {
        return;
    }
    let window = (2 * r + 1) as u32;
    let recip = (1u64 << 32) / u64::from(window);
    let mut tmp = take_buf(ctx.pool, w * h);

    for y in 0..h {
        let row = y * w;
        let src = &data[row..row + w];
        let mut acc = [0u32; 4];
        let edge = src[0].to_le_bytes();
        for (lane, byte) in acc.iter_mut().zip(edge) {
            *lane = u32::from(byte) * (r as u32 + 1);
        }
        let hi0 = r.min(w - 1);
        for px in &src[1..=hi0] {
            let px = px.to_le_bytes();
            for (lane, byte) in acc.iter_mut().zip(px) {
                *lane += u32::from(byte);
            }
        }
        let tail = src[hi0].to_le_bytes();
        for (lane, byte) in acc.iter_mut().zip(tail) {
            *lane += u32::from(byte) * (r - hi0) as u32;
        }
        for x in 0..w {
            tmp[row + x] = u32::from_le_bytes(acc.map(|s| mean_u8(s, window, recip)));
            if x + 1 == w {
                break;
            }
            let add = src[(x + 1 + r).min(w - 1)].to_le_bytes();
            let sub = src[x.saturating_sub(r)].to_le_bytes();
            for k in 0..4 {
                acc[k] = acc[k] + u32::from(add[k]) - u32::from(sub[k]);
            }
        }
    }

    for x in 0..w {
        let mut acc = [0u32; 4];
        let edge = tmp[x].to_le_bytes();
        for (lane, byte) in acc.iter_mut().zip(edge) {
            *lane = u32::from(byte) * (r as u32 + 1);
        }
        let hi0 = r.min(h - 1);
        for y in 1..=hi0 {
            let px = tmp[y * w + x].to_le_bytes();
            for (lane, byte) in acc.iter_mut().zip(px) {
                *lane += u32::from(byte);
            }
        }
        let tail = tmp[hi0 * w + x].to_le_bytes();
        for (lane, byte) in acc.iter_mut().zip(tail) {
            *lane += u32::from(byte) * (r - hi0) as u32;
        }
        for y in 0..h {
            data[y * w + x] = u32::from_le_bytes(acc.map(|s| mean_u8(s, window, recip)));
            if y + 1 == h {
                break;
            }
            let add = tmp[(y + 1 + r).min(h - 1) * w + x].to_le_bytes();
            let sub = tmp[y.saturating_sub(r) * w + x].to_le_bytes();
            for k in 0..4 {
                acc[k] = acc[k] + u32::from(add[k]) - u32::from(sub[k]);
            }
        }
    }
    give_buf(ctx.pool, tmp);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SoftRenderer;
    fn rect(kind: f32, x: f32, y: f32, w: f32, h: f32) -> SoftInstance {
        SoftInstance {
            rect: [x, y, w, h],
            fill: [1.0, 1.0, 1.0, 1.0],
            params: [0.0, kind, 0.0, 1.0],
            clip: NO_CLIP,
            ..bytemuck::Zeroable::zeroed()
        }
    }

    #[test]
    fn matching_end_handles_nesting() {
        let v = [
            rect(8.0, 0.0, 0.0, 10.0, 10.0),
            rect(8.0, 1.0, 1.0, 10.0, 10.0),
            rect(9.0, 0.0, 0.0, 0.0, 0.0),
            rect(9.0, 0.0, 0.0, 0.0, 0.0),
        ];
        assert_eq!(matching_end(&v, 0, 4), 3);
        assert_eq!(matching_end(&v, 1, 4), 2);
    }

    #[test]
    fn isolated_layer_applies_opacity() {
        let mut r = SoftRenderer::new(PerfProfile::Full);
        let mut px = vec![0u32; 32 * 32];
        let mut open = rect(8.0, 4.0, 4.0, 16.0, 16.0);
        open.fill[3] = 0.5;
        let children = [rect(0.0, 8.0, 8.0, 8.0, 8.0), rect(9.0, 0.0, 0.0, 0.0, 0.0)];
        let mut v = vec![open];
        v.extend_from_slice(&children);
        let g = GlyphAtlasView { size: 16, pages: &[] };
        let stats = r.render_impl(&mut px, 32, 32, [0.0; 4], &v, &g, &[], true);
        assert!(stats.primitives_total >= 2);
        let p = px[12 * 32 + 12].to_le_bytes();
        assert!(p[3] > 0 && p[3] < 255, "{p:?}");
    }

    #[test]
    fn reused_buffers_do_not_grow_after_first_frame() {
        let mut r = SoftRenderer::new(PerfProfile::Full);
        let mut px = vec![0u32; 32 * 32];
        let open = rect(8.0, 4.0, 4.0, 16.0, 16.0);
        let children = [rect(0.0, 8.0, 8.0, 8.0, 8.0), rect(9.0, 0.0, 0.0, 0.0, 0.0)];
        let mut v = vec![open];
        v.extend_from_slice(&children);
        let g = GlyphAtlasView { size: 16, pages: &[] };
        r.render_impl(&mut px, 32, 32, [0.0; 4], &v, &g, &[], false);
        let cap = r.pool_capacities();
        for _ in 0..4 {
            r.render_impl(&mut px, 32, 32, [0.0; 4], &v, &g, &[], false);
            assert_eq!(r.pool_capacities(), cap);
        }
    }


    #[test]
    fn layer_blur_and_plus_lighter() {
        let mut r = SoftRenderer::new(PerfProfile::Full);
        let mut px = vec![0u32; 48 * 48];
        let mut open = rect(8.0, 4.0, 4.0, 32.0, 32.0);
        open.params[2] = 2.0;
        open.params[0] = 1.0;
        open.fill[3] = 1.0;
        let children = [
            rect(0.0, 8.0, 8.0, 16.0, 16.0),
            rect(0.0, 16.0, 16.0, 16.0, 16.0),
            rect(9.0, 0.0, 0.0, 0.0, 0.0),
        ];
        let mut v = vec![open];
        v.extend_from_slice(&children);
        let g = GlyphAtlasView { size: 16, pages: &[] };
        let s = r.render_impl(&mut px, 48, 48, [0.0; 4], &v, &g, &[], true);
        assert!(s.primitives_total >= 3);
        assert!(px.iter().any(|&v| v != 0));
    }

    #[test]
    fn turned_layer_composites_without_panic() {
        let mut r = SoftRenderer::new(PerfProfile::Balanced);
        let mut px = vec![0u32; 48 * 48];
        let mut open = rect(8.0, 8.0, 8.0, 24.0, 24.0);
        open.border = [0.3, 0.5, 24.0, 20.0];
        let children = [rect(0.0, 10.0, 10.0, 10.0, 10.0), rect(9.0, 0.0, 0.0, 0.0, 0.0)];
        let mut v = vec![open];
        v.extend_from_slice(&children);
        let g = GlyphAtlasView { size: 16, pages: &[] };
        let s = r.render_impl(&mut px, 48, 48, [0.0; 4], &v, &g, &[], true);
        assert!(s.primitives_total >= 2);
    }

    fn test_ctx<'a>(
        pool: &'a mut Vec<Vec<u32>>,
        scratch: &'a mut Vec<u32>,
        glyphs: &'a GlyphAtlasView<'a>,
    ) -> RenderCtx<'a> {
        RenderCtx {
            glyphs,
            images: &[],
            profile: PerfProfile::Full,
            srgb_blend: false,
            pool,
            scratch,
        }
    }

    /// Reference blur: same edge-replicated window, written with plain division.
    fn naive_blur(src: &[u32], w: usize, h: usize, r: usize) -> Vec<u32> {
        let window = 2 * r + 1;
        let n = window as u64;
        let mut mid = vec![0u32; w * h];
        let mut out = vec![0u32; w * h];
        for y in 0..h {
            for x in 0..w {
                let mut acc = [0u64; 4];
                for k in 0..window {
                    let sx = (x + k).saturating_sub(r).min(w - 1);
                    let px = src[y * w + sx].to_le_bytes();
                    for (lane, byte) in acc.iter_mut().zip(px) {
                        *lane += u64::from(byte);
                    }
                }
                mid[y * w + x] = u32::from_le_bytes(acc.map(|v| (v / n) as u8));
            }
        }
        for y in 0..h {
            for x in 0..w {
                let mut acc = [0u64; 4];
                for k in 0..window {
                    let sy = (y + k).saturating_sub(r).min(h - 1);
                    let px = mid[sy * w + x].to_le_bytes();
                    for (lane, byte) in acc.iter_mut().zip(px) {
                        *lane += u64::from(byte);
                    }
                }
                out[y * w + x] = u32::from_le_bytes(acc.map(|v| (v / n) as u8));
            }
        }
        out
    }

    #[test]
    fn blur_matches_a_naive_edge_replicated_box_blur() {
        // Second and third cases have a window wider than the buffer.
        let cases = [(9usize, 7usize, 2usize), (3, 2, 2), (5, 5, 1), (4, 9, 4), (6, 1, 2)];
        let mut pool = Vec::new();
        let mut scratch = Vec::new();
        let glyphs = GlyphAtlasView { size: 16, pages: &[] };
        for (w, h, r) in cases {
            // `blur_layer` clamps the radius to half the smaller side.
            let r = r.min(w.min(h) / 2).min(MAX_BLUR_RADIUS);
            let mut src = vec![0u32; w * h];
            for (i, p) in src.iter_mut().enumerate() {
                let v = (i * 37 % 251) as u8;
                *p = u32::from_le_bytes([v, v.wrapping_add(11), v.wrapping_mul(3), 255]);
            }
            let expected = naive_blur(&src, w, h, r);
            let mut data = src;
            {
                let mut c = test_ctx(&mut pool, &mut scratch, &glyphs);
                blur_layer(&mut data, w, h, r, &mut c);
            }
            assert_eq!(data, expected, "w={w} h={h} r={r}");
            // The scratch buffer came back to the pool instead of being dropped.
            if r > 0 {
                assert!(pool.iter().any(|b| b.len() >= w * h), "w={w} h={h} r={r}");
            }
        }
    }

    #[test]
    fn blur_handles_degenerate_input_without_panicking() {
        let mut pool = Vec::new();
        let mut scratch = Vec::new();
        let glyphs = GlyphAtlasView { size: 16, pages: &[] };
        let mut c = test_ctx(&mut pool, &mut scratch, &glyphs);
        let mut empty: Vec<u32> = Vec::new();
        blur_layer(&mut empty, 0, 0, 4, &mut c);
        blur_layer(&mut empty, 4, 4, 2, &mut c);
        let mut single = vec![0x0102_0304u32];
        blur_layer(&mut single, 1, 1, 8, &mut c);
        assert_eq!(single, [0x0102_0304]);
        let mut flat = vec![9u32; 4];
        blur_layer(&mut flat, 2, 2, 1_000, &mut c);
        assert_eq!(flat, vec![9u32; 4]);
        let mut row = vec![3u32; 12];
        blur_layer(&mut row, 12, 1, 5, &mut c);
        assert_eq!(row, vec![3u32; 12]);
    }

    #[test]
    fn mean_matches_integer_division_exactly() {
        for n in 1u32..=32 {
            let recip = (1u64 << 32) / u64::from(n);
            for k in 0..=255u32 {
                let base = k * n;
                for sum in [base, base + n - 1] {
                    assert_eq!(u32::from(mean_u8(sum, n, recip)), sum / n, "n={n} sum={sum}");
                }
            }
        }
    }

    fn layer_scene(marker: SoftInstance, content: SoftInstance) -> Vec<SoftInstance> {
        vec![marker, content, rect(9.0, 0.0, 0.0, 0.0, 0.0)]
    }

    #[test]
    fn a_layer_far_from_the_origin_paints_its_whole_frame() {
        let mut r = SoftRenderer::new(PerfProfile::Full);
        let g = GlyphAtlasView { size: 16, pages: &[] };
        let mut px = vec![0u32; 200 * 200];
        let mut open = rect(8.0, 100.0, 100.0, 40.0, 40.0);
        open.fill[3] = 0.5;
        let v = layer_scene(open, rect(0.0, 100.0, 100.0, 40.0, 40.0));
        r.render_impl(&mut px, 200, 200, [0.0; 4], &v, &g, &[], true);
        let white = crate::lut::lin_to_srgb_byte(0.5);
        for (x, y) in [(100, 100), (101, 101), (120, 120), (139, 139)] {
            let p = px[y * 200 + x].to_le_bytes();
            assert_eq!(p, [white, white, white, 128], "layer pixel ({x},{y})");
        }
        for (x, y) in [(99, 99), (140, 140), (140, 100), (100, 140)] {
            assert_eq!(px[y * 200 + x].to_le_bytes()[3], 0, "outside ({x},{y})");
        }

        // A blurred layer takes the same local window, so it must not clip either.
        let mut blur = vec![0u32; 200 * 200];
        let mut open = rect(8.0, 100.0, 100.0, 40.0, 40.0);
        open.params[2] = 2.0;
        let v = layer_scene(open, rect(0.0, 100.0, 100.0, 40.0, 40.0));
        r.render_impl(&mut blur, 200, 200, [0.0; 4], &v, &g, &[], true);
        assert_eq!(blur[120 * 200 + 120].to_le_bytes()[3], 255);
        assert!(blur[120 * 200 + 99].to_le_bytes()[3] > 0, "blur must spill past the edge");
        assert_eq!(blur[120 * 200 + 98].to_le_bytes()[3], 0);
    }

    #[test]
    fn nested_layers_keep_absolute_geometry() {
        let mut r = SoftRenderer::new(PerfProfile::Full);
        let g = GlyphAtlasView { size: 16, pages: &[] };
        let mut px = vec![0u32; 120 * 120];
        // Outer layer at 20, inner at 40: the inner local buffer is only 20 px
        // wide, so clamping its contents to that size would cull them entirely.
        let mut outer = rect(8.0, 20.0, 20.0, 60.0, 60.0);
        outer.fill[3] = 0.5;
        let mut inner = rect(8.0, 40.0, 40.0, 20.0, 20.0);
        inner.fill[3] = 0.5;
        let v = vec![
            outer,
            inner,
            rect(0.0, 40.0, 40.0, 20.0, 20.0),
            rect(9.0, 0.0, 0.0, 0.0, 0.0),
            rect(9.0, 0.0, 0.0, 0.0, 0.0),
        ];
        r.render_impl(&mut px, 120, 120, [0.0; 4], &v, &g, &[], true);
        let p = px[50 * 120 + 50].to_le_bytes();
        let white = crate::lut::lin_to_srgb_byte(0.25);
        assert_eq!(p, [white, white, white, 64], "nested layer pixel");
        assert_eq!(px[39 * 120 + 50].to_le_bytes()[3], 0, "above the inner layer");
        assert_eq!(px[21 * 120 + 50].to_le_bytes()[3], 0, "above the outer layer");
    }

    #[test]
    fn a_turned_layer_keeps_its_clip_rectangular() {
        let mut r = SoftRenderer::new(PerfProfile::Full);
        let g = GlyphAtlasView { size: 16, pages: &[] };
        let mut px = vec![0u32; 200 * 200];
        let mut open = rect(8.0, 0.0, 0.0, 100.0, 100.0);
        open.clip = [0.0, 0.0, 100.0, 100.0];
        // A turn lives in border[1..4]; it must never be read as a corner radius.
        open.border = [0.0, 0.001, 50.0, 50.0];
        let v = layer_scene(open, rect(0.0, 0.0, 0.0, 100.0, 100.0));
        r.render_impl(&mut px, 200, 200, [0.0; 4], &v, &g, &[], true);
        for (x, y) in [(2, 2), (2, 97), (97, 2), (97, 97), (50, 50)] {
            assert_eq!(px[y * 200 + x].to_le_bytes()[3], 255, "turned clip ({x},{y})");
        }
        for (x, y) in [(100, 50), (50, 100), (100, 100)] {
            assert_eq!(px[y * 200 + x].to_le_bytes()[3], 0, "outside the clip ({x},{y})");
        }
    }

    #[test]
    fn a_turned_layer_still_applies_its_packed_rounded_clip() {
        let mut r = SoftRenderer::new(PerfProfile::Full);
        let g = GlyphAtlasView { size: 16, pages: &[] };
        let mut px = vec![0u32; 200 * 200];
        let mut open = rect(8.0, 0.0, 0.0, 100.0, 100.0);
        open.clip = [0.0, 0.0, 100.0, 100.0];
        open.border = [0.0, 0.001, 50.0, 50.0];
        // A uniform 20 px radius is stored as exact f32 bits in fade word 3.
        open.fade[3] = f32::to_bits(20.0);
        let v = layer_scene(open, rect(0.0, 0.0, 0.0, 100.0, 100.0));
        r.render_impl(&mut px, 200, 200, [0.0; 4], &v, &g, &[], true);
        assert_eq!(px[2 * 200 + 2].to_le_bytes()[3], 0, "outside the rounded corner");
        assert_eq!(px[10 * 200 + 10].to_le_bytes()[3], 255, "inside the rounded corner");
        assert_eq!(px[50 * 200 + 50].to_le_bytes()[3], 255, "layer centre");
    }

    #[test]
    fn a_linear_layer_applies_opacity_in_linear_light() {
        // A white layer at 50% over a 0.2-linear background must land at 0.6
        // linear, not at "half of the encoded 255" (0.315 linear).
        let mut r = SoftRenderer::new(PerfProfile::Full);
        let g = GlyphAtlasView { size: 16, pages: &[] };
        let mut open = rect(8.0, 40.0, 40.0, 16.0, 16.0);
        open.fill[3] = 0.5;
        let v = layer_scene(open, rect(0.0, 40.0, 40.0, 16.0, 16.0));
        let mut px = vec![0u32; 64 * 64];
        r.render_impl(&mut px, 64, 64, [0.2, 0.2, 0.2, 1.0], &v, &g, &[], true);
        let p = px[48 * 64 + 48].to_le_bytes();
        let want = crate::lut::lin_to_srgb_byte(0.6);
        assert!(p[3] == 255 && p[0].abs_diff(want) <= 1, "linear layer {p:?}, want {want}");

        // Gamma frames scale the encoded channels instead: 255/2 over 51 reads 153.
        let mut px = vec![0u32; 64 * 64];
        r.set_srgb_blend(true);
        r.render_impl(&mut px, 64, 64, [0.2, 0.2, 0.2, 1.0], &v, &g, &[], true);
        let p = px[48 * 64 + 48].to_le_bytes();
        assert_eq!(p, [153, 153, 153, 255], "gamma layer {p:?}");
    }

    #[test]
    fn blur_256_matches_a_direct_window_sum() {
        let (w, h, r) = (256usize, 256usize, 17usize);
        let mut src = vec![0u32; w * h];
        for (i, p) in src.iter_mut().enumerate() {
            let v = (i * 53 % 251) as u8;
            *p = u32::from_le_bytes([v, v.wrapping_add(7), v.wrapping_mul(5), 255]);
        }
        let expected = naive_blur(&src, w, h, r);
        let mut data = src;
        let mut pool = Vec::new();
        let mut scratch = Vec::new();
        let glyphs = GlyphAtlasView { size: 16, pages: &[] };
        {
            let mut c = test_ctx(&mut pool, &mut scratch, &glyphs);
            blur_layer(&mut data, w, h, r, &mut c);
        }
        assert_eq!(data, expected, "256x256 r={r} drifted from the direct sum");
    }

    #[test]
    fn blurred_layers_keep_the_pool_flat_after_the_first_frame() {
        let mut r = SoftRenderer::new(PerfProfile::Full);
        let mut px = vec![0u32; 48 * 48];
        let mut open = rect(8.0, 4.0, 4.0, 32.0, 32.0);
        open.params[2] = 3.0;
        let children = [rect(0.0, 8.0, 8.0, 16.0, 16.0), rect(9.0, 0.0, 0.0, 0.0, 0.0)];
        let mut v = vec![open];
        v.extend_from_slice(&children);
        let g = GlyphAtlasView { size: 16, pages: &[] };
        r.render_impl(&mut px, 48, 48, [0.0; 4], &v, &g, &[], false);
        let cap = r.pool_capacities();
        for i in 0..4 {
            // Move a child so every frame really rasterizes and blurs again.
            v[1].rect[0] = 8.0 + i as f32;
            r.render_impl(&mut px, 48, 48, [0.0; 4], &v, &g, &[], false);
            assert_eq!(r.pool_capacities(), cap);
        }
    }
}
