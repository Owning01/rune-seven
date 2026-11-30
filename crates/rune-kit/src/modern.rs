//! A modern desktop kit that still runs on Windows 7 SP1 at 96 DPI on rune-soft.
//!
//! It starts from Kit::neutral and changes the look, not the components: hierarchy comes
//! from surface lightness and space instead of hairlines. Containers have no ring; borders are
//! reserved for inputs, focus and separators. One short shadow lifts cards, radii are a little
//! rounder, and the 13 pt scale is denser than the Windows 7 kit's 14 pt one.
//!
//! Three choices keep the kit additive: Kit::win7 and Kit::neutral are untouched,
//! Win7Accent supplies the same seven calibrated accent schemes, and the resolved ink comes
//! from win7::accent_for, so every accent still carries its text at WCAG AA.

use rune::{Color, Shadow, oklch, tok};

use crate::kit::{Kit, Motion, Radius, StateColors};
use crate::typography::type_scale;
use crate::win7::{Win7Accent, accent_for};

/// One compact drop shadow, centred under the element.
fn drop(y: f32, blur: f32, c: Color) -> Shadow {
    Shadow { y, blur, color: c, ..Shadow::default() }
}

/// The base hue and chroma at OKLCH lightness l: one rung of the theme's neutral family.
fn tone(l: f32, base: Color) -> Color {
    let [_, a, b, _] = base.to_oklab();
    oklch(l, (a * a + b * b).sqrt(), b.atan2(a).to_degrees())
}

impl Kit {
    /// The modern preset with the cobalt accent.
    ///
    /// Use it as any other kit: WindowTitlebar::new("App").build(&Kit::modern(false)).
    pub fn modern(dark: bool) -> Kit {
        Kit::modern_with_accent(dark, Win7Accent::Cobalt)
    }

