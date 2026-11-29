//! A kit preset tuned for Windows 7 at 96 DPI on `rune-soft`, with or without Aero.
//!
//! It starts from [`Kit::neutral`] and changes only what a 1x software-rendered screen needs:
//! a high-contrast accent, opaque contrast steps instead of washed-out translucent layers,
//! defined hairlines, one compact drop shadow per elevation and a 13 pt type scale.
//! Everything else stays identical to the neutral kit.
//!
//! Three schemes sit on the preset: [`Win7Accent`] picks the accent, [`FontScale`] resizes every
//! type token on whole-point line heights and [`Density`] tightens or loosens radii and row
//! heights. [`Kit::heading`], [`Kit::subheading`], [`Kit::caption`], [`Kit::muted`] and
//! [`Kit::mono`] write text with the kit's tokens in one line.

use rune::{Color, El, Shadow, TextStyle, oklch, text};

use crate::kit::{Kit, Radius, StateColors, Type};

/// A zero-blur ring painted just inside the border box (`Kit::shadow_layers` leaves it alone).
fn ring(c: Color) -> Shadow {
    Shadow { spread: 0.5, color: c, ..Shadow::default() }
}

/// One compact drop shadow: one pixel down, two pixels of blur.
fn drop(y: f32, blur: f32, c: Color) -> Shadow {
    Shadow { y, blur, color: c, ..Shadow::default() }
}

/// Source-over `ink` at `a` on an opaque `base`.
///
/// Neutral's layer tokens are translucent alphas over a card. At 96 DPI on a CPU rasteriser
/// those alphas disappear into the page: a Switch OFF track, a secondary button or a checkbox
/// hairline reads as empty space. Compositing once in the kit makes every step opaque and
/// visible on every surface the component paints over.
fn step(base: Color, a: f32, ink: Color) -> Color {
    crate::over(ink.alpha(a), base)
}

/// The accent schemes of the preset, one OKLCH hue family each.
///
/// The lightness is not authored: [`Kit::win7_with_accent`] solves it per scheme and per
/// appearance, so every accent carries its ink at WCAG AA.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Win7Accent {
    /// Windows' classic cobalt blue, the preset's own accent.
    #[default]
    Cobalt,
    /// Windows' "saving energy" green.
    Emerald,
    /// The alert gold of the classic scheme.
    Amber,
    /// A warm red that stays apart from the danger red.
    Crimson,
    /// Graphite: the same lightness ladder with almost no chroma.
    Slate,
    /// A cool violet, one step off the cobalt hue.
    Violet,
    /// The teal of Windows' personalisation palette.
    Teal,
}

impl Win7Accent {
    /// Every scheme, in the order the preset documents them.
    pub const ALL: [Win7Accent; 7] = [
        Win7Accent::Cobalt,
        Win7Accent::Emerald,
        Win7Accent::Amber,
        Win7Accent::Crimson,
        Win7Accent::Slate,
        Win7Accent::Violet,
        Win7Accent::Teal,
    ];

    /// The scheme's OKLCH hue, in degrees.
    pub const fn hue(self) -> f32 {
        match self {
            Win7Accent::Cobalt => 256.0,
            Win7Accent::Emerald => 152.0,
            Win7Accent::Amber => 80.0,
            // 15 degrees off the danger red (27), so a Crimson primary never reads as an error.
            Win7Accent::Crimson => 12.0,
            Win7Accent::Slate => 265.0,
            Win7Accent::Violet => 300.0,
            Win7Accent::Teal => 195.0,
        }
    }

    /// The scheme's OKLCH chroma, held while the lightness is solved for contrast.
    pub const fn chroma(self) -> f32 {
        match self {
            Win7Accent::Cobalt => 0.172,
            Win7Accent::Emerald => 0.158,
            Win7Accent::Amber => 0.14,
            Win7Accent::Crimson => 0.18,
            Win7Accent::Slate => 0.03,
            Win7Accent::Violet => 0.18,
            Win7Accent::Teal => 0.13,
        }
    }
}

