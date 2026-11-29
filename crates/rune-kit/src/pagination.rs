//! A pagination bar for a Windows 7 list: a summary of the rows on screen, the page numbers
//! with an ellipsis when there are many, and `Anterior` / `Siguiente`.
//!
//! ```ignore
//! PaginationBar::new(s.page, pages, 240, 20)
//!     .on_page(|s: &mut App, page| s.page = page)
//!     .build(&Kit::win7(false));
//! ```

use std::rc::Rc;

use rune::{Align, El, Key, row, text};

use crate::{Kit, press_over};

/// How many page buttons fit before the numbers fold into an ellipsis.
const MAX_BUTTONS: usize = 7;

/// What a page request tells the app: the state and the page it asked for.
type PageFn<S> = Rc<dyn Fn(&mut S, usize)>;

/// The page numbers a bar shows for `page` of `total`, with `None` where an ellipsis stands in.
fn window(page: usize, total: usize) -> Vec<Option<usize>> {
    let total = total.max(1);
    if total <= MAX_BUTTONS {
        return (1..=total).map(Some).collect();
    }
    let page = page.max(1).min(total);
    let first = page.saturating_sub(1).max(2);
    let last = (page + 1).min(total - 1);
    let mut out = vec![Some(1)];
    if first > 2 {
        out.push(None);
    }
    for p in first..=last {
        out.push(Some(p));
    }
    if last + 1 < total {
        out.push(None);
    }
    out.push(Some(total));
    out
}

/// One page button: the current page filled with the accent, the others on the neutral fill.
fn page_button(k: &Kit, page: usize, current: bool, total: usize) -> El {
    let c = &k.c;
    let (fill, ink, border) = if current {
        (c.bg_accent, c.text_contrast, c.bg_accent)
    } else {
        (c.bg_button_neutral, c.text_base, c.border_base)
    };
    let label = if current { format!("Page {page}, current page") } else { format!("Page {page}") };
    let mut button = row()
        .key(format!("pagination-page{page}"))
        .role("button")
        .label(label)
        .position_in_set(page, total)
        .focusable(true)
        .size(24.0, 22.0)
        .center()
        .radius(k.radius.xs)
        .fill(fill)
        .border(1.0, border)
        .child(text(page.to_string()).font(k.ty.small_medium).color(ink).a11y_hidden());
    button = button.focus_ring(2.0, 1.0, c.border_focus);
    if !current {
        button = button.hover(c.hover).press(press_over(c.hover, c.pressed));
    }
    button
}

/// A step button (`Anterior` or `Siguiente`), dimmed when the step leaves the range.
fn step_button(k: &Kit, key: &str, label: &str, enabled: bool) -> El {
    let c = &k.c;
    let mut button = row()
        .key(key.to_owned())
        .role("button")
        .label(label.to_owned())
        .focusable(enabled)
        .focus_ring(2.0, 1.0, c.border_focus)
        .h(22.0)
        .px(8.0)
        .center()
        .radius(k.radius.xs)
        .fill(c.bg_button_neutral)
        .border(1.0, c.border_base)
        .child(text(label).font(k.ty.small_medium).color(c.text_base).a11y_hidden());
    if enabled {
        button = button.hover(c.hover).press(press_over(c.hover, c.pressed));
    } else {
        button = button.disabled(true).dim(0.45);
    }
    button
}

/// The bar under a list: `Mostrando 21-40 de 240` on the left, the pages on the right.
pub struct PaginationBar<S = ()> {
    page: usize,
    total_pages: usize,
    total_items: usize,
    page_size: usize,
    go: Option<PageFn<S>>,
    label: Option<String>,
}

impl PaginationBar<()> {
    /// `page` is 1-based; `page_size` of 0 is read as 1.
    pub fn new(page: usize, total_pages: usize, total_items: usize, page_size: usize) -> PaginationBar {
        PaginationBar { page, total_pages, total_items, page_size, go: None, label: None }
    }
}

