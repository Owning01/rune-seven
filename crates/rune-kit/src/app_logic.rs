//! Reusable UI logic for app screens: paging, filtering, undo/redo and form validation.
//! Nothing here touches rune; it is plain data a view reads and a handler writes.

use std::collections::BTreeMap;
use std::marker::PhantomData;

/// The page size a [`Paginated`] starts with when it is built with [`Paginated::default`].
pub const DEFAULT_PAGE_SIZE: usize = 25;

/// How many history states an [`UndoStack`] keeps by default.
pub const DEFAULT_UNDO_LIMIT: usize = 100;

/// The rows of one page, as a view reads them.
#[derive(Debug)]
pub struct PageSlice<'a, T> {
    /// The rows of this page.
    pub items: &'a [T],
    /// This page's index, from 0.
    pub page: usize,
    /// The number of pages; at least 1, so an empty list still has one.
    pub pages: usize,
    /// The absolute index of `items[0]` among all the rows.
    pub first: usize,
    /// The number of rows in the whole list.
    pub total: usize,
}

impl<T> Copy for PageSlice<'_, T> {}

impl<T> Clone for PageSlice<'_, T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> PageSlice<'_, T> {
    /// The number of rows on this page.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Whether this page holds no rows.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The page's absolute row range, from `first` to `first + len`.
    pub fn range(&self) -> std::ops::Range<usize> {
        self.first..self.first + self.items.len()
    }
}

/// A page cursor over a list the app owns: the view keeps one page of rows on screen and the
/// handlers move the cursor. `Paginated::<Job>::new(25)` builds one.
#[derive(Clone, Debug)]
pub struct Paginated<T> {
    page: usize,
    page_size: usize,
    items: PhantomData<fn() -> T>,
}

impl<T> Paginated<T> {
    /// A cursor on the first page, `page_size` rows each.
    pub fn new(page_size: usize) -> Paginated<T> {
        Paginated { page: 0, page_size: page_size.max(1), items: PhantomData }
    }

    /// The current page index, from 0.
    pub fn page(&self) -> usize {
        self.page
    }

    /// The number of rows on a page.
    pub fn page_size(&self) -> usize {
        self.page_size
    }

    /// Changes the page size and returns to the first page.
    pub fn set_page_size(&mut self, page_size: usize) {
        self.page_size = page_size.max(1);
        self.page = 0;
    }

    /// The number of pages `total` rows need; at least 1.
    pub fn total_pages(&self, total: usize) -> usize {
        total.div_ceil(self.page_size).max(1)
    }

    /// Moves to the next page if one is left; returns whether it moved.
    pub fn next(&mut self, total: usize) -> bool {
        if self.page + 1 < self.total_pages(total) {
            self.page += 1;
            true
        } else {
            false
        }
    }

    /// Moves to the previous page if one is left; returns whether it moved.
    pub fn prev(&mut self) -> bool {
        if self.page > 0 {
            self.page -= 1;
            true
        } else {
            false
        }
    }

    /// Jumps to `page`, clamped to the pages `total` rows need; returns whether the page
    /// changed.
    pub fn go_to(&mut self, page: usize, total: usize) -> bool {
        let page = page.min(self.total_pages(total) - 1);
        let moved = page != self.page;
        self.page = page;
        moved
    }

    /// The rows of the current page.
    pub fn slice<'a>(&self, items: &'a [T]) -> PageSlice<'a, T> {
        let total = items.len();
        let pages = self.total_pages(total);
        let page = self.page.min(pages - 1);
        let first = (page * self.page_size).min(total);
        let end = (first + self.page_size).min(total);
        PageSlice { items: &items[first..end], page, pages, first, total }
    }

    /// A caption for the pager: `"1–25 of 53"`, or `"0 of 0"` when there are no rows.
    pub fn summary_label(&self, total: usize) -> String {
        if total == 0 {
            return "0 of 0".to_owned();
        }
        // A stale page (the list shrank under it) still reports the page it would show.
        let page = self.page.min(self.total_pages(total) - 1);
        let first = page * self.page_size;
        let last = (first + self.page_size).min(total);
        format!("{}–{last} of {total}", first + 1)
    }
}

