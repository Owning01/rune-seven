//! Win7WindowShell: one builder for a whole borderless Windows 7 window. A 1 pt frame, the
//! window's title bar, an optional sidebar, an optional command bar, the content pane, an
//! optional status bar and any overlays or toasts, stacked in the order Windows draws them.
//!
//! ```ignore
//! Win7WindowShell::new("Print queue")
//!     .subtitle("Win7 SP1 · Software")
//!     .sidebar(Sidebar::new().child(row).build(&k))
//!     .command_bar(CommandBar::new().action(refresh).build(&k))
//!     .content(main_view(&k))
//!     .status(StatusBar::new().left("Ready").build(&k))
//!     .build_for::<App>(&k)
//! ```

use rune::{El, col, el, row};

use crate::{Kit, WindowTitlebar};

/// The width a sidebar takes when [`Win7WindowShell::sidebar_width`] is not set.
pub const SIDEBAR_WIDTH: f32 = 240.0;

/// The frame of a borderless Windows 7 window. Build it with [`Self::build`] for a view whose
/// state is `()`, or [`Self::build_for`] with the app's own state type.
pub struct Win7WindowShell {
    title: String,
    subtitle: Option<String>,
    badge: Option<String>,
    leading: Option<El>,
    trailing: Option<El>,
    can_maximize: bool,
    maximized: bool,
    sidebar: Option<El>,
    sidebar_width: f32,
    command_bar: Option<El>,
    content: Vec<El>,
    status: Option<El>,
    overlays: Vec<El>,
}

impl Win7WindowShell {
    /// A window with its title, filling the app's window.
    pub fn new(title: impl Into<String>) -> Win7WindowShell {
        Win7WindowShell {
            title: title.into(),
            subtitle: None,
            badge: None,
            leading: None,
            trailing: None,
            can_maximize: true,
            maximized: false,
            sidebar: None,
            sidebar_width: SIDEBAR_WIDTH,
            command_bar: None,
            content: Vec::new(),
            status: None,
            overlays: Vec::new(),
        }
    }

    /// A quiet line beside the title.
    pub fn subtitle(mut self, s: impl Into<String>) -> Self {
        self.subtitle = Some(s.into());
        self
    }

    /// A small pill beside the title.
    pub fn badge(mut self, s: impl Into<String>) -> Self {
        self.badge = Some(s.into());
        self
    }

    /// An icon or chip at the left edge of the title bar.
    pub fn leading(mut self, e: El) -> Self {
        self.leading = Some(e);
        self
    }

    /// Extra controls at the right edge of the title bar, before the window buttons.
    pub fn trailing(mut self, e: El) -> Self {
        self.trailing = Some(e);
        self
    }

    /// Whether the title bar draws the maximise button; true by default.
    pub fn can_maximize(mut self, can: bool) -> Self {
        self.can_maximize = can;
        self
    }

    /// Whether the maximise button shows its restore glyph.
    pub fn maximized(mut self, on: bool) -> Self {
        self.maximized = on;
        self
    }

    /// A built [`crate::Sidebar`] down the leading edge, over `layer_01` and a 1 pt rule.
    pub fn sidebar(mut self, e: El) -> Self {
        self.sidebar = Some(e);
        self
    }

    /// The sidebar's width; `SIDEBAR_WIDTH` (240) by default.
    pub fn sidebar_width(mut self, w: f32) -> Self {
        self.sidebar_width = if w.is_finite() && w > 0.0 { w } else { SIDEBAR_WIDTH };
        self
    }

    /// A built [`crate::CommandBar`] under the title bar.
    pub fn command_bar(mut self, e: El) -> Self {
        self.command_bar = Some(e);
        self
    }

    /// The main pane. Call it once per element; the elements stack in the pane.
    pub fn content(mut self, e: El) -> Self {
        self.content.push(e);
        self
    }

    /// A built [`crate::StatusBar`] along the bottom edge.
    pub fn status(mut self, e: El) -> Self {
        self.status = Some(e);
        self
    }

    /// An overlay mounted with the window: a [`crate::ToastRegion`], a popover's content,
    /// a dialog. Pinned overlays (a toast region, a popover) draw over the window's content.
    pub fn overlay(mut self, e: El) -> Self {
        self.overlays.push(e);
        self
    }

    /// Build with handlers for an app whose state is `()`. Other state types use
    /// [`Self::build_for`].
    pub fn build(self, k: &Kit) -> El {
        self.build_for::<()>(k)
    }

    /// Build with handlers typed to the app's state `S`. Call it as
    /// `Win7WindowShell::new("App").build_for::<MyState>(&kit)`.
    pub fn build_for<S: 'static>(self, k: &Kit) -> El {
        let c = &k.c;
        let title = self.title.clone();
        let mut titlebar =
            WindowTitlebar::new(title.clone()).can_maximize(self.can_maximize).maximized(self.maximized);
        if let Some(subtitle) = self.subtitle {
            titlebar = titlebar.subtitle(subtitle);
        }
        if let Some(badge) = self.badge {
            titlebar = titlebar.badge(badge);
        }
        if let Some(leading) = self.leading {
            titlebar = titlebar.leading(leading);
        }
        if let Some(trailing) = self.trailing {
            titlebar = titlebar.trailing(trailing);
        }

