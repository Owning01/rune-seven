//! Wizard: chrome de varios pasos con un stepper y botones Atras / Siguiente / Cancelar.
//!
//!     Wizard::new(&s.wizard)
//!         .title("Nuevo contacto")
//!         .subtitle("Completa los datos")
//!         .content(text("Paso 1").build(&kit))
//!         .build(&kit);
//!
//! El componente no guarda el contenido: recibe el El del paso y el estado. La app decide
//! que mostrar en cada paso. Sin host, el wizard dibuja los botones; con el, los botones y
//! Alt+Izquierda / Alt+Derecha mueven el estado.

use std::rc::Rc;

use rune::{El, Key, KeyEvent, Tx, col, el, row, text};

use crate::{Button, ButtonVariant, Kit, StepIndicator, StepState, Stepper};

type Bind = Box<dyn FnOnce(El) -> El>;

/// Estado del asistente. El contenido y los pasos los elige la app.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WizardState {
    pub step: usize,
    pub steps: usize,
    pub can_back: bool,
    pub can_next: bool,
    pub next_label: String,
}

impl WizardState {
    pub fn new(steps: usize) -> Self {
        Self { step: 0, steps, can_back: false, can_next: true, next_label: "Siguiente".into() }
    }
    /// El ultimo paso no muestra Siguiente sino Finalizar.
    pub fn is_last(&self) -> bool {
        // saturating: un step absurdo no debe desbordar en debug.
        self.steps == 0 || self.step.saturating_add(1) >= self.steps
    }
    /// La palabra del boton principal.
    pub fn action_label(&self) -> &str {
        if self.is_last() {
            "Finalizar"
        } else {
            &self.next_label
        }
    }
    /// Retrocede si el estado lo permite. Devuelve true cuando cambia el paso.
    pub fn back(&mut self) -> bool {
        if self.can_back && self.step > 0 {
            self.step -= 1;
            true
        } else {
            false
        }
    }
    /// Avanza si el estado lo permite. Devuelve true cuando cambia el paso.
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> bool {
        if self.can_next && !self.is_last() {
            self.step += 1;
            true
        } else {
            false
        }
    }
}

/// Chrome del asistente, centrado en la ventana.
pub struct Wizard<'a> {
    state: &'a WizardState,
    title: Option<String>,
    subtitle: Option<String>,
    content: Option<El>,
    back: Vec<Bind>,
    next: Vec<Bind>,
    cancel: Vec<Bind>,
    keys: Vec<Bind>,
    width: f32,
}