impl<S: 'static> PaginationBar<S> {
    /// The bar's name for assistive technology ("Pagination" unless set).
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
    /// Called with the page the user asked for. The bar draws nothing until the app keeps it.
    pub fn on_page<A: 'static>(self, f: impl Fn(&mut A, usize) + 'static) -> PaginationBar<A> {
        PaginationBar {
            page: self.page,
            total_pages: self.total_pages,
            total_items: self.total_items,
            page_size: self.page_size,
            go: Some(Rc::new(f)),
            label: self.label,
        }
    }

    pub fn build(self, k: &Kit) -> El {
        let c = &k.c;
        let total_pages = self.total_pages.max(1);
        let page = self.page.max(1).min(total_pages);
        let page_size = self.page_size.max(1);
        let total_items = self.total_items;
        let start = if total_items == 0 { 0 } else { (page - 1) * page_size + 1 };
        let start = start.min(total_items);
        let end = if total_items == 0 { 0 } else { (start + page_size - 1).min(total_items) };
        let summary = if total_items == 0 {
            "Sin resultados".to_owned()
        } else {
            format!("Mostrando {start}-{end} de {total_items}")
        };
        let go = self.go;

        let mut root = row()
            .key("pagination")
            .role("navigation")
            .label(self.label.unwrap_or_else(|| "Pagination".to_owned()))
            .w_full()
            .gap(4.0)
            .center_y()
            .child(
                text(summary)
                    .key("pagination-summary")
                    .font(k.ty.small)
                    .color(c.text_muted)
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .truncate(),
            );

        let has_previous = page > 1;
        let mut previous = step_button(k, "pagination-prev", "Anterior", has_previous);
        if has_previous && let Some(go) = &go {
            let go = go.clone();
            previous = previous.on_press(move |s: &mut S| go(s, page - 1));
        }
        root = root.child(previous);

        for (slot_index, slot) in window(page, total_pages).into_iter().enumerate() {
            root = match slot {
                Some(number) => {
                    let current = number == page;
                    let mut button = page_button(k, number, current, total_pages);
                    if !current && let Some(go) = &go {
                        let go = go.clone();
                        button = button.on_press(move |s: &mut S| go(s, number));
                    }
                    root.child(button)
                }
                None => root.child(
                    text("…")
                        .key(format!("pagination-ellipsis{slot_index}"))
                        .font(k.ty.small)
                        .color(c.text_faint)
                        .w(16.0)
                        .align(Align::Center)
                        .a11y_hidden(),
                ),
            };
        }

        let has_next = page < total_pages;
        let mut next = step_button(k, "pagination-next", "Siguiente", has_next);
        if has_next && let Some(go) = &go {
            let go = go.clone();
            next = next.on_press(move |s: &mut S| go(s, page + 1));
        }
        root = root.child(next);
        // Page Up and Page Down walk the bar while it holds the keyboard, as a list does.
        if let Some(go) = go {
            let spec = (page, total_pages);
            root = root.focusable(has_previous || has_next).on_key(
                move |s: &mut S, ev: &rune::KeyEvent, _tx: &mut rune::Tx| {
                    let (page, total) = spec;
                    match &ev.key {
                        Key::PageUp | Key::Left if page > 1 => {
                            go(s, page - 1);
                            true
                        }
                        Key::PageDown | Key::Right if page < total => {
                            go(s, page + 1);
                            true
                        }
                        Key::Home => {
                            go(s, 1);
                            true
                        }
                        Key::End => {
                            go(s, total);
                            true
                        }
                        _ => false,
                    }
                },
            );
        }
        root
    }
}

impl Default for PaginationBar<()> {
    fn default() -> Self {
        PaginationBar::new(1, 1, 0, 20)
    }
}

#[cfg(test)]
mod tests {
    use rune::{Cx, Env, KeyEvent, Mods, Runtime, col};

    use super::*;

    #[derive(Default)]
    struct App {
        page: usize,
    }

    fn view(s: &App, _: &mut Cx<App>) -> El {
        let k = Kit::win7(false);
        let page = if s.page == 0 { 4 } else { s.page };
        col().w_full().child(
            PaginationBar::new(page, 10, 95, 10).on_page(|s: &mut App, page| s.page = page).build(&k).key("pagination"),
        )
    }

