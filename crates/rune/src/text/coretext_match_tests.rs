use super::*;
use crate::text::{ApplePipeline, GlyphQuad, TextSystem};
use crate::tok::TextStyle;

#[test]
fn the_default_is_on_on_macos_and_off_elsewhere() {
    let want = if cfg!(target_os = "macos") { FontSmoothing::On } else { FontSmoothing::Off };
    assert_eq!(FontSmoothing::default(), want);
    assert_eq!(TextSystem::default().smoothing, want);
    assert_eq!(TextSystem::default().apple_pipeline(), want.pipeline());
    // Windows has no CoreText to match, so its default fits small stems to the pixel grid.
    assert_eq!(want.pipeline().stem, cfg!(windows), "{want:?} on {}", std::env::consts::OS);
    assert!(!ApplePipeline::SMOOTHED.stem && !ApplePipeline::UNSMOOTHED.stem, "CoreText's own stages");
}

/// The first glyph of `text`'s mask: column coverage over its rows `rows` (fractions of the
/// mask's height, from its top, as the atlas stores it), and its total ink.
fn mask_columns(text: &mut TextSystem, glyph: &str, size: f32, pen: f32, rows: std::ops::Range<f32>) -> (Vec<f32>, f32) {
    let mut q = Vec::new();
    text.glyphs(glyph, TextStyle::new(size, 400.0), 1.0, [pen, 0.0], &mut q);
    let g = *q.first().expect("a glyph");
    let (ax, ay) = (g.atlas_uv()[0] as usize, g.atlas_uv()[1] as usize);
    let (w, h) = (g.rect[2] as usize, g.rect[3] as usize);
    let page = text.atlas.page_data(g.atlas_page()).expect("a glyph atlas page");
    let at = |x: usize, y: usize| page[(ay + y) * crate::text::ATLAS_SIZE as usize + ax + x];
    let (y0, y1) = ((h as f32 * rows.start) as usize, (h as f32 * rows.end) as usize);
    let (y0, y1) = (y0.min(h - 1), y1.clamp(y0 + 1, h));
    let columns = (0..w)
        .map(|x| (y0..y1).map(|y| u32::from(at(x, y))).sum::<u32>() as f32 / (255 * (y1 - y0)) as f32)
        .collect();
    let mut ink = 0.0;
    for y in 0..h {
        for x in 0..w {
            ink += f32::from(at(x, y)) / 255.0;
        }
    }
    (columns, ink)
}

/// The Windows stage at 96 DPI: a thin stem's core covers a whole pixel column at every
/// subpixel phase, where CoreText's pipeline leaves it split across two half-covered columns.
/// The stage keeps the stem's weight (and adds at most its 1/8 px) instead of thinning it.
#[test]
fn the_stem_stage_fits_thin_stems_to_a_pixel_column() {
    let mut text = TextSystem::default();
    let phases = [0.0, 0.15, 0.3, 0.45, 0.6, 0.75, 0.9];
    let (mut fitted, mut plain) = (0, 0);
    for size in [11.0, 12.0, 13.0, 14.0] {
        text.set_apple_pipeline(ApplePipeline::LEGIBLE);
        let mut fitted_ink = 0.0;
        for phase in phases {
            let (columns, ink) = mask_columns(&mut text, "I", size, 20.0 + phase, 0.25..0.75);
            let peak = columns.iter().copied().fold(0.0f32, f32::max);
            assert!(peak >= 0.94, "I at {size} px, phase {phase}: the stem splits across columns: {columns:?}");
            fitted_ink += ink;
            fitted += 1;
        }
        text.set_apple_pipeline(ApplePipeline { stem: false, ..ApplePipeline::LEGIBLE });
        let mut plain_ink = 0.0;
        let mut peaks = Vec::new();
        for phase in phases {
            let (columns, ink) = mask_columns(&mut text, "I", size, 20.0 + phase, 0.25..0.75);
            peaks.push(columns.iter().copied().fold(0.0f32, f32::max));
            plain_ink += ink;
            plain += 1;
        }
        assert!(peaks.iter().any(|&p| p < 0.9), "I at {size} px never splits without the stage: {peaks:?}");
        let ratio = fitted_ink / plain_ink;
        assert!((0.98..=1.3).contains(&ratio), "I at {size} px: fitted ink is {ratio} times the plain ink");
    }
    assert_eq!((fitted, plain), (28, 28), "every size and phase ran through both pipelines");
}

/// Every stem of a two- and a three-stem glyph gets its own whole column, so fitting the first
/// doesn't leave the next split or crossed. Measured over the mask's lower rows, where every
/// stem of these glyphs has its straight side: an arch's side is a straight line only for its
/// lower three fifths, and above that its curve spreads the column.
#[test]
fn each_stem_of_a_glyph_lands_on_its_own_column() {
    let mut text = TextSystem::default();
    text.set_apple_pipeline(ApplePipeline::LEGIBLE);
    for (glyph, stems) in [("H", 2), ("m", 3)] {
        for size in [11.0, 12.0, 13.0, 14.0] {
            for phase in [0.0, 0.3, 0.6] {
                let (columns, _) = mask_columns(&mut text, glyph, size, 20.0 + phase, 0.55..0.85);
                let whole = columns.iter().filter(|&&c| c >= 0.94).count();
                assert!(whole >= stems, "{glyph} at {size} px, phase {phase}: {whole} whole columns, not {stems}: {columns:?}");
            }
        }
    }
}