/// The WCAG 2 contrast ratio of two opaque colours.
fn contrast_ratio(a: Color, b: Color) -> f32 {
    let (x, y) = (a.luminance(), b.luminance());
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// What a light-mode accent must clear against white ink. 4.5 is AA; 5.2 leaves the accent
/// legible as text on the page too, so links and labels in the accent keep AA.
const LIGHT_INK_TARGET: f32 = 5.2;

/// What a dark-mode accent must clear against the kit's dark `text_contrast` ink. 4.6 leaves
/// room for round-off and puts the accent at 5.1 or better on the dark page.
const DARK_INK_TARGET: f32 = 4.6;

/// The accent at `hue` / `chroma` that carries `ink` at the mode's contrast target.
///
/// At a fixed hue and chroma, OKLCH lightness moves relative luminance one way, so the most
/// colourful compliant accent is the lightness that just clears the target: the highest one for
/// white ink (light mode) and the lowest one for the kit's dark ink (dark mode). Forty halvings
/// land well under one 8-bit step; the tests measure the result, not the assumption.
fn accent_for(ink: Color, hue: f32, chroma: f32, dark: bool) -> Color {
    let target = if dark { DARK_INK_TARGET } else { LIGHT_INK_TARGET };
    let clears = |l: f32| contrast_ratio(ink, oklch(l, chroma, hue)) >= target;
    if dark {
        let (mut lo, mut hi) = (0.30, 0.98);
        for _ in 0..40 {
            let mid = (lo + hi) * 0.5;
            if clears(mid) { hi = mid } else { lo = mid }
        }
        oklch(hi, chroma, hue)
    } else {
        let (mut lo, mut hi) = (0.10, 0.95);
        for _ in 0..40 {
            let mid = (lo + hi) * 0.5;
            if clears(mid) { lo = mid } else { hi = mid }
        }
        oklch(lo, chroma, hue)
    }
}

/// How large the kit's type scale is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FontScale {
    /// One step down, for dense panes on a small screen.
    Small,
    /// The preset's own 13 pt scale.
    #[default]
    Normal,
    /// One step up, for a console read from a distance.
    Large,
}

impl FontScale {
    /// The multiplier applied to every size and line height.
    pub const fn factor(self) -> f32 {
        match self {
            FontScale::Small => 0.92,
            FontScale::Normal => 1.0,
            FontScale::Large => 1.15,
        }
    }
}

/// How tight the kit's radii and row heights are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Density {
    /// 0.75x radii and 0.9x row heights: toolbars, tables and dense lists.
    Compact,
    /// The preset's own radii (4/6/8) and row heights.
    #[default]
    Standard,
    /// 1.25x radii and 1.1x row heights: dialogs and touch-sized rows.
    Comfortable,
}

impl Density {
    /// The multiplier applied to every radius; row heights move a third as far.
    pub const fn factor(self) -> f32 {
        match self {
            Density::Compact => 0.75,
            Density::Standard => 1.0,
            Density::Comfortable => 1.25,
        }
    }
}

/// `t` at `factor`: sizes snap to half points and line heights to whole points, so every
/// baseline stays on a 96 DPI pixel row.
fn scaled_style(t: TextStyle, factor: f32) -> TextStyle {
    TextStyle { size: (t.size * factor * 2.0).round() / 2.0, line_height: (t.line_px() * factor).round(), ..t }
}

/// Every type token scaled by `factor` (see `scaled_style`).
fn scaled_type(t: Type, factor: f32) -> Type {
    let s = |s: TextStyle| scaled_style(s, factor);
    Type {
        ui: s(t.ui),
        ui_medium: s(t.ui_medium),
        ui_compact: s(t.ui_compact),
        small: s(t.small),
        small_medium: s(t.small_medium),
        body: s(t.body),
        body_medium: s(t.body_medium),
        text_small: s(t.text_small),
        text_small_medium: s(t.text_small_medium),
        text_xsmall: s(t.text_xsmall),
        text_xsmall_medium: s(t.text_xsmall_medium),
        mono: s(t.mono),
    }
}

