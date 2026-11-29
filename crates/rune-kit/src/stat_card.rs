//! StatCard: a Windows 7 KPI tile. A label, a large value and optional subtitle and delta,
//! with a short accent rule and one crisp elevation. The tile is full width and shrinks to a
//! share of a row, so three of them side by side never overflow.
//!
//! ```ignore
//! StatCard::new("Active jobs", "128")
//!     .subtitle("of 240 queued")
//!     .delta("+12%")
//!     .delta_color(Kit::win7(false).c.success.icon)
//!     .build(&Kit::win7(false))
//! ```

use rune::{Color, El, TextStyle, col, el, row, text};

use crate::Kit;

/// A single KPI tile. The root is unkeyed; key the result (`.build(k).key("jobs")`) when
/// cards can reorder in a list.
pub struct StatCard {
    label: String,
    value: String,
    delta: Option<String>,
    delta_color: Option<Color>,
    subtitle: Option<String>,
    accent: Option<Color>,
    grow: f32,
    min_w: f32,
}

impl StatCard {
    /// Start a card with its caption and its headline value.
    pub fn new(label: impl Into<String>, value: impl Into<String>) -> StatCard {
        StatCard {
            label: label.into(),
            value: value.into(),
            delta: None,
            delta_color: None,
            subtitle: None,
            accent: None,
            grow: 0.0,
            min_w: 0.0,
        }
    }

    /// A change indicator, e.g. `"+12%"` or `"-3 ms"`.
    pub fn delta(mut self, text: impl Into<String>) -> Self {
        self.delta = Some(text.into());
        self
    }

    /// The change indicator's ink; defaults to `text_muted`. Pass a state's `icon` or `fg`.
    pub fn delta_color(mut self, c: Color) -> Self {
        self.delta_color = Some(c);
        self
    }

    /// A quiet line of context below the value, e.g. `"of 240 queued"`.
    pub fn subtitle(mut self, text: impl Into<String>) -> Self {
        self.subtitle = Some(text.into());
        self
    }

    /// The colour of the short rule at the top; defaults to `icon_accent`.
    pub fn accent(mut self, c: Color) -> Self {
        self.accent = Some(c);
        self
    }

    /// The share of a row's free width the card takes. 0 (the default) leaves the card full
    /// width, so siblings share the row by shrinking instead.
    pub fn grow(mut self, g: f32) -> Self {
        self.grow = if g.is_finite() { g.max(0.0) } else { 0.0 };
        self
    }

    /// The narrowest the card shrinks to; 0 by default, so tiles in a row never overflow it.
    pub fn min_w(mut self, w: f32) -> Self {
        self.min_w = if w.is_finite() { w.max(0.0) } else { 0.0 };
        self
    }

    pub fn build(self, k: &Kit) -> El {
        let c = &k.c;
        let label = self.label.clone();
        let accent = self.accent.unwrap_or(c.icon_accent);
        let delta_ink = self.delta_color.unwrap_or(c.text_muted);

        // The value scales from the kit's body type: no raw sizes or colours outside the kit.
        let value_font = TextStyle {
            size: k.ty.body.size * 1.6,
            line_height: k.ty.body.line_height * 1.6,
            ..k.ty.body_medium
        };

        let mut body = col().key("stat-body").grow(1.0).min_w(0.0).gap(4.0);
        body = body.child(text(label.clone()).key("label").font(k.ty.small).color(c.text_muted).truncate());
        body = body.child(text(self.value).key("value").font(value_font).color(c.text_base).truncate());
        if let Some(subtitle) = self.subtitle {
            body = body.child(text(subtitle).key("subtitle").font(k.ty.small).color(c.text_muted).truncate());
        }
        if let Some(delta) = self.delta {
            body = body.child(
                row()
                    .key("delta")
                    .shrink()
                    .center_y()
                    .gap(4.0)
                    .h(k.ty.small.line_height + 4.0)
                    .px(6.0)
                    .radius(k.radius.xs)
                    .fill(c.layer_02)
                    .child(text(delta).key("delta-text").font(k.ty.small_medium).color(delta_ink).truncate()),
            );
        }

        let rule = el().key("accent").w(24.0).h(2.0).radius(1.0).fill(accent).a11y_hidden();
        let mut root = col()
            .role("group")
            .label(label)
            .w_full()
            .shrink()
            .gap(10.0)
            .px(14.0)
            .py(12.0)
            .radius(k.radius.md)
            .fill(c.bg_base)
            .border(1.0, c.border_base)
            .child(rule)
            .child(body);
        if self.grow > 0.0 {
            root = root.grow(self.grow);
        }
        if self.min_w > 0.0 {
            root = root.min_w(self.min_w);
        }
        crate::shadows(k, root, &k.elevation.raised)
    }
}