impl<T> Default for Paginated<T> {
    fn default() -> Self {
        Self::new(DEFAULT_PAGE_SIZE)
    }
}

/// A list's search text, category and sort order, ready to drive a filtered table.
#[derive(Clone, Debug)]
pub struct FilterState {
    /// What the search field holds.
    pub query: String,
    /// The selected category, if the screen has categories.
    pub category: Option<String>,
    /// The column the list is sorted by.
    pub sort_key: Option<String>,
    /// Whether the sort is ascending; true until a column is picked again.
    pub sort_asc: bool,
}

impl FilterState {
    /// No text, no category, no sort.
    pub fn new() -> FilterState {
        FilterState { query: String::new(), category: None, sort_key: None, sort_asc: true }
    }

    /// Sets the search text, as a search field's change handler does.
    pub fn set_query(&mut self, query: impl Into<String>) {
        self.query = query.into();
    }

    /// Selects a category; `None` clears it.
    pub fn set_category(&mut self, category: Option<impl Into<String>>) {
        self.category = category.map(Into::into);
    }

    /// Whether any filter or sort is set, so a view can show a "Clear" button.
    pub fn is_active(&self) -> bool {
        !self.query.trim().is_empty() || self.category.is_some() || self.sort_key.is_some()
    }

    /// Whether `text` passes the search: every whitespace-separated word of the query appears
    /// in it, ignoring case. An empty query matches everything.
    pub fn matches(&self, text: &str) -> bool {
        let haystack = text.to_lowercase();
        self.query.split_whitespace().all(|word| haystack.contains(&word.to_lowercase()))
    }

    /// Sorts by `key`: a new key starts ascending, the current key flips direction.
    pub fn toggle_sort(&mut self, key: impl Into<String>) {
        let key = key.into();
        if self.sort_key.as_deref() == Some(key.as_str()) {
            self.sort_asc = !self.sort_asc;
        } else {
            self.sort_key = Some(key);
            self.sort_asc = true;
        }
    }

    /// Whether `key` is the column the list is sorted by.
    pub fn is_sorted_by(&self, key: &str) -> bool {
        self.sort_key.as_deref() == Some(key)
    }
}

impl Default for FilterState {
    fn default() -> Self {
        Self::new()
    }
}

/// An undo/redo history over a cheap-to-clone state, such as a document value.
#[derive(Clone, Debug)]
pub struct UndoStack<T: Clone> {
    past: Vec<T>,
    present: T,
    future: Vec<T>,
    max_len: usize,
}

impl<T: Clone> UndoStack<T> {
    /// A history holding `present`, with nothing to undo and room for
    /// [`DEFAULT_UNDO_LIMIT`] states.
    pub fn new(present: T) -> UndoStack<T> {
        Self::with_limit(present, DEFAULT_UNDO_LIMIT)
    }

    /// A history that keeps at most `max_len` past states (at least 1); older ones drop.
    pub fn with_limit(present: T, max_len: usize) -> UndoStack<T> {
        UndoStack { past: Vec::new(), present, future: Vec::new(), max_len: max_len.max(1) }
    }

    /// The state the app shows.
    pub fn current(&self) -> &T {
        &self.present
    }

    /// How many past states the history keeps.
    pub fn max_len(&self) -> usize {
        self.max_len
    }

    /// Records `next` as the current state, keeping the old one for undo and dropping any redo
    /// history.
    pub fn push(&mut self, next: T) {
        self.past.push(self.present.clone());
        if self.past.len() > self.max_len {
            self.past.remove(0);
        }
        self.present = next;
        self.future.clear();
    }

