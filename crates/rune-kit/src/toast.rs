//! Toast and ToastRegion (`@opencode/ui` feedback/toast).

use rune::{Color, Edge, El, Icon, TextStyle, Transition, Tx, col, el, icon, row, text};

use crate::{Acts, Button, ButtonVariant, ControlSize, Kit, StateColors, over, press_over, shadows};

/// The status a toast reports. It paints the toast's leading edge, its hairline and a 30% tint
/// of the status surface in the kit's colour for that status, so a success and a failure read
/// apart at a glance and in both appearances at 96 DPI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tone {
    Info,
    Success,
    Warning,
    Danger,
}

impl Tone {
    fn colors(self, k: &Kit) -> StateColors {
        let c = &k.c;
        match self {
            Tone::Info => c.info,
            Tone::Success => c.success,
            Tone::Warning => c.warning,
            Tone::Danger => c.danger,
        }
    }
}

/// The edge a toned toast draws, in points.
const TONE_BAR: f32 = 3.0;

/// WCAG contrast between two colours, by relative luminance.
fn contrast(a: Color, b: Color) -> f32 {
    let (x, y) = (a.luminance(), b.luminance());
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// The status ink for a toned toast's edge on `backdrop`: the strongest of the status's own
/// inks, deepened until it clears 3:1, which WCAG asks of a control's edge and which a pale
/// step of the same hue loses at 96 DPI (Windows 7's danger border is 2.9:1 on its card).
fn edge_ink(k: &Kit, colors: &StateColors, backdrop: Color) -> Color {
    let mut ink = colors.icon;
    for cand in [colors.border, colors.fg] {
        if contrast(cand, backdrop) > contrast(ink, backdrop) {
            ink = cand;
        }
    }
    let deep = if k.dark { Color::WHITE } else { Color::BLACK };
    for _ in 0..8 {
        if contrast(ink, backdrop) >= 3.0 {
            break;
        }
        ink = ink.mix(deep, 0.14);
    }
    ink
}

pub struct Toast {
    title: String,
    description: Option<String>,
    icon: Option<El>,
    actions: Vec<El>,
    /// `None`: no close button. `Some(None)`: a gallery's button that does nothing, kept out of
    /// the tab order. `Some(Some(..))`: a live close.
    close: Option<Option<Acts>>,
    key: String,
    tone: Option<Tone>,
}

impl Toast {
    pub fn new(key: impl Into<String>, title: impl Into<String>) -> Toast {
        Toast {
            key: key.into(),
            title: title.into(),
            description: None,
            icon: None,
            actions: Vec::new(),
            close: None,
            tone: None,
        }
    }
    /// A neutral report ("Synced", "2 updates ready"): the kit's card, no status colour.
    pub fn info(key: impl Into<String>, title: impl Into<String>) -> Toast {
        Toast { tone: Some(Tone::Info), ..Toast::new(key, title) }
    }
    /// Something that worked ("Saved", "3 files written").
    pub fn success(key: impl Into<String>, title: impl Into<String>) -> Toast {
        Toast { tone: Some(Tone::Success), ..Toast::new(key, title) }
    }
    /// Something the app carried on through ("Offline", "Retrying").
    pub fn warning(key: impl Into<String>, title: impl Into<String>) -> Toast {
        Toast { tone: Some(Tone::Warning), ..Toast::new(key, title) }
    }
    /// Something that did not work ("Could not save", "Permission denied").
    pub fn danger(key: impl Into<String>, title: impl Into<String>) -> Toast {
        Toast { tone: Some(Tone::Danger), ..Toast::new(key, title) }
    }
    pub fn description(mut self, d: impl Into<String>) -> Self {
        self.description = Some(d.into());
        self
    }
    /// A 16 point icon in the theme's base icon colour.
    pub fn icon(mut self, k: &Kit, i: &'static Icon) -> Self {
        self.icon = Some(icon(i, 16.0).color(k.c.icon_base));
        self
    }
    /// Any 16 point leading element (coloured icons, a loader).
    pub fn lead(mut self, e: El) -> Self {
        self.icon = Some(e);
        self
    }
    /// A primary (neutral) or secondary (ghost) small action button.
    pub fn action<S: 'static>(
        mut self,
        k: &Kit,
        label: &str,
        primary: bool,
        f: impl Fn(&mut S, &mut Tx) + 'static,
    ) -> Self {
        let v = if primary { ButtonVariant::Neutral } else { ButtonVariant::Ghost };
        self.actions.push(Button::new(label).variant(v).control_size(ControlSize::Regular).on_press_tx(f).build(k));
        self
    }
    /// Shows the close button; `f` dismisses.
    pub fn on_close<S: 'static>(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        let mut a = Acts::default();
        a.press(f);
        self.close = Some(Some(a));
        self
    }
    /// Shows the close button without a handler (galleries). It is drawn but inert: not a tab
    /// stop, no hover or press paint, and nothing happens when it is pressed.
    pub fn closable(mut self) -> Self {
        self.close.get_or_insert(None);
        self
    }

    pub fn build(self, k: &Kit) -> El {
        let c = &k.c;
        let key = self.key;
        let radius = k.radius.lg;
        // The status's name and description read the title and the line under it.
        let mut content = col().key("content").grow(1.0).shrink().gap(4.0).a11y_hidden().child(
            text(self.title.clone())
                .key("title")
                .font(TextStyle { line_height: 20.0, ..k.ty.ui_medium })
                .color(c.text_base)
                .truncate(),
        );
        let described = self.description.clone().unwrap_or_default();
        if let Some(d) = self.description {
            content = content.child(text(d).key("description").font(k.ty.ui).color(c.text_muted).wrap().w_full());
        }
        let mut top = row().key("top").w_full().gap(12.0).items_start();
        if let Some(i) = self.icon {
            top = top.child(el().key("icon").size(16.0, 20.0).center().child(i).a11y_hidden());
        }
        top = top.child(content);
        if let Some(close) = self.close {
            let live = close.is_some();
            let mut b = row()
                .key("close")
                .role("button")
                .label("Close")
                .size(20.0, 20.0)
                .center()
                .radius(4.0)
                .focusable(live)
                .disabled(!live)
                .child(icon(k.glyph.close, 16.0).color(c.icon_muted));
            if live {
                b = b.focus_ring(2.0, 0.0, c.border_focus).hover(c.hover).press(press_over(c.hover, c.pressed));
            }
            top = top.child(match close {
                Some(a) => a.apply(b, true),
                None => b,
            });
        }
        let tone = self.tone.map(|t| t.colors(k));
        // Opaque at 96 DPI: the status surface stepped 30% into the card, so the value behind
        // the toast stays covered and the hairline keeps the shape.
        let fill = match tone {
            Some(a) => over(k.alpha(a.bg, 0.30), c.layer_01),
            None => c.layer_01,
        };
        let bar = tone.map(|a| edge_ink(k, &a, fill));
        let mut root = col()
            .key(key.clone())
            .role("status")
            .label(self.title)
            .description(described)
            .w(320.0)
            .padding(12.0)
            .gap(12.0)
            .radius(radius)
            .fill(fill);
        if let (Some(a), Some(bar)) = (tone, bar) {
            // Decoration: the status is already in the name and description a reader hears.
            root = root.border(1.0, a.border).child(
                el().key(format!("{key}-tone"))
                    .absolute(0.0, 0.0)
                    .w(TONE_BAR)
                    .h_full()
                    .fill(bar)
                    .corners([radius, 0.0, 0.0, radius])
                    .a11y_hidden(),
            );
        }
        root = shadows(k, root, &k.elevation.floating).child(top);
        if !self.actions.is_empty() {
            let indent = 16.0 + 12.0;
            root = root.child(row().key("actions").pl(indent).gap(8.0).flex_wrap().children(self.actions));
        }
        root.transition(Transition::move_edge(Edge::Bottom)).motion(rune::Spring::new(0.28, 0.0))
    }
}

