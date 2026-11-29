//! EmptyState: a centred title, description and optional call to action for a pane that has
//! nothing to show yet.
//!
//! ```ignore
//! EmptyState::new("No print jobs")
//!     .description("Everything that leaves the queue disappears from here.")
//!     .icon(&PRINTER)
//!     .action(Button::new("Add a printer").build(&k))
//!     .build(&k)
//! ```

use rune::{Align, El, Icon, col, el, icon, text};

use crate::Kit;

/// A block for an empty pane: an optional icon, a title, a description and an action, all
/// centred and named for assistive technology by their title.
pub struct EmptyState {
    title: String,
    description: Option<String>,
    icon: Option<&'static Icon>,
    action: Option<El>,
    grow: f32,
}

impl EmptyState {
    /// An empty state with its headline.
    pub fn new(title: impl Into<String>) -> EmptyState {
        EmptyState { title: title.into(), description: None, icon: None, action: None, grow: 1.0 }
    }

    /// A muted line under the title saying what would fill the pane.
    pub fn description(mut self, d: impl Into<String>) -> Self {
        self.description = Some(d.into());
        self
    }

    /// A 28 pt glyph above the title, in `icon_faint`.
    pub fn icon(mut self, i: &'static Icon) -> Self {
        self.icon = Some(i);
        self
    }

    /// The call to action under the description, usually a button.
    pub fn action(mut self, e: El) -> Self {
        self.action = Some(e);
        self
    }

    /// The share of the parent's free space the block takes (1.0 by default, so it fills the
    /// content pane). `0.0` sizes it to its content.
    pub fn grow(mut self, g: f32) -> Self {
        self.grow = g.max(0.0);
        self
    }

    pub fn build(self, k: &Kit) -> El {
        let c = &k.c;
        let mut block = col()
            .key("empty-state")
            .role("group")
            .label(self.title.clone())
            .w_full()
            .min_w(0.0)
            .px(48.0)
            .py(40.0)
            .center()
            .gap(10.0);
        if self.grow > 0.0 {
            block = block.grow(self.grow);
        }
        if let Some(i) = self.icon {
            block = block.child(
                el().key("empty-icon").size(32.0, 32.0).center().child(icon(i, 28.0).color(c.icon_faint)).a11y_hidden(),
            );
        }
        block = block.child(
            text(self.title).key("empty-title").font(k.ty.ui_medium).color(c.text_base).align(Align::Center),
        );
        if let Some(d) = self.description {
            block = block.child(
                text(d)
                    .key("empty-description")
                    .font(k.ty.ui)
                    .color(c.text_muted)
                    .align(Align::Center)
                    .wrap()
                    .max_w(360.0),
            );
        }
        if let Some(a) = self.action {
            block = block.child(el().key("empty-action").child(a));
        }
        block
    }
}

impl Default for EmptyState {
    fn default() -> Self {
        Self::new("")
    }
}

#[cfg(test)]
mod tests {
    use rune::{Cx, El, Env, Runtime, col};

    use super::*;
    use crate::Button;

    const W: f32 = 600.0;
    const H: f32 = 400.0;

    fn view(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::win7(false);
        col().h_full().child(
            EmptyState::new("No print jobs")
                .description("Jobs leave this list as soon as they print.")
                .icon(&crate::shell::SIDEBAR)
                .action(Button::new("Add a printer").build(&k).key("cta"))
                .build(&k),
        )
    }

    #[test]
    fn an_empty_state_centres_its_parts() {
        let mut rt = Runtime::new((), view, (W, H), Env { system_dark: false, scale: 1.0 });
        rt.frame(0.0);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key));
        for key in ["empty-state", "empty-icon", "empty-title", "empty-description", "empty-action", "cta"] {
            assert!(at(key).is_some(), "missing {key}");
        }
        let block = at("empty-state").unwrap_or_else(|| panic!("no block"));
        assert_eq!(block.role, "group");
        assert_eq!(block.label.as_deref(), Some("No print jobs"));
        let title = at("empty-title").unwrap_or_else(|| panic!("no title"));
        assert_eq!(title.text.as_deref(), Some("No print jobs"));
        let mid = W / 2.0;
        let centred = title.rect[0] + title.rect[2] / 2.0;
        assert!((centred - mid).abs() < 1.0, "the title is centred: {centred} vs {mid}");
        assert!(at("empty-description").is_some_and(|d| d.rect[2] <= 360.0 + 0.01));
        assert!(at("empty-action").is_some());
    }

    fn compact_view(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::win7(false);
        col().items_start().child(EmptyState::new("Nothing here").grow(0.0).build(&k))
    }

    #[test]
    fn an_empty_state_can_size_to_its_content() {
        let mut rt = Runtime::new((), compact_view, (W, H), Env { system_dark: false, scale: 1.0 });
        rt.frame(0.0);
        let els = rt.elements();
        let block = els.iter().find(|e| e.key.as_deref() == Some("empty-state")).unwrap_or_else(|| panic!("no block"));
        assert!(block.rect[3] < H, "a non-growing block does not fill the window");
        assert!(els.iter().all(|e| e.key.as_deref() != Some("empty-description")));
    }
}
