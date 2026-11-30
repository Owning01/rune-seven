//! A borderless window's title bar: one builder line, a drag region and the three window
//! buttons. Put it at the top of the view; Rune moves the window on a drag of the bar and
//! toggles maximise on a double click. Buttons inside the bar intercept their own presses.

use rune::{Color, El, Tx, row, text};

use crate::{Badge, Kit};

/// The default height, in points, of a [`WindowTitlebar`].
pub const DEFAULT_HEIGHT: f32 = 36.0;

/// The height, in points, of a compact bar (`WindowTitlebar::compact`).
pub const COMPACT_HEIGHT: f32 = 32.0;

/// A compact bar's caption button width, in points.
const COMPACT_BUTTON: f32 = 36.0;

/// A title bar for a borderless window:
///
/// ```ignore
/// WindowTitlebar::new("Rune")
///     .subtitle("Win7 SP1 · Software")
///     .badge("1.0")
///     .trailing(segmented_build(&k))
///     .build(&Kit::win7(false))
/// ```
///
/// `.build` gives handlers typed to an app whose state is `()`. Apps with their own state
/// type use [`Self::build_for`] with that type instead.
pub struct WindowTitlebar {
    title: String,
    subtitle: Option<String>,
    badge: Option<String>,
    leading: Option<El>,
    trailing: Option<El>,
    height: f32,
    compact: bool,
    can_maximize: bool,
    maximized: bool,
}

impl WindowTitlebar {
    /// Start a title bar with the window's title.
    pub fn new(title: impl Into<String>) -> WindowTitlebar {
        WindowTitlebar {
            title: title.into(),
            subtitle: None,
            badge: None,
            leading: None,
            trailing: None,
            height: DEFAULT_HEIGHT,
            compact: false,
            can_maximize: true,
            maximized: false,
        }
    }

    /// A quiet line beside the title, e.g. `"Win7 SP1 · Software"`.
    pub fn subtitle(mut self, s: impl Into<String>) -> Self {
        self.subtitle = Some(s.into());
        self
    }

    /// A small pill beside the title, e.g. a version or a mode.
    pub fn badge(mut self, s: impl Into<String>) -> Self {
        self.badge = Some(s.into());
        self
    }

    /// An icon or chip at the left edge, before the title.
    pub fn leading(mut self, e: El) -> Self {
        self.leading = Some(e);
        self
    }

    /// The app icon at the left edge, before the title: the common case of [`Self::leading`].
    pub fn icon(self, e: El) -> Self {
        self.leading(e)
    }

    /// Extra controls at the right edge, before the window buttons (e.g. a `Full | Balanced |
    /// Retro` selector). They keep their own presses because the bar is a drag region.
    pub fn trailing(mut self, e: El) -> Self {
        self.trailing = Some(e);
        self
    }

    /// The bar's height; `DEFAULT_HEIGHT` (36) by default. Non-finite and non-positive values
    /// fall back to the default. The window buttons fill the full height of the bar.
    pub fn height(mut self, h: f32) -> Self {
        self.height = h;
        self
    }

    /// The compact bar: `COMPACT_HEIGHT` (32) tall with 36 point caption buttons, for a tool
    /// window or a dialog that sits under a full-size one. `false` restores the default height.
    /// A later [`Self::height`] overrides the height; the button width stays compact.
    pub fn compact(mut self, on: bool) -> Self {
        self.compact = on;
        self.height = if on { COMPACT_HEIGHT } else { DEFAULT_HEIGHT };
        self
    }

    /// Whether to draw the maximise button. True by default; a fixed-size window sets false.
    pub fn can_maximize(mut self, can: bool) -> Self {
        self.can_maximize = can;
        self
    }

    /// Whether the maximise button shows its restore glyph. False by default.
    pub fn maximized(mut self, on: bool) -> Self {
        self.maximized = on;
        self
    }

    /// Build with handlers for an app whose state is `()`. Other state types use
    /// [`Self::build_for`].
    pub fn build(self, k: &Kit) -> El {
        self.build_for::<()>(k)
    }

    /// Build with handlers typed to the app's state `S`. Call this as
    /// `WindowTitlebar::new("App").build_for::<MyState>(&kit)`.
    pub fn build_for<S: 'static>(self, k: &Kit) -> El {
        let h = if self.height.is_finite() && self.height > 0.0 { self.height } else { DEFAULT_HEIGHT };
        // Windows' caption buttons are square and flush: 40 pt wide (36 in a compact bar), full
        // bar height, no gaps.
        let bw = if self.compact { COMPACT_BUTTON } else { 40.0 };

