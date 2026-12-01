//! `rune-soft`: a CPU rasterizer for Rune's instance stream and a zero-copy
//! Win32 GDI presenter. Built for Windows 7 machines without DX12 or Vulkan.
//!
//! The public types mirror `rune::render` exactly; `SoftInstance` is a POD
//! 128-byte struct so a GPU instance buffer can be reused without conversion.

use std::time::Instant;

use bytemuck::{Pod, Zeroable};

mod clip;
mod damage;
mod layer;
mod lut;
mod raster;
#[cfg(target_os = "windows")]
mod gdi;
#[cfg(all(target_os = "windows", feature = "d3d11"))]
pub mod d3d11;

pub use clip::{NO_CLIP, clip_alpha, clip_bounds, ramp, sd_continuous, sd_rounded, unpack_clip_radii};
pub use damage::DamageTracker;
pub use lut::{
    LIN_TO_SRGB, SRGB_TO_LIN, alpha_to_u8, blend_linear_bgra, blend_over_bgra, decode_bgra_u32,
    encode_bgra_u32, encode_covered, encode_covered_srgb, encode_premultiplied_srgb, encode_solid,
    lin_to_srgb_byte,
};
#[cfg(target_os = "windows")]
pub use gdi::GdiSurface;

pub const KIND_RECT: f32 = 0.0;
pub const KIND_SHADOW: f32 = 1.0;
pub const KIND_GLYPH: f32 = 2.0;
pub const KIND_INSET: f32 = 3.0;
pub const KIND_GRADIENT: f32 = 4.0;
pub const KIND_SEGMENT: f32 = 5.0;
pub const KIND_TRIANGLE: f32 = 6.0;
pub const KIND_IMAGE: f32 = 7.0;
pub const KIND_LAYER: f32 = 8.0;
pub const KIND_LAYER_END: f32 = 9.0;
pub const KIND_DASHED: f32 = 10.0;
pub const KIND_RADIAL: f32 = 11.0;
pub const KIND_EFFECT: f32 = 12.0;
pub const KIND_BACKDROP_BLUR: f32 = 13.0;

/// Exact 128-byte POD mirror of `rune::render::Instance`.
///
/// # Colour space
///
/// `fill`, `border` and the gradient stops in `uv` arrive premultiplied in the
/// frame's blend space, exactly as `rune::runtime::paint::premul` builds them:
///
/// - `set_srgb_blend(false)` (linear frames): premultiplied **linear** light.
/// - `set_srgb_blend(true)` (gamma frames): premultiplied **sRGB-encoded**
///   values, already through the transfer function.
///
/// The output buffer is sRGB-encoded `BGRA8` in both cases, so a gamma-space
/// colour must be quantized, never encoded again.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct SoftInstance {
    pub rect: [f32; 4],
    pub radii: [f32; 4],
    pub fill: [f32; 4],
    pub border: [f32; 4],
    pub params: [f32; 4],
    pub uv: [f32; 4],
    pub clip: [f32; 4],
    pub fade: [u32; 4],
}

const _: () = assert!(core::mem::size_of::<SoftInstance>() == 128);
const _: () = assert!(core::mem::align_of::<SoftInstance>() <= 16);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PerfProfile {
    Full,
    #[default]
    Balanced,
    Retro,
}

impl PerfProfile {
    #[allow(clippy::disallowed_methods)] // Reading the environment at startup is intentional here.
    pub fn from_env() -> Self {
        match std::env::var("RUNE_WIN7_PROFILE").ok().as_deref() {
            Some("full" | "FULL") => Self::Full,
            Some("retro" | "RETRO" | "low" | "LOW") => Self::Retro,
            _ => Self::Balanced,
        }
    }

    pub fn prefers_reduced_motion(self) -> bool {
        matches!(self, Self::Retro)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DirtyRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

pub struct GlyphAtlasView<'a> {
    pub size: u32,
    pub pages: &'a [&'a [u8]],
}

pub struct ImagePageView<'a> {
    pub width: u32,
    pub height: u32,
    pub data: &'a [u8],
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FrameStats {
    pub primitives_total: usize,
    pub primitives_culled: usize,
    pub dirty_rect: Option<DirtyRect>,
    pub render_us: u64,
    pub present_us: u64,
}

pub struct SoftRenderer {
    profile: PerfProfile,
    srgb_blend: bool,
    damage: DamageTracker,
    pool: Vec<Vec<u32>>,
    scratch: Vec<u32>,
    rgba_scratch: Vec<u32>,
}

