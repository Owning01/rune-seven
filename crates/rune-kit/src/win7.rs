//! A kit preset tuned for Windows 7 at 96 DPI on `rune-soft`, with or without Aero.
//!
//! It starts from [`Kit::neutral`] and changes only what a 1x software-rendered screen needs:
//! a high-contrast accent, a documented surface ladder, measured hairlines, short elevations and
//! a 14 pt modular type scale. Everything else stays identical to the neutral kit.
//!
//! # The surface ladder
//!
//! Windows 7 draws in two families: paper (the white client area, cards, fields) and chrome
//! (gray toolbars, sidebars, menus, dialogs). The preset keeps that split and gives every rung
//! its own OKLCH lightness, so `bg_base`, `layer_01` and `surface_raised` stop competing:
//!
//! | rung   | tokens                                               | light | dark  | reads as                                     |
//! | ------ | ---------------------------------------------------- | ----- | ----- | -------------------------------------------- |
//! | page   | `page`                                               | 0.958 | 0.238 | the desk behind panels                       |
//! | chrome | `layer_01`, `surface_raised`, `surface_raised_base`  | 0.978 | 0.258 | sidebar, popover, menu, dialog, toast, track |
//! | paper  | `bg_base`                                            | 0.993 | 0.280 | a card, a field, the window client           |
//! | well 2 | `layer_02`, `surface_base`                           | 0.925 | 0.330 | a control track or a search field            |
//! | well 3 | `layer_03`, `bg_deep`                                | 0.893 | 0.360 | a chip, a key hint, a code block             |
//! | well 4 | `layer_04`                                           | 0.855 | 0.430 | the Switch OFF track                         |
//! Paper is the brightest rung in both appearances, and chrome sits between the page and the
//! paper: exactly how a gray Windows 7 menu or dialog floated over white content, and why the
//! segmented control's chrome track still reads under a paper-coloured selected segment. The
//! wells step away from the paper instead of up from the page — darker in a light window,
//! lighter in a dark one, the way ink is added in one appearance and light in the other.
//!
//! Every rung is opaque and 5 to 22 sRGB levels from its neighbour, which a 96 DPI LCD shows as
//! a real step; 1 level is invisible. `the_surface_ladder_steps_by_several_srgb_levels` measures
//! the floor. The preset authors lightness in OKLCH instead of compositing alpha over the page:
//! 28% black in linear light lands near #DCDCDC on white, a hairline that disappears at 1x.
//!
//! # Elevation
//!
//! `raised` (a card, a neutral button), `md` (a popover), `floating` (a menu, a dialog) and
//! `overlay` (a modal) are four short drops — 1/2, 2/4, 3/8 and 6/18 points — each ending in a
//! 1 px ring so a corner stays crisp at 96 DPI. A card without its border still lifts off the
//! page: its contact shadow darkens the page by 10 to 23 levels. A modal adds `border_strong`
//! and the scrim; the shadow ladder itself is measured by `the_elevation_rungs_grow_in_reach`.
//!
//! Three schemes sit on the preset: [`Win7Accent`] picks the accent, [`FontScale`] resizes every
//! type token on whole-point line heights and [`Density`] tightens or loosens radii and row
//! heights. [`Kit::heading`], [`Kit::subheading`], [`Kit::caption`], [`Kit::muted`] and
//! [`Kit::mono`] write text with the kit's tokens in one line.

use rune::{Color, El, Shadow, TextStyle, oklch, text};

use crate::kit::{Kit, Radius, StateColors, Type};
use crate::typography::{RATIO, type_scale};

/// A zero-blur ring painted just inside the border box (`Kit::shadow_layers` leaves it alone).
fn ring(c: Color) -> Shadow {
    Shadow { spread: 0.5, color: c, ..Shadow::default() }
}

/// One compact drop shadow: one pixel down, two pixels of blur.
fn drop(y: f32, blur: f32, c: Color) -> Shadow {
    Shadow { y, blur, color: c, ..Shadow::default() }
}