        // A flat kit reads as a 2026 window: the title sits at the start of the bar, in line
        // with the content below, and a version chip beside it would compete with the name. The
        // lifted kit keeps the centred caption a Windows 7 window draws.
        let flat = !k.sheen;
        let mut title = row().key("win-title").gap(6.0);
        if !flat {
            title = title.center();
        }
        title = title.child(text(self.title.clone()).font(k.ty.ui_medium).color(k.c.text_base).a11y_hidden());
        if let Some(badge) = self.badge.filter(|_| !flat) {
            title = title.child(Badge::new(badge).build(k).key("win-badge"));
        }
        if let Some(subtitle) = self.subtitle {
            title = title.child(text(subtitle).key("win-subtitle").font(k.ty.small).color(k.c.text_muted));
        }

        // A transparent top edge leaves only the bottom hairline: the bar reads as a separate
        // band without a full border box around it.
        let mut bar = row()
            .key("win-titlebar")
            .role("toolbar")
            .label(self.title.clone())
            .h(h)
            .w_full()
            .pl(12.0)
            .gap(8.0)
            .center()
            .fill(if flat { k.c.page } else { k.c.bg_base })
            .border_gradient(1.0, Color::TRANSPARENT, k.c.border_muted)
            .window_drag();

        if let Some(lead) = self.leading {
            bar = bar.child(lead.key("win-leading"));
        }
        bar = bar.child(title.grow(1.0));
        if let Some(trail) = self.trailing {
            bar = bar.child(trail.key("win-trailing"));
        }

        // One row owns the three caption buttons. `gap(0)` and no right padding on the bar put
        // the close button flush against the window edge, as Windows 7 draws it.
        let mut controls = row().key("win-controls").role("group").label("Window controls").gap(0.0).h(h);
        let size = (bw, h);
        controls = controls.child(window_button::<S>(k, "win-min", "—", "Minimize", size, Tx::minimize, false));
        if self.can_maximize {
            let (glyph, label) = if self.maximized { ("❐", "Restore") } else { ("□", "Maximize") };
            controls = controls.child(window_button::<S>(k, "win-max", glyph, label, size, Tx::toggle_maximize, false));
        }
        controls = controls.child(window_button::<S>(k, "win-close", "✕", "Close", size, Tx::close_window, true));
        bar.child(controls)
    }
}

/// One window button. Its handler is a plain `fn(&mut Tx)`, so it needs no access to the app's
/// state; the builder's `S` is only the type the press handler is registered for.
fn window_button<S: 'static>(
    k: &Kit,
    key: &'static str,
    glyph: &'static str,
    label: &'static str,
    (w, h): (f32, f32),
    action: fn(&mut Tx),
    danger: bool,
) -> El {
    // Close button uses the kit's danger red at rest with a soft red wash on hover/press so the
    // glyph stays legible on both light and dark titlebars without mutating `Kit::c.danger.fg`.
    let hover = if danger { k.c.danger.bg.alpha(0.16) } else { k.c.hover };
    let pressed = if danger { k.c.danger.bg.alpha(0.28) } else { k.c.pressed };
    let ink = if danger { k.c.danger.bg } else { k.c.text_muted };
    row()
        .key(key)
        .role("button")
        .label(label)
        .help(label)
        .size(w, h)
        .center()
        .radius(0.0)
        .focusable(true)
        .focus_ring(2.0, 2.5, k.c.border_focus)
        .hover(hover)
        .press(crate::press_over(hover, pressed))
        .on_press_tx(move |_: &mut S, tx: &mut Tx| action(tx))
        .child(text(glyph).font(k.ty.ui_medium).color(ink).a11y_hidden())
}

#[cfg(test)]
mod tests {
    use rune::{Cx, El, Env, Runtime, col};

    use super::*;

    const W: f32 = 800.0;
    const H: f32 = 200.0;

    fn view(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::win7(false);
        col().items_start().child(WindowTitlebar::new("Rune").subtitle("Win7 SP1 · Software").badge("1.0").build(&k))
    }

