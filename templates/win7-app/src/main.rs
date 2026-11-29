//! Plantilla base de una app Rune para Windows 7 SP1 y equipos viejos.
//!
//! Trae lo mínimo que ya se ve bien en 96 DPI, sin dependencias extra:
//! - `Kit::win7` + `WindowTitlebar` en una ventana borderless (arrastre, minimizar,
//!   maximizar y cerrar los pone el componente).
//! - Dos `StatCard`, contador, filtro, lista con `Checkbox`, `Switch` de tema y `StatusBar`.
//! - Teclado: `+`/`-` mueven el contador, `1`..`3` cambian el filtro, `Ctrl+D` el tema.
//! - `--snap salida.png` renderiza sin ventana ni GPU (modo agentes y CI).
//!
//! Ciclo completo desde la raíz del repo:
//! ```text
//! .\scripts\new-win7-app.ps1 -Name mi-app-win7
//! .\scripts\dev-win7.ps1  -Package mi-app-win7 -Snap snap\mi-app-win7.png
//! .\scripts\ship-win7.ps1 -Package mi-app-win7 -Zip
//! ```

use rune::{
    App, AppSpec, Cx, El, Key, KeyEvent, PerfProfile, Tx, WindowOptions, col, oklch, row, text,
};
use rune_kit::{
    Badge, BadgeVariant, Button, ButtonVariant, Checkbox, ControlSize, Kit, SegmentedControl,
    StatCard, StatusBar, Switch, WindowTitlebar,
};

const WINDOW: (f32, f32) = (720.0, 520.0);

/// Acento del kit: hue y chroma OKLCH. `new-win7-app.ps1 -Accent` reescribe estas dos líneas.
const ACCENT_HUE: f32 = 256.0; // cobalt
const ACCENT_CHROMA: f32 = 0.172;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum Filter {
    #[default]
    Todas,
    Activas,
    Hechas,
}

impl Filter {
    fn from_index(index: usize) -> Self {
        match index {
            1 => Self::Activas,
            2 => Self::Hechas,
            _ => Self::Todas,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Todas => "Todas",
            Self::Activas => "Activas",
            Self::Hechas => "Hechas",
        }
    }