/// Every type token on a line height `factor` times as tall, whole points kept. Sizes stay.
fn denser_type(t: Type, factor: f32) -> Type {
    let lh = |s: TextStyle| TextStyle { line_height: (s.line_px() * factor).round(), ..s };
    Type {
        ui: lh(t.ui),
        ui_medium: lh(t.ui_medium),
        ui_compact: lh(t.ui_compact),
        small: lh(t.small),
        small_medium: lh(t.small_medium),
        body: lh(t.body),
        body_medium: lh(t.body_medium),
        text_small: lh(t.text_small),
        text_small_medium: lh(t.text_small_medium),
        text_xsmall: lh(t.text_xsmall),
        text_xsmall_medium: lh(t.text_xsmall_medium),
        mono: lh(t.mono),
    }
}

/// Every radius at `factor`, snapped to half points.
fn scaled_radius(r: Radius, factor: f32) -> Radius {
    let half = |v: f32| (v * factor * 2.0).round() / 2.0;
    Radius { xs: half(r.xs), sm: half(r.sm), md: half(r.md), lg: half(r.lg), xl: half(r.xl) }
}

impl Kit {
    /// The Windows 7 preset: crisp cobalt accent, readable hairlines and light elevations.
    ///
    /// Use it as any other kit: `WindowTitlebar::new("App").build(&Kit::win7(false))`.
    pub fn win7(dark: bool) -> Kit {
        Kit::win7_with_accent(dark, Win7Accent::Cobalt)
    }

    /// The preset with another `Win7Accent`.
    ///
    /// The accent is calibrated on OKLCH lightness per scheme and per appearance: a light
    /// window's accent carries white text at 5.2:1 or better, and a dark window's accent carries
    /// the kit's dark `text_contrast` ink at 4.6:1 or better. Both clear WCAG AA (4.5:1) and
    /// the accent reads as text on the page behind it, so one call makes a switch track, a radio
    /// dot, a focus ring and a link all legible.
    pub fn win7_with_accent(dark: bool, accent: Win7Accent) -> Kit {
        let mut k = Kit::win7_base(dark);
        // The ink the accent carries: white in a light window and the dark contrast ink in a
        // dark one; `text_contrast` is each of those in the neutral palette.
        let accent = accent_for(k.c.text_contrast, accent.hue(), accent.chroma(), dark);
        k.c.bg_accent = accent;
        k.c.text_accent = accent;
        k.c.icon_accent = accent;
        k.c.border_focus = accent;
        k.c.border_active = accent;
        k
    }

