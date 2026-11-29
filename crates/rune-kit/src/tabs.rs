//! Tabs: the horizontal page strip of a Windows 7 window. One row of tabs, the active one
//! underlined in the accent colour, with arrow-key navigation between them.
//!
//! ```ignore
//! Tabs::new()
//!     .tab("queue", "Queue")
//!     .tab("done", "Printed")
//!     .active("queue")
//!     .on_select::<App>(|s, id| s.open(id))
//!     .build(&k)
//! ```

use rune::{Color, El, Tx, col, el, row, text};

use crate::Kit;

/// The strip's height, in points.
pub const TAB_HEIGHT: f32 = 34.0;

type Apply = Box<dyn FnOnce(El) -> El>;
type Pick = Box<dyn Fn(&str) -> Apply>;

struct Tab {
    id: String,
    label: String,
}

/// A page strip. The active tab carries a 2 pt `bg_accent` rule under its label. The strip is
/// one Tab stop: Left and Right (and Home and End) move between tabs, and the focused tab is
/// pressed, as AppKit presses the tab a keyboard user lands on.
pub struct Tabs {
    tabs: Vec<Tab>,
    active: Option<String>,
    pick: Option<Pick>,
    label: String,
    height: f32,
}

impl Tabs {
    pub fn new() -> Tabs {
        Tabs { tabs: Vec::new(), active: None, pick: None, label: "Tabs".into(), height: TAB_HEIGHT }
    }

    /// Adds a tab, keyed by `id` in the app's state and shown by `label`.
    pub fn tab(mut self, id: impl Into<String>, label: impl Into<String>) -> Self {
        self.tabs.push(Tab { id: id.into(), label: label.into() });
        self
    }

    /// Marks the tab with `id` as active. An id no tab carries leaves none active.
    pub fn active(mut self, id: impl Into<String>) -> Self {
        self.active = Some(id.into());
        self
    }

    /// Called with the pressed tab's id, from a press or from the arrow keys.
    pub fn on_select<S: 'static>(mut self, f: impl Fn(&mut S, &str) + Clone + 'static) -> Self {
        self.pick = Some(Box::new(move |id: &str| {
            let f = f.clone();
            let id = id.to_owned();
            Box::new(move |e: El| e.on_press_tx(move |s: &mut S, _: &mut Tx| f(s, &id)))
        }));
        self
    }

    /// The strip's accessible name.
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.label = l.into();
        self
    }

    /// The strip's height; `TAB_HEIGHT` (34) by default.
    pub fn height(mut self, h: f32) -> Self {
        self.height = if h.is_finite() && h > 0.0 { h } else { TAB_HEIGHT };
        self
    }

    pub fn build(self, k: &Kit) -> El {
        let c = &k.c;
        let Tabs { tabs, active, pick, label, height } = self;
        let n = tabs.len().max(1);
        let mut strip = row()
            .key("tabs")
            .role("tablist")
            .label(label)
            .w_full()
            .h(height)
            .gap(2.0)
            .focus_group()
            .border_gradient(1.0, Color::TRANSPARENT, c.border_muted);
        for (i, tab) in tabs.into_iter().enumerate() {
            let on = active.as_deref() == Some(tab.id.as_str());
            let ink = if on { c.text_base } else { c.text_muted };
            let font = if on { k.ty.ui_medium } else { k.ty.ui };
            let mut t = col()
                .key(format!("tab-{i}"))
                .role("tab")
                .label(tab.label.clone())
                .position_in_set(i + 1, n)
                .h(height)
                .px(12.0)
                .focusable(true)
                .focus_selected(on)
                .focus_ring(2.0, 2.0, c.border_focus)
                .hover(c.hover)
                .press(crate::press_over(c.hover, c.pressed))
                .child(
                    row()
                        .key("tab-label")
                        .grow(1.0)
                        .w_full()
                        .center()
                        .child(text(tab.label).font(font).color(ink).a11y_hidden()),
                )
                .child(if on {
                    el().key("tab-indicator").w_full().h(2.0).fill(c.bg_accent).a11y_hidden()
                } else {
                    el().h(2.0)
                });
            if let Some(p) = &pick {
                t = p(tab.id.as_str())(t);
            }
            strip = strip.child(t);
        }
        strip
    }
}

impl Default for Tabs {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use rune::{Cx, El, Env, Runtime, col};

    use super::*;

    const W: f32 = 600.0;
    const H: f32 = 160.0;

    fn view(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::win7(false);
        let strip = Tabs::new()
            .tab("queue", "Queue")
            .tab("printed", "Printed")
            .tab("failed", "Failed")
            .active("printed")
            .on_select::<()>(|_, _| {})
            .build(&k);
        col().items_start().child(strip)
    }

    #[test]
    fn tabs_draw_their_labels_and_the_active_rule() {
        let mut rt = Runtime::new((), view, (W, H), Env { system_dark: false, scale: 1.0 });
        rt.frame(0.0);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key));
        for key in ["tabs", "tab-0", "tab-1", "tab-2", "tab-indicator"] {
            assert!(at(key).is_some(), "missing {key}");
        }
        let strip = at("tabs").unwrap_or_else(|| panic!("no strip"));
        assert_eq!(strip.role, "tablist");
        assert_eq!(strip.rect[3], TAB_HEIGHT);
        assert_eq!(strip.rect[2], W);
        let k = Kit::win7(false);
        let indicator = at("tab-indicator").unwrap_or_else(|| panic!("no indicator"));
        assert_eq!(indicator.fill, k.c.bg_accent, "the rule uses the accent token");
        let printed = at("tab-1").unwrap_or_else(|| panic!("no active tab"));
        assert!(printed.item_selected, "the active tab is selected");
        assert!(printed.focusable);
        let queue = at("tab-0").unwrap_or_else(|| panic!("no queue tab"));
        assert!(!queue.item_selected);
        assert_eq!(queue.role, "tab");
        assert!(els.iter().any(|e| e.text.as_deref() == Some("Printed")));
        assert_eq!(indicator.rect[2], printed.rect[2] - 24.0, "the rule spans the tab inside its padding");
        assert!(
            (indicator.rect[1] + indicator.rect[3] - (printed.rect[1] + printed.rect[3])).abs() < 0.01,
            "the rule sits on the tab's baseline"
        );
    }

    fn bare_view(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::win7(true);
        col().items_start().child(Tabs::new().tab("a", "Alpha").active("missing").build(&k))
    }

    #[test]
    fn an_unknown_active_id_leaves_every_tab_unselected() {
        let mut rt = Runtime::new((), bare_view, (W, H), Env { system_dark: true, scale: 1.0 });
        rt.frame(0.0);
        let els = rt.elements();
        assert!(els.iter().all(|e| e.key.as_deref() != Some("tab-indicator")));
        assert!(els.iter().filter(|e| e.role == "tab").all(|e| !e.item_selected));
    }
}