    fn shows(self, done: bool) -> bool {
        match self {
            Self::Todas => true,
            Self::Activas => !done,
            Self::Hechas => done,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum Speed {
    Full,
    #[default]
    Balanceado,
    Retro,
}

impl Speed {
    fn index(self) -> usize {
        match self {
            Self::Full => 0,
            Self::Balanceado => 1,
            Self::Retro => 2,
        }
    }

    fn from_index(index: usize) -> Self {
        match index {
            0 => Self::Full,
            2 => Self::Retro,
            _ => Self::Balanceado,
        }
    }
}

struct Task {
    name: &'static str,
    done: bool,
}

struct State {
    dark: bool,
    counter: u32,
    filter: Filter,
    speed: Speed,
    tasks: Vec<Task>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            dark: false,
            counter: 0,
            filter: Filter::Todas,
            speed: Speed::Balanceado,
            tasks: vec![
                Task { name: "Copiar la plantilla", done: true },
                Task { name: "Compilar con dev-win7.ps1", done: false },
                Task { name: "Auditar con ship-win7.ps1", done: false },
                Task { name: "Probar en Windows 7 SP1", done: false },
            ],
        }
    }
}

impl State {
    fn done(&self) -> usize {
        self.tasks.iter().filter(|task| task.done).count()
    }
}

/// `Kit::win7` con el acento de `ACCENT_HUE` y `ACCENT_CHROMA`.
///
/// La luminosidad OKLCH no se escribe a mano: se resuelve con la misma regla del preset
/// (WCAG AA, 5.2:1 con la tinta del modo claro y 4.6:1 con la del oscuro). Cambiar de acento
/// nunca rompe el contraste de un botón, un switch, un foco ni un enlace.
fn kit(dark: bool) -> Kit {
    let mut k = Kit::win7(dark);
    let ink = k.c.text_contrast;
    let target = if dark { 4.6 } else { 5.2 };
    let passes = |l: f32| {
        let sampled = oklch(l, ACCENT_CHROMA, ACCENT_HUE).luminance();
        let (a, b) = (ink.luminance(), sampled);
        (a.max(b) + 0.05) / (a.min(b) + 0.05) >= target
    };
    // Claro: la luminosidad más alta que todavía pasa. Oscuro: la más baja que pasa.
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

/// Atajos de la ventana. `AppSpec::on_key` los recibe cuando ningún control tomó la tecla.
fn on_key(s: &mut State, ev: &KeyEvent, _: &mut Tx) -> bool {
    // En Windows, Ctrl+letra llega como `Key::Command`.
    if let Key::Command('d') = ev.key {
        s.dark = !s.dark;
        return true;
    }
    if ev.mods.cmd {
        return false;
    }
    match &ev.key {
        Key::Text(t) if t == "+" || t == "=" => {
            s.counter = s.counter.saturating_add(1);
            true
        }
        Key::Text(t) if t == "-" || t == "_" => {
            s.counter = s.counter.saturating_sub(1);
            true
        }
        Key::Text(t) if matches!(t.as_str(), "1" | "2" | "3") => match t.parse::<usize>() {
            Ok(n) => {
                s.filter = Filter::from_index(n.saturating_sub(1));
                true
            }
            Err(_) => false,
        },
        Key::Escape => {
            s.filter = Filter::Todas;
            true
        }
        _ => false,
    }
}

fn view(s: &State, _: &mut Cx<State>) -> El {
    let k = kit(s.dark);
    let c = &k.c;

    let speed = SegmentedControl::new(
        &["Full", "Balanceado", "Retro"],
        Some(s.speed.index()),
    )
    .fit()
    .label("Perfil de animación")
    .on_pick(|st: &mut State, index, _| st.speed = Speed::from_index(index))
    .build(&k);
    let bar = WindowTitlebar::new("Mi App Win7")
        .subtitle("Win7 SP1 · CPU + GDI")
        .badge("v0.1")
        .trailing(speed)
        .build_for::<State>(&k);

    let kpis = row().key("kpis").gap(10.0)
        .child(
            StatCard::new("Contador", s.counter.to_string())
                .subtitle("teclas + y −")
                .build(&k)
                .key("stat-counter"),
        )
        .child(
            StatCard::new("Tareas hechas", format!("{} de {}", s.done(), s.tasks.len()))
                .subtitle(format!("filtro: {}", s.filter.label()))
                .build(&k)
                .key("stat-done"),
        );

    let step = |key: &'static str, label: &'static str, delta: i32| {
        Button::new(label)
            .control_size(ControlSize::Mini)
            .variant(ButtonVariant::Neutral)
            .on_press(move |st: &mut State| {
                st.counter = if delta > 0 {
                    st.counter.saturating_add(1)
                } else {
                    st.counter.saturating_sub(1)
                };
            })
            .build(&k)
            .key(key)
    };
    let counter = row().key("counter").gap(8.0).center_y()
        .child(step("dec", "−", -1))
        .child(text(format!("Contador {}", s.counter)).key("count").font(k.ty.ui).color(c.text_base))
        .child(step("inc", "+", 1))
        .child(
            Badge::new(s.counter.to_string())
                .variant(BadgeVariant::Accent)
                .build(&k)
                .key("count-badge"),
        );

    let chip = |key: &'static str, filter: Filter| {
        Button::new(filter.label())
            .control_size(ControlSize::Mini)
            .variant(if s.filter == filter { ButtonVariant::Submit } else { ButtonVariant::Neutral })
            .on_press(move |st: &mut State| st.filter = filter)
            .build(&k)
            .key(key)
    };
    let filters = row().key("filters").gap(6.0)
        .child(chip("filter-todas", Filter::Todas))
        .child(chip("filter-activas", Filter::Activas))
        .child(chip("filter-hechas", Filter::Hechas));

    let visible: Vec<(usize, &Task)> = s
        .tasks
        .iter()
        .enumerate()
        .filter(|(_, task)| s.filter.shows(task.done))
        .collect();
    let mut list = col().key("list").gap(4.0);
    for (index, task) in &visible {
        let index = *index;
        let check = Checkbox::new(task.done)
            .label(task.name)
            .hide_label()
            .on_toggle(move |st: &mut State| {
                if let Some(task) = st.tasks.get_mut(index) {
                    task.done = !task.done;
                }
            })
            .build(&k)
            .key(format!("toggle-{index}"));
        list = list.child(
            row().key(format!("row-{index}")).h(32.0).px(10.0).gap(10.0).center_y()
                .radius(k.radius.sm)
                .fill(c.layer_01)
                .child(check)
                .child(text(task.name).font(k.ty.body).color(c.text_base)),
        );
    }
    if visible.is_empty() {
        list = list.child(
            text(format!("Nada con el filtro «{}»", s.filter.label()))
                .key("list-empty")
                .font(k.ty.ui)
                .color(c.text_muted)
                .py(8.0),
        );
    }

    let dark = Switch::new(s.dark)
        .label("Modo oscuro")
        .on_toggle(|st: &mut State| st.dark = !st.dark)
        .build(&k)
        .key("dark");

    let status = StatusBar::new()
        .left(format!(
            "Filtro: {} · {} de {} tareas hechas",
            s.filter.label(),
            s.done(),
            s.tasks.len()
        ))
        .badge(if s.dark { "Oscuro" } else { "Claro" }, c.success)
        .right("Ctrl+D tema · 1-3 filtro · +/− contador")
        .build(&k)
        .key("status-bar");

    col().key("root").w_full().h_full().padding(16.0).gap(10.0).fill(c.page)
        .child(bar)
        .child(kpis)
        .child(counter)
        .child(text("Filtro rápido").font(k.ty.ui_medium).color(c.text_muted))
        .child(filters)
        .child(list.grow(1.0).shrink().min_h(0.0))
        .child(dark)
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

    fn press(rt: &mut Runtime<State>, key: Key, mods: Mods) {
        rt.key(KeyEvent { key, mods });
        rt.frame(0.0);
    }

    #[test]
    fn la_ventana_tiene_barra_kpis_lista_y_estado() {
        let rt = runtime();
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key));
        for key in [
            "root", "win-titlebar", "win-min", "win-max", "win-close", "kpis", "stat-counter",
            "stat-done", "counter", "count", "filters", "filter-todas", "list", "toggle-0",
            "dark", "status-bar",
        ] {
            assert!(at(key).is_some(), "falta {key}");
        }
        assert_eq!(at("win-titlebar").map(|e| e.role), Some("toolbar"));
        assert_eq!(at("status-bar").map(|e| e.role), Some("status"));
        assert_eq!(at("stat-done").map(|e| e.role), Some("group"));
        assert!(els.iter().any(|e| e.text.as_deref() == Some("Mi App Win7")));
        assert!(els.iter().any(|e| e.text.as_deref() == Some("Win7 SP1 · CPU + GDI")));
        assert_eq!(at("count").and_then(|e| e.text.as_deref()), Some("Contador 0"));
    }

    #[test]
    fn los_taps_mueven_el_contador_el_filtro_y_el_tema() {
        let mut rt = runtime();
        tap(&mut rt, "inc");
        tap(&mut rt, "inc");
        assert_eq!(rt.state.counter, 2);
        tap(&mut rt, "dec");
        assert_eq!(rt.state.counter, 1);

        tap(&mut rt, "filter-hechas");
        assert_eq!(rt.state.filter, Filter::Hechas);
        // Solo la tarea hecha queda montada: sus claves son las del índice original.
        assert!(rt.presented("toggle-0").is_some());
        assert!(rt.presented("toggle-1").is_none());

        let was_done = rt.state.tasks[0].done;
        tap(&mut rt, "toggle-0");
        assert_ne!(rt.state.tasks[0].done, was_done);

        assert!(!rt.state.dark);
        tap(&mut rt, "dark");
        assert!(rt.state.dark);
        let bar = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("status-bar"));
        assert!(bar.is_some_and(|e| e.label.as_deref() == Some("Filtro: Hechas · 0 de 4 tareas hechas")));
    }

    #[test]
    fn el_teclado_mueve_contador_filtro_y_tema() {
        let mut rt = runtime();
        rt.on_key = Some(on_key);

        press(&mut rt, Key::Text("+".to_owned()), Mods::default());
        assert_eq!(rt.state.counter, 1);
        press(&mut rt, Key::Text("-".to_owned()), Mods::default());
        assert_eq!(rt.state.counter, 0);

        press(&mut rt, Key::Text("2".to_owned()), Mods::default());
        assert_eq!(rt.state.filter, Filter::Activas);
        press(&mut rt, Key::Escape, Mods::default());
        assert_eq!(rt.state.filter, Filter::Todas);

        press(&mut rt, Key::Command('d'), Mods { cmd: true, ..Mods::default() });
        assert!(rt.state.dark, "Ctrl+D prende el tema oscuro");
    }

    #[test]
    fn el_acento_carga_la_tinta_del_modo_en_wcag_aa() {
        for dark in [false, true] {
            let k = kit(dark);
            let (ink, accent) = (k.c.text_contrast.luminance(), k.c.bg_accent.luminance());
            let ratio = (ink.max(accent) + 0.05) / (ink.min(accent) + 0.05);
            assert!(ratio >= 4.5, "dark={dark}: la tinta del acento queda en {ratio:.2}:1");
            assert_eq!(k.c.bg_accent, k.c.border_focus, "el foco sigue al acento");
        }
        assert_ne!(kit(false).c.bg_accent, kit(true).c.bg_accent);
    }
}