    /// The preset without its accent: borders, layers, elevations and the 96 DPI scale.
    fn win7_base(dark: bool) -> Kit {
        let mut k = Kit::neutral(dark);
        let white = Color::WHITE;
        let black = Color::BLACK;
        let ink = if dark { white } else { black };
        let on = |a: f32, base: Color| step(base, a, ink);
        let page = k.c.page;
        let card = k.c.bg_base;

        // Opaque, progressively deeper (light) or lighter (dark) layers over the page.
        // layer_04 is the Switch OFF track; it must read as a filled capsule at 1x.
        k.c.layer_01 = on(0.03, page);
        k.c.layer_02 = on(if dark { 0.06 } else { 0.10 }, page);
        k.c.layer_03 = on(if dark { 0.10 } else { 0.16 }, page);
        k.c.layer_04 = on(if dark { 0.15 } else { 0.24 }, page);

        // Windows' close-button red, with ink that stays legible on it. Read by the titlebar's
        // close hover through `c.danger.bg` / `c.danger.fg`, and by the field's error strip.
        k.c.danger = StateColors {
            bg: oklch(0.55, 0.22, 27.0),
            fg: white,
            border: oklch(0.64, 0.18, 27.0),
            icon: oklch(0.64, 0.18, 27.0),
        };

        // Defined hairlines: `edge` for quiet borders, `strong` for the border a control needs
        // to keep its shape. Both are opaque over the card, so no surface can wash them out.
        let edge = on(if dark { 0.22 } else { 0.28 }, card);
        let strong = on(if dark { 0.38 } else { 0.42 }, card);
        k.c.border_muted = edge;
        k.c.border_base = edge;
        k.c.border_strong = strong;
        k.c.border_weak = edge;
        k.c.border_hover = strong;
        k.c.border_disabled = on(if dark { 0.14 } else { 0.16 }, card);
        k.c.std_border = strong;

        // Standard-appearance fills: a visible checker/track step, a clear hover step and a
        // disabled fill that still has an edge. Checkbox, Radio, TextInput and Select all read
        // these instead of the neutral kit's translucent control token.
        k.c.surface_base = k.c.layer_02;
        k.c.surface_weak = on(if dark { 0.20 } else { 0.14 }, card);
        k.c.surface_hover = on(if dark { 0.26 } else { 0.18 }, card);
        k.c.surface_disabled = on(if dark { 0.10 } else { 0.08 }, card);

        // A crisp, opaque knob: white on a light track, a light step on a dark one. The ON knob
        // stays white because every accent carries white ink at AA or better.
        k.c.knob = if dark { on(0.75, page) } else { white };
        k.c.knob_on = white;

        // One drop shadow plus one crisp ring, instead of the neutral kit's deeper stacks.
        // The CPU rasteriser composites two layers instead of four or more, and 1x screens
        // get a hard edge rather than a smeared one. The knob and the OFF switch get a defined
        // contour so the capsule and the thumb keep their shape at 96 DPI.
        let shadow = black.alpha(if dark { 0.55 } else { 0.22 });
        let lift = || vec![drop(1.0, 2.0, shadow), ring(edge)];
        k.elevation.raised = lift();
        k.elevation.floating = lift();
        k.elevation.button_neutral = lift();
        k.elevation.button_contrast = lift();
        k.elevation.knob = vec![drop(1.0, 1.5, shadow), ring(strong)];
        k.elevation.switch_off = vec![ring(edge)];

        // 96 DPI calibration: 13 pt controls, a half-point larger body, familiar radii.
        k.ty.ui = TextStyle::new(13.0, 400.0).lh(20.0);
        k.ty.ui_medium = TextStyle { weight: 500.0, ..k.ty.ui };
        k.ty.body = TextStyle::new(13.5, 400.0).lh(20.0);
        k.ty.body_medium = TextStyle { weight: 500.0, ..k.ty.body };
        k.radius.sm = 4.0;
        k.radius.md = 6.0;
        k.radius.lg = 8.0;
        k
    }

    /// Scales every type token by `FontScale`, keeping line heights on whole points.
    ///
    /// `FontScale::Normal` returns the kit unchanged. Sizes move to half points, so 13
    /// becomes 12 (Small) or 15 (Large) and line heights stay integers for 96 DPI. Weights,
    /// families and tracking are kept; components that read `k.ty` follow with no change of
    /// their own.
    pub fn with_font_scale(mut self, scale: FontScale) -> Self {
        let factor = scale.factor();
        if factor != 1.0 {
            self.ty = scaled_type(self.ty, factor);
        }
        self
    }

    /// Adjusts every radius and row height by `Density`.
    ///
    /// `Density::Compact` takes radii to 0.75x (4/6/8 becomes 3/4.5/6) and line heights to
    /// 0.9x; `Density::Comfortable` takes them to 1.25x and 1.1x. `Density::Standard`
    /// returns the kit unchanged. Type sizes do not move: `with_font_scale` owns those.
    /// Both radii and line heights snap to half and whole points.
    pub fn with_density(mut self, density: Density) -> Self {
        let factor = density.factor();
        if factor != 1.0 {
            self.radius = scaled_radius(self.radius, factor);
            self.ty = denser_type(self.ty, 1.0 + (factor - 1.0) * 0.4);
        }
        self
    }

