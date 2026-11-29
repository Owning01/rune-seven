//! Accordion (`@opencode/ui` data-display/accordion): bordered stacked triggers whose content
//! opens below, sharing borders, with rounded outer corners.
//!
//! [`Disclosure`] is the single-section form: a controlled `open`, a toggle callback and content
//! that is only built while the section is open.

use rune::{El, Tx, col, icon, row, text};

use crate::badge::{Badge, BadgeSize};
use crate::{Acts, Kit, State};

pub struct AccordionItem {
    title: String,
    expanded: bool,
    content: Vec<El>,
    state: State,
    acts: Acts,
}

impl AccordionItem {
    pub fn new(title: impl Into<String>) -> AccordionItem {
        AccordionItem {
            title: title.into(),
            expanded: false,
            content: Vec::new(),
            state: State::Rest,
            acts: Acts::default(),
        }
    }
    pub fn expanded(mut self, e: bool) -> Self {
        self.expanded = e;
        self
    }
    pub fn child(mut self, c: El) -> Self {
        self.content.push(c);
        self
    }
    pub fn state(mut self, s: State) -> Self {
        self.state = s;
        self
    }
    pub fn disabled(mut self, d: bool) -> Self {
        if d {
            self.state = State::Disabled;
        }
        self
    }
    pub fn on_toggle<S: 'static>(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.acts.press(f);
        self
    }
    pub fn on_toggle_tx<S: 'static>(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.acts.press_tx(f);
        self
    }
}

pub struct Accordion {
    items: Vec<AccordionItem>,
    width: Option<f32>,
}

impl Accordion {
    pub fn new() -> Accordion {
        Accordion { items: Vec::new(), width: None }
    }
    pub fn item(mut self, i: AccordionItem) -> Self {
        self.items.push(i);
        self
    }
    pub fn width(mut self, w: f32) -> Self {
        self.width = Some(w);
        self
    }

    pub fn build(self, k: &Kit) -> El {
        let c = &k.c;
        let r = k.radius.lg;
        let n = self.items.len();
        let mut root = col().role("group").items_stretch();
        root = match self.width {
            Some(w) => root.w(w),
            None => root.w_full(),
        };
        for (i, item) in self.items.into_iter().enumerate() {
            let (first, last) = (i == 0, i + 1 == n);
            let bottom = if last && !item.expanded { r } else { 0.0 };
            let top = if first { r } else { 0.0 };
            let enabled = item.state != State::Disabled;
            let mut trigger = row()
                .key("trigger")
                .role("button")
                .label(item.title.clone())
                .expanded(item.expanded)
                .focusable(enabled)
                .focus_ring(2.0, -2.0, c.border_focus)
                .disabled(!enabled)
                .h(32.0)
                .px(12.0)
                .py(8.0)
                .center_y()
                .justify_between()
                .corners([top, top, bottom, bottom])
                .fill(if item.state == State::Hover { c.hover } else { c.bg_base })
                .border(1.0, c.border_base)
                .token_motion(k.motion.control)
                .child(text(item.title.clone()).key("title").font(k.ty.text_small).color(c.text_base).a11y_hidden());
            if item.state == State::Rest {
                trigger = trigger.hover(c.hover);
            }
            let trigger = item.acts.apply(trigger, enabled);
            let mut e = col().key(format!("item{i}")).items_stretch().child(trigger);
            if i > 0 {
                e = e.mt(-1.0);
            }
            if item.expanded {
                let b = if last { r } else { 0.0 };
                // The content's own top border would double the trigger's (both translucent):
                // draw it one point up and clip that row away, as CSS's `border-top: 0` does.
                e = e.child(
                    col().key("content-clip").clip_soft(0.0).child(
                        col()
                            .key("content")
                            .role("region")
                            .label(item.title)
                            .corners([0.0, 0.0, b, b])
                            .fill(c.layer_01)
                            .border(1.0, c.border_base)
                            .mt(-1.0)
                            // Same inset as `Disclosure`'s body, plus the one point the
                            // negative top margin took back: a caller hands over content, not
                            // a box, so a bare line of text must not sit on the borders. The
                            // body is taller than its text by 6 + 8, which is what keeps
                            // ascenders and descenders off both rules at every font scale.
                            .pt(7.0)
                            .pb(8.0)
                            .px(12.0)
                            .children(item.content),
                    ),
                );
            }
            root = root.child(e);
        }
        root
    }
}

impl Default for Accordion {
    fn default() -> Self {
        Self::new()
    }
}

/// A section's body, built only while the section is open.
type Content = Box<dyn FnOnce(&Kit) -> El>;

