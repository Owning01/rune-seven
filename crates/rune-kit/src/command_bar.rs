//! CommandBar: the horizontal band of commands under a Windows 7 title bar. A primary
//! action, secondary actions and separators at the left, and right-aligned controls.
//!
//! ```ignore
//! CommandBar::new()
//!     .primary(Button::new("New job").build(&k))
//!     .action(Button::new("Refresh").build(&k))
//!     .separator()
//!     .right(TextField::new(&q).build(&k))
//!     .build(&k)
//! ```

use rune::{Color, El, row};

use crate::Kit;

/// The command bar's height, in points.
pub const COMMAND_BAR_HEIGHT: f32 = 34.0;
/// Padding at the bar's ends.
const PAD: f32 = 12.0;

enum Item {
    Primary(El),
    Action(El),
    Separator,
    Right(El),
}

/// A band of commands: `.primary(..)` first, then `.action(..)` items, `.separator()` rules
/// between groups and `.right(..)` controls flush with the trailing edge.
pub struct CommandBar {
    items: Vec<Item>,
    label: String,
    height: f32,
}

impl CommandBar {
    pub fn new() -> CommandBar {
        CommandBar { items: Vec::new(), label: "Commands".into(), height: COMMAND_BAR_HEIGHT }
    }

    /// The main action, drawn first.
    pub fn primary(mut self, e: El) -> Self {
        self.items.push(Item::Primary(e));
        self
    }

    /// A secondary action, after the earlier ones.
    pub fn action(mut self, e: El) -> Self {
        self.items.push(Item::Action(e));
        self
    }

    /// A 1 pt vertical rule that groups the commands around it.
    pub fn separator(mut self) -> Self {
        self.items.push(Item::Separator);
        self
    }

    /// A control flush with the bar's trailing edge, such as a search field.
    pub fn right(mut self, e: El) -> Self {
        self.items.push(Item::Right(e));
        self
    }

    /// The bar's accessible name.
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.label = l.into();
        self
    }

    /// The bar's height; `COMMAND_BAR_HEIGHT` (34) by default.
    pub fn height(mut self, h: f32) -> Self {
        self.height = if h.is_finite() && h > 0.0 { h } else { COMMAND_BAR_HEIGHT };
        self
    }

    pub fn build(self, k: &Kit) -> El {
        let c = &k.c;
        let mut left = row().key("cmd-left").grow(1.0).min_w(0.0).gap(6.0).center_y();
        let mut right = row().key("cmd-right").gap(6.0).center_y();
        let mut rules = 0;
        for item in self.items {
            match item {
                Item::Primary(e) | Item::Action(e) => left = left.child(e),
                Item::Separator => {
                    left = left.child(
                        row()
                            .key(format!("cmd-separator-{rules}"))
                            .w(1.0)
                            .h(18.0)
                            .fill(c.border_muted)
                            .a11y_hidden(),
                    );
                    rules += 1;
                }
                Item::Right(e) => right = right.child(e),
            }
        }
        row()
            .key("command-bar")
            .role("toolbar")
            .label(self.label)
            .w_full()
            .h(self.height)
            .px(PAD)
            .gap(12.0)
            .center_y()
            .fill(c.bg_base)
            .border_gradient(1.0, Color::TRANSPARENT, c.border_muted)
            .child(left)
            .child(right)
    }
}

impl Default for CommandBar {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use rune::{Cx, El, Env, Runtime, col};

    use super::*;
    use crate::Button;

    const W: f32 = 600.0;
    const H: f32 = 120.0;

    fn view(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::win7(false);
        let bar = CommandBar::new()
            .primary(Button::new("New job").build(&k).key("cmd-new"))
            .action(Button::new("Refresh").build(&k).key("cmd-refresh"))
            .separator()
            .action(Button::new("Delete").build(&k).key("cmd-delete"))
            .right(Button::new("Search").build(&k).key("cmd-search"))
            .build(&k);
        col().items_start().child(bar)
    }

    #[test]
    fn a_command_bar_groups_its_commands() {
        let mut rt = Runtime::new((), view, (W, H), Env { system_dark: false, scale: 1.0 });
        rt.frame(0.0);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key));
        for key in ["command-bar", "cmd-left", "cmd-right", "cmd-new", "cmd-refresh", "cmd-delete", "cmd-search"] {
            assert!(at(key).is_some(), "missing {key}");
        }
        let bar = at("command-bar").unwrap_or_else(|| panic!("no bar"));
        assert_eq!(bar.role, "toolbar");
        assert_eq!(bar.rect[3], COMMAND_BAR_HEIGHT);
        assert_eq!(bar.rect[2], W);
        let search = at("cmd-search").unwrap_or_else(|| panic!("no search"));
        let bar_right = bar.rect[0] + bar.rect[2];
        assert!((search.rect[0] + search.rect[2] - (bar_right - 12.0)).abs() < 0.01, "a right control is flush");
        let rule = at("cmd-separator-0");
        assert!(rule.is_some(), "the separator rule is drawn");
        assert_eq!(rule.map(|r| (r.rect[2], r.rect[3])), Some((1.0, 18.0)));
        let delete = at("cmd-delete").unwrap_or_else(|| panic!("no delete"));
        let refresh = at("cmd-refresh").unwrap_or_else(|| panic!("no refresh"));
        assert!(delete.rect[0] > refresh.rect[0], "commands keep their order");
        assert!(delete.rect[0] < search.rect[0], "commands sit to the left of the right group");
    }
}