        let mut shell = col()
            .key("win7-shell")
            .role("group")
            .label(title)
            .w_full()
            .h_full()
            .fill(c.bg_base)
            .border(1.0, c.border_strong)
            .child(titlebar.build_for::<S>(k));
        if let Some(bar) = self.command_bar {
            shell = shell.child(col().key("shell-command-bar").w_full().child(bar));
        }
        let mut body = row().key("shell-body").w_full().grow(1.0).min_h(0.0).items_stretch();
        if let Some(sidebar) = self.sidebar {
            body = body.child(
                col()
                    .key("shell-sidebar")
                    .w(self.sidebar_width)
                    .h_full()
                    .min_h(0.0)
                    .fill(c.layer_01)
                    .child(sidebar),
            );
            body = body.child(el().key("shell-sidebar-rule").w(1.0).h_full().fill(c.border_muted).a11y_hidden());
        }
        body = body.child(col().key("shell-main").grow(1.0).min_w(0.0).min_h(0.0).children(self.content));
        shell = shell.child(body);
        if let Some(status) = self.status {
            shell = shell.child(status);
        }
        shell.children(self.overlays)
    }
}

impl Default for Win7WindowShell {
    fn default() -> Self {
        Self::new("")
    }
}

#[cfg(test)]
mod tests {
    use rune::{Cx, El, Env, Runtime, col, el};

    use super::*;
    use crate::{Button, CommandBar, Sidebar, StatusBar, ToastRegion};

    const W: f32 = 800.0;
    const H: f32 = 600.0;

    fn view(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::win7(false);
        let sidebar = Sidebar::new().child(el().key("side-item").size(120.0, 20.0)).build(&k);
        let bar = CommandBar::new().action(Button::new("Refresh").build(&k).key("cmd-refresh")).build(&k);
        let status = StatusBar::new().left("Ready").build(&k);
        Win7WindowShell::new("Print queue")
            .subtitle("Win7 SP1 · Software")
            .badge("1.0")
            .sidebar(sidebar)
            .command_bar(bar)
            .content(col().key("main-panel").h_full().child(el().key("panel-body").size(100.0, 40.0)))
            .status(status)
            .overlay(ToastRegion::new().build(&k))
            .build(&k)
    }

    #[test]
    fn the_shell_stacks_the_whole_window() {
        let mut rt = Runtime::new((), view, (W, H), Env { system_dark: false, scale: 1.0 });
        rt.frame(0.0);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key));
        for key in [
            "win7-shell",
            "win-titlebar",
            "win-title",
            "win-close",
            "shell-command-bar",
            "command-bar",
            "cmd-refresh",
            "shell-body",
            "shell-sidebar",
            "shell-sidebar-rule",
            "side-item",
            "shell-main",
            "main-panel",
            "status-bar",
            "toast-region",
        ] {
            assert!(at(key).is_some(), "missing {key}");
        }
        let shell = at("win7-shell").unwrap_or_else(|| panic!("no shell"));
        assert_eq!(shell.role, "group");
        assert_eq!(shell.rect, [0.0, 0.0, W, H], "the frame fills the window");
        assert_eq!(at("win-titlebar").map(|e| e.rect[3]), Some(36.0));
        assert_eq!(at("command-bar").map(|e| e.rect[3]), Some(crate::command_bar::COMMAND_BAR_HEIGHT));

        let body = at("shell-body").unwrap_or_else(|| panic!("no body"));
        let status = at("status-bar").unwrap_or_else(|| panic!("no status"));
        assert!((body.rect[1] + body.rect[3] - status.rect[1]).abs() < 0.01, "the body ends where the status begins");
        assert!(body.rect[3] > 400.0, "the body keeps the free height: {}", body.rect[3]);

        let sidebar = at("shell-sidebar").unwrap_or_else(|| panic!("no sidebar"));
        assert_eq!(sidebar.rect[2], SIDEBAR_WIDTH);
        let main = at("shell-main").unwrap_or_else(|| panic!("no main pane"));
        assert_eq!(main.rect[0], sidebar.rect[0] + sidebar.rect[2] + 1.0, "the rule sits between the panes");
        assert!(
            (main.rect[0] + main.rect[2] - (shell.rect[0] + shell.rect[2])).abs() < 0.01,
            "the pane reaches the frame"
        );
    }

    fn minimal_view(_: &(), _: &mut Cx<()>) -> El {
        Win7WindowShell::new("Plain").can_maximize(false).content(el().key("only").size(10.0, 10.0)).build_for::<()>(&Kit::win7(true))
    }

    #[test]
    fn a_shell_with_only_content_still_fills_the_window() {
        let mut rt = Runtime::new((), minimal_view, (W, H), Env { system_dark: true, scale: 1.0 });
        rt.frame(0.0);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key));
        assert!(at("win-max").is_none(), "a fixed window has no maximise button");
        for key in ["shell-sidebar", "shell-command-bar", "status-bar", "toast-region"] {
            assert!(at(key).is_none(), "unexpected {key}");
        }
        let body = at("shell-body").unwrap_or_else(|| panic!("no body"));
        let shell = at("win7-shell").unwrap_or_else(|| panic!("no shell"));
        assert!(
            (body.rect[1] + body.rect[3] - (shell.rect[1] + shell.rect[3])).abs() < 0.01,
            "the body runs to the frame"
        );
        assert_eq!(at("shell-main").map(|e| e.rect[2]), Some(W));
        assert!(at("only").is_some());
    }
}
