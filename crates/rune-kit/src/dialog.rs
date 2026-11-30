//! Modal surface; focus, dismissal and background inertness belong to Rune.
use crate::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, shadows};
use rune::{Color, El, TextStyle, Tx, col, el, row, text};

/// A footer action, in the order the dialog adds them.
struct Action {
    label: String,
    primary: bool,
    press: Box<dyn FnOnce(El) -> El>,
}

pub struct Dialog {
    key: String,
    title: String,
    description: Option<String>,
    body: Vec<El>,
    actions: Vec<Action>,
    open: bool,
    outside: bool,
    width: f32,
    fit: bool,
    danger: bool,
    close: Option<Box<dyn FnOnce(El) -> El>>,
    button: Option<Box<dyn FnOnce(El) -> El>>,
}

/// WCAG contrast between two colours, by relative luminance.
fn contrast(a: Color, b: Color) -> f32 {
    let (x, y) = (a.luminance(), b.luminance());
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

impl Dialog {
    pub fn new(key: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            title: title.into(),
            description: None,
            body: Vec::new(),
            actions: Vec::new(),
            open: false,
            outside: true,
            width: 480.0,
            fit: false,
            danger: false,
            close: None,
            button: None,
        }
    }
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }
    pub fn child(mut self, body: El) -> Self {
        self.body.push(body);
        self
    }
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }
    /// Sizes the panel to its header, body and footer instead of the standard 368 point
    /// height, for short dialogs such as a confirmation. Content taller than the window isn't
    /// scrolled, so put a scroll view in the body if it can grow.
    pub fn fit(mut self) -> Self {
        self.fit = true;
        self
    }
    pub fn click_outside(mut self, close: bool) -> Self {
        self.outside = close;
        self
    }
    /// The dialog acts on something it can destroy: the panel keeps a red edge and the primary
    /// action reads as the destructive one ("Delete", "Discard"). Use the same words for the
    /// action, so the panel and its button agree.
    pub fn danger(mut self, danger: bool) -> Self {
        self.danger = danger;
        self
    }
    /// A primary action in the footer, to the right: "Save", "Delete". The footer appears with
    /// the first action added, 16 points in from the panel's edges and under the body, which
    /// then grows or scrolls above it.
    pub fn action<S: 'static>(mut self, label: impl Into<String>, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.actions.push(Action { label: label.into(), primary: true, press: Box::new(move |e| e.on_press_tx(f)) });
        self
    }
    /// A secondary action in the footer, left of the primaries: "Cancel", "Keep".
    pub fn secondary<S: 'static>(mut self, label: impl Into<String>, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.actions.push(Action { label: label.into(), primary: false, press: Box::new(move |e| e.on_press_tx(f)) });
        self
    }
    pub fn on_close<S: 'static>(mut self, f: impl Fn(&mut S) + Clone + 'static) -> Self {
        let button = f.clone();
        self.button = Some(Box::new(move |e| e.on_press(button)));
        // The policy is applied at build time, regardless of builder call order.
        self.close = Some(Box::new(move |e| e.modal(true, f)));
        self
    }

    pub fn build(self, k: &Kit, layer: &mut Vec<El>) {
        if !self.open {
            return;
        }
        let Some(close) = self.close else {
            return;
        };
        let c = &k.c;
        let mut dismiss = IconButton::new(k.glyph.close)
            .variant(IconButtonVariant::Ghost)
            .control_size(ControlSize::Regular)
            .label("Close")
            .build(k)
            .key("close");
        if let Some(button) = self.button {
            dismiss = button(dismiss);
        }
        dismiss = dismiss.size(20.0, 20.0).mt(-2.0).mr(-2.0);
        let mut title = col().grow(1.0).gap(4.0).child(
            text(self.title.clone())
                .font(if self.description.is_some() {
                    TextStyle { size: 15.0, tracking: -0.13, ..k.ty.ui_medium }.lh(20.0)
                } else {
                    k.ty.ui_medium.lh(16.0)
                })
                .color(c.text_base),
        );
        if let Some(description) = self.description.clone() {
            title = title.child(text(description).font(k.ty.ui.lh(20.0)).color(c.text_muted));
        }
        let body = col().key("body").w_full().children(self.body);
        let (panel, body) = if self.fit { (col(), body) } else { (col().h(368.0), body.grow(1.0)) };
        let panel = panel.description(self.description.unwrap_or_default());
        // A defined edge under the elevation: a modal has to read as a surface of its own over a
        // page the scrim already dimmed, in both appearances and at 96 DPI.
        let edge = if self.danger { c.danger.border } else { c.border_strong };
        let mut panel = panel
            .key(format!("{}-dialog", self.key))
            .role("dialog")
            .label(self.title.clone())
            .w_full()
            .max_w(self.width)
            .radius(k.radius.md)
            .fill(c.layer_01)
            .border(1.0, edge)
            .child(row().key("header").w_full().padding(16.0).items_start().child(title).child(dismiss))
            .child(body);
        if !self.actions.is_empty() {
            // The rightmost primary is the sheet's default: Return presses it from anywhere in
            // the dialog, Escape only closes, as AppKit's `keyEquivalent = "\r"` does.
            let default = self.actions.iter().rposition(|a| a.primary);
            let mut footer = row().key("footer").w_full().px(16.0).pt(8.0).pb(16.0).gap(8.0).justify_end();
            for (index, action) in self.actions.into_iter().enumerate() {
                footer = footer.child(footer_action(k, &self.key, self.danger, index, action, default == Some(index)));
            }
            panel = panel.child(footer);
        }
        let panel = shadows(k, panel.token_motion(k.motion.overlay), &k.elevation.floating);
        let panel = close(panel).modal_click_outside(self.outside);
        layer.push(
            el().key(format!("{}-scrim", self.key))
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .fill(c.scrim)
                .token_motion(k.motion.overlay)
                .a11y_hidden(),
        );
        layer.push(
            el().key(format!("{}-layer", self.key))
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .padding(16.0)
                .center()
                .child(panel),
        );
    }
}