/// The bottom-right stack toasts live in (32 points from the right, 48 from the bottom,
/// 12 apart). Mount it with `crate::root` as an overlay.
pub struct ToastRegion {
    toasts: Vec<El>,
}

impl ToastRegion {
    pub fn new() -> ToastRegion {
        ToastRegion { toasts: Vec::new() }
    }
    pub fn toast(mut self, t: El) -> Self {
        self.toasts.push(t);
        self
    }
    pub fn build(self, _k: &Kit) -> El {
        col()
            .key("toast-region")
            .role("region")
            .label("Notifications")
            .pin(None, None, Some(32.0), Some(48.0))
            .gap(12.0)
            .children(self.toasts)
    }
}

impl Default for ToastRegion {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use rune::{Cx, El, Env, Runtime, col};

    use super::*;

    fn view(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::win7(false);
        let region = ToastRegion::new()
            .toast(Toast::success("saved", "Saved").description("3 files written").build(&k))
            .toast(Toast::danger("failed", "Could not save").build(&k))
            .toast(Toast::warning("slow", "Slow network").build(&k))
            .toast(Toast::info("note", "Synced").build(&k))
            .toast(Toast::new("plain", "Plain").build(&k));
        crate::root(col().key("page"), [region.build(&k)])
    }

    #[test]
    fn a_toast_reports_its_status_in_the_kits_own_colour() {
        let mut rt = Runtime::new((), view, (480.0, 800.0), Env::new(false, 1.0));
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        let k = Kit::win7(false);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key));
        let mut edges = Vec::new();
        for key in ["saved", "failed", "slow", "note"] {
            let toast = at(key).unwrap_or_else(|| panic!("no {key} toast"));
            assert_eq!(toast.role, "status");
            let bar = at(&format!("{key}-tone")).unwrap_or_else(|| panic!("no {key} edge"));
            assert_eq!(bar.rect[2], TONE_BAR);
            assert!(bar.rect[3] >= toast.rect[3] - 2.5, "{key}'s edge runs the toast's height");
            assert!(contrast(bar.fill, toast.fill) >= 3.0, "{key} clears 3:1 on its own surface");
            assert_ne!(toast.fill, k.c.layer_01, "{key} is tinted, not the plain card");
            edges.push(bar.fill);
        }
        for (i, a) in edges.iter().enumerate() {
            for b in edges.iter().skip(i + 1) {
                assert_ne!(a, b, "statuses stay apart from each other");
            }
        }
        let plain = at("plain").unwrap_or_else(|| panic!("no plain toast"));
        assert_eq!(plain.fill, k.c.layer_01, "an untoned toast is the kit's card");
        assert!(at("plain-tone").is_none(), "and draws no status edge");
        assert_eq!(plain.role, "status");
    }

    #[test]
    fn an_inert_close_button_leaves_the_tab_order_and_runs_nothing() {
        fn closes(_: &(), _: &mut Cx<()>) -> El {
            let k = Kit::win7(false);
            let live = Toast::success("live", "Saved").on_close(|_: &mut ()| {}).build(&k);
            let inert = Toast::info("inert", "Synced").closable().build(&k);
            crate::root(col().key("page").child(live).child(inert), [])
        }
        let mut rt = Runtime::new((), closes, (400.0, 300.0), Env::new(true, 1.0));
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        let els = rt.elements();
        let close = |key: &str| {
            let toast = els.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"));
            els.iter()
                .find(|e| e.key.as_deref() == Some("close") && e.path.starts_with(&toast.path))
                .unwrap_or_else(|| panic!("no close in {key}"))
        };
        assert!(close("live").focusable, "a toast that can be dismissed is a Tab stop");
        assert!(!close("inert").focusable, "one without a handler is drawn but inert");
        assert_eq!(close("inert").role, "button");
    }

    #[test]
    fn a_toast_keeps_its_actions_and_its_close_button() {
        fn with_actions(_: &(), _: &mut Cx<()>) -> El {
            let k = Kit::win7(false);
            let toast = Toast::danger("failed", "Could not save")
                .action(&k, "Retry", true, |_: &mut (), _| {})
                .action(&k, "Dismiss", false, |_: &mut (), _| {})
                .on_close(|_: &mut ()| {})
                .build(&k);
            crate::root(col().key("page"), [toast])
        }
        let mut rt = Runtime::new((), with_actions, (400.0, 300.0), Env::new(false, 1.0));
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        let els = rt.elements();
        assert!(els.iter().any(|e| e.key.as_deref() == Some("close")), "the close button shows");
        assert!(els.iter().any(|e| e.role == "button" && e.label.as_deref() == Some("Retry")));
        assert!(els.iter().any(|e| e.role == "button" && e.label.as_deref() == Some("Dismiss")));
    }
}
