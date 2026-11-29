//! A resizable edge any app can wire in three lines: [`ResizeState`] is the size the app keeps
//! in its state, [`ResizeHandle`] is the grip that drags it.
//!
//! ```ignore
//! struct App { inspector: ResizeState }
//!
//! // State: a 280 point inspector, dragged between 180 and 520, a double click back to 280.
//! let inspector = ResizeState::new(ResizeAxis::Horizontal).range(180.0, 520.0).default_size(280.0).inverted(true);
//!
//! // View: the grip on the inspector's leading edge, then the pane it sizes.
//! row()
//!     .child(ResizeHandle::new(ResizeAxis::Horizontal).label("Resize inspector").build(&kit, &s.inspector, |s: &mut App| &mut s.inspector))
//!     .child(col().w(s.inspector.size()).h_full().child(inspector_view))
//! ```
//!
//! The grip is a 6 point strip with no fill that shows a 1 point hairline while the pointer is
//! over it or a drag goes on, reports itself to assistive technology as a separator whose value
//! is the size, steps 8 points an increment, and resets to the default size on a double click.
//! The size lives in the app's state, so a drag is a state change like any other: no live
//! values to keep in step.

use rune::{Color, Cursor, Drag, El, Phase, Tx, col, el, row};

use crate::Kit;

/// The grip's hit target, in points: wider than the 1 point line it draws.
const THICKNESS: f32 = 6.0;
/// Points one increment from assistive technology moves the size by.
const STEP: f32 = 8.0;

/// Which way the pointer travels while a drag changes the size: the axis the divider runs
/// across.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ResizeAxis {
    /// A vertical divider dragged left and right: it sizes a width (a sidebar, a column, a
    /// split's leading pane).
    #[default]
    Horizontal,
    /// A horizontal divider dragged up and down: it sizes a height (a bottom panel, a stacked
    /// split).
    Vertical,
}

/// A resizable edge's size, owned by the app so it can save it: the size itself, the range and
/// default it keeps to, and where a drag that is under way began.
///
/// ```ignore
/// let mut split = ResizeState::new(ResizeAxis::Horizontal).range(160.0, 480.0).default_size(248.0);
/// split.begin(0.0);      // the press; positions are in any space the moves share
/// split.drag(24.0);      // 24 points further along the axis: 272
/// split.end();
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResizeState {
    axis: ResizeAxis,
    size: f32,
    min: f32,
    max: f32,
    default_size: f32,
    dragging: bool,
    /// Which way the size follows the pointer: 1 with it, -1 against it (a trailing pane).
    sign: f32,
    /// Where the drag began, and the size then, in the positions the drag is reported in.
    from_pos: f32,
    from_size: f32,
}

impl ResizeState {
    /// The range a state keeps to until [`Self::range`] sets another.
    pub const MIN: f32 = 80.0;
    pub const MAX: f32 = 640.0;
    /// The size [`Self::new`] starts at.
    pub const SIZE: f32 = 240.0;

    /// A state 240 points across, dragged between 80 and 640.
    pub fn new(axis: ResizeAxis) -> ResizeState {
        ResizeState {
            axis,
            size: Self::SIZE,
            min: Self::MIN,
            max: Self::MAX,
            default_size: Self::SIZE,
            dragging: false,
            sign: 1.0,
            from_pos: 0.0,
            from_size: Self::SIZE,
        }
    }
    /// Its range. The size clamps into it.
    pub fn range(mut self, min: f32, max: f32) -> Self {
        self.min = min.max(0.0);
        self.max = max.max(self.min);
        self.size = self.clamp(self.size);
        self
    }
    /// The size it starts at and a double click on its grip returns to, which also sets the
    /// size now.
    pub fn default_size(mut self, size: f32) -> Self {
        self.default_size = self.clamp_of(size);
        self.size = self.default_size;
        self
    }
    /// A saved size, clamped and kept as the size (the default stays).
    pub fn with_size(mut self, size: f32) -> Self {
        self.size = self.clamp_of(size);
        self
    }
    /// The size grows as the pointer moves toward the start of the axis instead of its end: a
    /// pane against the window's trailing or bottom edge, which grows as its grip goes left or
    /// up.
    pub fn inverted(mut self, on: bool) -> Self {
        self.sign = if on { -1.0 } else { 1.0 };
        self
    }

    pub fn axis(&self) -> ResizeAxis {
        self.axis
    }
    pub fn size(&self) -> f32 {
        self.size
    }
    pub fn min(&self) -> f32 {
        self.min
    }
    pub fn max(&self) -> f32 {
        self.max
    }
    /// The size [`Self::reset`] returns to.
    pub fn reset_size(&self) -> f32 {
        self.default_size
    }
    /// Whether its grip is being dragged.
    pub fn is_dragging(&self) -> bool {
        self.dragging
    }