    /// A section title: the UI face three points larger at weight 600, in the base ink.
    pub fn heading(&self, s: impl Into<String>) -> El {
        let font = TextStyle {
            size: self.ty.ui.size + 3.0,
            weight: 600.0,
            line_height: self.ty.ui.line_px() + 2.0,
            ..self.ty.ui
        };
        text(s).font(font).color(self.c.text_base)
    }

    /// A block title: the UI face one point larger at the medium weight, in the base ink.
    pub fn subheading(&self, s: impl Into<String>) -> El {
        let font = TextStyle { size: self.ty.ui.size + 1.0, weight: 500.0, ..self.ty.ui };
        text(s).font(font).color(self.c.text_base)
    }

    /// A caption under a control or a row: the small face on a 16 point line, in muted ink.
    pub fn caption(&self, s: impl Into<String>) -> El {
        text(s).font(self.ty.caption()).color(self.c.text_muted)
    }

    /// Secondary copy: the UI face in muted ink.
    pub fn muted(&self, s: impl Into<String>) -> El {
        text(s).font(self.ty.ui).color(self.c.text_muted)
    }

    /// Code, a path or a number in the mono face, in the base ink.
    pub fn mono(&self, s: impl Into<String>) -> El {
        text(s).font(self.ty.mono).color(self.c.text_base)
    }
}

#[cfg(test)]
mod tests {
    use rune::{Cx, El, Env, Runtime, col};

    use super::*;

    #[test]
    fn win7_builds_in_light_and_dark() {
        let light = Kit::win7(false);
        let dark = Kit::win7(true);
        assert!(!light.dark);
        assert!(dark.dark);
        assert_ne!(light.c.bg_accent, dark.c.bg_accent);
        assert_eq!(light.c.bg_accent, light.c.text_accent);
        assert_eq!(light.c.bg_accent, light.c.border_focus);
    }

    #[test]
    fn the_light_accent_carries_white_text_at_wcag_aa() {
        let k = Kit::win7(false);
        // `Color` is already linear sRGB, so `luminance` is the WCAG relative luminance.
        let ratio = contrast_ratio(Color::WHITE, k.c.bg_accent);
        assert!(ratio >= 4.5, "white on the light accent is {ratio:.2}:1");
    }

    #[test]
    fn win7_keeps_the_96_dpi_scale_and_light_elevations() {
        let k = Kit::win7(false);
        assert_eq!(k.ty.ui.size, 13.0);
        assert_eq!(k.ty.ui.weight, 400.0);
        assert_eq!(k.ty.ui_medium.size, 13.0);
        assert_eq!(k.ty.ui_medium.weight, 500.0);
        assert_eq!(k.ty.body.size, 13.5);
        assert_eq!((k.radius.sm, k.radius.md, k.radius.lg), (4.0, 6.0, 8.0));
        for layers in
            [&k.elevation.raised, &k.elevation.floating, &k.elevation.button_neutral, &k.elevation.button_contrast]
        {
            assert_eq!(layers.len(), 2, "one drop shadow plus one ring");
            assert_eq!((layers[0].y, layers[0].blur), (1.0, 2.0));
            assert_eq!(layers[1].blur, 0.0, "the ring has no blur");
        }
        assert_eq!((k.elevation.knob[0].y, k.elevation.knob[0].blur), (1.0, 1.5));
        assert_eq!(k.elevation.knob[1].blur, 0.0, "the knob has a crisp contour");
        assert_eq!(k.elevation.switch_off.len(), 1, "the OFF switch has a ring only");
        assert_eq!(k.elevation.switch_off[0].blur, 0.0);
    }

