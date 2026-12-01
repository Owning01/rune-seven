//! Preset `settings`: panel de configuración completo, con persistencia real.
//!
//! Estructura:
//! - `Win7WindowShell`: barra de título, contenido y barra de estado en un solo builder.
//! - `SettingsPanel`: tema (claro/oscuro/sistema), 7 acentos, densidad, tamaño de texto,
//!   una sección propia de la app y la sección de datos con la ruta de `prefs.cfg` y
//!   "Restablecer todo".
//! - Las preferencias se cargan de `%APPDATA%\mi-app-win7\prefs.cfg` al arrancar y se
//!   guardan en cada cambio. Un archivo corrupto no rompe la app: cada clave inválida cae
//!   a su valor de fábrica y las demás se conservan.
//!
//! Teclado: `Ctrl+D` alterna claro/oscuro, `1`/`2`/`3` eligen claro, oscuro y sistema.

use rune::{
    App, AppSpec, Cx, El, Key, KeyEvent, PerfProfile, ScrollSpec, Tx, WindowOptions, col,
};
use rune_kit::{
    AppStorage, Kit, SettingsChange, SettingsPanel, StatusBar, Switch, Theme, Win7Accent,
    Win7WindowShell, WindowPrefs,
};

const WINDOW: (f32, f32) = (880.0, 760.0);

/// Acento del kit: `cobalt`, `emerald`, `amber`, `crimson`, `slate`, `violet` o `teal`.
/// `new-win7-app.ps1 -Accent` reescribe esta línea.
const ACCENT: Win7Accent = Win7Accent::Cobalt;

/// Las preferencias de fábrica de esta app: el acento de `ACCENT`, no el del framework.
fn factory_prefs() -> WindowPrefs {
    let mut prefs = WindowPrefs::default();
    prefs.set_accent_scheme(ACCENT);
    prefs
}

/// Kit base del preset. Sale moderno; `new-win7-app.ps1 -Style win7` reescribe solo
/// esta llamada (y la del test) al constructor `Kit::win7_with_accent`.
fn styled_kit(dark: bool, accent: Win7Accent) -> Kit {
    Kit::modern_with_accent(dark, accent)
}

/// El kit de la vista respeta tema, acento, densidad y escala guardados en `prefs.cfg`.
fn kit(prefs: &WindowPrefs) -> Kit {
    prefs.apply(styled_kit(prefs.dark, prefs.accent_scheme()))
}

/// El nombre en español del tema activo, para la barra de estado.
fn theme_label(theme: Theme) -> &'static str {
    match theme {
        Theme::Light => "Claro",
        Theme::Dark => "Oscuro",
        Theme::System => "Sistema",
    }
}

struct State {
    prefs: WindowPrefs,
    /// `None` en las pruebas: así un clic no toca el `%APPDATA%` de la máquina.
    storage: Option<AppStorage>,
    /// Una opción de la app que no vive en `prefs.cfg`; demuestra la sección propia.
    autostart: bool,
    saved: &'static str,
}

impl Default for State {
    fn default() -> Self {
        State {
            prefs: factory_prefs(),
            storage: None,
            autostart: true,
            saved: "Sin cambios",
        }
    }
}

impl State {
    /// Arranca con lo guardado. Si el archivo todavía no tiene acento, o trae uno de otra
    /// versión que este build no conoce, deja el de `ACCENT` en memoria: se escribe en el
    /// primer cambio, sin crear el archivo al abrir.
    fn load() -> State {
        let storage = AppStorage::for_app("mi-app-win7");
        let mut prefs = WindowPrefs::load(&storage);
        if !prefs.has_known_accent() {
            prefs.set_accent_scheme(ACCENT);
        }
        State { prefs, storage: Some(storage), ..State::default() }
    }

