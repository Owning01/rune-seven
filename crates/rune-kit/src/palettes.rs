//! Paletas de color listas para elegir, y el modo Vercel.
//!
//! Una app no deberia escribir 85 tokens para cambiar de color: elige una clave
//! (`"kyoto-dusk"`), y `kit()` devuelve un `Kit` moderno tenido por esa paleta. El agente
//! escribe `.palette("indigo-hour")` y la app entera cambia.
//!
//! Las paletas son degradados verticales de cuatro paradas: la primera es el fondo de la
//! ventana, la segunda la superficie de las tarjetas, la cuarta el borde inferior, y la mas
//! saturada el acento de la marca. La tinta (texto e iconos) se elige por contraste contra la
//! primera parada, no por gusto.

use rune::{Color, theme};

use crate::kit::{Elevation, Kit, Palette, Radius};

/// Un color desde `#rrggbb`. Una clave mal escrita da negro en vez de romper la app.
fn hex(text: &str) -> Color {
    theme::hex(text).unwrap_or(Color::BLACK)
}

/// Mezcla en Oklab: `t` = 0.1 se ve como un 10 %, no como un salto.
///
/// En luz lineal un 10 % sobre un azul oscuro pasa a un gris claro, porque la curva de sRGB
/// comprime los oscuros. Los tokens de superficie se mezclan aca.
/// Contraste WCAG entre dos colores, de 1:1 a 21:1.
fn contrast(a: Color, b: Color) -> f32 {
    let (x, y) = (a.luminance(), b.luminance());
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

fn mix_ok(a: Color, b: Color, t: f32) -> Color {
    let (from, to) = (a.to_oklab(), b.to_oklab());
    Color::from_oklab(std::array::from_fn(|i| from[i] + (to[i] - from[i]) * t))
}

/// Un degradado de cuatro paradas, con nombre.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GradientPalette {
    /// La clave que escribe el agente: minusculas y guiones.
    pub key: &'static str,
    /// El nombre que ve el usuario.
    pub name: &'static str,
    /// De arriba a abajo.
    pub stops: [&'static str; 4],
}

impl GradientPalette {
    pub fn colors(&self) -> [Color; 4] {
        self.stops.map(hex)
    }

    /// El fondo de la ventana: la parada de arriba.
    pub fn top(&self) -> Color {
        hex(self.stops[0])
    }

    /// El fondo de abajo, para el gradiente de la pagina.
    pub fn bottom(&self) -> Color {
        hex(self.stops[3])
    }

    /// Si la parada de arriba es oscura, la tinta va en claro.
    ///
    /// El umbral 0.18 no es gusto: con estas dos tintas, cualquier luminancia de un lado u otro
    /// del umbral da un contraste de al menos 4:1, asi que la app se lee siempre.
    pub fn dark(&self) -> bool {
        self.top().luminance() < 0.18
    }

    /// La parada con mas croma: el acento de la marca.
    ///
    /// No es la segunda: en una paleta clara y gris (Snow country, Low tide), la segunda parada es
    /// casi blanca y daria un boton apagado. Si el degradado no tiene croma, el acento es la tinta.
    pub fn accent(&self) -> Color {
        let chroma = |color: Color| {
            let [_, a, b, _] = color.to_oklab();
            (a * a + b * b).sqrt()
        };
        let most = self
            .colors()
            .into_iter()
            .max_by(|x, y| chroma(*x).total_cmp(&chroma(*y)));
        match most {
            Some(color) if chroma(color) > 0.04 => color,
            _ => self.ink(),
        }
    }

    /// Texto e iconos: maximo contraste contra la parada de arriba.
    pub fn ink(&self) -> Color {
        if self.dark() { hex("#f5f5f7") } else { hex("#141416") }
    }

    /// Un `Kit` moderno tenido por esta paleta.
    ///
    /// El degradado queda en `page` (la ventana), y las superficies se mezclan con la tinta para
    /// que el texto siempre se lea: una tarjeta sobre un degradado fuerte no puede ser el mismo
    /// color que el degradado.
    pub fn kit(&self) -> Kit {
        let mut kit = Kit::modern(self.dark());
        let [top, _second, _third, fourth] = self.colors();
        let ink = self.ink();
        let accent = self.accent();
        // La tinta que va encima del acento, y si el acento sirve como texto sobre el fondo.
        let accent_ink = if contrast(accent, Color::WHITE) >= contrast(accent, Color::BLACK) {
            Color::WHITE
        } else {
            Color::BLACK
        };
        let accent_text = if contrast(accent, top) >= 3.0 { accent } else { ink };
        // Las superficies van del fondo de la ventana a la tinta: 0.04 es casi el degradado y
        // 0.92 es casi la tinta, asi que un panel siempre se distingue.
        let surface = |t: f32| mix_ok(top, ink, t);
        kit.c = Palette {
            page: top,
            bg_base: surface(0.10),
            bg_deep: mix_ok(top, fourth, 0.5),
            layer_01: surface(0.06),
            layer_02: surface(0.12),
            layer_03: surface(0.18),
            layer_04: surface(0.24),
            bg_inverse: ink,
            bg_contrast: ink,
            bg_button_neutral: surface(0.14),
            bg_icon_button_contrast: ink,
            bg_accent: accent,
            // Plano: el acento es un color solido, sin brillo ni capas encima.
            submit_highlight: Color::TRANSPARENT,
            submit_hover: ink.alpha(0.12),
            submit_fg: accent_ink,
            submit_icon: accent_ink,
            text_base: ink,
            text_muted: ink.alpha(0.72),
            text_faint: ink.alpha(0.55),
            text_inverse: top,
            text_contrast: top,
            text_accent: accent_text,
            icon_base: ink,
            icon_muted: ink.alpha(0.72),
            icon_faint: ink.alpha(0.5),
            icon_inverse: top,
            icon_contrast: top,
            icon_accent: accent_text,
            border_muted: ink.alpha(0.10),
            border_base: ink.alpha(0.16),
            border_strong: ink.alpha(0.28),
            border_focus: accent,
            hover: ink.alpha(0.06),
            pressed: ink.alpha(0.12),
            border_active: accent,
            border_hover: ink.alpha(0.24),
            border_weak: ink.alpha(0.10),
            border_disabled: ink.alpha(0.08),
            text_strong: ink,
            text_weak: ink.alpha(0.6),
            text_invert_strong: top,
            icon_weaker: ink.alpha(0.45),
            std_border: ink.alpha(0.16),
            std_icon: ink.alpha(0.7),
            std_icon_invert: top,
            std_icon_strong: ink,
            std_text: ink,
            surface_base: surface(0.12),
            surface_weak: surface(0.08),
            surface_hover: surface(0.16),
            surface_raised: surface(0.12),
            surface_raised_base: surface(0.12),
            surface_raised_hover: surface(0.18),
            surface_float: surface(0.12),
            surface_disabled: surface(0.06),
            knob: if self.dark() { ink.alpha(0.9) } else { top },
            knob_on: accent,
            ..kit.c
        };
        kit
    }
}

/// Vercel: negro y blanco, bordes de un punto, radios chicos, sin brillo ni sombras.
impl Kit {
    pub fn vercel(dark: bool) -> Kit {
        let mut kit = Kit::modern(dark);
        let (page, ink) = if dark { (hex("#000000"), hex("#ededed")) } else { (hex("#ffffff"), hex("#000000")) };
        let surface = if dark { hex("#0a0a0a") } else { hex("#fafafa") };
        let border = if dark { hex("#262626") } else { hex("#eaeaea") };
        let muted = ink.alpha(0.6);
        kit.c = Palette {
            page,
            bg_base: page,
            bg_deep: page,
            layer_01: page,
            layer_02: surface,
            layer_03: surface,
            layer_04: surface,
            bg_inverse: ink,
            bg_contrast: ink,
            bg_button_neutral: page,
            bg_icon_button_contrast: ink,
            // Vercel no usa un color de marca: el acento es el propio negro.
            bg_accent: ink,
            submit_highlight: ink.alpha(0.0),
            submit_hover: ink.alpha(0.0),
            submit_fg: page,
            submit_icon: page,
            text_base: ink,
            text_muted: muted,
            text_faint: ink.alpha(0.45),
            text_inverse: page,
            text_contrast: page,
            text_accent: ink,
            icon_base: ink,
            icon_muted: muted,
            icon_faint: ink.alpha(0.4),
            icon_inverse: page,
            icon_contrast: page,
            icon_accent: ink,
            border_muted: border,
            border_base: border,
            border_strong: ink.alpha(0.5),
            border_focus: ink,
            hover: if dark { hex("#111111") } else { hex("#f2f2f2") },
            pressed: if dark { hex("#1a1a1a") } else { hex("#e8e8e8") },
            contrast_hover: ink.alpha(0.08),
            contrast_pressed: ink.alpha(0.16),
            scrim: if dark { hex("#000000").alpha(0.7) } else { hex("#000000").alpha(0.4) },
            depth_top: Color::TRANSPARENT,
            depth_bottom: Color::TRANSPARENT,
            knob: page,
            knob_on: ink,
            border_weak: border,
            border_hover: ink.alpha(0.3),
            border_active: ink,
            border_disabled: border,
            text_strong: ink,
            text_weak: muted,
            text_invert_strong: page,
            icon_weaker: ink.alpha(0.35),
            std_border: border,
            std_icon: muted,
            std_icon_invert: page,
            std_icon_strong: ink,
            std_text: ink,
            surface_base: surface,
            surface_weak: surface,
            surface_hover: if dark { hex("#111111") } else { hex("#f2f2f2") },
            surface_raised: page,
            surface_raised_base: page,
            surface_raised_hover: surface,
            surface_float: page,
            surface_disabled: surface,
            ..kit.c
        };
        // Radios chicos y esquinas casi rectas: la marca no redondea mas de 8.
        kit.radius = Radius { xs: 3.0, sm: 4.0, md: 6.0, lg: 8.0, xl: 10.0 };
        // Sin brillo ni profundidad: un borde de un punto hace todo el trabajo.
        kit.sheen = false;
        kit.elevation = Elevation {
            raised: Vec::new(),
            floating: Vec::new(),
            overlay: Vec::new(),
            button_neutral: Vec::new(),
            button_contrast: Vec::new(),
            elements: Vec::new(),
            switch_off: Vec::new(),
            switch_on: Vec::new(),
            md: Vec::new(),
            knob: Vec::new(),
        };
        kit
    }
}

/// Las 19 paletas visibles del post de Damir Sokolovsky. Faltan la 06 y la 07.
pub const ALL: &[GradientPalette] = &[
    GradientPalette { key: "indigo-hour", name: "Indigo hour", stops: ["#5c4b8a", "#c9bfe0", "#e8b4c0", "#f8dcc8"] },
    GradientPalette { key: "cedar-smoke", name: "Cedar smoke", stops: ["#4a3b33", "#8c7b6e", "#c9b8a6", "#ede3d6"] },
    GradientPalette { key: "moon-haze", name: "Moon haze", stops: ["#d8dee6", "#eef1f4", "#aebac6", "#4a5560"] },
    GradientPalette { key: "kyoto-dusk", name: "Kyoto dusk", stops: ["#1e2a56", "#3e5c8a", "#8fb8d8", "#f0a05a"] },
    GradientPalette { key: "harbor-dawn", name: "Harbor dawn", stops: ["#5b7a99", "#9fb6c9", "#e8a9a0", "#f7d5c8"] },
    GradientPalette { key: "moss-light", name: "Moss light", stops: ["#e8e4c0", "#c8d6a0", "#a8c07a", "#6e8c4e"] },
    GradientPalette { key: "yuzu-grove", name: "Yuzu grove", stops: ["#f2e28c", "#d8c86a", "#9ba85a", "#6b7b3e"] },
    GradientPalette { key: "aurora-field", name: "Aurora field", stops: ["#a8e0c0", "#7fc8a8", "#5aa0c8", "#2e5a8a"] },
    GradientPalette { key: "sage-horizon", name: "Sage horizon", stops: ["#c8d8c0", "#9bb89a", "#5a7a8a", "#1e3a5a"] },
    GradientPalette { key: "kelp-forest", name: "Kelp forest", stops: ["#1e3a2a", "#2e5a3a", "#4a7a4a", "#8aa86a"] },
    GradientPalette { key: "low-tide", name: "Low tide", stops: ["#d8e8e8", "#a8c8d0", "#6a9aa8", "#2a4a5a"] },
    GradientPalette { key: "snow-country", name: "Snow country", stops: ["#f8fafb", "#dce4e8", "#a8b8c0", "#5a6a78"] },
    GradientPalette { key: "lantern-dusk", name: "Lantern dusk", stops: ["#c8b8d8", "#a898c0", "#e0b0a8", "#f8dcc0"] },
    GradientPalette { key: "tottori-dunes", name: "Tottori dunes", stops: ["#f8e8c8", "#e8cfa0", "#c8a878", "#8a6a4a"] },
    GradientPalette { key: "autumn-ridge", name: "Autumn ridge", stops: ["#4a2e28", "#8a4a38", "#c86a48", "#e8a078"] },
    GradientPalette { key: "persimmon-haze", name: "Persimmon haze", stops: ["#d05850", "#e87868", "#f0a090", "#f8d8c8"] },
    GradientPalette { key: "plum-ember", name: "Plum ember", stops: ["#3a1e2e", "#6a2e48", "#a85068", "#e89098"] },
    GradientPalette { key: "shrine-gate", name: "Shrine gate", stops: ["#8a1e28", "#c83838", "#e87868", "#f8b8b0"] },
    GradientPalette { key: "red-horizon", name: "Red horizon", stops: ["#5a0e1e", "#a81e38", "#d84858", "#f8a8b8"] },
];

/// Busca una paleta por clave o por nombre, sin distinguir mayusculas ni acentos.
pub fn by_key(text: &str) -> Option<&'static GradientPalette> {
    let wanted = text.trim().to_lowercase().replace([' ', '_'], "-");
    ALL.iter().find(|p| p.key == wanted || p.name.to_lowercase() == wanted)
}