/// One footer action. A destructive primary takes the theme's danger ink on the card wherever
/// that ink reads on it, and the pair the theme does define (`danger.bg` under `danger.fg`)
/// where it does not: Windows 7 reserves `danger.fg` for ink on its solid close-button red,
/// which would otherwise be white on a white button.
fn footer_action(k: &Kit, key: &str, danger: bool, index: usize, action: Action, default: bool) -> El {
    let c = &k.c;
    let variant = match (action.primary, danger) {
        (false, _) => ButtonVariant::Ghost,
        (true, true) => ButtonVariant::Danger,
        (true, false) => ButtonVariant::Neutral,
    };
    let filled = danger && action.primary && contrast(c.danger.fg, c.bg_button_neutral) < 3.0;
    let (label, ink) = (action.label.clone(), c.danger.fg);
    let mut button = Button::new(action.label).variant(variant).control_size(ControlSize::Regular);
    if filled {
        button = button.label_with(move |font, _| text(label.clone()).font(font).color(ink));
    }
    let button = button.build(k);
    let button = if filled { button.fill(c.danger.bg) } else { button };
    let button = (action.press)(button).key(format!("{key}-action{index}"));
    // The Button draws its own two point ring on the box edge when it holds the keyboard; the
    // default flag only routes Return to it.
    if default { button.default_button() } else { button }
}

#[cfg(test)]
mod tests {
    use rune::{Cx, El, Env, Runtime, col, text};

    use super::*;

    #[derive(Default)]
    struct App {
        presses: usize,
        dark: bool,
    }

    fn view(s: &App, _: &mut Cx<App>) -> El {
        let k = Kit::win7(s.dark);
        let mut layer = Vec::new();
        Dialog::new("save", "Save changes?")
            .description("Your edits stay in this file.")
            .width(400.0)
            .danger(true)
            .open(true)
            .on_close(|s: &mut App| s.presses += 1)
            .child(text("Body").key("copy"))
            .secondary("Cancel", |s: &mut App, _| s.presses += 10)
            .action("Discard", |s: &mut App, _| s.presses += 100)
            .build(&k, &mut layer);
        crate::root(col().key("page").child(text("behind")), layer)
    }

    fn runtime(dark: bool) -> Runtime<App> {
        let mut rt = Runtime::new(App { dark, presses: 0 }, view, (800.0, 600.0), Env::new(dark, 1.0));
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        rt
    }