    /// `v` within the range; a value that isn't a number leaves the size as it is.
    pub fn clamp(&self, v: f32) -> f32 {
        if v.is_nan() { self.size } else { v.clamp(self.min, self.max) }
    }

    /// Sets the size, clamped (an infinite or NaN `v` is left out).
    pub fn set_size(&mut self, v: f32) {
        if v.is_finite() {
            self.size = self.clamp(v);
        }
    }
    /// A drag began at `pos`: a pointer position along the axis, in any space the following
    /// [`Self::drag`] calls share (a travel from the press, starting at 0, does).
    pub fn begin(&mut self, pos: f32) {
        self.dragging = true;
        self.from_pos = if pos.is_finite() { pos } else { 0.0 };
        self.from_size = self.size;
    }
    /// The pointer moved to `pos`: the size follows from where the drag began, within the
    /// range. A move without a press starts a drag where it is.
    pub fn drag(&mut self, pos: f32) {
        if !self.dragging {
            return self.begin(pos);
        }
        if pos.is_finite() {
            self.set_size(self.from_size + (pos - self.from_pos) * self.sign);
        }
    }
    /// The drag ended where it is.
    pub fn end(&mut self) {
        self.dragging = false;
    }
    /// The drag was called off (Escape, a lost pointer): the size goes back to where it began.
    pub fn cancel(&mut self) {
        self.size = self.clamp(self.from_size);
        self.dragging = false;
    }
    /// Back to the default size (a double click on the grip).
    pub fn reset(&mut self) {
        self.size = self.default_size;
    }

    /// `v` within the range, as `v` was asked, for a value that isn't the size yet.
    fn clamp_of(&self, v: f32) -> f32 {
        if v.is_nan() { self.size } else { v.clamp(self.min, self.max) }
    }
}

impl Default for ResizeState {
    /// A 240 point horizontal state, dragged between 80 and 640.
    fn default() -> Self {
        ResizeState::new(ResizeAxis::Horizontal)
    }
}

/// The grip that drags a [`ResizeState`]: a 6 point strip with a 1 point hairline, the cursor
/// for its axis, a double click back to the default size and a separator's value for a reader.
///
/// ```ignore
/// ResizeHandle::new(ResizeAxis::Horizontal).label("Resize sidebar").build(&kit, &s.sidebar, |s: &mut App| &mut s.sidebar)
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct ResizeHandle {
    axis: ResizeAxis,
    key: Option<String>,
    label: String,
    thickness: f32,
    line: Option<Color>,
    hover_line: Option<Color>,
    opacity: [f32; 2],
}