    /// Aplica un cambio y guarda el archivo. Un error de escritura se ve en la barra de
    /// estado, nunca se ignora en silencio.
    fn apply(&mut self, change: SettingsChange, system_dark: bool) {
        if !change.apply_to(&mut self.prefs, system_dark) {
            return;
        }
        let stored = match &self.storage {
            Some(storage) => self.prefs.save(storage).is_ok(),
            None => true,
        };
        self.saved = if stored { "Guardado" } else { "No se pudo guardar" };
    }
}

/// `Ctrl+D` alterna claro/oscuro; `1`..`3` eligen un tema; el resto va a los controles.
fn on_key(s: &mut State, ev: &KeyEvent, _: &mut Tx) -> bool {
    if let Key::Command('d') = ev.key {
        let theme = if s.prefs.dark { Theme::Light } else { Theme::Dark };
        s.apply(SettingsChange::Theme(theme), false);
        return true;
    }
    if ev.mods.cmd {
        return false;
    }
    match &ev.key {
        Key::Text(t) if t == "1" => {
            s.apply(SettingsChange::Theme(Theme::Light), false);
            true
        }
        Key::Text(t) if t == "2" => {
            s.apply(SettingsChange::Theme(Theme::Dark), false);
            true
        }
        Key::Text(t) if t == "3" => {
            s.apply(SettingsChange::Theme(Theme::System), false);
            true
        }
        _ => false,
    }
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let k = kit(&s.prefs);
    let system_dark = cx.system_dark();

    // La sección propia de la app: cualquier control ya construido entra como una fila más.
    let autostart = Switch::new(s.autostart)
        .label("Iniciar con Windows")
        .on_toggle(|st: &mut State| {
            st.autostart = !st.autostart;
            st.saved = "Inicio actualizado";
        })
        .build(&k)
        .key("settings-autostart");

    let path = match &s.storage {
        Some(storage) => storage.path().display().to_string(),
        None => String::from("prefs.cfg"),
    };
    let panel = SettingsPanel::new(&s.prefs)
        .system_dark(system_dark)
        .storage_path(path)
        .defaults(factory_prefs())
        .section("Aplicación")
        .row("Iniciar con Windows", "Abre la app al encender el equipo.", autostart)
        .build::<State>(&k, move |st, change| st.apply(change, system_dark));

    let status = StatusBar::new()
        .left(format!("{} · Tema {}", s.saved, theme_label(s.prefs.theme)))
        .badge(theme_label(s.prefs.theme), k.c.success)
        .right("Ctrl+D tema · 1-3 claro/oscuro/sistema")
        .build(&k)
        .key("status-bar");

    Win7WindowShell::new("Mi App Win7")
        .subtitle("Configuración · Win7 SP1")
        .badge("v0.1")
        .content(
            col()
                .key("settings-page")
                .w_full()
                .h_full()
                .padding(16.0)
                .scroll(ScrollSpec { stick_bottom: false })
                .child(panel),
        )
        .status(status)
        .build_for::<State>(&k)
}

fn main() {
    // Si este proceso es el relanzador de una actualizacion, espera al proceso viejo y
    // abre la app nueva. Devuelve enseguida en un arranque normal.
    rune_kit::handle_relaunch();
    let spec = AppSpec {
        on_key: Some(on_key),
        ..AppSpec::new("Mi App Win7", WINDOW, State::load, view)
    };
    App::new(spec)
        .window_options(WindowOptions { borderless: true, ..Default::default() })
        .perf_profile(PerfProfile::Balanced)
        .run();
}

#[cfg(test)]
mod tests {
    use rune::{Env, Mods, Runtime};
    use rune_kit::{Density, accent_name};

    use super::*;

    fn runtime() -> Runtime<State> {
        let mut rt = Runtime::new(State::default(), view, WINDOW, Env::new(false, 1.0));
        rt.frame(0.0);
        rt
    }