    #[test]
    fn layers_knob_and_borders_keep_a_minimum_96_dpi_contrast() {
        for dark in [false, true] {
            let k = Kit::win7(dark);
            let page_layer = contrast_ratio(k.c.page, k.c.layer_04);
            let layer_knob = contrast_ratio(k.c.layer_04, k.c.knob);
            let border_card = contrast_ratio(k.c.bg_base, k.c.border_weak);
            assert!(page_layer >= 1.2, "dark={dark} page / layer_04 is {page_layer:.2}:1");
            assert!(layer_knob >= 1.25, "dark={dark} layer_04 / knob is {layer_knob:.2}:1");
            assert!(border_card >= 1.25, "dark={dark} bg_base / border_weak is {border_card:.2}:1");

            // Every layer step must move away from the page, not wash back into it.
            let lums =
                [k.c.page.luminance(), k.c.layer_02.luminance(), k.c.layer_03.luminance(), k.c.layer_04.luminance()];
            let steps = if dark { lums.windows(2).all(|w| w[0] < w[1]) } else { lums.windows(2).all(|w| w[0] > w[1]) };
            assert!(steps, "dark={dark} layer steps are not progressive: {lums:?}");

            // The strong border used by `std_border` must be more defined than the quiet edge.
            assert!(
                contrast_ratio(k.c.bg_base, k.c.std_border) > border_card,
                "dark={dark} std_border must be stronger than border_weak"
            );
        }
    }

    #[test]
    fn every_accent_carries_the_kits_ink_at_wcag_aa() {
        for dark in [false, true] {
            for accent in Win7Accent::ALL {
                let k = Kit::win7_with_accent(dark, accent);
                // White in a light window, the dark contrast ink in a dark one.
                let ink = k.c.text_contrast;
                let ratio = contrast_ratio(ink, k.c.bg_accent);
                assert!(ratio >= 4.5, "{accent:?} dark={dark}: ink on the accent is {ratio:.2}:1");
                // The accent is also text (links, labels, icons) on the page behind it.
                let on_page = contrast_ratio(k.c.page, k.c.bg_accent);
                assert!(on_page >= 4.5, "{accent:?} dark={dark}: the accent on the page is {on_page:.2}:1");
                assert_eq!(k.c.bg_accent, k.c.text_accent);
                assert_eq!(k.c.bg_accent, k.c.icon_accent);
                assert_eq!(k.c.bg_accent, k.c.border_focus);
                assert_eq!(k.c.bg_accent, k.c.border_active);
                assert_eq!(k.c.bg_accent.a, 1.0, "{accent:?} dark={dark}: the accent is opaque");
            }
        }
    }

    #[test]
    fn the_accents_are_distinct_and_cobalt_is_the_default() {
        for dark in [false, true] {
            let kits: Vec<Kit> = Win7Accent::ALL.iter().map(|a| Kit::win7_with_accent(dark, *a)).collect();
            for (i, a) in kits.iter().enumerate() {
                for b in &kits[i + 1..] {
                    assert_ne!(a.c.bg_accent, b.c.bg_accent, "dark={dark}: two schemes share an accent");
                }
            }
            assert_eq!(Kit::win7(dark).c.bg_accent, kits[0].c.bg_accent, "Cobalt is the win7 default");
        }
    }