    /// Steps back one state; returns whether it moved.
    pub fn undo(&mut self) -> bool {
        match self.past.pop() {
            Some(previous) => {
                self.future.push(self.present.clone());
                self.present = previous;
                true
            }
            None => false,
        }
    }

    /// Steps forward one undone state; returns whether it moved.
    pub fn redo(&mut self) -> bool {
        match self.future.pop() {
            Some(next) => {
                self.past.push(self.present.clone());
                self.present = next;
                true
            }
            None => false,
        }
    }

    /// Whether [`Self::undo`] has a state to step back to.
    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    /// Whether [`Self::redo`] has a state to step forward to.
    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    /// Drops the history and keeps the current state.
    pub fn clear(&mut self) {
        self.past.clear();
        self.future.clear();
    }
}

impl From<BTreeMap<String, String>> for FormErrors {
    fn from(errors: BTreeMap<String, String>) -> Self {
        FormErrors { errors }
    }
}

impl<T: Clone + Default> Default for UndoStack<T> {
    fn default() -> Self {
        Self::new(T::default())
    }
}

/// A form's field errors: one message per field, in field-name order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FormErrors {
    errors: BTreeMap<String, String>,
}

impl FormErrors {
    /// A form with no errors.
    pub fn new() -> FormErrors {
        FormErrors { errors: BTreeMap::new() }
    }

    /// A form built from a field-name to message map, as a validator hands one back.
    pub fn from_map(errors: BTreeMap<String, String>) -> FormErrors {
        FormErrors { errors }
    }

    /// The field-name to message map, for a layer that stores errors as plain data.
    pub fn into_map(self) -> BTreeMap<String, String> {
        self.errors
    }

    /// Records `message` for `field`, replacing an earlier one.
    pub fn set(&mut self, field: impl Into<String>, message: impl Into<String>) {
        self.errors.insert(field.into(), message.into());
    }

    /// Removes `field`'s message if it has one.
    pub fn clear(&mut self, field: &str) {
        self.errors.remove(field);
    }

    /// Removes every message.
    pub fn clear_all(&mut self) {
        self.errors.clear();
    }

    /// `field`'s message, if it has one.
    pub fn get(&self, field: &str) -> Option<&str> {
        self.errors.get(field).map(String::as_str)
    }

    /// Whether every field is valid.
    pub fn is_valid(&self) -> bool {
        self.errors.is_empty()
    }

    /// The number of fields with a message.
    pub fn len(&self) -> usize {
        self.errors.len()
    }

    /// Whether no field has a message.
    pub fn is_empty(&self) -> bool {
        self.errors.is_empty()
    }