/// One collapsible section whose content is built only while it is open: the Windows 7
/// expander a settings pane or a wizard step is made of.
///
/// `open` and `on_toggle` are the whole contract: the app owns the state, and the content
/// closure runs only on the frames where the section is open, so a closed section costs
/// nothing to build. Set `badge` to keep a count on the header row.
///
/// ```ignore
/// Disclosure::new("Advanced", s.advanced)
///     .badge("3")
///     .on_toggle(|s: &mut App| s.advanced = !s.advanced)
///     .content(|k| text("Retries").font(k.ty.small).color(k.c.text_muted))
///     .build(&Kit::win7(false));
/// ```
pub struct Disclosure {
    title: String,
    open: bool,
    badge: Option<String>,
    state: State,
    content: Option<Content>,
    children: Vec<El>,
    acts: Acts,
}

impl Disclosure {
    pub fn new(title: impl Into<String>, open: bool) -> Disclosure {
        Disclosure {
            title: title.into(),
            open,
            badge: None,
            state: State::Rest,
            content: None,
            children: Vec::new(),
            acts: Acts::default(),
        }
    }
    /// A count or a short state on the header, right of the title.
    pub fn badge(mut self, badge: impl Into<String>) -> Self {
        self.badge = Some(badge.into());
        self
    }
    /// The section's content, built only while it is open.
    pub fn content(mut self, f: impl FnOnce(&Kit) -> El + 'static) -> Self {
        self.content = Some(Box::new(f));
        self
    }
    /// Content that is already built. It is dropped unshown while the section is closed, so a
    /// heavy body wants [`Self::content`].
    pub fn child(mut self, child: El) -> Self {
        self.children.push(child);
        self
    }
    /// A forced visual state ([`State::Hover`], [`State::Disabled`]) for galleries and stories.
    pub fn state(mut self, state: State) -> Self {
        self.state = state;
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        if disabled {
            self.state = State::Disabled;
        }
        self
    }
    /// Called when the header is pressed; flip the app's `open` there.
    pub fn on_toggle<S: 'static>(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.acts.press(f);
        self
    }
    pub fn on_toggle_tx<S: 'static>(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.acts.press_tx(f);
        self
    }

    pub fn build(self, k: &Kit) -> El {
        let c = &k.c;
        let radius = k.radius.sm;
        let enabled = self.state != State::Disabled;
        let hovered = self.state == State::Hover;
        let glyph = if self.open { k.glyph.triangle_down } else { k.glyph.triangle_right };
        let mut header = row()
            .key("disclosure-header")
            .role("button")
            .label(self.title.clone())
            .expanded(self.open)
            .focusable(enabled)
            .focus_ring(2.0, 1.0, c.border_focus)
            .disabled(!enabled)
            .w_full()
            .h(28.0)
            .px(8.0)
            .gap(8.0)
            .center_y()
            .fill(if hovered { c.layer_03 } else { c.layer_02 })
            .border(1.0, c.border_base)
            // The header's bottom edge belongs to the body while the section is open.
            .corners(if self.open { [radius, radius, 0.0, 0.0] } else { [radius, radius, radius, radius] })
            .child(icon(glyph, 10.0).key("disclosure-chevron").color(c.icon_muted).a11y_hidden())
            .child(
                text(self.title.clone())
                    .key("disclosure-title")
                    .font(k.ty.text_small_medium)
                    .color(c.text_base)
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .truncate()
                    .a11y_hidden(),
            );
        if let Some(badge) = &self.badge {
            header = header.child(Badge::new(badge.clone()).size(BadgeSize::Md).build(k).a11y_hidden());
        }
        if enabled && self.state == State::Rest {
            header = header.hover(c.hover);
        }
        let header = self.acts.apply(header, enabled);

        let mut root = col().key("disclosure").w_full().items_stretch().child(header);
        if self.open {
            let mut body = col()
                .key("disclosure-body")
                .role("region")
                .label(self.title)
                .w_full()
                .items_stretch()
                .gap(6.0)
                .pl(8.0)
                .pr(8.0)
                .pt(6.0)
                .pb(8.0);
            if let Some(f) = self.content {
                body = body.child(f(k));
            }
            body = body.children(self.children);
            root = root.child(body);
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use rune::{Cx, El, Env, Runtime, col, text};

    use super::*;
    use crate::win7::FontScale;

    fn view(s: &(bool, bool), _: &mut Cx<(bool, bool)>) -> El {
        let k = Kit::win7(false);
        col()
            .w_full()
            .gap(8.0)
            .child(
                Disclosure::new("Advanced", s.0)
                    .badge("3")
                    .on_toggle(|st: &mut (bool, bool)| st.0 = !st.0)
                    .content(|k| text("Retries").key("retries").font(k.ty.small).color(k.c.text_muted))
                    .build(&k)
                    .key("advanced"),
            )
            .child(Disclosure::new("Closed", s.1).content(|_| text("never built").key("never")).build(&k).key("closed"))
    }

    #[test]
    fn an_open_section_builds_its_body_and_a_closed_one_does_not() {
        let mut rt = Runtime::new((true, false), view, (320.0, 200.0), Env::new(false, 1.0));
        rt.frame(0.0);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key)).cloned();
        assert!(at("disclosure-body").is_some());
        assert!(at("retries").is_some(), "an open section builds its content");
        assert!(at("never").is_none(), "a closed section never runs its content closure");
        let header = at("disclosure-header").unwrap_or_else(|| panic!("no header"));
        assert_eq!(header.role, "button");
        assert_eq!(header.expanded, Some(true));
        assert_eq!(header.label.as_deref(), Some("Advanced"));
        let body = at("disclosure-body").unwrap_or_else(|| panic!("no body"));
        assert_eq!(body.role, "region");
        assert!(body.rect[1] >= header.rect[1] + header.rect[3] - 1.0, "the body follows its header");
        let chevron = at("disclosure-chevron").unwrap_or_else(|| panic!("no chevron"));
        let title = at("disclosure-title").unwrap_or_else(|| panic!("no title"));
        assert!(chevron.rect[0] < title.rect[0], "the chevron leads the title");
        assert!(title.rect[0] + title.rect[2] <= body.rect[0] + body.rect[2], "the title stays inside the section");
    }

    #[test]
    fn pressing_the_header_toggles_the_section() {
        let mut rt = Runtime::new((false, true), view, (320.0, 200.0), Env::new(false, 1.0));
        rt.frame(0.0);
        assert!(rt.elements().iter().all(|e| e.key.as_deref() != Some("retries")), "closed at rest");
        let (x, y) = rt.find("disclosure-header").unwrap_or_else(|| panic!("no header"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        assert!(rt.state.0, "the press reached on_toggle");
        assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("retries")), "and the body is built");
    }

    #[test]
    fn a_closed_section_drops_its_closure_without_calling_it() {
        let called = Rc::new(Cell::new(0u8));
        let flag = called.clone();
        let k = Kit::win7(false);
        Disclosure::new("Closed", false)
            .content(move |_| {
                flag.set(1);
                text("body")
            })
            .build(&k);
        assert_eq!(called.get(), 0, "a closed section never runs its content");
        let opened = Rc::new(Cell::new(0u8));
        let set = opened.clone();
        Disclosure::new("Open", true)
            .content(move |_| {
                set.set(1);
                text("body")
            })
            .build(&k);
        assert_eq!(opened.get(), 1, "an open section runs it once, at build time");
    }

    #[test]
    fn an_open_accordion_insets_its_body_from_both_rules() {
        // A caller hands over content, not a box. A bare line of text in an open section must
        // still clear the header's rule above and its own border below: without the inset the
        // ascenders sat on one line and the descenders on the other.
        fn stacked(_: &(), _: &mut Cx<()>) -> El {
            let k = Kit::win7(false);
            Accordion::new()
                .item(
                    AccordionItem::new("Open")
                        .expanded(true)
                        .child(text("A body line.").key("bare-line")),
                )
                .item(AccordionItem::new("Closed"))
                .build(&k)
                .key("stacked")
        }
        for scale in [FontScale::Normal, FontScale::Large] {
            let k = Kit::win7(false).with_font_scale(scale);
            let mut rt = Runtime::new((), stacked, (360.0, 300.0), Env::new(false, 1.0));
            rt.frame(0.0);
            let els = rt.elements();
            let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key)).cloned();
            let body = at("content").unwrap_or_else(|| panic!("no content at {scale:?}"));
            let line = at("bare-line").unwrap_or_else(|| panic!("no line at {scale:?}"));
            let top = line.rect[1] - body.rect[1];
            let bottom = (body.rect[1] + body.rect[3]) - (line.rect[1] + line.rect[3]);
            assert!(top >= 4.0, "the body clears the header rule above at {scale:?}: {top}");
            assert!(bottom >= 4.0, "and its own border below at {scale:?}: {bottom}");
            let left = line.rect[0] - body.rect[0];
            assert!(left >= 8.0, "the text clears the side borders at {scale:?}: {left}");
            let _ = &k;
        }
    }

    fn dark_view(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::win7(true);
        col().w_full().child(
            Disclosure::new("Advanced", true)
                .content(|k| text("Retries").key("retries").font(k.ty.small).color(k.c.text_muted))
                .build(&k)
                .key("advanced"),
        )
    }

    #[test]
    fn the_dark_kit_paints_an_opaque_header() {
        let mut rt = Runtime::new((), dark_view, (320.0, 160.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key)).cloned();
        let k = Kit::win7(true);
        let header = at("disclosure-header").unwrap_or_else(|| panic!("no header"));
        assert_eq!(header.fill, k.c.layer_02);
        assert_eq!(header.fill.a, 1.0, "an opaque header");
        assert_eq!(at("disclosure-title").unwrap_or_else(|| panic!("no title")).text_color, Some(k.c.text_base));
        assert_eq!(at("retries").unwrap_or_else(|| panic!("no body")).text_color, Some(k.c.text_muted));
    }
}