impl<'a> Wizard<'a> {
    pub fn new(state: &'a WizardState) -> Self {
        Self {
            state,
            title: None,
            subtitle: None,
            content: None,
            back: Vec::new(),
            next: Vec::new(),
            cancel: Vec::new(),
            keys: Vec::new(),
            width: 560.0,
        }
    }
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }
    pub fn subtitle(mut self, subtitle: impl Into<String>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }
    /// El contenido del paso actual. El wizard no lo guarda ni lo interpreta.
    pub fn content(mut self, content: El) -> Self {
        self.content = Some(content);
        self
    }
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// Conecta los botones y Alt+Izquierda / Alt+Derecha con el estado de la app.
    pub fn host<S: 'static>(
        mut self,
        access: impl for<'b> Fn(&'b mut S) -> &'b mut WizardState + 'static,
        on_back: impl Fn(&mut S) + 'static,
        on_next: impl Fn(&mut S, bool) + 'static,
        on_cancel: impl Fn(&mut S) + 'static,
    ) -> Self {
        let access = Rc::new(access);
        let on_back = Rc::new(on_back);
        let on_next = Rc::new(on_next);
        let on_cancel = Rc::new(on_cancel);

        let back_access = access.clone();
        let back_call = on_back.clone();
        self.back.push(Box::new(move |e| {
            let (access, call) = (back_access.clone(), back_call.clone());
            e.on_press(move |s: &mut S| {
                let moved = access(s).back();
                if moved {
                    call(s);
                }
            })
        }));
        let next_access = access.clone();
        let next_call = on_next.clone();
        self.next.push(Box::new(move |e| {
            let (access, call) = (next_access.clone(), next_call.clone());
            e.on_press(move |s: &mut S| {
                let finish = access(s).is_last();
                if finish {
                    if access(s).can_next {
                        call(s, true);
                    }
                } else if access(s).next() {
                    call(s, false);
                }
            })
        }));
        let cancel_call = on_cancel.clone();
        self.cancel.push(Box::new(move |e| {
            let call = cancel_call.clone();
            e.on_press(move |s: &mut S| call(s))
        }));

        let key_access = access;
        let key_back = on_back;
        let key_next = on_next;
        self.keys.push(Box::new(move |e| {
            let (access, back, next) = (key_access.clone(), key_back.clone(), key_next.clone());
            e.on_key(move |s: &mut S, ev: &KeyEvent, _: &mut Tx| {
                if !ev.mods.alt {
                    return false;
                }
                match &ev.key {
                    Key::Left => {
                        if access(s).back() {
                            back(s);
                            true
                        } else {
                            false
                        }
                    }
                    Key::Right => {
                        if access(s).is_last() {
                            if access(s).can_next {
                                next(s, true);
                                true
                            } else {
                                false
                            }
                        } else if access(s).next() {
                            next(s, false);
                            true
                        } else {
                            false
                        }
                    }
                    _ => false,
                }
            })
        }));
        self
    }

    /// El overlay con el wizard, listo para montar como capa de crate::root.
    pub fn build(self, k: &Kit) -> El {
        let c = &k.c;
        let state = self.state;
        let current = state.step.min(state.steps.saturating_sub(1));

        let mut steps = Stepper::new();
        for i in 0..state.steps {
            let flag = if i < current {
                StepState::Completed
            } else if i == current {
                StepState::Active
            } else {
                StepState::Pending
            };
            steps = steps.step(StepIndicator::new(format!("Paso {}", i + 1)).state(flag));
        }
        let bar = steps.build(k);
        let mut marks = row().key("wizard-step-keys").a11y_hidden();
        for i in 0..state.steps {
            let word = if i < current {
                "completed"
            } else if i == current {
                "current"
            } else {
                "pending"
            };
            marks = marks.child(
                el()
                    .key(format!("wizard-step-{i}"))
                    .size(0.0, 0.0)
                    .label(format!("Step {} of {}: Paso {}, {}", i + 1, state.steps, i + 1, word))
                    .a11y_hidden(),
            );
        }

        let mut heading = col().key("wizard-heading").w_full().gap(4.0);
        if let Some(title) = &self.title {
            heading = heading.child(text(title.clone()).font(k.ty.ui_medium).color(c.text_base));
        }
        if let Some(subtitle) = &self.subtitle {
            heading = heading.child(text(subtitle.clone()).font(k.ty.caption()).color(c.text_muted));
        }

        let body = row()
            .key("wizard-content")
            .w_full()
            .grow(1.0)
            .px(24.0)
            .py(16.0)
            .items_start()
            .children(self.content);

        let mut back = Button::new("Atrás")
            .variant(ButtonVariant::Ghost)
            .disabled(!state.can_back || current == 0)
            .build(k)
            .key("wizard-back");
        if state.can_back && current > 0 {
            for bind in self.back {
                back = bind(back);
            }
        }
        let mut next = Button::new(state.action_label())
            .variant(ButtonVariant::Accent)
            .disabled(!state.can_next)
            .build(k)
            .key("wizard-next");
        if state.can_next {
            for bind in self.next {
                next = bind(next);
            }
        }
        let mut cancel = Button::new("Cancelar")
            .variant(ButtonVariant::Ghost)
            .build(k)
            .key("wizard-cancel");
        for bind in self.cancel {
            cancel = bind(cancel);
        }
        let footer = row()
            .key("wizard-footer")
            .w_full()
            .px(20.0)
            .py(14.0)
            .gap(8.0)
            .center_y()
            .child(cancel)
            .child(el().grow(1.0).a11y_hidden())
            .child(back)
            .child(next);

        let mut panel = col()
            .key("wizard")
            .role("dialog")
            .label(self.title.clone().unwrap_or_else(|| "Asistente".to_owned()))
            .w(self.width.max(320.0))
            .h(520.0)
            .radius(k.radius.lg)
            .fill(c.layer_01)
            .child(row().key("wizard-steps").w_full().px(20.0).py(18.0).child(bar).child(marks))
            .child(el().key("wizard-divider").h(1.0).w_full().fill(c.border_weak))
            .child(row().key("wizard-head").w_full().px(24.0).pt(18.0).pb(6.0).child(heading))
            .child(body)
            .child(el().key("wizard-divider-bottom").h(1.0).w_full().fill(c.border_weak))
            .child(footer);
        if k.sheen {
            panel = panel.border(1.0, c.border_weak);
        }
        let panel = k.elevate(panel, &k.elevation.floating);
        let mut overlay = el()
            .key("wizard-layer")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .padding(20.0)
            .center()
            .child(panel)
            .focusable(true);
        for bind in self.keys {
            overlay = bind(overlay);
        }
        overlay
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Cx, Env, KeyEvent, Mods, Runtime, text as plain_text};

    #[derive(Default)]
    struct App {
        wizard: WizardState,
        moves: Vec<&'static str>,
    }

    fn state(step: usize, can_back: bool, can_next: bool) -> WizardState {
        WizardState { step, steps: 3, can_back, can_next, next_label: "Siguiente".into() }
    }

    fn view(s: &App, _: &mut Cx<App>) -> El {
        let k = Kit::win7(false);
        crate::root(
            Wizard::new(&s.wizard)
                .title("Nuevo contacto")
                .subtitle("Paso uno de tres")
                .content(plain_text("Escribe el nombre").key("step-body"))
                .build(&k),
            [],
        )
    }

    fn runtime(wizard: WizardState) -> Runtime<App> {
        let mut rt = Runtime::new(App { wizard, moves: Vec::new() }, view, (800.0, 600.0), Env::new(false, 1.0));
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        rt
    }

    #[test]
    fn state_moves_only_when_allowed() {
        let mut s = state(0, false, true);
        assert!(!s.back(), "sin atras no retrocede");
        assert!(s.next());
        assert_eq!(s.step, 1);
        s.can_back = true;
        assert!(s.back());
        assert_eq!(s.step, 0);
        s.step = 2;
        assert_eq!(s.action_label(), "Finalizar");
        assert!(!s.next(), "el ultimo paso no avanza");
        s.can_next = false;
        s.step = 0;
        assert!(!s.next(), "can_next=false bloquea");
    }

    #[test]
    fn last_step_shows_finish_and_the_stepper_marks_the_current_step() {
        let rt = runtime(state(2, true, true));
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key));
        assert!(els.iter().any(|e| e.text.as_deref() == Some("Finalizar")), "el botón dice Finalizar");
        for i in 0..3 {
            assert!(at(&format!("wizard-step-{i}")).is_some(), "falta wizard-step-{i}");
        }
        let current = at("wizard-step-2").unwrap_or_else(|| panic!("sin paso actual"));
        assert!(current.label.as_deref().is_some_and(|l| l.contains("current")), "el stepper debe marcar el paso: {:?}", current.label);
        let done = at("wizard-step-0").unwrap_or_else(|| panic!("sin paso 0"));
        assert!(done.label.as_deref().is_some_and(|l| l.contains("completed")));
        assert!(at("wizard-back").is_some());
        assert!(at("wizard-cancel").is_some());
        assert!(at("wizard").is_some());
    }

    #[test]
    fn disabled_next_never_fires() {
        fn hosted(s: &App, _: &mut Cx<App>) -> El {
            let k = Kit::win7(false);
            let wizard = Wizard::new(&s.wizard)
                .title("Nuevo contacto")
                .content(plain_text("Paso"))
                .host(
                    |s: &mut App| &mut s.wizard,
                    |s: &mut App| s.moves.push("back"),
                    |s: &mut App, finish| s.moves.push(if finish { "finish" } else { "next" }),
                    |s: &mut App| s.moves.push("cancel"),
                )
                .build(&k);
            crate::root(wizard, [])
        }
        let mut rt = Runtime::new(App { wizard: state(0, false, false), moves: Vec::new() }, hosted, (800.0, 600.0), Env::new(false, 1.0));
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        let next = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("wizard-next")).unwrap_or_else(|| panic!("sin boton"));
        assert!(!next.focusable, "un boton deshabilitado sale del tab order");
        let (x, y) = rt.find("wizard-next").unwrap_or_else(|| panic!("sin posicion"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        assert!(rt.state.moves.is_empty(), "el boton deshabilitado no dispara: {:?}", rt.state.moves);
        assert_eq!(rt.state.wizard.step, 0);
    }

    #[test]
    fn enabled_buttons_and_alt_keys_move_the_state() {
        fn hosted(s: &App, _: &mut Cx<App>) -> El {
            let k = Kit::win7(false);
            let wizard = Wizard::new(&s.wizard)
                .title("Nuevo contacto")
                .content(plain_text("Paso"))
                .host(
                    |s: &mut App| &mut s.wizard,
                    |s: &mut App| s.moves.push("back"),
                    |s: &mut App, finish| s.moves.push(if finish { "finish" } else { "next" }),
                    |s: &mut App| s.moves.push("cancel"),
                )
                .build(&k);
            crate::root(wizard, [])
        }
        let mut rt = Runtime::new(App { wizard: state(1, true, true), moves: Vec::new() }, hosted, (800.0, 600.0), Env::new(false, 1.0));
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        let tap = |rt: &mut Runtime<App>, key: &str| {
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("sin {key}"));
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.0);
        };
        tap(&mut rt, "wizard-next");
        assert_eq!(rt.state.wizard.step, 2);
        assert_eq!(rt.state.moves.last(), Some(&"next"));
        tap(&mut rt, "wizard-next");
        assert_eq!(rt.state.wizard.step, 2, "Finalizar no cambia el paso");
        assert_eq!(rt.state.moves.last(), Some(&"finish"));
        tap(&mut rt, "wizard-back");
        assert_eq!(rt.state.wizard.step, 1);
        assert_eq!(rt.state.moves.last(), Some(&"back"));
        tap(&mut rt, "wizard-cancel");
        assert_eq!(rt.state.moves.last(), Some(&"cancel"));

        rt.key(KeyEvent { key: Key::Tab, mods: Mods::default() });
        rt.frame(0.0);
        rt.key(KeyEvent { key: Key::Right, mods: Mods { alt: true, ..Mods::default() } });
        rt.frame(0.0);
        assert_eq!(rt.state.wizard.step, 2, "Alt+Derecha avanza");
        rt.key(KeyEvent { key: Key::Left, mods: Mods { alt: true, ..Mods::default() } });
        rt.frame(0.0);
        assert_eq!(rt.state.wizard.step, 1, "Alt+Izquierda retrocede");
    }

    #[test]
    fn wizard_fits_and_builds_with_the_modern_kit() {
        let rt = runtime(state(0, false, true));
        let els = rt.elements();
        let panel = els.iter().find(|e| e.key.as_deref() == Some("wizard")).unwrap_or_else(|| panic!("sin wizard"));
        assert!((panel.rect[2] - 560.0).abs() < 2.0, "ancho del wizard: {:?}", panel.rect);
        assert!(panel.rect[1] >= 0.0 && panel.rect[1] + panel.rect[3] <= 600.0, "el panel cabe: {:?}", panel.rect);
        for dark in [false, true] {
            let k = Kit::modern(dark);
            let _flat = Wizard::new(&state(0, false, true)).build(&k);
            assert!(!k.sheen, "el kit moderno no lleva sheen");
        }
    }
}