    /// Un clic completo. Avanza 12 frames de 16 ms para que el handler corra, el layout
    /// se asiente y lo que acaba de montarse ya sea clickeable.
    fn tap(rt: &mut Runtime<State>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("sin elemento {key}"));
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for _ in 0..12 {
            rt.frame(1.0 / 60.0);
        }
    }

    fn status_label(rt: &Runtime<State>) -> String {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("status-bar"))
            .and_then(|e| e.label)
            .unwrap_or_default()
    }

    #[test]
    fn el_panel_monta_secciones_filas_y_estado() {
        let rt = runtime();
        let els = rt.elements();
        for key in [
            "win7-shell",
            "settings-panel",
            "settings-title",
            "settings-section-appearance",
            "settings-row-theme",
            "settings-row-accent",
            "settings-row-density",
            "settings-section-text",
            "settings-row-font-scale",
            "settings-section-extra-0",
            "settings-row-extra-0-0",
            "settings-autostart",
            "settings-section-data",
            "settings-row-storage",
            "settings-row-reset",
            "settings-reset",
            "status-bar",
        ] {
            assert!(els.iter().any(|e| e.key.as_deref() == Some(key)), "falta {key}");
        }
        assert!(els.iter().any(|e| e.text.as_deref() == Some("Apariencia")));
        assert!(els.iter().any(|e| e.text.as_deref() == Some("Aplicación")));
        assert!(status_label(&rt).contains("Sin cambios"), "{}", status_label(&rt));
        assert!(status_label(&rt).contains("Claro"), "{}", status_label(&rt));
    }

    #[test]
    fn cambiar_tema_y_acento_se_ve_en_vivo_y_se_guarda() {
        let mut rt = runtime();
        assert!(!rt.state.prefs.dark);

        tap(&mut rt, "settings-theme/segment1");
        assert_eq!(rt.state.prefs.theme, Theme::Dark);
        assert!(rt.state.prefs.dark);
        assert_eq!(rt.state.saved, "Guardado");
        assert!(status_label(&rt).contains("Oscuro"), "{}", status_label(&rt));

        tap(&mut rt, "settings-accent-emerald");
        assert_eq!(rt.state.prefs.accent, "emerald");
        assert_eq!(
            kit(&rt.state.prefs).c.bg_accent,
            styled_kit(true, Win7Accent::Emerald).c.bg_accent
        );

        tap(&mut rt, "settings-density/segment0");
        assert_eq!(rt.state.prefs.density, "compact");
        let mut standard = rt.state.prefs.clone();
        standard.set_density(Density::Standard);
        assert!(kit(&rt.state.prefs).radius.md < kit(&standard).radius.md, "Compact achica los radios");
    }

    #[test]
    fn restablecer_vuelve_al_acento_de_la_app() {
        let mut rt = runtime();
        tap(&mut rt, "settings-accent-violet");
        tap(&mut rt, "settings-density/segment0");
        tap(&mut rt, "settings-theme/segment1");
        assert_eq!(rt.state.prefs.accent, "violet");

        tap(&mut rt, "settings-reset");
        assert_eq!(rt.state.prefs.accent, accent_name(ACCENT), "ACCENT es el valor de fábrica de esta app");
        assert_eq!(rt.state.prefs.density, "standard");
        assert_eq!(rt.state.prefs.font_scale, "100%");
        assert_eq!(rt.state.prefs.theme, Theme::Light);
        assert!(!rt.state.prefs.dark);
    }

    #[test]
    fn el_teclado_cambia_el_tema() {
        let mut rt = runtime();
        rt.on_key = Some(on_key);

        rt.key(KeyEvent { key: Key::Command('d'), mods: Mods { cmd: true, ..Mods::default() } });
        rt.frame(0.0);
        assert!(rt.state.prefs.dark);

        rt.key(KeyEvent { key: Key::Text("1".to_owned()), mods: Mods::default() });
        rt.frame(0.0);
        assert_eq!(rt.state.prefs.theme, Theme::Light);

        rt.key(KeyEvent { key: Key::Text("3".to_owned()), mods: Mods::default() });
        rt.frame(0.0);
        assert_eq!(rt.state.prefs.theme, Theme::System);
    }
}