    /// Every field and its message, in field-name order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.errors.iter().map(|(field, message)| (field.as_str(), message.as_str()))
    }

    /// Checks that `value` is not blank: records `message` and returns false when it is,
    /// clears the field and returns true when it is not.
    pub fn require_non_empty(&mut self, field: &str, value: &str, message: impl Into<String>) -> bool {
        if value.trim().is_empty() {
            self.set(field, message);
            false
        } else {
            self.clear(field);
            true
        }
    }

    /// Checks that `value` parses as a number: records `message` and returns false when it
    /// does not, clears the field and returns true when it does.
    pub fn require_number(&mut self, field: &str, value: &str, message: impl Into<String>) -> bool {
        if value.trim().parse::<f64>().is_ok() {
            self.clear(field);
            true
        } else {
            self.set(field, message);
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(n: u32) -> Vec<u32> {
        (0..n).collect()
    }

    #[test]
    fn pagination_reports_pages_and_slices() {
        let items = rows(53);
        let mut p = Paginated::<u32>::new(20);
        assert_eq!(p.page(), 0);
        assert_eq!(p.page_size(), 20);
        assert_eq!(p.total_pages(53), 3);
        let first = p.slice(&items);
        assert_eq!((first.first, first.pages, first.total), (0, 3, 53));
        assert_eq!(first.items, &items[0..20]);
        assert_eq!(p.summary_label(53), "1–20 of 53");
        assert!(p.next(53));
        assert_eq!(p.page(), 1);
        assert_eq!(p.slice(&items).items[0], 20);
        assert_eq!(p.summary_label(53), "21–40 of 53");
        assert!(p.next(53));
        assert!(!p.next(53), "the last page cannot move on");
        let last = p.slice(&items);
        assert_eq!((last.first, last.items.len()), (40, 13));
        assert_eq!(last.range(), 40..53);
        assert_eq!(p.summary_label(53), "41–53 of 53");
        assert!(p.prev());
        assert!(p.prev());
        assert!(!p.prev(), "the first page cannot move back");
        assert_eq!(p.page(), 0);
    }

    #[test]
    fn pagination_handles_empty_lists_and_page_size_changes() {
        let mut p = Paginated::<u32>::new(10);
        let empty: [u32; 0] = [];
        assert_eq!(p.total_pages(0), 1);
        assert_eq!(p.summary_label(0), "0 of 0");
        let page = p.slice(&empty);
        assert!(page.is_empty());
        assert_eq!(page.len(), 0);
        assert_eq!(page.range(), 0..0);
        assert!(!p.next(0));

        p.go_to(3, 100);
        assert_eq!(p.page(), 3);
        p.set_page_size(0);
        assert_eq!(p.page_size(), 1, "a page holds at least one row");
        assert_eq!(p.page(), 0, "changing the size returns to the first page");
        p.set_page_size(5);

        let items = rows(12);
        assert!(p.go_to(2, 12));
        assert_eq!(p.page(), 2);
        assert_eq!(p.slice(&items).items.len(), 2);
        assert!(p.go_to(0, 12));
        assert!(!p.go_to(0, 12), "an unchanged page does not move");
        assert!(p.go_to(99, 12), "an out-of-range page clamps to the last one");
        assert_eq!(p.page(), 2);
    }

    #[test]
    fn filters_match_words_ignoring_case() {
        let mut f = FilterState::new();
        assert!(f.matches("Anything at all"));
        assert!(!f.is_active());
        f.set_query("  ");
        assert!(f.matches("Anything"));
        f.set_query("JOB");
        assert!(f.matches("Active Jobs"));
        assert!(!f.matches("Archived"));
        f.set_query("job active");
        assert!(f.matches("Active Job · running"), "every word must appear");
        assert!(!f.matches("Active only"), "one missing word fails the match");
        assert!(f.is_active());
    }

    #[test]
    fn filters_track_the_category_and_the_sort() {
        let mut f = FilterState::new();
        assert_eq!(f.sort_key, None);
        assert!(f.sort_asc);
        f.toggle_sort("name");
        assert!(f.is_sorted_by("name"));
        assert!(f.sort_asc, "a new column starts ascending");
        f.toggle_sort("name");
        assert!(!f.sort_asc, "the same column flips");
        assert!(f.is_sorted_by("name"));
        f.toggle_sort("date");
        assert!(f.is_sorted_by("date"));
        assert!(f.sort_asc, "a new column starts ascending again");
        assert!(!f.is_sorted_by("name"));
        f.set_category(Some("Printing"));
        assert_eq!(f.category.as_deref(), Some("Printing"));
        f.set_category(None::<String>);
        assert_eq!(f.category, None);
        assert!(f.is_active(), "the sort alone makes the filter active");
    }

    #[test]
    fn undo_and_redo_walk_the_history() {
        let mut stack = UndoStack::new("a".to_owned());
        assert_eq!(stack.current().as_str(), "a");
        assert!(!stack.can_undo());
        assert!(!stack.can_redo());
        stack.push("b".to_owned());
        stack.push("c".to_owned());
        assert_eq!(stack.current().as_str(), "c");
        assert!(stack.can_undo());
        assert!(stack.undo());
        assert_eq!(stack.current().as_str(), "b");
        assert!(stack.undo());
        assert_eq!(stack.current().as_str(), "a");
        assert!(!stack.undo());
        assert!(stack.redo());
        assert_eq!(stack.current().as_str(), "b");
        assert!(stack.redo());
        assert_eq!(stack.current().as_str(), "c");
        assert!(!stack.redo());
    }

    #[test]
    fn a_new_state_drops_the_redo_history() {
        let mut stack = UndoStack::new(0);
        stack.push(1);
        stack.push(2);
        assert!(stack.undo());
        assert!(stack.can_redo());
        stack.push(9);
        assert_eq!(stack.current(), &9);
        assert!(!stack.can_redo());
        assert!(stack.undo());
        assert_eq!(stack.current(), &1, "undo returns to the state before the new one");
    }

    #[test]
    fn the_history_stops_at_its_limit() {
        let mut stack = UndoStack::with_limit(0, 2);
        assert_eq!(stack.max_len(), 2);
        for n in 1..=5 {
            stack.push(n);
        }
        assert_eq!(stack.current(), &5);
        assert!(stack.undo());
        assert!(stack.undo());
        assert!(!stack.undo(), "only the last two states are kept");
        assert_eq!(stack.current(), &3);
        assert_eq!(UndoStack::with_limit(0, 0).max_len(), 1, "the limit is at least one state");
        assert_eq!(UndoStack::<i32>::default().current(), &0);
    }

    #[test]
    fn clearing_keeps_the_current_state() {
        let mut stack = UndoStack::new("x".to_owned());
        stack.push("y".to_owned());
        stack.clear();
        assert_eq!(stack.current().as_str(), "y");
        assert!(!stack.can_undo());
        assert!(!stack.can_redo());
    }

    #[test]
    fn form_errors_set_clear_and_validate() {
        let mut e = FormErrors::new();
        assert!(e.is_valid());
        assert!(e.is_empty());
        e.set("name", "Required");
        e.set("port", "Not a number");
        assert!(!e.is_valid());
        assert_eq!(e.len(), 2);
        assert_eq!(e.get("name"), Some("Required"));
        assert_eq!(e.get("missing"), None);
        assert_eq!(e.iter().collect::<Vec<_>>(), vec![("name", "Required"), ("port", "Not a number")]);
        e.clear("name");
        assert_eq!(e.get("name"), None);
        assert_eq!(e.len(), 1);
        e.clear_all();
        assert!(e.is_valid());
    }

    #[test]
    fn form_errors_cross_the_map_boundary() {
        let map = BTreeMap::from([("name".to_owned(), "Required".to_owned()), ("port".to_owned(), "Bad".to_owned())]);
        let errors = FormErrors::from_map(map.clone());
        assert_eq!(errors.get("name"), Some("Required"));
        assert_eq!(errors.len(), 2);
        assert_eq!(FormErrors::from(map.clone()), errors, "From is the same as from_map");
        assert_eq!(errors.clone().into_map(), map);
        assert!(FormErrors::from(BTreeMap::new()).is_valid());
        assert_eq!(FormErrors::default(), FormErrors::new());
    }

    #[test]
    fn required_fields_and_numbers_clear_and_record_themselves() {
        let mut e = FormErrors::new();
        assert!(!e.require_non_empty("name", "   ", "Required"));
        assert_eq!(e.get("name"), Some("Required"));
        assert!(e.require_non_empty("name", "Printer", "Required"));
        assert_eq!(e.get("name"), None, "a valid value clears the error");

        assert!(!e.require_number("port", "", "Enter a number"));
        assert_eq!(e.get("port"), Some("Enter a number"));
        assert!(!e.require_number("port", "ninety", "Enter a number"));
        assert_eq!(e.get("port"), Some("Enter a number"));
        assert!(e.require_number("port", " 9100 ", "Enter a number"));
        assert_eq!(e.get("port"), None);
        assert!(e.require_number("port", "-1.5", "Enter a number"));
        assert!(e.is_valid());
    }
}