impl ResizeHandle {
    /// A grip for `axis`, whose line the kit colours: `border_weak` at rest, `border_strong`
    /// under the pointer.
    pub fn new(axis: ResizeAxis) -> ResizeHandle {
        ResizeHandle {
            axis,
            key: None,
            label: "Resize".into(),
            thickness: THICKNESS,
            line: None,
            hover_line: None,
            opacity: [0.0, 1.0],
        }
    }
    /// Its element key, when tools look it up by one.
    pub fn key(mut self, k: impl Into<String>) -> Self {
        self.key = Some(k.into());
        self
    }
    /// Its accessible name ("Resize sidebar").
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.label = l.into();
        self
    }
    /// The hit target's thickness in points (6 by default).
    pub fn thickness(mut self, points: f32) -> Self {
        self.thickness = points.max(1.0);
        self
    }
    /// The hairline's colour at rest.
    pub fn line(mut self, c: Color) -> Self {
        self.line = Some(c);
        self
    }
    /// The hairline's colour under the pointer and while dragging.
    pub fn hover_line(mut self, c: Color) -> Self {
        self.hover_line = Some(c);
        self
    }
    /// The hairline's opacity at rest and under the pointer (0 and 1 by default: hidden until
    /// looked at, as AppKit's dividers are). Give the rest a value above 0 for a splitter that
    /// should show at all times.
    pub fn line_opacity(mut self, rest: f32, hovered: f32) -> Self {
        self.opacity = [rest.clamp(0.0, 1.0), hovered.clamp(0.0, 1.0)];
        self
    }

    /// The grip, bound to `state`; `access` finds the same state in the app's. Put it beside
    /// the pane it sizes: the pane's size does the rest.
    pub fn build<S: 'static>(self, k: &Kit, state: &ResizeState, access: fn(&mut S) -> &mut ResizeState) -> El {
        let (size, min, max) = (state.size(), state.min(), state.max());
        let (line, hover) = (self.line.unwrap_or(k.c.border_weak), self.hover_line.unwrap_or(k.c.border_strong));
        let [rest, hovered] = self.opacity;
        let thickness = self.thickness;
        let (grip, hairline) = match self.axis {
            ResizeAxis::Horizontal => (row().w(thickness).h_full().justify_center(), el().w(1.0).h_full()),
            ResizeAxis::Vertical => (col().w_full().h(thickness).justify_center(), el().w_full().h(1.0)),
        };
        let cursor = match self.axis {
            ResizeAxis::Horizontal => Cursor::ResizeColumn,
            ResizeAxis::Vertical => Cursor::ResizeRow,
        };
        let mut grip = grip
            .role("separator")
            .label(self.label)
            // Its value is the size; a reader's increment and decrement step it.
            .range_value(f64::from(size), f64::from(min), f64::from(max))
            .range_step(f64::from(STEP))
            .cursor(cursor)
            .hover_group()
            .on_drag(move |s: &mut S, d: &mut Drag, tx: &mut Tx| {
                let st = access(s);
                match d.phase {
                    Phase::Down => st.begin(0.0),
                    Phase::Move => {
                        // The pane follows the pointer, not a spring on its way there.
                        tx.instant();
                        st.drag(d.dx);
                    }
                    Phase::Up if d.cancelled() => st.cancel(),
                    Phase::Up => st.end(),
                }
            })
            // A double click snaps back, like the drag itself.
            .on_double_press_tx(move |s: &mut S, tx: &mut Tx| {
                tx.instant();
                access(s).reset();
            })
            .on_step(move |s: &mut S, steps, _| {
                let st = access(s);
                let width = st.size();
                st.set_size(width + steps as f32 * STEP);
            })
            // A drag whose release is lost (window blur, pointer cancel) ends here.
            .on_window_focus(move |s: &mut S, focused, _| {
                if !focused {
                    access(s).end();
                }
            })
            // Two hairlines in the same place: the faint one at rest, the strong one under the
            // pointer or while dragging, which covers it.
            .child(hairline.clone().key("line").fill(line).group_opacity(rest, 0.0).a11y_hidden())
            .child(hairline.key("line-hover").fill(hover).group_opacity(0.0, hovered).a11y_hidden());
        // Not a Tab stop: AppKit's dividers aren't either.
        grip = grip.focusable(false);
        if let Some(key) = self.key {
            grip = grip.key(key);
        }
        grip
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> ResizeState {
        ResizeState::new(ResizeAxis::Horizontal).range(160.0, 480.0).default_size(248.0)
    }

    #[test]
    fn a_size_stays_within_its_range() {
        let mut st = state();
        assert_eq!((st.size(), st.min(), st.max(), st.reset_size()), (248.0, 160.0, 480.0, 248.0));
        assert_eq!(st.clamp(10.0), 160.0);
        assert_eq!(st.clamp(200.0), 200.0);
        assert_eq!(st.clamp(9_000.0), 480.0);
        assert_eq!(st.clamp(f32::NAN), 248.0, "a value that isn't a number leaves the size");
        st.set_size(20.0);
        assert_eq!(st.size(), 160.0, "a set size clamps too");
        st.set_size(f32::INFINITY);
        assert_eq!(st.size(), 160.0, "an infinite size is left out");
        assert_eq!(ResizeState::new(ResizeAxis::Vertical).with_size(9_000.0).size(), ResizeState::MAX);
        let squeezed = ResizeState::new(ResizeAxis::Horizontal).range(300.0, 100.0);
        assert_eq!((squeezed.min(), squeezed.max(), squeezed.size()), (300.0, 300.0, 300.0));
        assert_eq!(ResizeState::new(ResizeAxis::Horizontal).axis(), ResizeAxis::Horizontal);
    }

    #[test]
    fn a_drag_follows_the_pointer_from_where_it_began() {
        let mut st = state();
        st.begin(0.0);
        assert!(st.is_dragging());
        st.drag(24.0);
        assert_eq!(st.size(), 272.0);
        st.drag(1_000.0);
        assert_eq!(st.size(), 480.0, "clamped at the far end");
        st.drag(-1_000.0);
        assert_eq!(st.size(), 160.0, "and at the near one");
        st.end();
        assert!(!st.is_dragging());
        st.drag(40.0);
        assert_eq!(st.size(), 160.0, "a move without a press starts where it is, without a jump");
        st.end();
    }

    #[test]
    fn a_trailing_pane_grows_the_other_way() {
        let mut st = state().inverted(true);
        st.begin(0.0);
        st.drag(-32.0);
        assert_eq!(st.size(), 280.0, "a pointer going left grows an inspector");
        st.drag(32.0);
        assert_eq!(st.size(), 216.0);
        st.end();
    }

    #[test]
    fn a_called_off_drag_puts_the_size_back_and_a_double_click_resets_it() {
        let mut st = state();
        st.begin(0.0);
        st.drag(40.0);
        assert_eq!(st.size(), 288.0);
        st.cancel();
        assert_eq!(st.size(), 248.0, "a lost pointer or Escape restores what the drag began with");
        assert!(!st.is_dragging());
        st.cancel();
        assert_eq!(st.size(), 248.0, "with no drag in flight there is nothing to put back");
        st.reset();
        st.set_size(300.0);
        st.reset();
        assert_eq!(st.size(), 248.0, "a double click goes back to the default");
    }

    #[test]
    fn a_drag_that_lost_its_numbers_keeps_its_size() {
        let mut st = state();
        st.begin(f32::NAN);
        st.drag(f32::NAN);
        assert_eq!(st.size(), 248.0);
        st.drag(8.0);
        assert_eq!(st.size(), 256.0, "the drag goes on from where it began");
    }

    struct App {
        pane: ResizeState,
    }

    fn view(s: &App, _: &mut rune::Cx<App>) -> El {
        let k = Kit::neutral(false);
        row()
            .size(400.0, 200.0)
            .child(col().key("pane").w(s.pane.size()).h_full())
            .child(
                ResizeHandle::new(ResizeAxis::Horizontal)
                    .label("Resize pane")
                    .build(&k, &s.pane, |a: &mut App| &mut a.pane),
            )
            .child(col().key("rest").grow(1.0).h_full())
    }

    fn mounted() -> rune::Runtime<App> {
        let app = App { pane: ResizeState::new(ResizeAxis::Horizontal).range(160.0, 480.0).default_size(240.0) };
        let mut rt = rune::Runtime::new(app, view, (400.0, 200.0), rune::Env::new(false, 1.0));
        rt.frame(0.0);
        rt.frame(1.0 / 60.0);
        rt
    }

    fn info<S>(rt: &rune::Runtime<S>, find: impl Fn(&rune::ElementInfo) -> bool) -> rune::ElementInfo {
        rt.elements().into_iter().find(|e| find(e)).expect("an element")
    }

    fn grip<S>(rt: &rune::Runtime<S>) -> rune::ElementInfo {
        info(rt, |e| e.label.as_deref() == Some("Resize pane"))
    }

    fn pane_width<S>(rt: &rune::Runtime<S>) -> f32 {
        info(rt, |e| e.key.as_deref() == Some("pane")).rect[2]
    }

    /// A hairline's width and opacity.
    fn hairline<S>(rt: &rune::Runtime<S>, key: &str) -> (f32, f32) {
        let e = info(rt, |e| e.key.as_deref() == Some(key));
        (e.rect[2], e.opacity)
    }

    #[test]
    fn the_grip_is_a_six_point_strip_whose_hairline_shows_under_the_pointer() {
        let mut rt = mounted();
        let grip = grip(&rt);
        assert_eq!((grip.rect[0], grip.rect[2], grip.rect[3]), (240.0, 6.0, 200.0), "at the pane's edge");
        assert_eq!(grip.role, "separator");
        assert_eq!(hairline(&rt, "line"), (1.0, 0.0), "a 1 point hairline, hidden");
        rt.pointer_move(243.0, 100.0);
        rt.frame(1.0 / 60.0);
        assert_eq!(hairline(&rt, "line-hover"), (1.0, 1.0), "the pointer brings the strong one out");
        assert_eq!(hairline(&rt, "line"), (1.0, 0.0));
    }

    #[test]
    fn dragging_the_grip_resizes_the_pane_and_a_double_click_puts_it_back() {
        let mut rt = mounted();
        rt.pointer_move(243.0, 100.0);
        rt.pointer_down(243.0, 100.0);
        rt.pointer_move(283.0, 100.0);
        rt.frame(1.0 / 60.0);
        rt.pointer_up(283.0, 100.0);
        rt.frame(1.0 / 60.0);
        assert_eq!(pane_width(&rt), 280.0, "40 points to the right: 40 more points of pane");
        assert_eq!(grip(&rt).rect[0], 280.0, "the grip rides the pane's edge");

        rt.pointer_move(283.0, 100.0);
        rt.pointer_down(283.0, 100.0);
        rt.pointer_up(283.0, 100.0);
        rt.pointer_down(283.0, 100.0);
        rt.pointer_up(283.0, 100.0);
        rt.frame(1.0 / 60.0);
        assert_eq!(pane_width(&rt), 240.0, "a double click goes back to the default size");
    }
}