    /// The modern preset with one of the seven Win7Accent schemes.
    ///
    /// The accent is solved per scheme and per appearance against this kit's own page and card,
    /// so a switch track, a focus ring and a link all carry their ink at WCAG AA or better.
    pub fn modern_with_accent(dark: bool, accent: Win7Accent) -> Kit {
        let mut k = Kit::neutral(dark);
        let base = k.c.page;
        let surf = |l: f32| tone(l, base);
        let white = Color::WHITE;
        let black = Color::BLACK;
        // Borders and overlays are traced in the ink of the appearance, not in a pale surface
        // that could disappear against the card.
        let ink = if dark { white } else { black };

        // The surface ladder. Every rung is opaque, and the card sits above the page by
        // luminance alone: no hairline is needed to find the edge of a panel.
        let page = surf(if dark { 0.155 } else { 0.965 });
        let card = surf(if dark { 0.205 } else { 1.0 });
        let chrome = surf(if dark { 0.205 } else { 1.0 });
        let well_02 = surf(if dark { 0.245 } else { 0.955 });
        k.c.page = page;
        k.c.bg_base = card;
        k.c.bg_deep = surf(if dark { 0.245 } else { 0.925 });
        k.c.layer_01 = chrome;
        k.c.layer_02 = well_02;
        k.c.layer_03 = surf(if dark { 0.285 } else { 0.925 });
        k.c.layer_04 = surf(if dark { 0.325 } else { 0.895 });
        // A neutral button is a step above the card, not the card itself: with the ring and
        // the shadow removed, a white button on a white card has no edge left to find. It steps
        // one more than a well so it also reads on the page, where the command bar sits.
        k.c.bg_button_neutral = surf(if dark { 0.245 } else { 0.935 });

        // Text: the three ink levels read on the card, on chrome and on the step fills.
        k.c.text_base = surf(if dark { 0.955 } else { 0.20 });
        k.c.text_muted = surf(if dark { 0.72 } else { 0.52 });
        k.c.text_faint = surf(if dark { 0.60 } else { 0.63 });
        k.c.text_weak = k.c.text_muted;
        k.c.text_strong = k.c.text_base;
        k.c.icon_muted = k.c.text_muted;
        k.c.icon_faint = k.c.text_faint;
        k.c.icon_weaker = k.c.text_faint;

        // Hairlines are traces. border_weak is the outline Checkbox and Switch draw for their
        // own shape, so it is opaque and clears 3:1 on the card; border_strong is the hover
        // outline and the old components' standard border.
        k.c.border_muted = ink.alpha(if dark { 0.06 } else { 0.05 });
        k.c.border_base = ink.alpha(if dark { 0.10 } else { 0.09 });
        k.c.border_strong = ink.alpha(if dark { 0.20 } else { 0.18 });
        k.c.border_hover = k.c.border_strong;
        k.c.border_disabled = ink.alpha(if dark { 0.05 } else { 0.06 });
        k.c.border_weak = surf(if dark { 0.52 } else { 0.62 });

        // Rest, hover and press are soft overlays on the fill; the raised surfaces themselves
        // are opaque steps of the ladder.
        k.c.hover = ink.alpha(if dark { 0.05 } else { 0.045 });
        k.c.pressed = ink.alpha(if dark { 0.09 } else { 0.08 });
        k.c.surface_base = well_02;
        k.c.surface_weak = surf(if dark { 0.27 } else { 0.90 });
        k.c.surface_hover = surf(if dark { 0.30 } else { 0.965 });
        k.c.surface_disabled = surf(if dark { 0.22 } else { 0.925 });
        k.c.surface_raised = chrome;
        k.c.surface_raised_base = chrome;
        k.c.surface_raised_hover = surf(if dark { 0.30 } else { 0.94 });
        k.c.surface_float = if dark { well_02 } else { chrome };

        // Status roles are opaque tints, not alpha over the card: a badge reads the same on a
        // card, on chrome and on a well.
        let state = |h: f32| StateColors {
            bg: oklch(if dark { 0.28 } else { 0.94 }, 0.05, h),
            fg: oklch(if dark { 0.78 } else { 0.45 }, 0.13, h),
            border: oklch(if dark { 0.40 } else { 0.80 }, 0.07, h),
            icon: oklch(if dark { 0.78 } else { 0.45 }, 0.13, h),
        };
        k.c.success = state(150.0);
        k.c.warning = state(70.0);
        k.c.info = state(255.0);
        // Danger is the exception: a destructive button is a solid fill under white ink, so the
        // fill carries the contrast and the edge only outlines it.
        let danger_edge = oklch(if dark { 0.72 } else { 0.64 }, 0.17, 27.0);
        k.c.danger = StateColors {
            bg: oklch(if dark { 0.56 } else { 0.55 }, 0.20, 27.0),
            fg: white,
            border: danger_edge,
            icon: danger_edge,
        };

        k.c.knob = if dark { surf(0.92) } else { white };
        k.c.knob_on = white;
        k.c.scrim = black.alpha(if dark { 0.60 } else { 0.45 });
        k.c.std_border = k.c.border_strong;
        k.c.std_icon = k.c.text_muted;
        k.c.std_icon_invert = k.c.text_contrast;
        k.c.std_icon_strong = k.c.text_base;
        k.c.std_text = k.c.text_base;

        // One elevation for cards, reached with two short drops. No ring, bevel or gradient:
        // the surface ladder draws the edge, the shadow only lifts it off the page.
        k.elevation.raised = vec![
            drop(0.0, 2.0, black.alpha(if dark { 0.45 } else { 0.06 })),
            drop(0.0, 1.0, black.alpha(if dark { 0.30 } else { 0.04 })),
        ];
        k.elevation.button_neutral = vec![];
        k.elevation.button_contrast = vec![drop(0.0, 2.0, black.alpha(0.10))];
        k.elevation.md = vec![drop(0.0, 4.0, black.alpha(0.08)), drop(0.0, 1.0, black.alpha(0.05))];
        k.elevation.floating = vec![drop(0.0, 12.0, black.alpha(0.12)), drop(0.0, 2.0, black.alpha(0.06))];
        k.elevation.overlay = vec![drop(0.0, 24.0, black.alpha(0.16)), drop(0.0, 4.0, black.alpha(0.08))];
        k.elevation.elements = vec![drop(0.0, 1.0, black.alpha(0.05))];
        k.elevation.knob = vec![drop(0.0, 1.0, black.alpha(0.18))];
        k.elevation.switch_off = vec![];
        k.elevation.switch_on = vec![];

        // A 2026 surface is flat: no top highlight, no depth complement on the buttons.
        k.sheen = false;
        k.ty = type_scale(13.0, 1.25);
        k.radius = Radius { xs: 4.0, sm: 6.0, md: 8.0, lg: 10.0, xl: 14.0 };
        k.motion = Motion {
            control: tok::motion::SNAPPY,
            overlay: tok::motion::SNAPPY,
            disclosure: tok::motion::DEFAULT,
        };

        // The accent resolves last, against this kit's page and card, with the same solver the
        // seven accent schemes were calibrated for.
        let accent = accent_for(k.c.text_contrast, k.c.page, k.c.bg_base, accent.hue(), accent.chroma(), dark);
        k.c.bg_accent = accent;
        k.c.text_accent = accent;
        k.c.icon_accent = accent;
        k.c.border_focus = accent;
        k.c.border_active = accent;
        k
    }
}