    #[test]
    fn titlebar_builds_its_element_tree() {
        let mut rt = Runtime::new((), view, (W, H), Env { system_dark: false, scale: 1.0 });
        rt.frame(0.0);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key));
        for key in [
            "win-titlebar",
            "win-title",
            "win-subtitle",
            "win-badge",
            "win-controls",
            "win-min",
            "win-max",
            "win-close",
        ] {
            assert!(at(key).is_some(), "missing {key}");
        }
        assert!(at("win-leading").is_none());
        assert!(at("win-trailing").is_none());
        let bar = at("win-titlebar").unwrap_or_else(|| panic!("no bar"));
        assert_eq!(bar.rect[3], DEFAULT_HEIGHT);
        assert_eq!(bar.role, "toolbar");
        let controls = at("win-controls").unwrap_or_else(|| panic!("no controls"));
        assert_eq!((controls.rect[2], controls.rect[3]), (120.0, DEFAULT_HEIGHT));
        assert_eq!(controls.role, "group");
        for key in ["win-min", "win-max", "win-close"] {
            let b = at(key).unwrap_or_else(|| panic!("no {key}"));
            assert_eq!((b.rect[2], b.rect[3]), (40.0, DEFAULT_HEIGHT), "{key} hit target");
            assert_eq!(b.role, "button");
        }
        assert!(at("win-title").is_some());
        assert!(els.iter().any(|e| e.text.as_deref() == Some("Rune")), "the title text is drawn");
        // The close glyph inks the danger red at rest (never `danger.fg`, which a Win7-style
        // kit paints white): the hover wash is what carries the red plate.
        let glyph = els.iter().find(|e| e.text.as_deref() == Some("✕")).unwrap_or_else(|| panic!("no close glyph"));
        assert_eq!(glyph.text_color, Some(Kit::win7(false).c.danger.bg), "close glyph ink");
        let sub = at("win-subtitle").unwrap_or_else(|| panic!("no subtitle"));
        assert_eq!(sub.text.as_deref(), Some("Win7 SP1 · Software"));
    }

    fn fixed_view(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::win7(true);
        let bar = WindowTitlebar::new("Fixed")
            .height(32.0)
            .can_maximize(false)
            .maximized(true)
            .leading(rune::el().key("lead").size(16.0, 16.0))
            .trailing(rune::el().key("trail").size(40.0, 20.0))
            .build(&k);
        col().items_start().child(bar)
    }

    fn compact_view(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::win7(false);
        let bar = WindowTitlebar::new("Tool").compact(true).icon(rune::el().size(16.0, 16.0)).build(&k);
        col().items_start().child(bar)
    }

    #[test]
    fn titlebar_compact_draws_32_points_with_36_point_buttons() {
        let mut rt = Runtime::new((), compact_view, (W, H), Env { system_dark: false, scale: 1.0 });
        rt.frame(0.0);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key));
        let bar = at("win-titlebar").unwrap_or_else(|| panic!("no bar"));
        assert_eq!(bar.rect[3], COMPACT_HEIGHT);
        let controls = at("win-controls").unwrap_or_else(|| panic!("no controls"));
        assert_eq!((controls.rect[2], controls.rect[3]), (108.0, COMPACT_HEIGHT));
        for key in ["win-min", "win-max", "win-close"] {
            let b = at(key).unwrap_or_else(|| panic!("no {key}"));
            assert_eq!((b.rect[2], b.rect[3]), (36.0, COMPACT_HEIGHT), "{key} hit target");
        }
        let leading = at("win-leading").unwrap_or_else(|| panic!(".icon is .leading"));
        assert_eq!((leading.rect[2], leading.rect[3]), (16.0, 16.0), "the app icon draws at its size");
        // `.compact(false)` restores the full-size bar.
        let full = WindowTitlebar::new("Tool").compact(true).compact(false);
        assert_eq!(full.height, DEFAULT_HEIGHT);
    }

    #[test]
    fn titlebar_can_hide_maximize_and_take_extra_controls() {
        let mut rt = Runtime::new((), fixed_view, (W, H), Env { system_dark: true, scale: 1.0 });
        rt.frame(0.0);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key));
        assert!(at("win-max").is_none(), "a fixed window has no maximise button");
        assert!(at("win-leading").is_some());
        assert!(at("win-trailing").is_some());
        assert_eq!(at("win-titlebar").unwrap_or_else(|| panic!("no bar")).rect[3], 32.0);
        let controls = at("win-controls").unwrap_or_else(|| panic!("no controls"));
        assert_eq!((controls.rect[2], controls.rect[3]), (80.0, 32.0));
        let close = at("win-close").unwrap_or_else(|| panic!("no close"));
        assert_eq!((close.rect[2], close.rect[3]), (40.0, 32.0));
    }
}
