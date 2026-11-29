//! Inline alerts for a Windows 7 window: a 3 point accent bar, a title, a message, an optional
//! action and an optional close button, over the role's own surface.
//!
//! ```ignore
//! Banner::new("Update available")
//!     .tone(AlertTone::Info)
//!     .message("Version 2.4 is ready to install.")
//!     .action("Install", |s: &mut App| s.install())
//!     .on_dismiss(|s: &mut App| s.notice = None)
//!     .build(&Kit::win7(false));
//! ```

use rune::{Color, El, col, el, icon, row, text};

use crate::{Acts, Kit, StateColors};

/// The role an alert speaks for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AlertTone {
    #[default]
    Info,
    Success,
    Warning,
    Danger,
}

impl AlertTone {
    fn colors(self, k: &Kit) -> StateColors {
        match self {
            AlertTone::Info => k.c.info,
            AlertTone::Success => k.c.success,
            AlertTone::Warning => k.c.warning,
            AlertTone::Danger => k.c.danger,
        }
    }
    /// The role assistive technology reads it with: errors and warnings interrupt, the rest wait.
    fn role(self) -> &'static str {
        match self {
            AlertTone::Warning | AlertTone::Danger => "alert",
            AlertTone::Info | AlertTone::Success => "status",
        }
    }
}

/// A standing notice inside a page: title, message, action and close button.
///
/// [`InlineAlert`] is the same component under its other name.
pub struct Banner {
    tone: AlertTone,
    title: String,
    message: Option<String>,
    action_label: Option<String>,
    acts_action: Acts,
    dismissible: bool,
    acts_dismiss: Acts,
}

impl Banner {
    pub fn new(title: impl Into<String>) -> Banner {
        Banner {
            tone: AlertTone::default(),
            title: title.into(),
            message: None,
            action_label: None,
            acts_action: Acts::default(),
            dismissible: false,
            acts_dismiss: Acts::default(),
        }
    }
    /// The role the banner speaks for (default [`AlertTone::Info`]).
    pub fn tone(mut self, tone: AlertTone) -> Self {
        self.tone = tone;
        self
    }
    /// The body under the title.
    pub fn message(mut self, message: impl Into<String>) -> Self {
        self.message = Some(message.into());
        self
    }
    /// A button at the end of the message row: its label and what it does.
    pub fn action<S: 'static>(mut self, label: impl Into<String>, f: impl Fn(&mut S) + 'static) -> Self {
        self.action_label = Some(label.into());
        self.acts_action.press(f);
        self
    }
    /// Draws the `×` and calls `f` when it is pressed.
    pub fn on_dismiss<S: 'static>(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.dismissible = true;
        self.acts_dismiss.press(f);
        self
    }

    pub fn build(self, k: &Kit) -> El {
        let c = &k.c;
        let state = self.tone.colors(k);
        // A theme whose role surface carries light ink (Windows 7's red) inverts the text;
        // everywhere else the message keeps the page's base ink on the role's wash.
        let inverted = state.bg.luminance() < 0.3;
        let title_ink = state.fg;
        let body_ink = if inverted { state.fg } else { c.text_base };
        let accent = if inverted { k.on(Color::BLACK.alpha(0.3), state.bg) } else { state.icon };
        let border = if inverted { k.on(Color::BLACK.alpha(0.25), state.bg) } else { state.border };

        let mut body =
            col().key("banner-body").grow(1.0).shrink().min_w(0.0).gap(2.0).px(10.0).py(8.0).child(
                text(self.title.clone()).key("banner-title").font(k.ty.ui_medium).color(title_ink).a11y_hidden(),
            );
        if let Some(message) = &self.message {
            body = body.child(
                text(message.clone()).key("banner-message").font(k.ty.ui_compact).color(body_ink).wrap().a11y_hidden(),
            );
        }
        let mut actions = row().key("banner-actions").h(22.0).gap(8.0).center_y();
        if let Some(label) = &self.action_label {
            let ink = state.fg;
            let fill = if inverted { k.light_on(0.16, state.bg) } else { c.bg_button_neutral };
            let edge = if inverted { k.light_on(0.45, state.bg) } else { c.border_base };
            let button = row()
                .key("banner-action")
                .role("button")
                .label(label.clone())
                .focusable(true)
                .focus_ring(2.0, 1.0, c.border_focus)
                .h(22.0)
                .px(8.0)
                .center_y()
                .radius(k.radius.xs)
                .fill(fill)
                .border(1.0, edge)
                .hover(if inverted { k.light_on(0.3, state.bg) } else { c.hover })
                .child(text(label.clone()).font(k.ty.small_medium).color(ink).a11y_hidden());
            actions = actions.child(self.acts_action.apply(button, true));
        }
        if self.action_label.is_some() {
            body = body.child(actions);
        }

        let mut root = row()
            .key("banner")
            .role(self.tone.role())
            .label(self.title.clone())
            .w_full()
            .items_stretch()
            .radius(k.radius.sm)
            .fill(state.bg)
            .border(1.0, border)
            .clip_soft(0.0)
            .child(
                el().key("banner-accent")
                    .w(3.0)
                    .corners([k.radius.sm, 0.0, 0.0, k.radius.sm])
                    .fill(accent)
                    .a11y_hidden(),
            )
            .child(body);
        if self.dismissible {
            let close_ink = if inverted { state.fg } else { c.icon_muted };
            let close = row()
                .key("banner-dismiss")
                .role("button")
                .label("Dismiss")
                .help("Dismiss")
                .focusable(true)
                .focus_ring(2.0, 1.0, c.border_focus)
                .size(18.0, 18.0)
                .mt(6.0)
                .mr(6.0)
                .center()
                .radius(k.radius.xs)
                .hover(if inverted { k.light_on(0.2, state.bg) } else { c.hover })
                .child(icon(k.glyph.close, 10.0).color(close_ink).a11y_hidden());
            root = root.child(self.acts_dismiss.apply(close, true));
        }
        root
    }
}