    #[test]
    fn the_bar_shows_a_summary_page_numbers_and_steps() {
        let mut rt = Runtime::new(App::default(), view, (520.0, 120.0), Env::new(false, 1.0));
        rt.frame(0.0);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key)).cloned();
        let root = at("pagination").unwrap_or_else(|| panic!("no bar"));
        assert_eq!(root.role, "navigation");
        assert_eq!(
            at("pagination-summary").unwrap_or_else(|| panic!("no summary")).text.as_deref(),
            Some("Mostrando 31-40 de 95")
        );
        assert!(at("pagination-prev").is_some());
        assert!(at("pagination-next").is_some());
        let current = at("pagination-page4").unwrap_or_else(|| panic!("no current page"));
        let k = Kit::win7(false);
        assert_eq!(current.fill, k.c.bg_accent, "the page you are on is the accent");
        assert_eq!(current.label.as_deref(), Some("Page 4, current page"));
        assert!(at("pagination-page1").is_some() && at("pagination-page10").is_some(), "both ends stay reachable");
        let folds = els.iter().filter(|e| e.key.as_deref().is_some_and(|key| key.starts_with("pagination-ellipsis")));
        assert_eq!(folds.count(), 2, "two folds");
        let previous = at("pagination-prev").unwrap_or_else(|| panic!("no prev"));
        let first = at("pagination-page1").unwrap_or_else(|| panic!("no page 1"));
        assert!(previous.rect[0] < first.rect[0], "Anterior leads the numbers");
        assert!(
            at("pagination-next").unwrap_or_else(|| panic!("no next")).rect[0] > current.rect[0],
            "Siguiente follows them"
        );
    }

    #[test]
    fn pressing_a_number_asks_for_that_page() {
        let mut rt = Runtime::new(App::default(), view, (520.0, 120.0), Env::new(false, 1.0));
        rt.frame(0.0);
        let (x, y) = rt.find("pagination-page5").unwrap_or_else(|| panic!("no page 5"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        assert_eq!(rt.state.page, 5);
        let (x, y) = rt.find("pagination-next").unwrap_or_else(|| panic!("no next"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        assert_eq!(rt.state.page, 6, "Siguiente takes the next page");
    }

    #[test]
    fn the_first_page_disables_anterior_and_the_last_disables_siguiente() {
        let mut rt = Runtime::new(App { page: 1 }, view, (520.0, 120.0), Env::new(false, 1.0));
        rt.frame(0.0);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key)).cloned();
        assert_eq!(
            at("pagination-summary").unwrap_or_else(|| panic!("no summary")).text.as_deref(),
            Some("Mostrando 1-10 de 95")
        );
        let previous = at("pagination-prev").unwrap_or_else(|| panic!("no prev"));
        assert!(!previous.focusable, "Anterior is out of reach on the first page");
        assert!(at("pagination-next").unwrap_or_else(|| panic!("no next")).focusable);
        let numbers = window(1, 10);
        assert_eq!(numbers.first(), Some(&Some(1)));
        assert_eq!(numbers.last(), Some(&Some(10)));
        assert!(numbers.contains(&None));
        assert!(window(10, 10).contains(&Some(9)));
        assert_eq!(window(1, 3), vec![Some(1), Some(2), Some(3)]);
        let mut rt = Runtime::new(App { page: 10 }, view, (520.0, 120.0), Env::new(false, 1.0));
        rt.frame(0.0);
        let els = rt.elements();
        let next = els.iter().find(|e| e.key.as_deref() == Some("pagination-next")).cloned();
        assert!(!next.unwrap_or_else(|| panic!("no next")).focusable, "Siguiente is out of reach on the last page");
    }

    #[test]
    fn page_keys_walk_the_bar() {
        let mut rt = Runtime::new(App::default(), view, (520.0, 120.0), Env::new(false, 1.0));
        rt.frame(0.0);
        let (x, y) = rt.find("pagination-page3").unwrap_or_else(|| panic!("no page 3"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        assert_eq!(rt.state.page, 3);
        rt.key(KeyEvent { key: Key::PageDown, mods: Mods::default() });
        rt.frame(0.0);
        assert_eq!(rt.state.page, 4, "Page Down takes the next page");
    }

    fn dark_view(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::win7(true);
        col().w_full().child(PaginationBar::new(3, 6, 55, 10).on_page(|_: &mut (), _| {}).build(&k).key("pagination"))
    }

    #[test]
    fn the_dark_kit_paints_an_opaque_bar() {
        let mut rt = Runtime::new((), dark_view, (520.0, 120.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key)).cloned();
        let k = Kit::win7(true);
        let current = at("pagination-page3").unwrap_or_else(|| panic!("no current page"));
        assert_eq!(current.fill, k.c.bg_accent);
        assert_eq!(current.fill.a, 1.0, "the current page is opaque");
        let other = at("pagination-page2").unwrap_or_else(|| panic!("no page 2"));
        assert_eq!(other.fill, k.c.bg_button_neutral);
        assert_eq!(other.fill.a, 1.0);
        assert_eq!(at("pagination-summary").unwrap_or_else(|| panic!("no summary")).text_color, Some(k.c.text_muted));
    }
}