    #[test]
    fn font_scale_moves_sizes_and_keeps_whole_line_heights() {
        let base = Kit::win7(false);
        let normal = base.clone().with_font_scale(FontScale::Normal);
        let small = base.clone().with_font_scale(FontScale::Small);
        let large = base.clone().with_font_scale(FontScale::Large);
        assert_eq!(normal.ty.ui.size, base.ty.ui.size);
        assert_eq!(normal.ty.ui.line_height, base.ty.ui.line_height);
        assert!(small.ty.ui.size < base.ty.ui.size, "Small is one step down");
        assert!(base.ty.ui.size < large.ty.ui.size, "Large is one step up");
        for k in [&small, &large] {
            for font in [
                k.ty.ui,
                k.ty.ui_medium,
                k.ty.ui_compact,
                k.ty.small,
                k.ty.small_medium,
                k.ty.body,
                k.ty.body_medium,
                k.ty.text_small,
                k.ty.text_small_medium,
                k.ty.text_xsmall,
                k.ty.text_xsmall_medium,
                k.ty.mono,
            ] {
                assert_eq!(font.line_height, font.line_height.round(), "{font:?}: whole-point line height");
                assert!(font.line_height >= font.size, "{font:?}: a line fits its own text");
                assert_eq!(font.size * 2.0, (font.size * 2.0).round(), "{font:?}: half-point size");
            }
        }
        assert_eq!(large.ty.ui.weight, base.ty.ui.weight, "weights are kept");
        assert_eq!(large.ty.mono.family, base.ty.mono.family, "families are kept");
    }

    #[test]
    fn density_moves_radii_and_rows_but_not_sizes() {
        let base = Kit::win7(false);
        let compact = base.clone().with_density(Density::Compact);
        let standard = base.clone().with_density(Density::Standard);
        let comfortable = base.clone().with_density(Density::Comfortable);
        assert_eq!(standard.radius.md, base.radius.md, "Standard leaves the radii alone");
        assert!(compact.radius.sm < base.radius.sm && compact.radius.lg < base.radius.lg);
        assert!(comfortable.radius.sm > base.radius.sm && comfortable.radius.lg > base.radius.lg);
        assert_eq!((compact.radius.sm, compact.radius.md, compact.radius.lg), (3.0, 4.5, 6.0));
        for k in [&compact, &comfortable] {
            assert_eq!(k.ty.ui.size, base.ty.ui.size, "density never moves a size");
            assert_eq!(k.ty.ui.line_height, k.ty.ui.line_height.round(), "whole-point line heights");
        }
        assert!(compact.ty.ui.line_height < base.ty.ui.line_height);
        assert!(comfortable.ty.ui.line_height > base.ty.ui.line_height);
    }

    #[test]
    fn the_text_helpers_draw_from_the_kits_tokens() {
        fn view(_: &(), _: &mut Cx<()>) -> El {
            let k = Kit::win7(false);
            col()
                .gap(4.0)
                .child(k.heading("Invoices").key("heading"))
                .child(k.subheading("This month").key("subheading"))
                .child(k.caption("Updated 2 seconds ago").key("caption"))
                .child(k.muted("Only you can see this").key("muted"))
                .child(k.mono("C:\\Program Files\\Rune").key("mono"))
        }

        let mut rt = Runtime::new((), view, (420.0, 240.0), Env::new(false, 1.0));
        rt.frame(0.0);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key)).cloned();
        let k = Kit::win7(false);
        let heading = at("heading").unwrap_or_else(|| panic!("no heading"));
        assert_eq!(heading.text.as_deref(), Some("Invoices"));
        assert_eq!(heading.role, "text");
        assert_eq!(heading.text_color, Some(k.c.text_base));
        assert!(heading.rect[3] >= 20.0, "a heading gets a 22 point line");
        let caption = at("caption").unwrap_or_else(|| panic!("no caption"));
        assert_eq!(caption.text.as_deref(), Some("Updated 2 seconds ago"));
        assert_eq!(caption.text_color, Some(k.c.text_muted));
        assert_eq!(at("muted").unwrap_or_else(|| panic!("no muted")).text_color, Some(k.c.text_muted));
        let mono = at("mono").unwrap_or_else(|| panic!("no mono"));
        assert_eq!(mono.text.as_deref(), Some("C:\\Program Files\\Rune"));
        assert_eq!(mono.text_color, Some(k.c.text_base));
        assert_eq!(at("subheading").unwrap_or_else(|| panic!("no subheading")).text.as_deref(), Some("This month"));
    }
}