/// `base`'s hue and chroma at OKLCH lightness `l`: one step of the preset's neutral family.
///
/// The preset authors surfaces by lightness, not by alpha over the page. Neutral's layer tokens
/// are translucent, and 28% black composited in linear light lands near #DCDCDC on white — a
/// hairline that vanishes on a 96 DPI panel. OKLCH lightness is what the eye sees, so a step of
/// 0.02 is a step the tests can measure in sRGB levels.
fn tone(l: f32, base: Color) -> Color {
    let [_, a, b, _] = base.to_oklab();
    oklch(l, (a * a + b * b).sqrt(), b.atan2(a).to_degrees())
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

/// What a light-mode accent must clear against white ink. 4.5 is AA; 5.5 leaves the accent
/// legible as text on the page and on a card, so links and labels in the accent keep AA.
const LIGHT_INK_TARGET: f32 = 5.5;

/// What a dark-mode accent must clear against the kit's dark `text_contrast` ink. 4.6 leaves
/// room for round-off and puts the accent at 5.2 or better on the dark card.
const DARK_INK_TARGET: f32 = 4.6;

/// What an accent must clear against whichever surface is *closest* to it: the dark page in a
/// light window, the light card in a dark one. An accent is text wherever it lands (a link, a
/// label, an icon), so 4.6 leaves margin over AA instead of landing on 4.50.
const SURFACE_TARGET: f32 = 4.6;

/// The accent at `hue` / `chroma` that carries `ink` and stays legible on `page` and `paper`.
///
/// At a fixed hue and chroma, OKLCH lightness moves relative luminance one way, so the most
/// colourful compliant accent is the lightness that just clears every target: the highest one
/// for white ink (light mode) and the lowest one for the kit's dark ink (dark mode). Forty
/// halvings land well under one 8-bit step; the tests measure the result, not the assumption.
pub(crate) fn accent_for(ink: Color, page: Color, paper: Color, hue: f32, chroma: f32, dark: bool) -> Color {
    let target = if dark { DARK_INK_TARGET } else { LIGHT_INK_TARGET };
    let clears = |l: f32| {
        let c = oklch(l, chroma, hue);
        contrast_ratio(ink, c) >= target
            && contrast_ratio(page, c) >= SURFACE_TARGET
            && contrast_ratio(paper, c) >= SURFACE_TARGET
    };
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
    /// The preset's own 14 pt scale.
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
    /// window's accent carries white text at 5.5:1 or better, and a dark window's accent carries
    /// the kit's dark `text_contrast` ink at 4.6:1 or better. Both clear WCAG AA (4.5:1), and
    /// the accent is also checked against the page and the card it may sit on as text, so one
    /// call makes a switch track, a radio dot, a focus ring and a link all legible.
    ///
    /// A dark window's accent is a light tone on purpose: a saturated mid red or blue on black
    /// burns at 96 DPI, so the presets solve for the lightest tone that keeps its dark ink at
    /// AA instead of the darkest one that would.
    pub fn win7_with_accent(dark: bool, accent: Win7Accent) -> Kit {
        let mut k = Kit::win7_base(dark);
        // The ink the accent carries: white in a light window and the dark contrast ink in a
        // dark one; `text_contrast` is each of those in the neutral palette.
        let accent = accent_for(k.c.text_contrast, k.c.page, k.c.bg_base, accent.hue(), accent.chroma(), dark);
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
        let base = k.c.page;

        // The surface ladder (OKLCH lightness, one neutral family; see the module docs).
        // Paper is the brightest rung in both appearances and chrome sits between it and the
        // page, the way Windows 7 floated gray menus and dialogs over white content. The wells
        // step away from the paper: darker in a light window, lighter in a dark one.
        let page = tone(if dark { 0.238 } else { 0.958 }, base);
        let chrome = tone(if dark { 0.258 } else { 0.978 }, base);
        let paper = tone(if dark { 0.280 } else { 0.993 }, base);
        let well_02 = tone(if dark { 0.330 } else { 0.925 }, base);
        let well_03 = tone(if dark { 0.360 } else { 0.893 }, base);
        let well_04 = tone(if dark { 0.430 } else { 0.855 }, base);
        k.c.page = page;
        k.c.bg_base = paper;
        k.c.bg_deep = well_03;
        k.c.layer_01 = chrome;
        k.c.layer_02 = well_02;
        k.c.layer_03 = well_03;
        k.c.layer_04 = well_04;

        // A push button is the brightest surface of a light window and one step above the card
        // in a dark one, so it reads as raised before its ring is painted.
        k.c.bg_button_neutral = if dark { tone(0.300, base) } else { white };

        // Hairlines measured against the paper, from a quiet rule to a control outline.
        // `border_weak` is the outline Checkbox and Switch draw for their own shape, so it
        // clears 3:1 where the control sits; `border_strong` is the dialog edge and the hover
        // outline; `border_muted` stays a decorative separator.
        k.c.border_muted = tone(if dark { 0.400 } else { 0.800 }, base);
        k.c.border_base = tone(if dark { 0.455 } else { 0.735 }, base);
        k.c.border_weak = tone(if dark { 0.565 } else { 0.648 }, base);
        k.c.border_strong = tone(if dark { 0.660 } else { 0.575 }, base);
        k.c.border_hover = k.c.border_strong;
        k.c.border_disabled = tone(if dark { 0.350 } else { 0.855 }, base);
        k.c.std_border = k.c.border_strong;

        // Control surfaces: a track in the paper, a hover step, a checked fill and a disabled
        // fill that stays flat. Checkbox, Switch, TextInput, Select and List read these instead
        // of the neutral kit's translucent control tokens.
        k.c.surface_base = well_02;
        k.c.surface_weak = tone(if dark { 0.430 } else { 0.905 }, base);
        k.c.surface_hover = tone(if dark { 0.365 } else { 0.955 }, base);
        k.c.surface_disabled = tone(if dark { 0.255 } else { 0.925 }, base);
        k.c.surface_raised = chrome;
        k.c.surface_raised_base = chrome;
        k.c.surface_raised_hover = tone(if dark { 0.400 } else { 0.945 }, base);

        // Secondary ink, opaque so it reads the same on the paper, on chrome and on the step
        // fills a chip or a key hint paints. A translucent faint token lost up to half its
        // contrast on a well at 96 DPI.
        k.c.text_muted = tone(if dark { 0.740 } else { 0.470 }, base);
        k.c.text_faint = tone(if dark { 0.680 } else { 0.530 }, base);
        k.c.text_weak = k.c.text_muted;
        k.c.icon_muted = k.c.text_muted;
        k.c.icon_faint = k.c.text_faint;
        k.c.icon_weaker = k.c.text_faint;

        // Hover and press overlays: 12 sRGB levels on the paper in light and 11 in dark, with 12
        // and 9 levels between hover and press (measured by `control_states_are_measurably...`).
        k.c.hover = ink.alpha(if dark { 0.012 } else { 0.10 });
        k.c.pressed = ink.alpha(if dark { 0.024 } else { 0.20 });

        // A crisp, opaque knob: white on a light track, a light step on a dark one. The ON knob
        // stays white because every accent carries white ink at AA or better.
        k.c.knob = if dark { tone(0.920, base) } else { white };
        k.c.knob_on = white;

        // Windows' close-button red. In light it is the classic fill under white ink; in dark it
        // is a touch lighter so the glyph still reads on the titlebar (3:1) while white stays at
        // AA on the fill. The edge is a lighter red for a 1 pt error outline.
        let danger_edge = oklch(if dark { 0.720 } else { 0.640 }, if dark { 0.140 } else { 0.180 }, 27.0);
        k.c.danger = StateColors {
            bg: oklch(if dark { 0.585 } else { 0.550 }, if dark { 0.190 } else { 0.205 }, 27.0),
            fg: white,
            border: danger_edge,
            icon: danger_edge,
        };

        // A modal dims the page enough for the panel to own the eye without turning it black.
        k.c.scrim = black.alpha(if dark { 0.55 } else { 0.40 });

        // Four short elevations, 1/2, 2/4, 3/8 and 6/18 points, each with a 1 px ring. The CPU
        // rasteriser paints two or three layers instead of a smeared glow, and a 1x screen gets
        // a hard contour. `raised` stays at two layers because it also paints every card and
        // every neutral button; only overlays add the wider second drop.
        let shadow = black.alpha(if dark { 0.60 } else { 0.20 });
        let soft = black.alpha(if dark { 0.40 } else { 0.12 });
        let lift = || vec![drop(1.0, 2.0, shadow), ring(k.c.border_base)];
        k.elevation.raised = lift();
        k.elevation.button_neutral = lift();
        k.elevation.md = vec![drop(2.0, 4.0, shadow), drop(1.0, 1.0, soft), ring(k.c.border_base)];
        k.elevation.floating = vec![drop(3.0, 8.0, shadow), drop(1.0, 2.0, soft), ring(k.c.border_base)];
        k.elevation.overlay = vec![
            drop(6.0, 18.0, black.alpha(if dark { 0.68 } else { 0.26 })),
            drop(2.0, 4.0, soft),
            ring(k.c.border_strong),
        ];
        k.elevation.button_contrast = vec![drop(1.0, 2.0, shadow)];
        k.elevation.elements = vec![drop(0.5, 0.5, soft)];
        k.elevation.knob = vec![drop(1.0, 1.5, shadow), ring(k.c.border_strong)];
        k.elevation.switch_off = vec![ring(k.c.border_base)];

        // 96 DPI calibration: one modular scale anchored at 14 pt. Every size and line height
        // is a whole point, and the medium cuts are 600: Segoe UI has no 500 at 96 DPI, so the
        // old hand-built 500 rendered as Regular.
        k.ty = type_scale(14.0, RATIO);
        k.radius.sm = 4.0;
        k.radius.md = 6.0;
        k.radius.lg = 8.0;
        k
    }

    /// Scales every type token by `FontScale`, keeping line heights on whole points.
    ///
    /// `FontScale::Normal` returns the kit unchanged. Sizes move to half points, so 14
    /// becomes 13 (Small) or 16 (Large) and line heights stay integers for 96 DPI. Weights,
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

    /// A block title: the UI face one point larger at 600, in the base ink.
    pub fn subheading(&self, s: impl Into<String>) -> El {
        let font = TextStyle { size: self.ty.ui.size + 1.0, weight: 600.0, ..self.ty.ui };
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
    use crate::{over, press_over};

    /// The 8-bit sRGB levels of a colour: what a 96 DPI panel actually shows.
    fn levels_of(c: Color) -> [i32; 3] {
        [c.r, c.g, c.b].map(|v| (rune::color::srgb_encode(v) * 255.0).round() as i32)
    }

    /// The largest per-channel sRGB step between two colours.
    fn levels(a: Color, b: Color) -> i32 {
        let (a, b) = (levels_of(a), levels_of(b));
        (0..3).map(|i| (a[i] - b[i]).abs()).max().unwrap_or(0)
    }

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
        // One modular scale anchored at 14: body and controls share the size, the medium cuts
        // are 600 (Segoe UI has no 500 at 96 DPI), and every line height is a whole point.
        assert_eq!(k.ty.ui.size, 14.0);
        assert_eq!(k.ty.ui.weight, 400.0);
        assert_eq!(k.ty.ui_medium.size, 14.0);
        assert_eq!(k.ty.ui_medium.weight, 600.0);
        assert_eq!(k.ty.body.size, 14.0);
        assert_eq!(k.ty.ui.line_height, 21.0);
        assert_eq!(k.ty.ui_compact.size, 14.0);
        assert_eq!(k.ty.ui_compact.line_height, 16.0);
        assert_eq!(k.ty.small.size, 11.0, "the caption is the scale's floor");
        assert_eq!(k.ty.small.line_height, 16.0);
        assert_eq!(k.ty.text_small.size, 12.0, "labels sit one step under body");
        assert_eq!(k.ty.text_small.line_height, 17.0);
        assert_eq!((k.radius.sm, k.radius.md, k.radius.lg), (4.0, 6.0, 8.0));
        for layers in [&k.elevation.raised, &k.elevation.button_neutral] {
            assert_eq!(layers.len(), 2, "a card is one drop shadow plus one ring");
            assert_eq!((layers[0].y, layers[0].blur), (1.0, 2.0));
            assert_eq!(layers[1].blur, 0.0, "the ring has no blur");
        }
        assert_eq!(k.elevation.floating.len(), 3, "a dialog adds a wider drop under the short one");
        assert_eq!((k.elevation.floating[0].y, k.elevation.floating[0].blur), (3.0, 8.0));
        assert_eq!(k.elevation.floating[1].blur, 2.0);
        assert_eq!(k.elevation.floating[2].blur, 0.0, "the ring has no blur");
        assert_eq!(k.elevation.button_contrast.len(), 1, "a contrast button is a fill, not a card");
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
    fn the_surface_ladder_steps_by_several_srgb_levels() {
        for dark in [false, true] {
            let k = Kit::win7(dark);
            let c = &k.c;
            // page -> chrome -> paper -> the wells, each step measured in 8-bit levels.
            for (name, behind, front, floor) in [
                ("page -> chrome", c.page, c.layer_01, 4),
                ("chrome -> paper", c.layer_01, c.bg_base, 4),
                ("paper -> well 2", c.bg_base, c.layer_02, 6),
                ("well 2 -> well 3", c.layer_02, c.layer_03, 4),
                ("well 3 -> well 4", c.layer_03, c.layer_04, 4),
            ] {
                let step = levels(behind, front);
                assert!(step >= floor, "dark={dark}: {name} is {step} levels ({} -> {})", behind.hex(), front.hex());
            }
            // Every rung is opaque: nothing can wash a surface out over what it covers.
            for (name, surface) in [
                ("page", c.page),
                ("card", c.bg_base),
                ("chrome", c.layer_01),
                ("well 2", c.layer_02),
                ("well 3", c.layer_03),
                ("well 4", c.layer_04),
                ("raised card", c.surface_raised_hover),
            ] {
                assert_eq!(surface.a, 1.0, "dark={dark}: {name} is opaque");
            }
            // Popovers, menus, dialogs, toasts and the segmented track share the chrome rung:
            // a popover can never be a different colour than the dialog it opens.
            assert_eq!(c.surface_raised, c.layer_01, "dark={dark}: overlays share the chrome rung");
            assert_eq!(c.surface_raised_base, c.layer_01);
            // Paper is the brightest rung in both appearances, and chrome is above the page.
            assert!(c.bg_base.luminance() > c.layer_01.luminance(), "dark={dark}: paper outshines chrome");
            assert!(c.layer_01.luminance() > c.page.luminance(), "dark={dark}: chrome sits above the page");
        }
    }

    #[test]
    fn the_elevation_rungs_grow_in_reach_and_shadow() {
        for dark in [false, true] {
            let k = Kit::win7(dark);
            let first = |layers: &[rune::Shadow]| layers.first().copied().unwrap_or_default();
            let (raised, md, floating, overlay) =
                (first(&k.elevation.raised), first(&k.elevation.md), first(&k.elevation.floating), first(&k.elevation.overlay));
            assert_eq!((raised.y, raised.blur), (1.0, 2.0), "dark={dark}: a card's shadow is short");
            assert!(md.y > raised.y && md.blur > raised.blur, "dark={dark}: a popover reaches past a card");
            assert!(floating.y > md.y && floating.blur > md.blur, "dark={dark}: a dialog reaches past a popover");
            assert!(overlay.y > floating.y && overlay.blur > floating.blur, "dark={dark}: a modal reaches furthest");
            assert!(floating.blur <= 8.0, "dark={dark}: Win7 shadows stay short ({} pt)", floating.blur);

            // Every rung ends in an opaque, 1 px ring: the contour a 96 DPI panel needs.
            for (name, layers) in [
                ("raised", &k.elevation.raised),
                ("md", &k.elevation.md),
                ("floating", &k.elevation.floating),
                ("overlay", &k.elevation.overlay),
            ] {
                let ring = layers.iter().find(|s| s.blur == 0.0).unwrap_or_else(|| panic!("dark={dark}: {name} has no ring"));
                assert_eq!((ring.spread, ring.y), (0.5, 0.0), "dark={dark}: {name}'s ring is 1 px");
                assert!(ring.color.a >= 0.99, "dark={dark}: {name}'s ring is opaque");
            }

            // A card lifts off the page with its shadow alone: the contact band moves at least
            // 10 levels in light and 6 in dark, where black has less room under a near-black page.
            let under = over(k.elevation.raised[0].color, k.c.page);
            let contact = levels(k.c.page, under);
            let floor = if dark { 6 } else { 10 };
            assert!(contact >= floor, "dark={dark}: the raised shadow moves the page {contact} levels");
            // The modal ring is stronger than the card ring, so a dialog keeps its edge flat.
            let ring_of = |layers: &[rune::Shadow]| layers.iter().find(|s| s.blur == 0.0).map(|s| s.color).unwrap_or_default();
            assert_eq!(ring_of(&k.elevation.overlay), k.c.border_strong);
            assert_eq!(ring_of(&k.elevation.raised), k.c.border_base);
        }
    }

    #[test]
    fn control_states_are_measurably_distinct_from_rest() {
        for dark in [false, true] {
            let k = Kit::win7(dark);
            let c = &k.c;
            // Rest, hover and press, composited the way the runtime paints them.
            let hover = over(c.hover, c.bg_base);
            // The runtime paints the press overlay on top of the hover one it already shows.
            let pressed = over(press_over(c.hover, c.pressed), hover);
            assert!(levels(c.bg_base, hover) >= 8, "dark={dark}: hover moves {} levels", levels(c.bg_base, hover));
            assert!(levels(hover, pressed) >= 6, "dark={dark}: pressed moves {} levels past hover", levels(hover, pressed));
            let away = if dark {
                c.bg_base.luminance() < hover.luminance() && hover.luminance() < pressed.luminance()
            } else {
                c.bg_base.luminance() > hover.luminance() && hover.luminance() > pressed.luminance()
            };
            assert!(
                away,
                "dark={dark}: hover {} and pressed {} must step away from {}",
                hover.hex(),
                pressed.hex(),
                c.bg_base.hex()
            );

            // The opaque fills: a track, a hover, a checked fill and a disabled fill.
            let (to_hover, to_checked, to_disabled) = (
                levels(c.bg_base, c.surface_hover),
                levels(c.bg_base, c.surface_weak),
                levels(c.bg_base, c.surface_disabled),
            );
            assert!(to_hover >= 8, "dark={dark}: the hover fill is {to_hover} levels");
            assert!(to_checked >= 12, "dark={dark}: the checked fill is {to_checked} levels");
            assert!(to_disabled >= 6, "dark={dark}: the disabled fill is {to_disabled} levels");
            assert!(levels(c.surface_hover, c.surface_weak) >= 8, "dark={dark}: hover and checked must differ");
            assert!(levels(c.surface_hover, c.surface_disabled) >= 6, "dark={dark}: hover and disabled must differ");

            // Borders: the rest outline clears 3:1 on the card and on chrome; hover darkens it;
            // focus is the accent; disabled is a trace.
            let rest = contrast_ratio(c.bg_base, c.border_weak);
            let rest_chrome = contrast_ratio(c.layer_01, c.border_weak);
            assert!(rest >= 3.0 && rest_chrome >= 3.0, "dark={dark}: the rest outline is {rest:.2} / {rest_chrome:.2}:1");
            let hovered = contrast_ratio(c.bg_base, c.border_strong);
            assert!(hovered >= rest + 0.9, "dark={dark}: hover outline {hovered:.2} must pass rest {rest:.2}");
            let focused = contrast_ratio(c.bg_base, c.border_focus);
            assert!(focused >= 4.5, "dark={dark}: the focus ring is {focused:.2}:1");
            let disabled = contrast_ratio(c.bg_base, c.border_disabled);
            assert!((1.15..=1.8).contains(&disabled), "dark={dark}: the disabled outline is {disabled:.2}:1");

            // Text: AA on the card, on chrome and on the step fills a chip or a key hint uses.
            for (name, surface) in
                [("card", c.bg_base), ("chrome", c.layer_01), ("well 2", c.layer_02), ("well 3", c.layer_03)]
            {
                let muted = contrast_ratio(surface, c.text_muted);
                assert!(muted >= 4.5, "dark={dark}: muted on {name} is {muted:.2}:1");
            }
            for (name, surface) in [("card", c.bg_base), ("chrome", c.layer_01)] {
                let faint = contrast_ratio(surface, c.text_faint);
                assert!(faint >= 4.5, "dark={dark}: faint on {name} is {faint:.2}:1");
            }
            assert!(contrast_ratio(c.bg_base, c.text_base) >= 10.0, "dark={dark}: base ink is strong");
        }
    }

    #[test]
    fn the_dark_appearance_is_its_own_ladder_and_keeps_accents_light() {
        let light = Kit::win7(false);
        let dark = Kit::win7(true);
        // Both appearances stack page < chrome < paper; the dark one is not the light one flipped.
        for k in [&light, &dark] {
            assert!(k.c.page.luminance() < k.c.layer_01.luminance());
            assert!(k.c.layer_01.luminance() < k.c.bg_base.luminance());
        }
        assert!(dark.c.bg_base.luminance() < light.c.page.luminance(), "a dark card is not a washed light one");

        for dark in [false, true] {
            for accent in Win7Accent::ALL {
                let k = Kit::win7_with_accent(dark, accent);
                // The accent reads as text on the card, not only on the page behind it.
                let on_card = contrast_ratio(k.c.bg_base, k.c.bg_accent);
                assert!(on_card >= 4.5, "{accent:?} dark={dark}: the accent on the card is {on_card:.2}:1");
                // A dark window's accent stays a light tone; a saturated mid tone on black burns.
                let lightness = k.c.bg_accent.to_oklab()[0];
                if dark {
                    assert!(lightness >= 0.60, "{accent:?}: the dark accent is L {lightness:.2}, too hot");
                } else {
                    assert!(lightness <= 0.58, "{accent:?}: the light accent is L {lightness:.2}, too pale");
                }
                assert!(contrast_ratio(k.c.text_contrast, k.c.bg_accent) >= 4.5);
            }
            // The close-button red is a glyph on the titlebar and a fill under white ink.
            let k = Kit::win7(dark);
            let glyph = contrast_ratio(k.c.bg_base, k.c.danger.bg);
            let ink = contrast_ratio(k.c.danger.fg, k.c.danger.bg);
            assert!(glyph >= 3.0, "dark={dark}: the close glyph is {glyph:.2}:1");
            assert!(ink >= 4.5, "dark={dark}: white on the close fill is {ink:.2}:1");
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