impl SoftRenderer {
    pub fn new(profile: PerfProfile) -> Self {
        Self {
            profile,
            srgb_blend: false,
            damage: DamageTracker::new(),
            pool: Vec::new(),
            scratch: Vec::new(),
            rgba_scratch: Vec::new(),
        }
    }

    pub fn profile(&self) -> PerfProfile {
        self.profile
    }

    pub fn set_profile(&mut self, profile: PerfProfile) {
        if profile != self.profile {
            self.profile = profile;
            self.invalidate();
        }
    }

    pub fn set_srgb_blend(&mut self, enabled: bool) {
        if enabled != self.srgb_blend {
            self.srgb_blend = enabled;
            self.invalidate();
        }
    }

    pub fn invalidate(&mut self) {
        self.damage.invalidate();
    }

    /// Damage tracker, exposed so a host can plan its own presentation path.
    pub fn damage(&self) -> &DamageTracker {
        &self.damage
    }

    #[cfg(test)]
    pub(crate) fn pool_capacities(&self) -> Vec<usize> {
        self.pool.iter().map(Vec::capacity).collect()
    }

    /// Render into a BGRA8 premultiplied buffer.
    #[allow(clippy::too_many_arguments)] // Public contract fixed by the host API.
    pub fn render_bgra(
        &mut self,
        bgra: &mut [u8],
        width: u32,
        height: u32,
        clear: [f32; 4],
        instances: &[SoftInstance],
        glyphs: &GlyphAtlasView<'_>,
        images: &[ImagePageView<'_>],
    ) -> FrameStats {
        let need = width as usize * height as usize * 4;
        if bgra.len() < need {
            return FrameStats::default();
        }
        if bgra.len().is_multiple_of(4) && (bgra.as_ptr() as usize).is_multiple_of(align_of::<u32>()) {
            let pixels: &mut [u32] = bytemuck::cast_slice_mut(bgra);
            return self.render_impl(pixels, width, height, clear, instances, glyphs, images, false);
        }
        let mut fallback = std::mem::take(&mut self.rgba_scratch);
        fallback.resize(need / 4, 0);
        for (out, chunk) in fallback.iter_mut().zip(bgra[..need].as_chunks::<4>().0.iter()) {
            *out = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        }
        let stats = self.render_impl(&mut fallback, width, height, clear, instances, glyphs, images, false);
        for (chunk, px) in bgra[..need].as_chunks_mut::<4>().0.iter_mut().zip(fallback.iter()) {
            chunk.copy_from_slice(&px.to_le_bytes());
        }
        self.rgba_scratch = fallback;
        stats
    }

    /// Render into an RGBA8 buffer. The byte order is swapped in place, then
    /// swapped back after rendering, so no extra frame buffer is needed.
    #[allow(clippy::too_many_arguments)] // Public contract fixed by the host API.
    pub fn render_rgba(
        &mut self,
        rgba: &mut [u8],
        width: u32,
        height: u32,
        clear: [f32; 4],
        instances: &[SoftInstance],
        glyphs: &GlyphAtlasView<'_>,
        images: &[ImagePageView<'_>],
    ) -> FrameStats {
        let need = width as usize * height as usize * 4;
        if rgba.len() < need {
            return FrameStats::default();
        }
        for c in rgba[..need].as_chunks_mut::<4>().0.iter_mut() {
            c.swap(0, 2);
        }
        let stats = if rgba.len().is_multiple_of(4) && (rgba.as_ptr() as usize).is_multiple_of(align_of::<u32>()) {
            let pixels: &mut [u32] = bytemuck::cast_slice_mut(&mut rgba[..need]);
            self.render_impl(pixels, width, height, clear, instances, glyphs, images, false)
        } else {
            let mut fallback = std::mem::take(&mut self.rgba_scratch);
            fallback.resize(need / 4, 0);
            for (out, chunk) in fallback.iter_mut().zip(rgba[..need].as_chunks::<4>().0.iter()) {
                *out = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
            }
            let stats = self.render_impl(&mut fallback, width, height, clear, instances, glyphs, images, false);
            for (chunk, px) in rgba[..need].as_chunks_mut::<4>().0.iter_mut().zip(fallback.iter()) {
                chunk.copy_from_slice(&px.to_le_bytes());
            }
            self.rgba_scratch = fallback;
            stats
        };
        for c in rgba[..need].as_chunks_mut::<4>().0.iter_mut() {
            c.swap(0, 2);
        }
        stats
    }

    #[allow(clippy::too_many_arguments)] // Internal renderer takes the whole frame context.
    pub(crate) fn render_impl(
        &mut self,
        pixels: &mut [u32],
        width: u32,
        height: u32,
        clear: [f32; 4],
        instances: &[SoftInstance],
        glyphs: &GlyphAtlasView<'_>,
        images: &[ImagePageView<'_>],
        force_full: bool,
    ) -> FrameStats {
        let started = Instant::now();
        let mut stats = FrameStats {
            primitives_total: instances.len(),
            ..FrameStats::default()
        };
        let need = width as usize * height as usize;
        if width == 0 || height == 0 || pixels.len() < need {
            return stats;
        }
        if force_full {
            self.damage.invalidate();
        }
        let dirty = self.damage.update(instances, clear, width, height);
        stats.dirty_rect = dirty;
        if let Some(d) = dirty {
            // `rune` hands the clear colour in the frame's own space, so it is
            // quantized, not encoded a second time, in gamma frames.
            let clear_px = crate::lut::encode_solid(clear, self.srgb_blend);
            if d.w == width && d.h == height && d.x == 0 && d.y == 0 {
                pixels.fill(clear_px);
            } else {
                for y in d.y as usize..(d.y + d.h) as usize {
                    let row = y * width as usize;
                    pixels[row + d.x as usize..row + (d.x + d.w) as usize].fill(clear_px);
                }
            }
            let mut target = raster::Target {
                pixels,
                width,
                height,
                ox: 0,
                oy: 0,
                dirty,
            };
            let mut ctx = layer::RenderCtx {
                glyphs,
                images,
                profile: self.profile,
                srgb_blend: self.srgb_blend,
                pool: &mut self.pool,
                scratch: &mut self.scratch,
            };
            stats.primitives_culled = layer::render_range(instances, 0, instances.len(), &mut target, &mut ctx);
        } else {
            stats.primitives_culled = instances.len();
        }
        stats.render_us = started.elapsed().as_micros() as u64;
        stats
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
    fn contract_layout_and_constants() {
        assert_eq!(size_of::<SoftInstance>(), 128);
        assert_eq!((KIND_RECT, KIND_SHADOW, KIND_BACKDROP_BLUR), (0.0, 1.0, 13.0));
    }

    #[test]
    fn profiles_and_env() {
        assert_eq!(PerfProfile::default(), PerfProfile::Balanced);
        assert!(PerfProfile::Retro.prefers_reduced_motion());
        assert!(!PerfProfile::Full.prefers_reduced_motion());
        // No test should depend on the machine's environment variable.
        let _ = PerfProfile::from_env();
    }

    #[test]
    fn render_bgra_and_rgba_agree() {
        let inst = [rect(0.0, 4.0, 4.0, 8.0, 8.0)];
        let glyphs = GlyphAtlasView { size: 16, pages: &[] };
        let mut a = vec![0u8; 32 * 32 * 4];
        let mut b = vec![0u8; 32 * 32 * 4];
        let mut ra = SoftRenderer::new(PerfProfile::Full);
        let mut rb = SoftRenderer::new(PerfProfile::Full);
        ra.render_bgra(&mut a, 32, 32, [0.0; 4], &inst, &glyphs, &[]);
        rb.render_rgba(&mut b, 32, 32, [0.0; 4], &inst, &glyphs, &[]);
        for (x, y) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0.iter()) {
            assert_eq!(x, y);
        }
    }

    #[test]
    fn identical_frame_skips_rasterization() {
        let inst = [rect(0.0, 4.0, 4.0, 8.0, 8.0)];
        let glyphs = GlyphAtlasView { size: 16, pages: &[] };
        let mut px = vec![0u8; 32 * 32 * 4];
        let mut r = SoftRenderer::new(PerfProfile::Full);
        r.render_bgra(&mut px, 32, 32, [0.0; 4], &inst, &glyphs, &[]);
        let s = r.render_bgra(&mut px, 32, 32, [0.0; 4], &inst, &glyphs, &[]);
        assert_eq!(s.dirty_rect, None);
        assert_eq!(s.primitives_culled, 1);
    }

    #[test]
    fn tiny_and_unaligned_buffers_are_safe() {
        let inst = [rect(0.0, 0.0, 0.0, 4.0, 4.0)];
        let glyphs = GlyphAtlasView { size: 16, pages: &[] };
        let mut px = vec![0u8; 8 * 8 * 4 + 1];
        let mut r = SoftRenderer::new(PerfProfile::Full);
        let s = r.render_bgra(&mut px[1..], 8, 8, [0.0; 4], &inst, &glyphs, &[]);
        assert!(s.render_us < 1_000_000);
        let mut short = vec![0u8; 4];
        assert_eq!(r.render_rgba(&mut short, 8, 8, [0.0; 4], &inst, &glyphs, &[]).render_us, 0);
    }

    #[test]
    fn perf_ui_frame_1280x720_with_200_primitives() {
        let mut inst = Vec::with_capacity(210);
        for n in 0..200 {
            let mut i = rect(KIND_RECT, (n % 20) as f32 * 60.0 + 4.0, (n / 20) as f32 * 70.0 + 4.0, 50.0, 18.0);
            i.radii = [4.0; 4];
            i.fill = [0.2, 0.3, 0.4, 0.9];
            inst.push(i);
        }
        for n in 0..10 {
            let mut g = rect(KIND_GLYPH, 20.0 + n as f32 * 100.0, 720.0 - 30.0, 16.0, 16.0);
            g.uv = [0.0, 0.0, 0.0, 0.0];
            inst.push(g);
        }
        let atlas_data = vec![200u8; 16 * 16];
        let pages: &[&[u8]] = &[&atlas_data];
        let glyphs = GlyphAtlasView { size: 16, pages };
        let mut px = vec![0u8; 1280 * 720 * 4];
        let mut r = SoftRenderer::new(PerfProfile::Balanced);
        // Warm up caches and the damage tracker, then time four identical frames.
        for _ in 0..2 {
            r.render_bgra(&mut px, 1280, 720, [0.05; 4], &inst, &glyphs, &[]);
        }
        let mut total = 0u64;
        for _ in 0..4 {
            r.invalidate();
            let s = r.render_bgra(&mut px, 1280, 720, [0.05; 4], &inst, &glyphs, &[]);
            total += s.render_us;
        }
        let us = total / 4;
        println!("1280x720, {} primitives, Balanced: {} us/frame", inst.len(), us);
        assert!(us < 1_000_000, "frame took {us} us");
    }

    #[test]
    fn perf_rounded_cards_1280x720_fast_path_vs_general() {
        let mut fast = Vec::with_capacity(160);
        for n in 0..160 {
            let mut i = rect(KIND_RECT, (n % 16) as f32 * 78.0 + 4.0, (n / 16) as f32 * 88.0 + 4.0, 64.0, 28.0);
            i.radii = [6.0; 4];
            i.fill = [0.2, 0.3, 0.5, 1.0];
            if n % 2 == 0 {
                i.params[0] = 2.0;
                i.border = [0.9, 0.8, 0.7, 1.0];
            }
            fast.push(i);
        }
        // A one-bit f16 fade leaves clip_alpha at exactly 1 but disables all
        // rect fast paths, so this is the same frame on the general SDF path.
        let general: Vec<SoftInstance> = fast
            .iter()
            .map(|i| {
                let mut copy = *i;
                copy.fade[0] = 1;
                copy
            })
            .collect();
        let glyphs = GlyphAtlasView { size: 16, pages: &[] };
        let mut px = vec![0u8; 1280 * 720 * 4];
        let mut r = SoftRenderer::new(PerfProfile::Balanced);
        for _ in 0..2 {
            r.render_bgra(&mut px, 1280, 720, [0.05; 4], &fast, &glyphs, &[]);
        }
        let mut fast_total = 0u64;
        for _ in 0..4 {
            r.invalidate();
            fast_total += r.render_bgra(&mut px, 1280, 720, [0.05; 4], &fast, &glyphs, &[]).render_us;
        }
        for _ in 0..2 {
            r.render_bgra(&mut px, 1280, 720, [0.05; 4], &general, &glyphs, &[]);
        }
        let mut general_total = 0u64;
        for _ in 0..4 {
            r.invalidate();
            general_total += r.render_bgra(&mut px, 1280, 720, [0.05; 4], &general, &glyphs, &[]).render_us;
        }
        let fast_us = fast_total / 4;
        let general_us = general_total / 4;
        println!(
            "1280x720, {} rounded cards: fast path {fast_us} us/frame, general SDF {general_us} us/frame",
            fast.len()
        );
        assert!(fast_us < 1_000_000, "fast path took {fast_us} us");
        assert!(general_us < 1_000_000, "general path took {general_us} us");
    }

    fn render_general_bytes(
        inst: &SoftInstance,
        w: u32,
        h: u32,
        glyphs: &GlyphAtlasView<'_>,
        profile: PerfProfile,
        srgb: bool,
    ) -> Vec<u8> {
        let mut px = vec![0u32; (w * h) as usize];
        crate::raster::render_general(inst, &mut px, w, h, glyphs, &[], profile, srgb);
        px.iter().flat_map(|p| p.to_le_bytes()).collect()
    }

    fn render_fast_bytes(
        inst: &SoftInstance,
        w: u32,
        h: u32,
        glyphs: &GlyphAtlasView<'_>,
        profile: PerfProfile,
        srgb: bool,
    ) -> Vec<u8> {
        let mut out = vec![0u8; (w * h * 4) as usize];
        let mut r = SoftRenderer::new(profile);
        r.set_srgb_blend(srgb);
        r.render_bgra(&mut out, w, h, [0.0; 4], std::slice::from_ref(inst), glyphs, &[]);
        out
    }

    fn max_channel_diff(a: &[u8], b: &[u8]) -> u8 {
        a.iter().zip(b.iter()).map(|(x, y)| x.abs_diff(*y)).max().unwrap_or(0)
    }

    #[test]
    fn glyph_integer_fast_path_matches_the_general_path() {
        // A dense atlas exercises a wide spread of coverage bytes, including
        // the repeated mid tones the per-byte source cache is built for.
        let atlas: Vec<u8> = (0..256u32).map(|i| ((i * 97 + 13) & 0xff) as u8).collect();
        let pages: &[&[u8]] = &[&atlas];
        let glyphs = GlyphAtlasView { size: 16, pages };
        for srgb in [false, true] {
            let fills = [
                [1.0, 1.0, 1.0, 1.0],
                [0.2, 0.55, 0.9, 1.0],
                [0.9, 0.2, 0.1, 0.7],
                [0.04, 0.05, 0.06, 1.0],
            ];
            for fill in fills {
                let mut i = rect(KIND_GLYPH, 6.0, 5.0, 16.0, 16.0);
                i.fill = fill;
                i.uv = [0.0, 0.0, 0.0, 0.0];
                let fast = render_fast_bytes(&i, 32, 32, &glyphs, PerfProfile::Balanced, srgb);
                let general = render_general_bytes(&i, 32, 32, &glyphs, PerfProfile::Balanced, srgb);
                let diff = max_channel_diff(&fast, &general);
                assert!(diff <= 1, "srgb={srgb} fill={fill:?}: max channel diff {diff}");
            }
        }
    }

    #[test]
    fn vertical_gradient_fast_path_matches_the_general_path() {
        for srgb in [false, true] {
            for (x, y, w, h) in [(4.0, 5.0, 24.0, 21.0), (3.5, 4.0, 20.0, 18.0)] {
                let mut i = rect(KIND_GRADIENT, x, y, w, h);
                i.fill = [0.9, 0.25, 0.1, 1.0];
                i.uv = [0.05, 0.35, 0.75, 0.62];
                let fast = render_fast_bytes(&i, 32, 32, &GlyphAtlasView { size: 16, pages: &[] }, PerfProfile::Full, srgb);
                let general = render_general_bytes(&i, 32, 32, &GlyphAtlasView { size: 16, pages: &[] }, PerfProfile::Full, srgb);
                let diff = max_channel_diff(&fast, &general);
                assert!(diff <= 1, "srgb={srgb} rect=({x},{y},{w},{h}): max channel diff {diff}");
            }
        }
    }

    #[test]
    fn rect_fast_path_with_rectangular_clip_matches_the_general_path() {
        let empty = GlyphAtlasView { size: 16, pages: &[] };
        let clips = [[8.0, 8.0, 33.0, 30.0], [8.4, 7.25, 33.5, 29.0]];
        for srgb in [false, true] {
            for radii in [[0.0; 4], [6.0; 4]] {
                for clip in clips {
                    let mut i = rect(KIND_RECT, 10.0, 9.0, 40.0, 26.0);
                    i.radii = radii;
                    i.fill = [0.2, 0.5, 0.85, 1.0];
                    i.border = [0.9, 0.4, 0.1, 1.0];
                    i.params[0] = if radii[0] > 0.0 { 3.0 } else { 0.0 };
                    i.clip = clip;
                    let fast = render_fast_bytes(&i, 48, 44, &empty, PerfProfile::Full, srgb);
                    let general = render_general_bytes(&i, 48, 44, &empty, PerfProfile::Full, srgb);
                    let diff = max_channel_diff(&fast, &general);
                    assert!(
                        diff <= 1,
                        "srgb={srgb} radii={radii:?} clip={clip:?}: max channel diff {diff}"
                    );
                }
            }
        }
        // The clip must still cut the card: a pixel left of the clip is clear.
        let mut i = rect(KIND_RECT, 10.0, 9.0, 40.0, 26.0);
        i.radii = [6.0; 4];
        i.params[0] = 3.0;
        i.clip = [20.0, 12.0, 40.0, 30.0];
        let px = render_fast_bytes(&i, 48, 44, &empty, PerfProfile::Full, false);
        assert_eq!(px[(15 * 48 + 12) * 4 + 3], 0);
        assert_eq!(px[(20 * 48 + 30) * 4 + 3], 255);
    }

    #[test]
    fn shadow_straight_band_matches_the_quadrature() {
        let half = [40.0, 30.0];
        for corner in [0.0, 8.0] {
            for sigma in [1.5, 4.0] {
                for n in [2usize, 4] {
                    let weight = crate::raster::shadow_weight_sum(n, sigma);
                    for qy in [-30.0, -20.5, -12.0, -3.0, 0.0, 11.5, 20.0, 29.0] {
                        for qx in [-46.0, -40.5, -30.0, -8.0, 0.0, 12.0, 40.2, 47.0] {
                            let q = [qx, qy];
                            let want = crate::raster::shadow_cov_bruteforce(q, half, sigma, corner, n);
                            let got = crate::raster::shadow_cov(q, half, sigma, corner, n, PerfProfile::Full, weight);
                            assert!(
                                (got - want).abs() * 255.0 <= 2.0,
                                "corner={corner} sigma={sigma} n={n} q={q:?}: {got} vs {want}"
                            );
                        }
                    }
                }
            }
        }
    }

    /// Frame bytes of one pixel, as `BGRA`.
    fn pixel_at(px: &[u8], w: usize, x: usize, y: usize) -> [u8; 4] {
        let at = (y * w + x) * 4;
        [px[at], px[at + 1], px[at + 2], px[at + 3]]
    }

    #[test]
    fn gamma_frames_get_exact_authored_bytes() {
        let atlas = vec![255u8; 16 * 16];
        let pages: &[&[u8]] = &[&atlas];
        let glyphs = GlyphAtlasView { size: 16, pages };
        // #0062C7 authored in sRGB. A gamma frame receives those channels
        // premultiplied and must quantize them, never re-encode them.
        let blue = [0x00 as f32 / 255.0, 0x62 as f32 / 255.0, 0xc7 as f32 / 255.0, 1.0];
        // The buffer is `BGRA`, so #0062C7 is stored as C7, 62, 00.
        let want = [0xc7, 0x62, 0x00, 255];

        // Rect: opaque fast path writes the encoded word.
        let mut flat = rect(KIND_RECT, 0.0, 0.0, 8.0, 8.0);
        flat.fill = blue;
        let px = render_fast_bytes(&flat, 8, 8, &glyphs, PerfProfile::Full, true);
        assert_eq!(pixel_at(&px, 8, 4, 4), want, "rect");

        // Rounded rect with a border.
        let mut card = rect(KIND_RECT, 0.0, 0.0, 12.0, 12.0);
        card.radii = [3.0; 4];
        card.params[0] = 1.0;
        card.fill = blue;
        card.border = blue;
        let px = render_fast_bytes(&card, 16, 16, &glyphs, PerfProfile::Full, true);
        assert_eq!(pixel_at(&px, 16, 6, 6), want, "rounded rect");

        // Vertical gradient with equal stops is a flat encoded row.
        let mut grad = rect(KIND_GRADIENT, 0.0, 0.0, 8.0, 8.0);
        grad.fill = blue;
        grad.uv = blue;
        let px = render_fast_bytes(&grad, 8, 8, &glyphs, PerfProfile::Full, true);
        assert_eq!(pixel_at(&px, 8, 4, 4), want, "gradient");

        // Glyph at full coverage.
        let mut glyph = rect(KIND_GLYPH, 0.0, 0.0, 16.0, 16.0);
        glyph.fill = blue;
        let px = render_fast_bytes(&glyph, 16, 16, &glyphs, PerfProfile::Full, true);
        assert_eq!(pixel_at(&px, 16, 8, 8), want, "glyph");

        // Translucent fill through the general path: 50% of an encoded word is
        // half its channels, over transparent black.
        let mut soft = rect(KIND_RECT, 0.0, 0.0, 8.0, 8.0);
        soft.fill = [blue[0] * 0.5, blue[1] * 0.5, blue[2] * 0.5, 0.5];
        let px = render_fast_bytes(&soft, 8, 8, &glyphs, PerfProfile::Full, true);
        assert_eq!(pixel_at(&px, 8, 4, 4), [0x64, 0x31, 0x00, 0x80], "blend");

        // Gray 0.5: 0x80 in a gamma frame, 0xBC once encoded from linear light.
        let mut grey = rect(KIND_RECT, 0.0, 0.0, 8.0, 8.0);
        grey.fill = [0.5, 0.5, 0.5, 1.0];
        let px = render_fast_bytes(&grey, 8, 8, &glyphs, PerfProfile::Full, true);
        assert_eq!(pixel_at(&px, 8, 4, 4), [0x80, 0x80, 0x80, 255], "gamma grey");
        let px = render_fast_bytes(&grey, 8, 8, &glyphs, PerfProfile::Full, false);
        assert_eq!(pixel_at(&px, 8, 4, 4), [0xbc, 0xbc, 0xbc, 255], "linear grey");
    }

    #[test]
    fn linear_frames_encode_the_same_authored_colour() {
        let glyphs = GlyphAtlasView { size: 16, pages: &[] };
        // `Color::hex` decodes #0062C7 to linear light, which the frame then
        // encodes back: the authored byte survives within one LSB.
        let linear = [SRGB_TO_LIN[0x00], SRGB_TO_LIN[0x62], SRGB_TO_LIN[0xc7], 1.0];
        let mut i = rect(KIND_RECT, 0.0, 0.0, 8.0, 8.0);
        i.fill = linear;
        let px = render_fast_bytes(&i, 8, 8, &glyphs, PerfProfile::Full, false);
        let got = pixel_at(&px, 8, 4, 4);
        assert_eq!(got[3], 255);
        for (k, author) in [0xc7u8, 0x62, 0x00].iter().enumerate() {
            assert!(got[k].abs_diff(*author) <= 1, "linear #{:02X}: {got:?}", author);
        }
    }

    #[test]
    fn perf_shadow_straight_band_prints_microseconds() {
        let half = [60.0, 40.0];
        // A real renderer passes the blur radius at runtime, so the Gaussian
        // terms in the reference loop are real `exp` calls, not constants.
        let sigma = std::hint::black_box(3.0f32);
        let corner = 8.0;
        let weight = crate::raster::shadow_weight_sum(4, sigma);
        let mut sinks = [0.0f32; 2];
        let mut time = |f: &mut dyn FnMut() -> f32| -> u64 {
            let started = std::time::Instant::now();
            for _ in 0..8 {
                sinks[0] += f();
            }
            started.elapsed().as_micros() as u64 / 8
        };
        // Points on the straight left edge, outside the far-inside early exit,
        // where a card shadow actually paints.
        let fast_us = time(&mut || {
            let mut acc = 0.0;
            for y in -20..20 {
                for x in 0..160 {
                    let q = [-45.0 - x as f32 * 0.25, y as f32 * 0.5];
                    acc += crate::raster::shadow_cov(q, half, sigma, corner, 4, PerfProfile::Full, weight);
                }
            }
            acc
        });
        let slow_us = time(&mut || {
            let mut acc = 0.0;
            for y in -20..20 {
                for x in 0..160 {
                    let q = [-45.0 - x as f32 * 0.25, y as f32 * 0.5];
                    acc += crate::raster::shadow_cov_bruteforce(q, half, sigma, corner, 4);
                }
            }
            acc
        });
        println!(
            "shadow 160x40 straight band, n=4: 1D erf {fast_us} us, 4-step quadrature {slow_us} us (checksum {:.1})",
            sinks[0]
        );
        assert!(fast_us < 1_000_000 && slow_us < 1_000_000);
    }

    #[test]
    fn perf_full_frame_1280x720_prints_microseconds() {
        let atlas: Vec<u8> = (0..256u32).map(|i| ((i * 31 + 7) & 0xff) as u8).collect();
        let pages: &[&[u8]] = &[&atlas];
        let glyphs = GlyphAtlasView { size: 16, pages };
        let mut inst: Vec<SoftInstance> = Vec::with_capacity(420);
        for n in 0..90 {
            let mut card = rect(
                KIND_RECT,
                (n % 10) as f32 * 126.0 + 8.0,
                (n / 10) as f32 * 78.0 + 8.0,
                110.0,
                62.0,
            );
            card.radii = [6.0; 4];
            card.fill = [0.16, 0.18, 0.22, 1.0];
            card.params[0] = 1.0;
            card.border = [0.3, 0.32, 0.36, 1.0];
            inst.push(card);
            if n % 15 == 0 {
                let mut sh = card;
                sh.params = [0.0, KIND_SHADOW, 6.0, 1.0];
                sh.radii = [6.0; 4];
                sh.fill = [0.0, 0.0, 0.0, 0.55];
                sh.border = [0.0; 4];
                inst.push(sh);
            }
        }
        for n in 0..3 {
            let mut grad = rect(KIND_GRADIENT, 40.0 + n as f32 * 400.0, 600.0, 360.0, 100.0);
            grad.fill = [0.1, 0.2, 0.4, 1.0];
            grad.uv = [0.3, 0.6, 0.9, 1.0];
            inst.push(grad);
        }
        for n in 0..300 {
            let mut g = rect(
                KIND_GLYPH,
                (n % 60) as f32 * 20.0 + 6.0,
                (n / 60) as f32 * 18.0 + 12.0,
                12.0,
                16.0,
            );
            g.uv = [(n % 16) as f32 * 16.0, (n % 16) as f32 * 16.0, 0.0, 0.0];
            inst.push(g);
        }
        // A one-bit fade leaves `clip_alpha` at exactly 1 for every instance
        // here but disables each fast path, so this is the same frame on the
        // general per-pixel path: a timing baseline and an end-to-end check.
        let general: Vec<SoftInstance> = inst
            .iter()
            .map(|i| {
                let mut copy = *i;
                copy.fade[0] = 1;
                copy
            })
            .collect();
        let mut px = vec![0u8; 1280 * 720 * 4];
        let mut ref_px = vec![0u8; 1280 * 720 * 4];
        let mut r = SoftRenderer::new(PerfProfile::Balanced);
        for _ in 0..2 {
            r.render_bgra(&mut px, 1280, 720, [0.05; 4], &inst, &glyphs, &[]);
        }
        let mut total = 0u64;
        for _ in 0..4 {
            r.invalidate();
            total += r.render_bgra(&mut px, 1280, 720, [0.05; 4], &inst, &glyphs, &[]).render_us;
        }
        let us = total / 4;
        for _ in 0..2 {
            r.render_bgra(&mut ref_px, 1280, 720, [0.05; 4], &general, &glyphs, &[]);
        }
        let mut general_total = 0u64;
        for _ in 0..4 {
            r.invalidate();
            general_total += r.render_bgra(&mut ref_px, 1280, 720, [0.05; 4], &general, &glyphs, &[]).render_us;
        }
        let general_us = general_total / 4;
        let diff = max_channel_diff(&px, &ref_px);
        println!(
            "1280x720 full frame, {} primitives: fast paths {us} us/frame, general {general_us} us/frame (max channel diff {diff})",
            inst.len()
        );
        assert!(us < 1_000_000 && general_us < 1_000_000);
        assert!(diff <= 2, "fast paths drifted {diff} from the general path");
    }

    #[test]
    fn perf_glyph_1x_1280x720() {
        let mut inst = Vec::with_capacity(200);
        for n in 0..200 {
            let mut g = rect(
                KIND_GLYPH,
                (n % 40) as f32 * 32.0,
                (n / 40) as f32 * 144.0 + 20.0,
                16.0,
                16.0,
            );
            g.uv = [(n % 8) as f32 * 16.0, 0.0, 0.0, 0.0];
            inst.push(g);
        }
        let atlas_data = vec![128u8; 8 * 16 * 16];
        let pages: &[&[u8]] = &[&atlas_data];
        let glyphs = GlyphAtlasView { size: 16, pages };
        let mut px = vec![0u8; 1280 * 720 * 4];
        let mut r = SoftRenderer::new(PerfProfile::Full);
        for _ in 0..2 {
            r.render_bgra(&mut px, 1280, 720, [0.05; 4], &inst, &glyphs, &[]);
        }
        let mut total = 0u64;
        for _ in 0..4 {
            r.invalidate();
            total += r.render_bgra(&mut px, 1280, 720, [0.05; 4], &inst, &glyphs, &[]).render_us;
        }
        let us = total / 4;
        println!("1280x720, 200 glyphs at 1x, Full: {us} us/frame");
        assert!(us < 1_000_000, "frame took {us} us");
    }
}
