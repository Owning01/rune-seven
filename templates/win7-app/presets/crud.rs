//! Preset `crud`: gestion de tareas con busqueda, alta, baja y completado.
//!
//! Usa `TextInput`, `Button`, `Checkbox`, `Badge`, `Switch`, `WindowTitlebar` y `StatusBar`
//! con APIs verificadas de `rune` y `rune-kit`. Sin `unwrap` en el codigo de la app.

use rune::{App, AppSpec, Cx, El, PerfProfile, TextEdit, WindowOptions, col, oklch, row, text};
use rune_kit::{
    Badge, BadgeVariant, Button, ButtonVariant, Checkbox, ControlSize, Kit, StatusBar, Switch, TextInput,
    WindowTitlebar,
};

/// Acento del kit: hue y chroma OKLCH. `new-win7-app.ps1 -Accent` reescribe estas dos líneas.
const ACCENT_HUE: f32 = 256.0; // cobalt
const ACCENT_CHROMA: f32 = 0.172;

struct Item {
    name: String,
    done: bool,
}

struct State {
    dark: bool,
    query: TextEdit,
    items: Vec<Item>,
    next_id: u32,
    notice: String,
}

impl Default for State {
    fn default() -> Self {
        Self {
            dark: false,
            query: TextEdit::default(),
            items: vec![
                Item { name: "Copiar la plantilla".to_owned(), done: true },
                Item { name: "Compilar con dev-win7.ps1".to_owned(), done: false },
                Item { name: "Auditar con ship-win7.ps1".to_owned(), done: false },
            ],
            next_id: 3,
            notice: "Listo".to_owned(),
        }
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

fn view(s: &State, _: &mut Cx<State>) -> El {
    let k = kit(s.dark);
    let c = &k.c;

    let bar = WindowTitlebar::new("Mi App Win7")
        .subtitle("Inventario · Win7 SP1")
        .badge("v0.1")
        .build_for::<State>(&k);

    let search = TextInput::new(&s.query)
        .placeholder("Buscar tareas...")
        .label("Buscar tareas")
        .on_edit(|st: &mut State| &mut st.query)
        .on_change(|st: &mut State, _| st.notice = "Busqueda actualizada".to_owned())
        .width(None)
        .build(&k)
        .key("search");

    let add = Button::new("Agregar")
        .control_size(ControlSize::Small)
        .variant(ButtonVariant::Submit)
        .on_press(|st: &mut State| {
            st.next_id += 1;
            st.items.push(Item { name: format!("Tarea nueva {}", st.next_id), done: false });
            st.notice = "Tarea agregada".to_owned();
        })
        .build(&k)
        .key("add");

    let query = s.query.text.to_lowercase();
    let mut list = col().key("list").gap(4.0);
    for (index, item) in s.items.iter().enumerate() {
        if !item.name.to_lowercase().contains(&query) {
            continue;
        }
        let check = Checkbox::new(item.done)
            .label(item.name.clone())
            .hide_label()
            .on_toggle(move |st: &mut State| {
                if let Some(it) = st.items.get_mut(index) {
                    it.done = !it.done;
                }
            })
            .build(&k)
            .key(format!("toggle-{index}"));
        let del = Button::new("Eliminar")
            .control_size(ControlSize::Mini)
            .variant(ButtonVariant::Neutral)
            .on_press(move |st: &mut State| {
                if index < st.items.len() {
                    st.items.remove(index);
                    st.notice = "Tarea eliminada".to_owned();
                }
            })
            .build(&k)
            .key(format!("del-{index}"));
        list = list.child(
            row().key(format!("row-{index}")).h(34.0).px(10.0).gap(10.0).center_y()
                .radius(k.radius.sm)
                .fill(c.layer_01)
                .child(check)
                .child(text(item.name.clone()).font(k.ty.body).color(c.text_base).grow(1.0))
                .child(del),
        );
    }

    let pending = s.items.iter().filter(|it| !it.done).count();
    let counter = row().key("counter").gap(8.0).center_y()
        .child(text(format!("{} pendientes", pending)).key("count").font(k.ty.ui).color(c.text_base))
        .child(Badge::new(s.items.len().to_string()).variant(BadgeVariant::Accent).build(&k).key("count-badge"));

    let dark = Switch::new(s.dark)
        .label("Modo oscuro")
        .on_toggle(|st: &mut State| st.dark = !st.dark)
        .build(&k)
        .key("dark");

    let status = StatusBar::new()
        .left(s.notice.clone())
        .badge("Local", k.c.success)
        .right(format!("{} de {} tareas", s.items.len() - pending, s.items.len()))
        .build(&k)
        .key("status-bar");

    col().key("root").w_full().h_full().padding(16.0).gap(10.0).fill(c.page)
        .child(bar)
        .child(row().key("toolbar").gap(10.0).center_y().child(search.grow(1.0)).child(add))
        .child(counter)
        .child(list)
        .child(dark)
        .child(status)
}

fn main() {
    App::new(AppSpec::new("Mi App Win7", (680.0, 480.0), State::default, view))
        .window_options(WindowOptions { borderless: true, ..Default::default() })
        .perf_profile(PerfProfile::Balanced)
        .run();
}

#[cfg(test)]
mod tests {
    use rune::{Env, Runtime};

    use super::*;

    fn runtime() -> Runtime<State> {
        let mut rt = Runtime::new(State::default(), view, (680.0, 480.0), Env::new(false, 1.0));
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
    fn la_gestion_tiene_busqueda_lista_y_estado() {
        let rt = runtime();
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key));
        for key in [
            "win-titlebar", "search", "add", "toolbar", "count", "count-badge",
            "list", "row-0", "toggle-0", "del-0", "dark", "status-bar", "root",
        ] {
            assert!(at(key).is_some(), "falta {key}");
        }
        assert_eq!(at("status-bar").map(|e| e.role), Some("status"));
        assert_eq!(rt.state.items.len(), 3);
    }

    #[test]
    fn agregar_eliminar_y_completar_actualizan_el_estado() {
        let mut rt = runtime();
        tap(&mut rt, "add");
        assert_eq!(rt.state.items.len(), 4);
        let was_done = rt.state.items[0].done;
        tap(&mut rt, "toggle-0");
        assert_ne!(rt.state.items[0].done, was_done);
        tap(&mut rt, "del-0");
        assert_eq!(rt.state.items.len(), 3);
        assert_eq!(rt.state.notice, "Tarea eliminada");
    }
}
