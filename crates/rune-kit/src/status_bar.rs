//! StatusBar: the bottom band of a Windows 7 window. A left message, a right message,
//! state badges and arbitrary extra controls, over a 1 px top hairline.
//!
//! ```ignore
//! StatusBar::new()
//!     .left("Ready")
//!     .badge("Online", Kit::win7(false).c.success)
//!     .right("Win7 SP1 · Software")
//!     .build(&Kit::win7(false))
//! ```

use rune::{Color, El, row, text};

use crate::{Kit, StateColors};

/// A bottom status band. The left group grows, so the right group sits flush with the edge.
pub struct StatusBar {
    left: Option<String>,
    right: Option<String>,
    badges: Vec<(String, StateColors)>,
    children: Vec<El>,
}

impl StatusBar {
    pub fn new() -> StatusBar {
        StatusBar { left: None, right: None, badges: Vec::new(), children: Vec::new() }
    }

    /// The main message at the left edge. A later call replaces an earlier one.
    pub fn left(mut self, text: impl Into<String>) -> Self {
        self.left = Some(text.into());
        self
    }

    /// The quiet message at the right edge, e.g. a build or connection label.
    pub fn right(mut self, text: impl Into<String>) -> Self {
        self.right = Some(text.into());
        self
    }

    /// A small state pill in the left group. The role's `bg`, `fg` and `border` are used as-is.
    pub fn badge(mut self, text: impl Into<String>, state: StateColors) -> Self {
        self.badges.push((text.into(), state));
        self
    }

    /// An extra control (icon, button, spinner) at the right edge, after the right message.
    pub fn child(mut self, e: El) -> Self {
        self.children.push(e);
        self
    }

    pub fn build(self, k: &Kit) -> El {
        let c = &k.c;
        let bar_label = self.left.clone().unwrap_or_else(|| "Status".to_owned());
        let mut left_group = row().key("status-left").gap(12.0).center_y().grow(1.0);
        if let Some(message) = &self.left {
            left_group = left_group.child(text(message.clone()).key("left").font(k.ty.small).color(c.text_muted));
        }
        for (i, (label, state)) in self.badges.iter().enumerate() {
            let badge = row()
                .key(format!("status-badge-{i}"))
                .role("status")
                .label(label.clone())
                .center()
                .gap(4.0)
                .h(18.0)
                .px(6.0)
                .radius(k.radius.xs)
                .fill(state.bg)
                .border(0.5, state.border)
                .child(text(label.clone()).font(k.ty.small_medium).color(state.fg).a11y_hidden());
            left_group = left_group.child(badge);
        }

        let mut right_group = row().key("status-right").gap(12.0).center_y();
        if let Some(message) = &self.right {
            right_group = right_group.child(text(message.clone()).key("right").font(k.ty.small).color(c.text_muted));
        }
        right_group = right_group.children(self.children);

        row()
            .key("status-bar")
            .role("status")
            .label(bar_label)
            .h(26.0)
            .w_full()
            .px(12.0)
            .gap(12.0)
            .center_y()
            .fill(c.bg_base)
            .border_gradient(1.0, c.border_muted, Color::TRANSPARENT)
            .child(left_group)
            .child(right_group)
    }
}

impl Default for StatusBar {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use rune::{Cx, El, Env, Runtime, col, el};

    use super::*;

    fn view(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::win7(false);
        let bar = StatusBar::new()
            .left("Ready")
            .badge("Online", k.c.success)
            .right("Win7 SP1 · Software")
            .child(el().key("extra").size(16.0, 16.0))
            .build(&k)
            .key("status");
        col().items_start().child(bar)
    }

    #[test]
    fn status_bar_builds_the_bottom_band() {
        let mut rt = Runtime::new((), view, (600.0, 200.0), Env { system_dark: false, scale: 1.0 });
        rt.frame(0.0);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key));
        for key in ["status", "status-left", "left", "status-badge-0", "status-right", "right", "extra"] {
            assert!(at(key).is_some(), "missing {key}");
        }
        let bar = at("status").unwrap_or_else(|| panic!("no status bar"));
        assert_eq!(bar.role, "status");
        assert_eq!(bar.rect[3], 26.0);
        let left = at("left").unwrap_or_else(|| panic!("no left message"));
        assert_eq!(left.text.as_deref(), Some("Ready"));
        let right = at("right").unwrap_or_else(|| panic!("no right message"));
        assert_eq!(right.text.as_deref(), Some("Win7 SP1 · Software"));
        let badge = at("status-badge-0").unwrap_or_else(|| panic!("no badge"));
        assert_eq!(badge.role, "status");
        assert_eq!(badge.label.as_deref(), Some("Online"));
    }
}