#[cfg(test)]
mod tests {
    use rune::color::srgb_encode;

    use super::*;

    /// The WCAG 2 contrast ratio of two opaque colours. Color is linear sRGB, so its
    /// luminance is the WCAG relative luminance.
    fn contrast_ratio(a: Color, b: Color) -> f32 {
        let (x, y) = (a.luminance(), b.luminance());
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    /// The 8-bit sRGB levels of a colour: what a 96 DPI panel actually shows.
    fn levels_of(c: Color) -> [i32; 3] {
        [c.r, c.g, c.b].map(|v| (srgb_encode(v) * 255.0).round() as i32)
    }

    /// The SMALLEST per-channel sRGB step between two colours: the weakest channel of a
    /// separation is the one the eye loses first on a bad panel.
    fn levels(a: Color, b: Color) -> i32 {
        let (a, b) = (levels_of(a), levels_of(b));
        (0..3).map(|i| (a[i] - b[i]).abs()).min().unwrap_or(0)
    }

    #[test]
    fn modern_builds_in_light_and_dark() {
        let light = Kit::modern(false);
        let dark = Kit::modern(true);
        assert!(!light.dark);
        assert!(dark.dark);
        assert_ne!(light.c.bg_accent, dark.c.bg_accent);
        assert_eq!(light.c.bg_accent, light.c.text_accent);
        assert_eq!(light.c.bg_accent, light.c.icon_accent);
        assert_eq!(light.c.bg_accent, light.c.border_focus);
        assert_eq!(light.c.bg_accent, light.c.border_active);
        assert_eq!(dark.c.bg_accent, dark.c.border_focus);
    }

    #[test]
    fn el_acento_moderno_lleva_su_tinta_en_aa() {
        for dark in [false, true] {
            for accent in Win7Accent::ALL {
                let k = Kit::modern_with_accent(dark, accent);
                let ratio = contrast_ratio(k.c.text_contrast, k.c.bg_accent);
                assert!(ratio >= 4.5, "{accent:?} dark={dark}: ink on the accent is {ratio:.2}:1");
                assert_eq!(k.c.bg_accent.a, 1.0, "{accent:?} dark={dark}: the accent is opaque");
            }
        }
    }

    #[test]
    fn la_jerarquia_la_da_la_superficie() {
        for dark in [false, true] {
            let k = Kit::modern(dark);
            let page_card = levels(k.c.page, k.c.bg_base);
            let card_well = levels(k.c.bg_base, k.c.layer_02);
            assert!(page_card >= 6, "dark={dark}: page / card is {page_card} sRGB levels");
            assert!(card_well >= 4, "dark={dark}: card / layer_02 is {card_well} sRGB levels");
        }
    }

    #[test]
    fn el_texto_lee_sobre_la_tarjeta() {
        for dark in [false, true] {
            let k = Kit::modern(dark);
            for (name, ink, floor) in [
                ("base", k.c.text_base, 10.0),
                ("muted", k.c.text_muted, 4.5),
                ("faint", k.c.text_faint, 3.0),
            ] {
                let ratio = contrast_ratio(k.c.bg_base, ink);
                assert!(ratio >= floor, "dark={dark}: {name} on the card is {ratio:.2}:1");
            }
        }
    }

    #[test]
    fn los_estados_se_leen_sobre_su_tinte() {
        for dark in [false, true] {
            let k = Kit::modern(dark);
            for (name, role) in [("success", k.c.success), ("warning", k.c.warning), ("info", k.c.info)] {
                let on_tint = contrast_ratio(role.bg, role.fg);
                let on_card = contrast_ratio(k.c.bg_base, role.fg);
                assert!(on_tint >= 4.5, "dark={dark}: {name} fg on its tint is {on_tint:.2}:1");
                assert!(on_card >= 4.5, "dark={dark}: {name} fg on the card is {on_card:.2}:1");
            }
        }
    }

    #[test]
    fn el_peligro_moderno_es_solido_y_legible() {
        for dark in [false, true] {
            let k = Kit::modern(dark);
            let ratio = contrast_ratio(k.c.danger.bg, k.c.danger.fg);
            assert!(ratio >= 4.5, "dark={dark}: white on danger is {ratio:.2}:1");
            assert_eq!(k.c.danger.fg, Color::WHITE);
            assert_eq!(k.c.danger.bg.a, 1.0, "dark={dark}: danger is a solid fill");
        }
    }

    #[test]
    fn el_boton_neutro_no_lleva_sombra_y_el_de_acento_si() {
        for dark in [false, true] {
            let k = Kit::modern(dark);
            assert!(k.elevation.button_neutral.is_empty(), "dark={dark}: the neutral button is flat");
            assert!(!k.elevation.raised.is_empty(), "dark={dark}: a card still lifts off the page");
            for (name, layers) in [
                ("raised", &k.elevation.raised),
                ("md", &k.elevation.md),
                ("floating", &k.elevation.floating),
                ("overlay", &k.elevation.overlay),
                ("button_contrast", &k.elevation.button_contrast),
            ] {
                assert!(layers.iter().all(|s| s.spread <= 0.0), "dark={dark}: {name} carries a ring");
            }
        }
    }

    #[test]
    fn el_boton_neutro_se_ve_sobre_la_tarjeta() {
        // With no ring and no shadow, a neutral button painted the card colour would vanish.
        // It has to step away from the card by surface alone.
        for dark in [false, true] {
            let k = Kit::modern(dark);
            let on_card = levels(k.c.bg_button_neutral, k.c.bg_base);
            let on_page = levels(k.c.bg_button_neutral, k.c.page);
            assert!(on_card >= 4, "dark={dark}: the neutral button is {on_card} sRGB levels from the card");
            assert!(on_page >= 6, "dark={dark}: the neutral button is {on_page} sRGB levels from the page");
        }
    }

    #[test]
    fn el_moderno_es_plano_y_el_win7_no() {
        assert!(!Kit::modern(false).sheen, "the modern kit paints flat surfaces");
        assert!(Kit::win7(false).sheen, "the win7 kit keeps its sheen");
    }

    #[test]
    fn los_radios_y_la_escala_son_los_modernos() {
        let k = Kit::modern(false);
        assert_eq!(
            (k.radius.xs, k.radius.sm, k.radius.md, k.radius.lg, k.radius.xl),
            (4.0, 6.0, 8.0, 10.0, 14.0)
        );
        assert_eq!(k.ty.ui.size, 13.0);
        assert_eq!(k.ty.ui.weight, 400.0);
        assert_eq!(k.ty.ui_medium.weight, 600.0);
    }
}
