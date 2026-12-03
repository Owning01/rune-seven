//! Alto contraste de Windows.
//!
//! Windows 7 avisa el modo por `SPI_GETHIGHCONTRAST` y publica los colores del
//! esquema por `GetSysColor`. `system()` los lee; `apply` devuelve un kit plano
//! y legible. Los componentes no cambian: siguen leyendo los mismos tokens.

use rune::Color;

use crate::kit::{Elevation, Kit, Palette, StateColors};

/// Estado de alto contraste y los colores que Windows tiene seleccionados.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HighContrast {
    /// `true` cuando el usuario activó el modo.
    pub enabled: bool,
    /// `true` cuando el esquema es oscuro (texto claro sobre fondo negro).
    pub dark: bool,
    pub background: Color,
    pub foreground: Color,
    pub accent: Color,
}

impl HighContrast {
    /// Modo apagado, con los colores del kit intactos.
    pub fn off() -> Self {
        Self { enabled: false, dark: false, background: Color::BLACK, foreground: Color::WHITE, accent: Color::WHITE }
    }

    /// Lee el modo y los colores actuales del sistema.
    pub fn system() -> Self {
        #[cfg(windows)]
        let hc = {
            let mut info = HighContrastInfo { size: std::mem::size_of::<HighContrastInfo>() as u32, flags: 0, default_scheme: std::ptr::null_mut() };
            // SAFETY: `info` tiene el tamaño declarado en su primer campo.
            let ok = unsafe { SystemParametersInfoW(SPI_GETHIGHCONTRAST, info.size, &mut info, 0) };
            let enabled = ok != 0 && info.flags & HCF_HIGHCONTRASTON != 0;
            let background = system_color(COLOR_WINDOW);
            let foreground = system_color(COLOR_WINDOWTEXT);
            let accent = system_color(COLOR_HIGHLIGHT);
            Self { enabled, dark: background.luminance() < 0.5, background, foreground, accent }
        };
        #[cfg(not(windows))]
        let hc = Self::off();
        hc
    }
}

/// Devuelve `kit` con los colores del esquema de alto contraste.
///
/// Si el modo está apagado, devuelve el kit tal cual. Cuando está prendido,
/// todo pasa a fondo, texto, borde y acento del sistema, sin sombras: el
/// contraste no se negocia con degradados.
pub fn apply(kit: &Kit, hc: &HighContrast) -> Kit {
    if !hc.enabled {
        return kit.clone();
    }
    let (bg, fg, accent) = (hc.background, hc.foreground, hc.accent);
    let on_accent = ink_on(accent);
    let mut out = kit.clone();
    out.dark = hc.dark;
    out.sheen = false;
    out.c = Palette {
        page: bg,
        bg_base: bg,
        bg_deep: bg,
        layer_01: bg,
        layer_02: bg,
        layer_03: bg,
        layer_04: bg,
        bg_inverse: fg,
        bg_contrast: fg,
        bg_button_neutral: bg,
        bg_icon_button_contrast: fg,
        bg_accent: accent,
        text_base: fg,
        text_muted: fg,
        text_faint: fg,
        text_inverse: bg,
        text_contrast: on_accent,
        text_accent: accent,
        icon_base: fg,
        icon_muted: fg,
        icon_faint: fg,
        icon_inverse: bg,
        icon_contrast: on_accent,
        icon_accent: accent,
        border_muted: fg,
        border_base: fg,
        border_strong: fg,
        border_focus: accent,
        hover: accent.alpha(0.22),
        pressed: accent.alpha(0.38),
        contrast_hover: bg.alpha(0.14),
        contrast_pressed: bg.alpha(0.24),
        scrim: fg.alpha(0.55),
        knob: bg,
        knob_on: accent,
        success: StateColors { bg, fg, border: fg, icon: kit.c.success.icon },
        warning: StateColors { bg, fg, border: fg, icon: kit.c.warning.icon },
        danger: StateColors { bg, fg, border: fg, icon: kit.c.danger.icon },
        info: StateColors { bg, fg, border: fg, icon: kit.c.info.icon },
        surface_base: bg,
        surface_weak: bg,
        surface_hover: accent.alpha(0.22),
        surface_raised: bg,
        surface_raised_base: bg,
        surface_raised_hover: accent.alpha(0.22),
        surface_float: bg,
        surface_disabled: bg,
        border_weak: fg,
        border_hover: fg,
        border_active: fg,
        border_disabled: fg,
        text_strong: fg,
        text_weak: fg,
        text_invert_strong: bg,
        icon_weaker: fg,
        std_border: fg,
        std_icon: fg,
        std_icon_invert: bg,
        std_icon_strong: fg,
        std_text: fg,
        ..kit.c
    };
    out.elevation = Elevation::default();
    out
}

/// Tinta que se lee sobre `surface`: negro o blanco, el que gane.
fn ink_on(surface: Color) -> Color {
    if surface.luminance() > 0.45 { Color::BLACK } else { Color::WHITE }
}

#[cfg(windows)]
#[repr(C)]
struct HighContrastInfo {
    size: u32,
    flags: u32,
    default_scheme: *mut u16,
}

#[cfg(windows)]
const SPI_GETHIGHCONTRAST: u32 = 0x0042;
#[cfg(windows)]
const HCF_HIGHCONTRASTON: u32 = 0x0001;
#[cfg(windows)]
const COLOR_WINDOW: i32 = 5;
#[cfg(windows)]
const COLOR_WINDOWTEXT: i32 = 8;
#[cfg(windows)]
const COLOR_HIGHLIGHT: i32 = 13;

#[cfg(windows)]
fn system_color(index: i32) -> Color {
    // SAFETY: GetSysColor no tiene parámetros que puedan ser inválidos.
    let value = unsafe { GetSysColor(index) };
    Color { r: (value & 0xFF) as f32 / 255.0, g: ((value >> 8) & 0xFF) as f32 / 255.0, b: ((value >> 16) & 0xFF) as f32 / 255.0, a: 1.0 }
}

#[cfg(windows)]
#[link(name = "user32")]
unsafe extern "system" {
    fn SystemParametersInfoW(action: u32, param: u32, data: *mut HighContrastInfo, update: u32) -> i32;
    fn GetSysColor(index: i32) -> u32;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kit() -> Kit {
        crate::Kit::modern(false)
    }

    #[test]
    fn off_returns_the_same_kit() {
        let base = kit();
        let same = apply(&base, &HighContrast::off());
        assert_eq!(same.c.bg_base, base.c.bg_base);
        assert_eq!(same.c.text_base, base.c.text_base);
    }

    #[test]
    fn on_flattens_surfaces_and_keeps_the_scheme_colors() {
        let hc = HighContrast { enabled: true, dark: true, background: Color::BLACK, foreground: Color::WHITE, accent: Color::WHITE };
        let out = apply(&kit(), &hc);
        assert_eq!(out.c.bg_base, Color::BLACK);
        assert_eq!(out.c.text_base, Color::WHITE);
        assert_eq!(out.c.border_base, Color::WHITE);
        assert!(out.elevation.raised.is_empty() && out.elevation.floating.is_empty() && out.elevation.overlay.is_empty());
        assert!(out.dark);
    }

    #[test]
    fn ink_on_accent_always_contrasts() {
        assert_eq!(ink_on(Color::WHITE), Color::BLACK);
        assert_eq!(ink_on(Color::BLACK), Color::WHITE);
    }
}