//! Declarative layout blocks for a Windows 7 screen: stacks, sections, panels, key/value
//! rows, dividers and metric rows. Every helper returns an `El` painted from the kit's
//! tokens, so a screen is assembled by composition instead of by hand.
//!
//! ```ignore
//! let k = Kit::win7(false);
//! vstack(12.0)
//!     .child(section(&k, "Connection", panel(&k, kv_row(&k, "Server", "win7.local"))))
//!     .child(metric_row([StatCard::new("Jobs", "12").build(&k)]));
//! ```

use rune::{El, col, el, row, text};

use crate::Kit;

/// Points between the tiles of [`metric_row`].
pub const METRIC_GAP: f32 = 12.0;

/// A column that stacks its children `gap` points apart and fills the parent's width.
pub fn vstack(gap: f32) -> El {
    col().w_full().gap(gap.max(0.0))
}

/// A row that places its children `gap` points apart, centred vertically and full width.
pub fn hstack(gap: f32) -> El {
    row().w_full().center_y().gap(gap.max(0.0))
}

/// A titled group: a medium-weight heading over `child`, named for assistive technology.
pub fn section(k: &Kit, title: impl Into<String>, child: El) -> El {
    let title = title.into();
    col()
        .role("group")
        .label(title.clone())
        .w_full()
        .gap(8.0)
        .child(text(title).key("section-title").font(k.ty.ui_medium).color(k.c.text_base))
        .child(child)
}

/// An elevated card: `bg_base`, a 1 pt `border_base` edge, the kit's medium radius and one
/// raised elevation.
pub fn panel(k: &Kit, child: El) -> El {
    let panel = col()
        .w_full()
        .gap(8.0)
        .padding(12.0)
        .radius(k.radius.md)
        .fill(k.c.bg_base)
        .border(1.0, k.c.border_base)
        .child(child);
    k.elevate(panel, &k.elevation.raised)
}

/// A label and its value on one line: the label in `text_muted` over a fixed 140 pt, the value
/// in `text_base` taking the rest. Both truncate instead of overflowing.
pub fn kv_row(k: &Kit, label: impl Into<String>, value: impl Into<String>) -> El {
    row()
        .w_full()
        .h(k.ty.ui.line_height + 8.0)
        .gap(12.0)
        .center_y()
        .child(text(label).key("kv-label").w(140.0).font(k.ty.ui).color(k.c.text_muted).truncate())
        .child(text(value).key("kv-value").grow(1.0).min_w(0.0).font(k.ty.ui).color(k.c.text_base).truncate())
}

/// Takes the free space along the parent's main axis.
pub fn spacer() -> El {
    el().grow(1.0).a11y_hidden()
}

/// A 1 pt horizontal hairline in `border_base`.
pub fn h_divider(k: &Kit) -> El {
    el().role("separator").w_full().h(1.0).fill(k.c.border_base)
}

/// A 1 pt vertical hairline in `border_base`, as tall as its parent.
pub fn v_divider(k: &Kit) -> El {
    el().role("separator").w(1.0).h_full().fill(k.c.border_base)
}

/// A row of KPI tiles: each child takes an equal share of the width, [`METRIC_GAP`] apart.
pub fn metric_row(children: impl IntoIterator<Item = El>) -> El {
    row().w_full().gap(METRIC_GAP).items_stretch().children(children.into_iter().map(|e| e.grow(1.0)))
}

#[cfg(test)]
mod tests {
    use rune::{Cx, El, Env, Runtime, col, el, row};

    use super::*;

    const W: f32 = 400.0;
    const H: f32 = 300.0;

    fn run(view: fn(&(), &mut Cx<()>) -> El) -> Runtime<()> {
        let mut rt = Runtime::new((), view, (W, H), Env { system_dark: false, scale: 1.0 });
        rt.frame(0.0);
        rt
    }

    fn at(rt: &Runtime<()>, key: &str) -> [f32; 4] {
        let els = rt.elements();
        els.iter().find(|e| e.key.as_deref() == Some(key)).map(|e| e.rect)
            .unwrap_or_else(|| panic!("missing {key}"))
    }