    #[test]
    fn a_dialog_has_a_crisp_surface_a_header_a_body_and_a_footer() {
        for dark in [false, true] {
            let rt = runtime(dark);
            let k = Kit::win7(dark);
            let els = rt.elements();
            let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key));
            let panel = at("save-dialog").unwrap_or_else(|| panic!("no panel in dark={dark}"));
            assert_eq!(panel.role, "dialog");
            assert_eq!(panel.fill, k.c.layer_01, "the modal is the kit's own surface");
            assert_eq!(panel.fill.a, 1.0, "opaque at 96 DPI, in both appearances");
            for key in ["header", "body", "footer", "copy", "close", "save-action0", "save-action1"] {
                assert!(at(key).is_some(), "missing {key} in dark={dark}");
            }
            let rect = |key: &str| at(key).unwrap_or_else(|| panic!("no {key}")).rect;
            let (panel, footer) = (panel.rect, rect("footer"));
            assert_eq!(footer[0], panel[0], "the footer spans the panel");
            assert_eq!(footer[1] + footer[3], panel[1] + panel[3], "and ends at its bottom edge");
            let (cancel, primary) = (rect("save-action0"), rect("save-action1"));
            assert_eq!(primary[0] + primary[2], panel[0] + panel[2] - 16.0, "16 points in from the edge");
            assert_eq!(primary[0] - (cancel[0] + cancel[2]), 8.0, "the pair sits 8 apart");
            assert!(rect("copy")[1] + rect("copy")[3] <= footer[1], "the body stays above the footer");
            assert_eq!(panel[0], (800.0 - panel[2]) / 2.0, "centred in its layer");
        }
    }

    #[test]
    fn a_destructive_dialog_fills_its_primary_where_the_danger_ink_needs_red() {
        let light = Kit::win7(false);
        assert!(contrast(light.c.danger.fg, light.c.bg_button_neutral) < 3.0, "this theme inks red with white");
        let (rt, k) = (runtime(false), &light);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"));
        assert_eq!(at("save-action1").fill, k.c.danger.bg, "the primary keeps the pair the ink was made for");
        assert_eq!(at("save-action0").fill.a, 0.0, "the secondary stays a ghost");

        let dark = Kit::win7(true);
        let rt = runtime(true);
        let els = rt.elements();
        let primary = els.iter().find(|e| e.key.as_deref() == Some("save-action1")).unwrap_or_else(|| panic!("no primary"));
        // `danger.fg` is white in both appearances: it reads on the dark card, but it is
        // the theme's normal text ink, so a neutral fill would paint the destructive action
        // like any other button. The dialog keeps the red pair in both appearances.
        assert!(contrast(dark.c.danger.fg, dark.c.bg_button_neutral) >= 3.0, "dark ink reads on the card");
        assert_eq!(primary.fill, dark.c.danger.bg, "and the destructive button still wears the danger fill");
    }

    fn key(rt: &mut Runtime<App>, k: rune::Key) {
        rt.key(rune::KeyEvent { key: k, mods: rune::Mods::default() });
        rt.frame(0.0);
        rt.frame(1.0 / 60.0);
    }

    #[test]
    fn return_runs_the_rightmost_primary_and_escape_only_closes() {
        let mut rt = runtime(false);
        key(&mut rt, rune::Key::Enter);
        assert_eq!(rt.state.presses, 100, "Return presses the default action, not the secondary");
        key(&mut rt, rune::Key::Escape);
        assert_eq!(rt.state.presses, 101, "Escape runs the close handler and applies nothing");
    }

    #[test]
    fn tab_stays_inside_a_modal_dialog() {
        fn behind(_: &App, _: &mut Cx<App>) -> El {
            let k = Kit::win7(false);
            let mut layer = Vec::new();
            Dialog::new("save", "Save changes?")
                .open(true)
                .on_close(|s: &mut App| s.presses += 1)
                .action("Save", |s: &mut App, _| s.presses += 100)
                .build(&k, &mut layer);
            crate::root(
                col().child(crate::Button::new("Behind").on_press(|s: &mut App| s.presses += 1000).build(&k).key("behind")),
                layer,
            )
        }
        let mut rt = Runtime::new(App::default(), behind, (800.0, 600.0), Env::new(true, 1.0));
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        let panel = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("save-dialog"))
            .unwrap_or_else(|| panic!("no dialog"))
            .path;
        let mut seen = Vec::new();
        for _ in 0..8 {
            key(&mut rt, rune::Key::Tab);
            let focused = rt.elements().into_iter().find(|e| e.focused);
            let focused = focused.unwrap_or_else(|| panic!("Tab left nothing focused inside the modal"));
            assert!(focused.path.starts_with(&panel), "Tab landed on {} outside the dialog", focused.path);
            if let Some(key) = focused.key {
                seen.push(key);
            }
        }
        assert!(!seen.iter().any(|k| k == "behind"), "the page behind never takes focus: {seen:?}");
        assert!(seen.iter().any(|k| k.starts_with("save-action")), "the actions are Tab stops: {seen:?}");
        assert_eq!(rt.state.presses, 0, "Tab chose nothing");
    }

    #[test]
    fn a_footer_action_runs_its_handler() {
        let mut rt = runtime(false);
        for (key, presses) in [("save-action1", 100), ("save-action0", 110)] {
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.0);
            assert_eq!(rt.state.presses, presses, "{key} ran");
        }
    }
}