/// A pen that summed advances in a different order lands within f32 noise of the same 1/256 px
/// and so on the same step.
#[test]
fn summation_noise_does_not_move_a_pen_across_a_step() {
    assert_eq!(glyph_x(935.99945, 26.0), glyph_x(936.0, 26.0));
    assert_eq!(glyph_x(1013.9993, 26.0), glyph_x(1014.0, 26.0));
    assert_eq!(glyph_x(353.0 - 1.0 / 256.0, 40.0), (352.0, 0));
}

#[test]
fn pens_floor_to_coregraphics_steps() {
    // 13 pt at 2× (26 ppem): halves.
    assert_eq!(glyph_x(10.49, 26.0), (10.0, 0));
    assert_eq!(glyph_x(10.5, 26.0), (10.0, 30));
    assert_eq!(glyph_x(10.99, 26.0), (10.0, 30));
    // 13 pt at 1×: thirds.
    assert_eq!(glyph_x(10.74, 13.0), (10.0, 40));
    assert_eq!(glyph_x(-0.1, 13.0), (-1.0, 40));
    assert_eq!(glyph_x(10.74, 9.0), (10.0, 30), "quarters at 9 ppem");
    assert_eq!(glyph_x(10.5, 6.0), (10.0, 24), "fifths at 6 ppem");
    assert_eq!(glyph_x(10.99, 40.0), (10.0, 0), "whole pixels at 40 ppem");
}

#[test]
fn quantisation_steps_follow_coregraphics_boundaries() {
    for (ppem, steps) in [(6.0, 5.0), (8.25, 5.0), (8.5, 4.0), (11.0, 4.0), (11.25, 3.0), (16.5, 3.0), (16.75, 2.0), (33.25, 2.0), (33.5, 1.0), (80.0, 1.0)] {
        assert_eq!(quantisation_steps(ppem), steps, "{ppem} ppem");
    }
}

fn quads(text: &mut TextSystem, x: f32) -> Vec<GlyphQuad> {
    let mut out = Vec::new();
    text.glyphs("Hamburgefonstiv", TextStyle::new(13.0, 400.0), 2.0, [x, 0.0], &mut out);
    out
}

/// Each mode rasterises its own atlas entries: switching draws new coverage rather than
/// reusing another mode's glyphs, and switching back reuses the first mode's.
#[test]
fn each_mode_keys_its_own_glyphs_and_changes_the_pixels() {
    let mut text = TextSystem::default();
    let coverage = |text: &mut TextSystem, mode| {
        text.set_font_smoothing(mode);
        let before = text.atlas.rasterized();
        let q = quads(text, 10.3);
        let sum: u64 = q.iter().map(|q| {
            let (uv, page) = (q.atlas_uv(), text.atlas.page_data(q.atlas_page()).unwrap());
            let mut s = 0u64;
            for y in 0..q.rect[3] as u32 {
                for x in 0..q.rect[2] as u32 {
                    s += page[((uv[1] as u32 + y) * crate::text::ATLAS_SIZE + uv[0] as u32 + x) as usize] as u64;
                }
            }
            s
        }).sum();
        (text.atlas.rasterized() - before, sum, q.iter().map(|q| q.rect[0]).collect::<Vec<_>>())
    };
    let (new_on, ink_on, x_on) = coverage(&mut text, FontSmoothing::On);
    let (new_off, ink_off, x_off) = coverage(&mut text, FontSmoothing::Off);
    let (again, _, _) = coverage(&mut text, FontSmoothing::On);
    assert!(new_on > 0 && new_off > 0, "every mode rasterises its own glyphs: {new_on} {new_off}");
    assert_eq!(again, 0, "switching back reuses the mode's glyphs");
    assert!(ink_off < ink_on, "Off has no dilation: {ink_off} < {ink_on}");
    // Same CoreGraphics pen steps; On's dilation can widen a glyph's box by a pixel to the left.
    assert!(x_on.iter().zip(&x_off).all(|(a, b)| (a - b).abs() <= 1.0), "both modes floor pens to the same CoreGraphics steps: {x_on:?} {x_off:?}");
}

/// `Tx::set_font_smoothing` switches a running window: the next frame rasterises the new
/// mode's glyphs and draws them; asking for the current mode asks for no frame.
#[test]
fn a_handler_switches_font_smoothing_at_run_time() {
    use crate::{Cx, El, Env, Runtime};
    fn view(_: &(), _: &mut Cx<()>) -> El { crate::el::text("Hamburgefonstiv").size(13.0, 400.0) }
    let mut rt = Runtime::new((), view, (300.0, 100.0), Env::new(false, 2.0));
    rt.set_font_smoothing(FontSmoothing::On);
    rt.frame(0.0);
    let glyphs = |rt: &Runtime<()>| rt.instances.iter().filter(|i| i.params[1] == crate::render::KIND_GLYPH).map(|i| (i.rect, i.uv)).collect::<Vec<_>>();
    let before = (glyphs(&rt), rt.text.atlas.rasterized());
    assert!(!rt.update_if(|_, tx| { tx.set_font_smoothing(FontSmoothing::On); false }), "the current mode asks for no frame");
    assert!(rt.update_if(|_, tx| { tx.set_font_smoothing(FontSmoothing::Off); false }), "a new mode asks for a frame");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.font_smoothing(), FontSmoothing::Off);
    assert_eq!(rt.text.apple_pipeline(), FontSmoothing::Off.pipeline(), "the platform's Off pipeline");
    assert!(rt.text.atlas.rasterized() > before.1, "Off rasterises its own glyphs");
    assert_ne!(glyphs(&rt), before.0, "and draws them");
    let srgb = rt.srgb_blend();
    assert!(rt.update_if(|_, tx| { tx.set_font_smoothing(FontSmoothing::On); false }));
    assert_eq!(rt.srgb_blend(), srgb, "blending is separate from the mode");
}