impl Default for Banner {
    fn default() -> Self {
        Banner::new("")
    }
}

/// [`Banner`] under the name an inline notice usually goes by.
pub type InlineAlert = Banner;

#[cfg(test)]
mod tests {
    use rune::{Cx, El, Env, Runtime, col};

    use super::*;

    fn view(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::win7(false);
        col()
            .w_full()
            .gap(8.0)
            .child(
                Banner::new("Update available")
                    .message("Version 2.4 is ready to install.")
                    .action("Install", |_: &mut ()| {})
                    .on_dismiss(|_: &mut ()| {})
                    .tone(AlertTone::Info)
                    .build(&k)
                    .key("info"),
            )
            .child(
                Banner::new("Sync failed")
                    .message("The folder is read-only.")
                    .tone(AlertTone::Danger)
                    .build(&k)
                    .key("danger"),
            )
    }

    #[test]
    fn a_banner_draws_its_accent_bar_title_message_action_and_close() {
        let mut rt = Runtime::new((), view, (420.0, 200.0), Env::new(false, 1.0));
        rt.frame(0.0);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key)).cloned();
        for key in ["info", "banner-accent", "banner-title", "banner-message", "banner-action", "banner-dismiss"] {
            assert!(at(key).is_some(), "missing {key}");
        }
        let banner = at("info").unwrap_or_else(|| panic!("no banner"));
        assert_eq!(banner.role, "status", "an info banner waits to be read");
        let accent = at("banner-accent").unwrap_or_else(|| panic!("no accent"));
        assert_eq!(accent.rect[2], 3.0, "the accent bar is 3 points wide");
        assert_eq!(accent.rect[0], banner.rect[0], "and flush with the banner's edge");
        assert_eq!(accent.rect[3], banner.rect[3], "and spans its height");
        let k = Kit::win7(false);
        assert_eq!(banner.fill, k.c.info.bg);
        assert_eq!(banner.fill.a, 1.0, "the surface is opaque");
        let title = at("banner-title").unwrap_or_else(|| panic!("no title"));
        assert_eq!(title.text.as_deref(), Some("Update available"));
        let message = at("banner-message").unwrap_or_else(|| panic!("no message"));
        assert_eq!(message.text.as_deref(), Some("Version 2.4 is ready to install."));
        let action = at("banner-action").unwrap_or_else(|| panic!("no action"));
        assert_eq!(action.role, "button");
        assert!(action.rect[1] > message.rect[1], "the action sits under the message");
        assert!(at("banner-dismiss").unwrap_or_else(|| panic!("no close")).rect[0] > action.rect[0], "the × is last");
    }

    #[test]
    fn a_danger_banner_interrupts_and_carries_light_ink() {
        let mut rt = Runtime::new((), view, (420.0, 200.0), Env::new(false, 1.0));
        rt.frame(0.0);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key)).cloned();
        let k = Kit::win7(false);
        let banner = at("danger").unwrap_or_else(|| panic!("no banner"));
        assert_eq!(banner.role, "alert");
        assert_eq!(banner.fill, k.c.danger.bg);
        let title =
            els.iter().find(|e| e.key.as_deref() == Some("banner-title") && e.text.as_deref() == Some("Sync failed"));
        let title = title.unwrap_or_else(|| panic!("no danger title"));
        assert_eq!(title.text_color, Some(k.c.danger.fg), "white on Windows' red");
        assert!(banner.rect[3] > 34.0, "a banner is taller than its border");
    }

    fn dark_view(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::win7(true);
        col()
            .w_full()
            .child(Banner::new("Heads up").message("Two files changed.").tone(AlertTone::Info).build(&k).key("info"))
    }

    #[test]
    fn the_dark_kit_inverts_the_banners_ink() {
        let mut rt = Runtime::new((), dark_view, (420.0, 160.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key)).cloned();
        let k = Kit::win7(true);
        let banner = at("info").unwrap_or_else(|| panic!("no banner"));
        assert_eq!(banner.fill, k.c.info.bg);
        assert_eq!(banner.fill.a, 1.0, "the surface is opaque");
        assert!(banner.fill.luminance() < 0.3, "a dark window's info surface is dark");
        assert_eq!(
            at("banner-message").unwrap_or_else(|| panic!("no message")).text_color,
            Some(k.c.info.fg),
            "the message takes the role's light ink"
        );
        assert_eq!(at("banner-title").unwrap_or_else(|| panic!("no title")).text_color, Some(k.c.info.fg));
    }
}
