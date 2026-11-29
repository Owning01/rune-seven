//! Preset `settings`: panel de configuración con categorías, toggles y tema.
//!
//! Estructura, de arriba abajo:
//! - `WindowTitlebar` con el tema claro/oscuro siempre a mano (`SegmentedControl`).
//! - Sidebar de categorías (General, Apariencia, Dispositivos, Avanzado).
//! - Panel de la categoría activa, con `Switch`, `RadioGroup` y `SegmentedControl`.
//! - `StatusBar` con el resumen de opciones activas.
//!
//! Teclado: `1`..`4` cambian de categoría y `Ctrl+D` el tema. Sin `unwrap` en la app.

use rune::{
    App, AppSpec, Color, Cx, El, Key, KeyEvent, PerfProfile, Tx, WindowOptions, col, oklch, row, text,
};
use rune_kit::{
    Button, ButtonVariant, Card, ControlSize, Kit, RadioGroup, RadioItem, SegmentedControl, Switch,
    WindowTitlebar,
};

const WINDOW: (f32, f32) = (860.0, 560.0);

/// Acento del kit: hue y chroma OKLCH. `new-win7-app.ps1 -Accent` reescribe estas dos líneas.
const ACCENT_HUE: f32 = 256.0; // cobalt
const ACCENT_CHROMA: f32 = 0.172;

/// Las categorías del panel, en el orden de la sidebar y de las teclas 1..4.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum Section {
    #[default]
    General,
    Apariencia,
    Dispositivos,
    Avanzado,
}

impl Section {
    const ALL: [Section; 4] =
        [Section::General, Section::Apariencia, Section::Dispositivos, Section::Avanzado];

    fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Apariencia => "Apariencia",
            Self::Dispositivos => "Dispositivos",
            Self::Avanzado => "Avanzado",
        }
    }

    fn from_index(index: usize) -> Self {
        match index {
            1 => Self::Apariencia,
            2 => Self::Dispositivos,
            3 => Self::Avanzado,
            _ => Self::General,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum Language {
    #[default]
    Espanol,
    Ingles,
    Portugues,
}

impl Language {
    fn label(self) -> &'static str {
        match self {
            Self::Espanol => "Español",
            Self::Ingles => "Inglés",
            Self::Portugues => "Portugués",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum TextScale {
    #[default]
    Normal,
    Grande,
}

struct State {
    dark: bool,
    section: Section,
    compact: bool,
    /// General
    autostart: bool,
    tray: bool,
    language: Language,
    /// Apariencia
    shadows: bool,
    animations: bool,
    scale: TextScale,
    /// Dispositivos
    printer: bool,
    scanner: bool,
    scale_device: bool,
    /// Avanzado
    debug_log: bool,
    retro: bool,
    saved: &'static str,
}

impl Default for State {
    fn default() -> Self {
        Self {
            dark: false,
            section: Section::General,
            compact: false,
            autostart: true,
            tray: false,
            language: Language::Espanol,
            shadows: true,
            animations: true,
            scale: TextScale::Normal,
            printer: true,
            scanner: false,
            scale_device: false,
            debug_log: false,
            retro: false,
            saved: "Sin cambios",
        }
    }
}

impl State {
    /// Todas las opciones booleanas, para el resumen de la barra de estado.
    fn toggles(&self) -> [(&'static str, bool); 8] {
        [
            ("Iniciar con Windows", self.autostart),
            ("Bandeja", self.tray),
            ("Sombras", self.shadows),
            ("Animaciones", self.animations),
            ("Impresora", self.printer),
            ("Lector", self.scanner),
            ("Balanza", self.scale_device),
            ("Registro", self.debug_log),
        ]
    }

    fn enabled(&self) -> usize {
        self.toggles().iter().filter(|(_, on)| *on).count()
    }

    fn reset(&mut self) {
        let section = self.section;
        let dark = self.dark;
        *self = Self { section, dark, saved: "Restablecido", ..Self::default() };
    }
}

/// `Kit::win7` con el acento de `ACCENT_HUE` y `ACCENT_CHROMA`, calibrado a WCAG AA por modo.
fn kit(dark: bool) -> Kit {
    let mut k = Kit::win7(dark);
    let ink = k.c.text_contrast;
    let target = if dark { 4.6 } else { 5.2 };
    let passes = |l: f32| {
        let sampled = oklch(l, ACCENT_CHROMA, ACCENT_HUE).luminance();
        let (a, b) = (ink.luminance(), sampled);
        (a.max(b) + 0.05) / (a.min(b) + 0.05) >= target
    };
    let (mut lo, mut hi) = if dark { (0.30_f32, 0.98_f32) } else { (0.10_f32, 0.95_f32) };
    for _ in 0..40 {
        let mid = (lo + hi) * 0.5;
        match (dark, passes(mid)) {
            (true, true) | (false, false) => hi = mid,
            (true, false) | (false, true) => lo = mid,
        }
    }
    let accent = oklch(if dark { hi } else { lo }, ACCENT_CHROMA, ACCENT_HUE);
    k.c.bg_accent = accent;
    k.c.text_accent = accent;
    k.c.icon_accent = accent;
    k.c.border_focus = accent;
    k.c.border_active = accent;
    k
}

/// Atajos: `1`..`4` categorías, `Ctrl+D` tema, `Escape` vuelve a General.
fn on_key(s: &mut State, ev: &KeyEvent, _: &mut Tx) -> bool {
    if let Key::Command('d') = ev.key {
        s.dark = !s.dark;
        s.saved = "Tema cambiado";
        return true;
    }
    if ev.mods.cmd {
        return false;
    }
    match &ev.key {
        Key::Text(t) if matches!(t.as_str(), "1" | "2" | "3" | "4") => match t.parse::<usize>() {
            Ok(n) => {
                s.section = Section::from_index(n.saturating_sub(1));
                true
            }
            Err(_) => false,
        },
        Key::Escape => {
            s.section = Section::General;
            true
        }
        _ => false,
    }
}

/// Una fila de la sidebar: botón plano, marcado cuando es la categoría activa.
fn category_row(k: &Kit, section: Section, active: bool) -> El {
    let c = &k.c;
    row()
        .key(format!("cat-{}", Section::ALL.iter().position(|s| *s == section).unwrap_or(0)))
        .h(30.0)
        .px(8.0)
        .gap(8.0)
        .center_y()
        .radius(k.radius.sm)
        .fill(if active { c.layer_03 } else { Color::TRANSPARENT })
        .focusable(true)
        .role("tab")
        .focus_selected(active)
        .label(section.label())
        .on_press(move |st: &mut State| {
            st.section = section;
            st.saved = "Categoría abierta";
        })
        .child(text(section.label()).font(k.ty.ui).color(if active { c.text_base } else { c.text_muted }))
}

/// Un toggle con su explicación, en una fila que ocupa todo el ancho.
fn toggle_row(k: &Kit, key: &'static str, label: &'static str, description: &'static str, on: bool) -> El {
    row().key(key).w_full().gap(12.0).center_y().py(6.0)
        .child(
            col().grow(1.0).gap(2.0)
                .child(text(label).font(k.ty.ui).color(k.c.text_base))
                .child(text(description).font(k.ty.caption()).color(k.c.text_muted)),
        )
        .child(text(if on { "Activado" } else { "Desactivado" }).font(k.ty.small).color(k.c.text_muted))
}

fn general(s: &State, k: &Kit) -> El {
    let language = RadioGroup::new()
        .label("Idioma de la interfaz")
        .item(
            RadioItem::new(Language::Espanol.label(), s.language == Language::Espanol)
                .description("Latinoamérica · formato de fecha dd/mm")
                .on_select(|st: &mut State| {
                    st.language = Language::Espanol;
                    st.saved = "Idioma guardado";
                }),
        )
        .item(
            RadioItem::new(Language::Ingles.label(), s.language == Language::Ingles)
                .description("Inglés de Estados Unidos · mm/dd")
                .on_select(|st: &mut State| {
                    st.language = Language::Ingles;
                    st.saved = "Idioma guardado";
                }),
        )
        .item(
            RadioItem::new(Language::Portugues.label(), s.language == Language::Portugues)
                .description("Brasil · dd/mm")
                .on_select(|st: &mut State| {
                    st.language = Language::Portugues;
                    st.saved = "Idioma guardado";
                }),
        )
        .build(k);

    let start = Card::new()
        .title("Inicio", None)
        .description("Qué hace la app al arrancar Windows 7.")
        .child(
            row().key("start-switches").w_full().gap(24.0)
                .child(
                    Switch::new(s.autostart)
                        .label("Iniciar con Windows")
                        .on_toggle(|st: &mut State| {
                            st.autostart = !st.autostart;
                            st.saved = "Inicio actualizado";
                        })
                        .build(k)
                        .key("sw-autostart"),
                )
                .child(
                    Switch::new(s.tray)
                        .label("Minimizar a la bandeja")
                        .on_toggle(|st: &mut State| {
                            st.tray = !st.tray;
                            st.saved = "Inicio actualizado";
                        })
                        .build(k)
                        .key("sw-tray"),
                ),
        )
        .build(k)
        .key("card-inicio");

    col().key("group-general").w_full().gap(14.0)
        .child(start)
        .child(language.key("language"))
}

fn appearance(s: &State, k: &Kit) -> El {
    let scale = RadioGroup::new()
        .label("Tamaño del texto")
        .item(
            RadioItem::new("Normal", s.scale == TextScale::Normal)
                .description("13 pt de control, 96 DPI")
                .on_select(|st: &mut State| {
                    st.scale = TextScale::Normal;
                    st.saved = "Tamaño guardado";
                }),
        )
        .item(
            RadioItem::new("Grande", s.scale == TextScale::Grande)
                .description("15 pt, para monitores lejos")
                .on_select(|st: &mut State| {
                    st.scale = TextScale::Grande;
                    st.saved = "Tamaño guardado";
                }),
        )
        .build(k);

    let effects = Card::new()
        .title("Efectos", None)
        .description("El perfil Retro del rasterizador apaga todo en equipos de 2 GB.")
        .child(
            row().key("effects").w_full().gap(24.0)
                .child(
                    Switch::new(s.shadows)
                        .label("Sombras")
                        .on_toggle(|st: &mut State| {
                            st.shadows = !st.shadows;
                            st.saved = "Efectos actualizados";
                        })
                        .build(k)
                        .key("sw-shadows"),
                )
                .child(
                    Switch::new(s.animations)
                        .label("Animaciones")
                        .on_toggle(|st: &mut State| {
                            st.animations = !st.animations;
                            st.saved = "Efectos actualizados";
                        })
                        .build(k)
                        .key("sw-animations"),
                ),
        )
        .build(k)
        .key("card-efectos");

    col().key("group-apariencia").w_full().gap(14.0)
        .child(effects)
        .child(scale.key("text-scale"))
}

fn devices(s: &State, k: &Kit) -> El {
    Card::new()
        .title("Periféricos", None)
        .description("Se reconectan solos cuando Windows 7 vuelve del suspenso.")
        .child(
            col().key("devices").w_full().gap(6.0)
                .child(
                    row().w_full().gap(12.0).center_y()
                        .child(toggle_row(k, "dev-printer", "Impresora térmica", "ESC/POS por USB", s.printer).grow(1.0))
                        .child(
                            Switch::new(s.printer)
                                .label("Impresora térmica")
                                .hide_label()
                                .on_toggle(|st: &mut State| {
                                    st.printer = !st.printer;
                                    st.saved = "Periféricos actualizados";
                                })
                                .build(k)
                                .key("sw-printer"),
                        ),
                )
                .child(
                    row().w_full().gap(12.0).center_y()
                        .child(toggle_row(k, "dev-scanner", "Lector de barras", "Teclado HID, prefijo F9", s.scanner).grow(1.0))
                        .child(
                            Switch::new(s.scanner)
                                .label("Lector de barras")
                                .hide_label()
                                .on_toggle(|st: &mut State| {
                                    st.scanner = !st.scanner;
                                    st.saved = "Periféricos actualizados";
                                })
                                .build(k)
                                .key("sw-scanner"),
                        ),
                )
                .child(
                    row().w_full().gap(12.0).center_y()
                        .child(toggle_row(k, "dev-scale", "Balanza serial", "COM1 a 9600 baudios", s.scale_device).grow(1.0))
                        .child(
                            Switch::new(s.scale_device)
                                .label("Balanza serial")
                                .hide_label()
                                .on_toggle(|st: &mut State| {
                                    st.scale_device = !st.scale_device;
                                    st.saved = "Periféricos actualizados";
                                })
                                .build(k)
                                .key("sw-scale"),
                        ),
                ),
        )
        .build(k)
        .key("card-perifericos")
}

fn advanced(s: &State, k: &Kit) -> El {
    let diagnostics = Card::new()
        .title("Diagnóstico", None)
        .description("Solo para soporte: agrega trabajo por frame.")
        .child(
            row().key("advanced").w_full().gap(24.0)
                .child(
                    Switch::new(s.debug_log)
                        .label("Registro de depuración")
                        .on_toggle(|st: &mut State| {
                            st.debug_log = !st.debug_log;
                            st.saved = "Diagnóstico actualizado";
                        })
                        .build(k)
                        .key("sw-debug"),
                )
                .child(
                    Switch::new(s.retro)
                        .label("Perfil Retro")
                        .on_toggle(|st: &mut State| {
                            st.retro = !st.retro;
                            st.saved = "Diagnóstico actualizado";
                        })
                        .build(k)
                        .key("sw-retro"),
                ),
        )
        .build(k)
        .key("card-diagnostico");

    col().key("group-avanzado").w_full().gap(14.0)
        .child(diagnostics)
        .child(
            row().key("reset-row").w_full().gap(12.0).center_y().py(8.0)
                .child(
                    text("Vuelve todas las opciones a su valor de fábrica.")
                        .font(k.ty.caption())
                        .color(k.c.text_muted)
                        .grow(1.0),
                )
                .child(
                    Button::new("Restablecer todo")
                        .control_size(ControlSize::Small)
                        .variant(ButtonVariant::Neutral)
                        .on_press(|st: &mut State| st.reset())
                        .build(k)
                        .key("reset"),
                ),
        )
}

fn pane(s: &State, k: &Kit) -> El {
    let body = match s.section {
        Section::General => general(s, k),
        Section::Apariencia => appearance(s, k),
        Section::Dispositivos => devices(s, k),
        Section::Avanzado => advanced(s, k),
    };
    col().key("pane").grow(1.0).shrink().min_h(0.0).gap(14.0).padding(16.0)
        .fill(k.c.bg_base)
        .border(1.0, k.c.border_base)
        .radius(k.radius.md)
        .child(text(s.section.label()).key("pane-title").font(k.ty.ui_medium).color(k.c.text_base))
        .child(body)
}

fn view(s: &State, _: &mut Cx<State>) -> El {
    let k = kit(s.dark);
    let c = &k.c;

    let theme = SegmentedControl::new(&["Claro", "Oscuro"], Some(if s.dark { 1 } else { 0 }))
        .fit()
        .label("Tema")
        .on_pick(|st: &mut State, index, _| {
            st.dark = index == 1;
            st.saved = "Tema cambiado";
        })
        .build(&k);
    let bar = WindowTitlebar::new("Mi App Win7")
        .subtitle("Configuración · Win7 SP1")
        .badge("v0.1")
        .trailing(theme)
        .build_for::<State>(&k);

    let mut sidebar = col().key("sidebar").w(184.0).gap(2.0).padding(10.0)
        .fill(c.layer_01)
        .border(1.0, c.border_base)
        .radius(k.radius.md)
        .child(text("Ajustes").key("sidebar-title").font(k.ty.small_medium).color(c.text_faint).pb(4.0));
    for section in Section::ALL {
        sidebar = sidebar.child(category_row(&k, section, s.section == section));
    }
    sidebar = sidebar.child(
        text(format!("{} de {} activas", s.enabled(), s.toggles().len()))
            .key("sidebar-count")
            .font(k.ty.caption())
            .color(c.text_muted)
            .pt(8.0),
    );

    let status = StatusBar::new()
        .left(format!("{} · {} de {} opciones activas", s.saved, s.enabled(), s.toggles().len()))
        .badge(if s.dark { "Oscuro" } else { "Claro" }, c.success)
        .right("1-4 categorías · Ctrl+D tema")
        .build(&k)
        .key("status-bar");

    col().key("root").w_full().h_full().fill(c.page)
        .child(bar)
        .child(
            row().key("body").grow(1.0).shrink().min_h(0.0).gap(12.0).padding(16.0)
                .items_stretch()
                .child(sidebar)
                .child(pane(s, &k)),
        )
        .child(status)
}

fn main() {
    let spec = AppSpec {
        on_key: Some(on_key),
        ..AppSpec::new("Mi App Win7", WINDOW, State::default, view)
    };
    App::new(spec)
        .window_options(WindowOptions { borderless: true, ..Default::default() })
        .perf_profile(PerfProfile::Balanced)
        .run();
}

#[cfg(test)]
mod tests {
    use rune::{Env, Mods, Runtime};

    use super::*;

    fn runtime() -> Runtime<State> {
        let mut rt = Runtime::new(State::default(), view, WINDOW, Env::new(false, 1.0));
        rt.frame(0.0);
        rt
    }

    fn tap(rt: &mut Runtime<State>, key: &str) {
        let [x, y, w, h] = rt.presented(key).unwrap_or_else(|| panic!("sin elemento {key}")).0;
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        rt.pointer_move(cx, cy);
        rt.pointer_down(cx, cy);
        rt.pointer_up(cx, cy);
        rt.frame(0.0);
    }

    #[test]
    fn el_panel_tiene_sidebar_categorias_y_barra_de_estado() {
        let rt = runtime();
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key));
        for key in [
            "root", "win-titlebar", "win-close", "sidebar", "sidebar-title", "cat-0", "cat-1",
            "cat-2", "cat-3", "pane", "pane-title", "sw-autostart", "sw-tray", "language",
            "status-bar",
        ] {
            assert!(at(key).is_some(), "falta {key}");
        }
        assert_eq!(at("status-bar").map(|e| e.role), Some("status"));
        assert_eq!(at("cat-0").map(|e| e.role), Some("tab"));
        assert_eq!(at("pane-title").and_then(|e| e.text.as_deref()), Some("General"));
        assert!(els.iter().any(|e| e.text.as_deref() == Some("Mi App Win7")));
    }

    #[test]
    fn cambiar_de_categoria_redibuja_el_panel() {
        let mut rt = runtime();
        tap(&mut rt, "cat-1");
        assert_eq!(rt.state.section, Section::Apariencia);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key));
        assert_eq!(at("pane-title").and_then(|e| e.text.as_deref()), Some("Apariencia"));
        assert!(at("sw-shadows").is_some(), "Apariencia muestra sus switches");
        assert!(at("sw-autostart").is_none(), "General ya no está montado");
        assert!(at("text-scale").is_some(), "el radio de tamaño de texto");

        tap(&mut rt, "cat-2");
        assert_eq!(rt.state.section, Section::Dispositivos);
        tap(&mut rt, "cat-0");
        assert_eq!(rt.state.section, Section::General);
    }

    #[test]
    fn los_toggles_y_el_idioma_actualizan_el_estado() {
        let mut rt = runtime();
        assert!(rt.state.autostart);
        tap(&mut rt, "sw-autostart");
        assert!(!rt.state.autostart);
        assert_eq!(rt.state.saved, "Inicio actualizado");

        let was = rt.state.language;
        tap(&mut rt, "item1");
        assert_ne!(rt.state.language, was);
        assert_eq!(rt.state.language, Language::Ingles);

        tap(&mut rt, "cat-3");
        tap(&mut rt, "reset");
        assert!(rt.state.autostart, "Restablecer vuelve a fábrica");
        assert_eq!(rt.state.language, Language::Espanol);
        assert_eq!(rt.state.saved, "Restablecido");
    }

    #[test]
    fn el_teclado_cambia_categoria_y_tema() {
        let mut rt = runtime();
        rt.on_key = Some(on_key);
        rt.key(KeyEvent { key: Key::Text("3".to_owned()), mods: Mods::default() });
        rt.frame(0.0);
        assert_eq!(rt.state.section, Section::Dispositivos);
        rt.key(KeyEvent { key: Key::Command('d'), mods: Mods { cmd: true, ..Mods::default() } });
        rt.frame(0.0);
        assert!(rt.state.dark);
        // El tema claro/oscuro vive en la barra de título: el segmento 1 lo prende.
        tap(&mut rt, "segment0");
        assert!(!rt.state.dark);
    }
}
