//! Breadcrumbs: the path to the view on screen, each earlier segment a link and the last one
//! the page itself.
//!
//! ```ignore
//! Breadcrumbs::new()
//!     .segment("Inicio")
//!     .segment("Proyectos")
//!     .segment("notas.txt")
//!     .on_press(|s: &mut App, index, name| s.open(index, name))
//!     .build(&Kit::win7(false));
//! ```

use std::rc::Rc;

use rune::{El, row, text};

use crate::{Kit, press_over};

/// The separator between segments.
const SEPARATOR: &str = "›";

/// What a segment's press tells the app: the state, the index and the segment's text.
type NavigateFn<S> = Rc<dyn Fn(&mut S, usize, &str)>;

/// A trail of segments: the earlier ones pressable, the last one the page itself, in the base
/// ink at the medium weight.
pub struct Breadcrumbs<S = ()> {
    segments: Vec<String>,
    navigate: Option<NavigateFn<S>>,
    label: Option<String>,
}

impl Breadcrumbs<()> {
    pub fn new() -> Breadcrumbs {
        Breadcrumbs { segments: Vec::new(), navigate: None, label: None }
    }
}

impl<S: 'static> Breadcrumbs<S> {
    /// A segment after the ones already added.
    pub fn segment(mut self, segment: impl Into<String>) -> Self {
        self.segments.push(segment.into());
        self
    }
    /// Several segments after the ones already added.
    pub fn segments<I, T>(mut self, segments: I) -> Self
    where
        I: IntoIterator<Item = T>,
        T: Into<String>,
    {
        self.segments.extend(segments.into_iter().map(Into::into));
        self
    }
    /// The trail's name for assistive technology ("Ubicación" unless set).
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
    /// Called with a segment's index and its text when an earlier segment is pressed.
    pub fn on_press<A: 'static>(self, f: impl Fn(&mut A, usize, &str) + 'static) -> Breadcrumbs<A> {
        Breadcrumbs { segments: self.segments, navigate: Some(Rc::new(f)), label: self.label }
    }

    pub fn build(self, k: &Kit) -> El {
        let c = &k.c;
        let navigate = self.navigate;
        let n = self.segments.len();
        let name = self.label.clone().unwrap_or_else(|| "Breadcrumb".to_owned());
        let mut root = row().key("breadcrumbs").role("navigation").label(name).gap(6.0).center_y().h(20.0);
        for (i, segment) in self.segments.into_iter().enumerate() {
            if i > 0 {
                root = root.child(
                    text(SEPARATOR)
                        .key(format!("breadcrumb-separator{i}"))
                        .font(k.ty.small)
                        .color(c.text_faint)
                        .a11y_hidden(),
                );
            }
            if i + 1 == n {
                root = root.child(
                    text(segment)
                        .key(format!("breadcrumb{i}"))
                        .font(k.ty.text_small_medium)
                        .color(c.text_base)
                        .truncate(),
                );
                continue;
            }
            let presses = navigate.is_some();
            let mut crumb = row()
                .key(format!("breadcrumb{i}"))
                .role("link")
                .label(segment.clone())
                .focusable(presses)
                .focus_ring(2.0, 1.0, c.border_focus)
                .h(20.0)
                .px(4.0)
                .radius(k.radius.xs)
                .center_y()
                .child(
                    text(segment.clone())
                        .key(format!("breadcrumb-text{i}"))
                        .font(k.ty.text_small)
                        .color(c.text_muted)
                        .a11y_hidden(),
                );
            if presses {
                crumb = crumb.hover(c.hover).press(press_over(c.hover, c.pressed));
            }
            if let Some(navigate) = &navigate {
                let navigate = navigate.clone();
                crumb = crumb.on_press(move |s: &mut S| navigate(s, i, &segment));
            }
            root = root.child(crumb);
        }
        root
    }
}

impl Default for Breadcrumbs<()> {
    fn default() -> Self {
        Breadcrumbs::new()
    }
}

#[cfg(test)]
mod tests {
    use rune::{Cx, El, Env, Runtime, col};

    use super::*;

    #[derive(Default)]
    struct App {
        at: Option<usize>,
    }

    fn view(_: &App, _: &mut Cx<App>) -> El {
        let k = Kit::win7(false);
        col().items_start().child(
            Breadcrumbs::new()
                .segment("Inicio")
                .segment("Proyectos")
                .segment("notas.txt")
                .on_press(|s: &mut App, index, _| s.at = Some(index))
                .build(&k)
                .key("crumbs"),
        )
    }

    #[test]
    fn the_trail_draws_links_then_the_page_itself() {
        let mut rt = Runtime::new(App::default(), view, (420.0, 120.0), Env::new(false, 1.0));
        rt.frame(0.0);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key)).cloned();
        let root = at("crumbs").unwrap_or_else(|| panic!("no trail"));
        assert_eq!(root.role, "navigation");
        assert_eq!(root.label.as_deref(), Some("Breadcrumb"));
        let (first, second, last) = (
            at("breadcrumb0").unwrap_or_else(|| panic!("no first")),
            at("breadcrumb1").unwrap_or_else(|| panic!("no second")),
            at("breadcrumb2").unwrap_or_else(|| panic!("no last")),
        );
        assert_eq!(first.role, "link");
        assert_eq!(second.role, "link");
        assert_eq!(last.role, "text", "the page you are on is not a link");
        assert_eq!(last.text.as_deref(), Some("notas.txt"));
        let k = Kit::win7(false);
        assert_eq!(last.text_color, Some(k.c.text_base), "the page reads in the base ink");
        assert_eq!(
            at("breadcrumb-text0").unwrap_or_else(|| panic!("no first text")).text_color,
            Some(k.c.text_muted),
            "earlier segments stay quiet"
        );
        assert!(first.rect[0] < second.rect[0] && second.rect[0] < last.rect[0], "segments follow the arrow");
        for i in 1..3 {
            let separator = at(&format!("breadcrumb-separator{i}")).unwrap_or_else(|| panic!("no separator {i}"));
            assert_eq!(separator.text.as_deref(), Some("›"));
        }
    }

    #[test]
    fn pressing_an_earlier_segment_reports_its_index() {
        let mut rt = Runtime::new(App::default(), view, (420.0, 120.0), Env::new(false, 1.0));
        rt.frame(0.0);
        let (x, y) = rt.find("breadcrumb1").unwrap_or_else(|| panic!("no crumb"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        assert_eq!(rt.state.at, Some(1));
    }

    fn dark_view(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::win7(true);
        col().items_start().child(
            Breadcrumbs::new()
                .segment("Inicio")
                .segment("notas.txt")
                .on_press(|_: &mut (), _, _| {})
                .build(&k)
                .key("crumbs"),
        )
    }

    #[test]
    fn the_dark_kit_keeps_both_inks_apart() {
        let mut rt = Runtime::new((), dark_view, (420.0, 120.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key)).cloned();
        let k = Kit::win7(true);
        assert_eq!(at("breadcrumb-text0").unwrap_or_else(|| panic!("no first")).text_color, Some(k.c.text_muted));
        let last = at("breadcrumb1").unwrap_or_else(|| panic!("no last"));
        assert_eq!(last.text_color, Some(k.c.text_base), "the page itself stays in the base ink");
        assert_ne!(k.c.text_base, k.c.text_muted, "the two inks stay apart on a dark window");
    }
}