/// Las claves, para listarlas en un error o en un menu.
pub fn keys() -> impl Iterator<Item = &'static str> {
    ALL.iter().map(|p| p.key)
}

#[cfg(test)]
mod tests {
    use super::{ALL, by_key, hex};

    #[test]
    fn una_paleta_se_encuentra_por_clave_o_por_nombre() {
        assert_eq!(by_key("kyoto-dusk").map(|p| p.key), Some("kyoto-dusk"));
        assert_eq!(by_key("Kyoto Dusk").map(|p| p.key), Some("kyoto-dusk"));
        assert_eq!(by_key("kyoto_dusk").map(|p| p.key), Some("kyoto-dusk"));
        assert!(by_key("no-existe").is_none());
    }

    #[test]
    fn el_texto_contrasta_con_el_fondo_en_todas_las_paletas() {
        for palette in ALL {
            let kit = palette.kit();
            let (a, b) = (kit.c.page.luminance(), kit.c.text_base.luminance());
            let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
            assert!(ratio >= 4.0, "{} da {ratio:.2}:1, y el piso es 4:1", palette.key);
        }
    }

    #[test]
    fn cada_paleta_es_unica() {
        let mut seen: Vec<&str> = Vec::new();
        for palette in ALL {
            assert!(!seen.contains(&palette.key), "{} esta dos veces", palette.key);
            seen.push(palette.key);
        }
        assert_eq!(ALL.len(), 19);
    }

    #[test]
    fn vercel_es_negro_sobre_blanco_y_sin_brillo() {
        let light = crate::kit::Kit::vercel(false);
        assert!(light.c.page.luminance() > 0.95, "el fondo claro es blanco");
        assert!(light.c.text_base.luminance() < 0.05, "el texto claro es negro");
        assert!(!light.sheen, "Vercel no usa brillo");
        assert!(light.elevation.raised.is_empty(), "Vercel no usa sombras");
        assert_eq!(light.radius.md, 6.0, "radios chicos");
        let dark = crate::kit::Kit::vercel(true);
        assert!(dark.c.page.luminance() < 0.05, "el fondo oscuro es negro");
        assert!(dark.c.text_base.luminance() > 0.7, "el texto oscuro es claro");
    }
}