impl Default for StatCard {
    fn default() -> Self {
        Self::new("", "")
    }
}

#[cfg(test)]
mod tests {
    use rune::{Cx, El, Env, Runtime, col, row};

    use super::*;

    fn view(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::win7(false);
        let card = StatCard::new("Active jobs", "128")
            .subtitle("of 240 queued")
            .delta("+12%")
            .delta_color(k.c.success.icon)
            .accent(k.c.bg_accent)
            .build(&k)
            .key("jobs");
        col().items_start().child(card)
    }

    #[test]
    fn stat_card_builds_its_kpi_tree() {
        let mut rt = Runtime::new((), view, (400.0, 200.0), Env { system_dark: false, scale: 1.0 });
        rt.frame(0.0);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key));
        for key in ["jobs", "accent", "stat-body", "label", "value", "subtitle", "delta", "delta-text"] {
            assert!(at(key).is_some(), "missing {key}");
        }
        let value = at("value").unwrap_or_else(|| panic!("no value"));
        assert_eq!(value.text.as_deref(), Some("128"));
        let label = at("label").unwrap_or_else(|| panic!("no label"));
        assert_eq!(label.text.as_deref(), Some("Active jobs"));
        let delta = at("delta-text").unwrap_or_else(|| panic!("no delta"));
        assert_eq!(delta.text.as_deref(), Some("+12%"));
        let root = at("jobs").unwrap_or_else(|| panic!("no card"));
        assert_eq!(root.role, "group");
        assert!(root.rect[3] > 40.0, "a KPI tile has room for label, value and delta");
    }

    fn three_view(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::win7(false);
        let card = |label: &str, value: &str, key: &str| {
            StatCard::new(label.to_owned(), value.to_owned()).build(&k).key(key)
        };
        row().w_full().gap(12.0).child(card("Queued", "12", "c1")).child(card("Printing", "1", "c2"))
            .child(card("Failed", "3", "c3"))
    }

    #[test]
    fn three_tiles_share_a_row_without_overflowing() {
        const W: f32 = 480.0;
        let mut rt = Runtime::new((), three_view, (W, 200.0), Env { system_dark: false, scale: 1.0 });
        rt.frame(0.0);
        let els = rt.elements();
        let cards: Vec<_> =
            els.iter().filter(|e| matches!(e.key.as_deref(), Some("c1" | "c2" | "c3"))).collect();
        assert_eq!(cards.len(), 3);
        let each = (W - 24.0) / 3.0;
        for card in &cards {
            assert!((card.rect[2] - each).abs() < 0.01, "tile width {} vs {each}", card.rect[2]);
        }
        let right = cards[2].rect[0] + cards[2].rect[2];
        assert!(right <= W + 0.01, "the row ends inside the window: {right} vs {W}");
    }

    fn floor_view(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::win7(false);
        row()
            .w_full()
            .child(StatCard::new("Long label", "1").min_w(200.0).build(&k).key("floor"))
            .child(StatCard::new("Other", "2").build(&k).key("rest"))
    }

    #[test]
    fn a_minimum_width_keeps_a_tile_readable() {
        let mut rt = Runtime::new((), floor_view, (480.0, 200.0), Env { system_dark: false, scale: 1.0 });
        rt.frame(0.0);
        let els = rt.elements();
        let floor = els.iter().find(|e| e.key.as_deref() == Some("floor")).unwrap_or_else(|| panic!("no tile"));
        assert!(floor.rect[2] >= 200.0 - 0.01, "the floor holds: {}", floor.rect[2]);
    }
}