    fn text_of(rt: &Runtime<()>, key: &str) -> Option<String> {
        let els = rt.elements();
        els.iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.text.clone())
    }

    fn stack_view(_: &(), _: &mut Cx<()>) -> El {
        col()
            .items_start()
            .child(vstack(8.0).child(el().key("a").size(20.0, 20.0)).child(el().key("b").size(20.0, 20.0)))
            .child(hstack(6.0).child(el().key("c").size(20.0, 20.0)).child(el().key("d").size(20.0, 20.0)))
    }

    #[test]
    fn stacks_space_their_children_by_the_gap() {
        let rt = run(stack_view);
        let (a, b) = (at(&rt, "a"), at(&rt, "b"));
        assert_eq!(b[1] - (a[1] + a[3]), 8.0, "vstack gap");
        let (c, d) = (at(&rt, "c"), at(&rt, "d"));
        assert_eq!(d[0] - (c[0] + c[2]), 6.0, "hstack gap");
        assert_eq!(c[1], d[1], "hstack centres its children on one line");
    }

    fn section_view(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::win7(false);
        section(&k, "Connection", el().key("body").size(30.0, 12.0))
    }

    #[test]
    fn sections_name_themselves_and_hold_their_child() {
        let rt = run(section_view);
        let els = rt.elements();
        let group = els
            .iter()
            .find(|e| e.role == "group" && e.label.as_deref() == Some("Connection"))
            .unwrap_or_else(|| panic!("no section group"));
        assert!(group.rect[3] > 20.0);
        assert_eq!(text_of(&rt, "section-title").as_deref(), Some("Connection"));
        assert_eq!(at(&rt, "body")[3], 12.0);
    }

    fn panel_view(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::win7(false);
        col().child(panel(&k, el().key("p-inner").size(40.0, 20.0)))
    }

    #[test]
    fn panels_pad_and_surround_their_child() {
        let rt = run(panel_view);
        let els = rt.elements();
        let inner = els.iter().position(|e| e.key.as_deref() == Some("p-inner")).unwrap_or_else(|| panic!("no child"));
        let parent = els[inner].parent.unwrap_or_else(|| panic!("no parent"));
        let panel = &els[parent];
        assert_eq!(panel.fill, Kit::win7(false).c.bg_base);
        assert_eq!(panel.rect[2], W, "a panel takes the parent's width");
        assert_eq!(panel.rect[3], 20.0 + 24.0, "12 pt of padding above and below the child");
        assert_eq!(els[inner].rect[1] - panel.rect[1], 12.0);
    }

    fn kv_view(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::win7(false);
        kv_row(&k, "Server", "win7.local")
    }

    #[test]
    fn key_value_rows_align_label_and_value() {
        let rt = run(kv_view);
        let (label, value) = (at(&rt, "kv-label"), at(&rt, "kv-value"));
        assert_eq!(text_of(&rt, "kv-label").as_deref(), Some("Server"));
        assert_eq!(text_of(&rt, "kv-value").as_deref(), Some("win7.local"));
        assert_eq!(label[2], 140.0);
        assert_eq!(value[0], label[0] + 140.0 + 12.0, "the value follows the label and its gap");
        assert_eq!(value[2], W - 152.0);
        assert_eq!(label[1], value[1], "both sit on one line");
    }

    fn divider_view(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::win7(false);
        col().items_start().gap(4.0).child(h_divider(&k)).child(row().h(50.0).child(v_divider(&k)))
    }

    #[test]
    fn dividers_are_one_point_hairlines() {
        let rt = run(divider_view);
        let rules: Vec<_> = rt.elements().into_iter().filter(|e| e.role == "separator").collect();
        assert_eq!(rules.len(), 2);
        assert_eq!((rules[0].rect[2], rules[0].rect[3]), (W, 1.0), "horizontal rule");
        assert_eq!((rules[1].rect[2], rules[1].rect[3]), (1.0, 50.0), "vertical rule");
    }

    fn metric_view(_: &(), _: &mut Cx<()>) -> El {
        metric_row([el().key("m1").h(20.0), el().key("m2").h(20.0), el().key("m3").h(20.0)])
    }

    #[test]
    fn metric_rows_share_the_width_between_tiles() {
        let rt = run(metric_view);
        let (m1, m2, m3) = (at(&rt, "m1"), at(&rt, "m2"), at(&rt, "m3"));
        let each = (W - 2.0 * METRIC_GAP) / 3.0;
        for tile in [m1, m2, m3] {
            assert!((tile[2] - each).abs() < 0.01, "tile width {} vs {each}", tile[2]);
        }
        assert!((m2[0] - (m1[0] + m1[2]) - METRIC_GAP).abs() < 0.05, "uniform gap between tiles");
        assert!((m3[0] - (m2[0] + m2[2]) - METRIC_GAP).abs() < 0.05, "uniform gap between tiles");
    }

    fn spacer_view(_: &(), _: &mut Cx<()>) -> El {
        col().items_start().child(
            row()
                .w(200.0)
                .child(el().key("lead").size(20.0, 10.0))
                .child(spacer())
                .child(el().key("trail").size(20.0, 10.0)),
        )
    }

    #[test]
    fn a_spacer_pushes_its_siblings_apart() {
        let rt = run(spacer_view);
        assert_eq!(at(&rt, "trail")[0], 180.0, "the trailing element sits flush with the 200 pt row");
        assert_eq!(at(&rt, "lead")[0], 0.0);
    }
}
