//! Sliders and numeric inputs for a Windows 7 window at 96 DPI: a 6 point rail, a 12 × 18 grip
//! and a spinner built from `−`, the value and `+`.
//!
//! The value is owned by the app: the control reports every change through [`Slider::on_change`]
//! or [`NumberInput::on_change`], and the next frame draws whatever the app kept.
//!
//! ```ignore
//! Slider::new(s.volume).range(0.0, 100.0).step(1.0).show_value(true)
//!     .on_change(|s: &mut App, v| s.volume = v)
//!     .build(&Kit::win7(false));
//!
//! NumberInput::new(s.copies).min(1.0).max(99.0).suffix("copies")
//!     .on_change(|s: &mut App, v| s.copies = v)
//!     .build(&Kit::win7(false));
//! ```

use std::rc::Rc;

use rune::{Cursor, Drag, El, Key, KeyEvent, TextStyle, Tx, col, el, row, spacer, text};

use crate::{Kit, State, press_over, shadows};

/// What a value control tells the app: the state and the value it settled on.
type ChangeFn<S> = Rc<dyn Fn(&mut S, f32)>;

/// The grip's width in points.
const GRIP_W: f32 = 12.0;
/// The grip's height in points.
const GRIP_H: f32 = 18.0;
/// The rail's thickness in points.
const RAIL_H: f32 = 6.0;
/// The height the slider's own box takes, so the press area covers the grip.
const TRACK_H: f32 = 20.0;

/// `v` brought inside `min..=max` without panicking on a NaN value or inverted bounds.
fn clamp_to(v: f32, min: f32, max: f32) -> f32 {
    if v.is_nan() || v < min {
        min
    } else if v > max {
        max
    } else {
        v
    }
}

/// `v` to four decimals: short enough to print, long enough for any step.
fn round_to(v: f32) -> f32 {
    if v.is_finite() { (v * 1e4).round() / 1e4 } else { v }
}

/// A value as a field shows it: no trailing zeros, four decimals at most.
fn number(v: f32) -> String {
    if v.is_finite() { format!("{}", round_to(v)) } else { "—".to_owned() }
}

/// The numbers a value control works from, resolved once per build.
#[derive(Clone, Copy, Debug)]
struct Limits {
    min: f32,
    max: f32,
    /// 0 for a continuous control.
    step: f32,
    value: f32,
}

impl Limits {
    /// Finite bounds in order, a positive finite step or none, and the value inside them.
    fn new(min: f32, max: f32, step: f32, value: f32) -> Limits {
        let mut lo = if min.is_finite() { min } else { 0.0 };
        let mut hi = if max.is_finite() { max } else { lo };
        if hi < lo {
            std::mem::swap(&mut lo, &mut hi);
        }
        let step = if step.is_finite() && step > 0.0 { step } else { 0.0 };
        Limits { min: lo, max: hi, step, value: clamp_to(value, lo, hi) }
    }
    fn span(&self) -> f32 {
        self.max - self.min
    }
    /// How far `v` is through the range, in `0.0..=1.0`.
    fn fraction(&self, v: f32) -> f32 {
        let span = self.span();
        if span <= 0.0 {
            return 0.0;
        }
        clamp_to((v - self.min) / span, 0.0, 1.0)
    }
    /// The value `f` of the way through the range, snapped to the step.
    fn at(&self, f: f32) -> f32 {
        self.snap(self.min + clamp_to(f, 0.0, 1.0) * self.span())
    }
    /// `v` on the step grid, inside the bounds.
    fn snap(&self, v: f32) -> f32 {
        let v = clamp_to(v, self.min, self.max);
        if self.step <= 0.0 {
            return round_to(v);
        }
        let steps = ((v - self.min) / self.step).round();
        clamp_to(round_to(self.min + steps * self.step), self.min, self.max)
    }
    /// The step a key press or a button press takes: the step, or a hundredth of the range.
    fn unit(&self) -> f32 {
        if self.step > 0.0 { self.step } else { (self.span() / 100.0).max(0.0) }
    }
    /// `dir` steps away from the value, snapped and clamped.
    fn nudged(&self, dir: i32) -> f32 {
        self.snap(self.snap(self.value) + dir as f32 * self.unit())
    }
}

/// Where a pointer at `x` points on a track `w` wide, in `0.0..=1.0`.
fn fraction_at(x: f32, w: f32) -> f32 {
    let travel = (w - GRIP_W).max(1.0);
    clamp_to((x - GRIP_W / 2.0) / travel, 0.0, 1.0)
}

/// A horizontal slider with a grip the pointer drags and arrow keys that step.
///
/// The app owns the value: `on_change` reports it, the app keeps it, and the next frame draws
/// it. Without `on_change` the slider is a read-only gauge: it reports its value to assistive
/// technology and takes no input.
pub struct Slider<S = ()> {
    value: f32,
    min: f32,
    max: f32,
    step: f32,
    width: f32,
    show_value: bool,
    label: Option<String>,
    change: Option<ChangeFn<S>>,
    state: State,
}

impl Slider<()> {
    /// A slider at `value`, over `0.0..=1.0` until [`Slider::range`] says otherwise.
    pub fn new(value: f32) -> Slider {
        Slider {
            value,
            min: 0.0,
            max: 1.0,
            step: 0.0,
            width: 200.0,
            show_value: false,
            label: None,
            change: None,
            state: State::Rest,
        }
    }
}

impl<S: 'static> Slider<S> {
    /// The range's ends.
    pub fn range(mut self, min: f32, max: f32) -> Self {
        self.min = min;
        self.max = max;
        self
    }
    /// The grid the value snaps to; 0 (the default) is continuous.
    pub fn step(mut self, step: f32) -> Self {
        self.step = step;
        self
    }
    /// The control's width in points (default 200).
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }
    /// The value at the right end of the caption row.
    pub fn show_value(mut self, on: bool) -> Self {
        self.show_value = on;
        self
    }
    /// A caption above the rail; it also names the control for assistive technology.
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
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
    /// Called with every value the pointer or a key settles on.
    pub fn on_change<A: 'static>(self, f: impl Fn(&mut A, f32) + 'static) -> Slider<A> {
        Slider {
            value: self.value,
            min: self.min,
            max: self.max,
            step: self.step,
            width: self.width,
            show_value: self.show_value,
            label: self.label,
            change: Some(Rc::new(f)),
            state: self.state,
        }
    }

    pub fn build(self, k: &Kit) -> El {
        let c = &k.c;
        let enabled = self.state != State::Disabled;
        let limits = Limits::new(self.min, self.max, self.step, self.value);
        let fraction = limits.fraction(limits.value);
        let width = if self.width.is_finite() && self.width >= GRIP_W * 4.0 { self.width } else { 200.0 };
        let travel = (width - GRIP_W).max(1.0);
        let name = self.label.clone().unwrap_or_else(|| "Value".to_owned());

        let mut root = col()
            .key("slider")
            .role("slider")
            .label(name)
            .range_value(f64::from(limits.value), f64::from(limits.min), f64::from(limits.max))
            .range_step(f64::from(limits.unit()))
            .a11y_value(number(limits.value))
            .w(width)
            .gap(4.0);
        if self.label.is_some() || self.show_value {
            let mut header = row().key("slider-header").h(16.0).gap(8.0).center_y().a11y_hidden();
            if let Some(label) = &self.label {
                header = header.child(
                    text(label.clone())
                        .key("slider-label")
                        .font(k.ty.small)
                        .color(c.text_muted)
                        .truncate()
                        .shrink()
                        .min_w(0.0),
                );
            }
            if self.show_value {
                header = header
                    .child(spacer())
                    .child(text(number(limits.value)).key("slider-value").font(k.ty.small_medium).color(c.text_base));
            }
            root = root.child(header);
        }

        let fill_ink = if enabled { c.bg_accent } else { c.icon_faint };
        let rail = el()
            .key("slider-rail")
            .absolute(0.0, (TRACK_H - RAIL_H) / 2.0)
            .w(width)
            .h(RAIL_H)
            .radius(RAIL_H / 2.0)
            .fill(c.layer_02)
            .border(1.0, c.border_muted)
            .clip_soft(0.0)
            .a11y_hidden()
            .child(
                el().key("slider-fill")
                    .h_full()
                    .w((width - 2.0) * fraction)
                    .radius(1.0)
                    .fill(fill_ink)
                    .gradient(k.light_on(0.35, fill_ink), fill_ink)
                    .a11y_hidden(),
            );
        let grip_ink = if enabled { c.knob } else { c.surface_disabled };
        let mut grip = el()
            .key("slider-grip")
            .absolute(travel * fraction, (TRACK_H - GRIP_H) / 2.0)
            .size(GRIP_W, GRIP_H)
            .center()
            .radius(k.radius.xs)
            .fill(grip_ink)
            .border(1.0, if enabled { c.border_strong } else { c.border_disabled })
            .a11y_hidden();
        grip = shadows(k, grip, &k.elevation.knob);
        let bars_ink = k.alpha(c.text_base, if enabled { 0.45 } else { 0.2 });
        let mut bars = row().key("slider-grip-bars").gap(2.0).center();
        for i in 0..3 {
            bars = bars.child(el().key(format!("slider-bar{i}")).w(1.0).h(6.0).fill(bars_ink).a11y_hidden());
        }
        let mut track = el().key("slider-track").w(width).h(TRACK_H).a11y_hidden().child(rail).child(grip.child(bars));

        if enabled && self.change.is_some() {
            track = track.cursor(Cursor::Pointer);
        }
        let mut root = root;
        if enabled {
            if let Some(change) = self.change {
                root = root.focusable(true).focus_ring(2.0, 2.0, c.border_focus);
                let drag_change = change.clone();
                let key_change = change;
                let spec = limits;
                track = track.on_drag(move |s: &mut S, drag: &mut Drag, _tx: &mut Tx| {
                    if drag.cancelled() {
                        return;
                    }
                    let w = if drag.w > 0.0 { drag.w } else { width };
                    drag_change(s, spec.at(fraction_at(drag.x, w)));
                });
                root = root.on_key(move |s: &mut S, ev: &KeyEvent, _tx: &mut Tx| match &ev.key {
                    Key::Left | Key::Down => {
                        key_change(s, spec.nudged(-1));
                        true
                    }
                    Key::Right | Key::Up => {
                        key_change(s, spec.nudged(1));
                        true
                    }
                    Key::Home => {
                        key_change(s, spec.min);
                        true
                    }
                    Key::End => {
                        key_change(s, spec.max);
                        true
                    }
                    Key::PageUp => {
                        key_change(s, spec.nudged(10));
                        true
                    }
                    Key::PageDown => {
                        key_change(s, spec.nudged(-10));
                        true
                    }
                    _ => false,
                });
            }
        } else {
            root = root.dim(0.5).disabled(true);
        }
        root.child(track)
    }
}

impl Default for Slider<()> {
    fn default() -> Self {
        Slider::new(0.0)
    }
}

/// A numeric field: `−`, the value and `+` inside one bordered box.
///
/// The app owns the value, as with [`Slider`]. Typing needs a text editor, so the value moves
/// with the buttons and with Up, Down, Page Up and Page Down while the box has focus.
pub struct NumberInput<S = ()> {
    value: f32,
    min: f32,
    max: f32,
    step: f32,
    prefix: Option<String>,
    suffix: Option<String>,
    width: f32,
    change: Option<ChangeFn<S>>,
    state: State,
}

impl NumberInput<()> {
    /// A field at `value`, over `0.0..=100.0` in steps of 1 until told otherwise.
    pub fn new(value: f32) -> NumberInput {
        NumberInput {
            value,
            min: 0.0,
            max: 100.0,
            step: 1.0,
            prefix: None,
            suffix: None,
            width: 120.0,
            change: None,
            state: State::Rest,
        }
    }
}

impl<S: 'static> NumberInput<S> {
    pub fn min(mut self, min: f32) -> Self {
        self.min = min;
        self
    }
    pub fn max(mut self, max: f32) -> Self {
        self.max = max;
        self
    }
    /// The step a button or a key press takes (default 1).
    pub fn step(mut self, step: f32) -> Self {
        self.step = step;
        self
    }
    /// Quiet text before the number, e.g. a currency sign.
    pub fn prefix(mut self, prefix: impl Into<String>) -> Self {
        self.prefix = Some(prefix.into());
        self
    }
    /// Quiet text after the number, e.g. `"copies"` or `"px"`.
    pub fn suffix(mut self, suffix: impl Into<String>) -> Self {
        self.suffix = Some(suffix.into());
        self
    }
    /// The box's width in points (default 120).
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }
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
    /// Called with every value a button or a key settles on.
    pub fn on_change<A: 'static>(self, f: impl Fn(&mut A, f32) + 'static) -> NumberInput<A> {
        NumberInput {
            value: self.value,
            min: self.min,
            max: self.max,
            step: self.step,
            prefix: self.prefix,
            suffix: self.suffix,
            width: self.width,
            change: Some(Rc::new(f)),
            state: self.state,
        }
    }

    pub fn build(self, k: &Kit) -> El {
        let c = &k.c;
        let enabled = self.state != State::Disabled;
        let limits = Limits::new(self.min, self.max, if self.step > 0.0 { self.step } else { 1.0 }, self.value);
        let width = if self.width.is_finite() && self.width >= 64.0 { self.width } else { 120.0 };
        let name = self.suffix.clone().unwrap_or_else(|| "Value".to_owned());
        // Only a control that reports changes takes the focus and the keys.
        let live = enabled && self.change.is_some();

        let mut root = row()
            .key("number-input")
            .role("spinbutton")
            .label(name)
            .range_value(f64::from(limits.value), f64::from(limits.min), f64::from(limits.max))
            .range_step(f64::from(limits.unit()))
            .a11y_value(number(limits.value))
            .w(width)
            .h(24.0)
            .items_stretch()
            .radius(k.radius.sm)
            .fill(c.bg_base)
            .border(1.0, c.border_base)
            .clip_soft(0.0);

        let button = |key: &str, label: &str, glyph: &str| {
            row()
                .key(key.to_owned())
                .role("button")
                .label(label.to_owned())
                .help(label.to_owned())
                .focusable(live)
                .focus_ring(2.0, 0.0, c.border_focus)
                .w(20.0)
                .center()
                .fill(c.bg_button_neutral)
                .hover(c.hover)
                .press(press_over(c.hover, c.pressed))
                .child(text(glyph).font(k.ty.ui).color(c.text_base).a11y_hidden())
        };
        let mut minus = button("number-minus", "Decrease", "−");
        let mut plus = button("number-plus", "Increase", "+");
        if !enabled {
            minus = minus.disabled(true);
            plus = plus.disabled(true);
        }

        let mut value_cell = row().key("number-value").grow(1.0).shrink().min_w(0.0).gap(3.0).center().px(6.0);
        if let Some(prefix) = &self.prefix {
            value_cell = value_cell
                .child(text(prefix.clone()).key("number-prefix").font(k.ty.small).color(c.text_muted).a11y_hidden());
        }
        value_cell = value_cell.child(
            text(number(limits.value))
                .key("number-text")
                .font(TextStyle { line_height: 16.0, ..k.ty.mono })
                .color(c.text_base)
                .a11y_hidden(),
        );
        if let Some(suffix) = &self.suffix {
            value_cell = value_cell
                .child(text(suffix.clone()).key("number-suffix").font(k.ty.small).color(c.text_muted).a11y_hidden());
        }

        if enabled && let Some(change) = &self.change {
            let spec = limits;
            let down = change.clone();
            let up = change.clone();
            minus = minus.on_press(move |s: &mut S| down(s, spec.nudged(-1)));
            plus = plus.on_press(move |s: &mut S| up(s, spec.nudged(1)));
        }

        root = root
            .child(minus)
            .child(el().key("number-rule-left").w(1.0).fill(c.border_base).a11y_hidden())
            .child(value_cell)
            .child(el().key("number-rule-right").w(1.0).fill(c.border_base).a11y_hidden())
            .child(plus);

        if enabled {
            if let Some(change) = self.change {
                root = root.focusable(true).focus_ring(2.0, 1.0, c.border_focus);
                let spec = limits;
                let keys = change;
                root = root.on_key(move |s: &mut S, ev: &KeyEvent, _tx: &mut Tx| match &ev.key {
                    Key::Up | Key::Right => {
                        keys(s, spec.nudged(1));
                        true
                    }
                    Key::Down | Key::Left => {
                        keys(s, spec.nudged(-1));
                        true
                    }
                    Key::PageUp => {
                        keys(s, spec.nudged(10));
                        true
                    }
                    Key::PageDown => {
                        keys(s, spec.nudged(-10));
                        true
                    }
                    Key::Home => {
                        keys(s, spec.min);
                        true
                    }
                    Key::End => {
                        keys(s, spec.max);
                        true
                    }
                    Key::Text(t) if t == "+" => {
                        keys(s, spec.nudged(1));
                        true
                    }
                    Key::Text(t) if t == "-" || t == "−" => {
                        keys(s, spec.nudged(-1));
                        true
                    }
                    _ => false,
                });
            }
        } else {
            root = root.dim(0.5).disabled(true);
        }
        root
    }
}

impl Default for NumberInput<()> {
    fn default() -> Self {
        NumberInput::new(0.0)
    }
}

#[cfg(test)]
mod tests {
    use rune::{Cx, El, Env, Mods, Runtime, col};

    use super::*;

    #[derive(Default)]
    struct App {
        volume: f32,
        copies: f32,
    }

    fn view(s: &App, _: &mut Cx<App>) -> El {
        let k = Kit::win7(false);
        col()
            .items_start()
            .gap(12.0)
            .child(
                Slider::new(s.volume)
                    .range(0.0, 100.0)
                    .step(1.0)
                    .width(200.0)
                    .label("Volume")
                    .show_value(true)
                    .on_change(|s: &mut App, v| s.volume = v)
                    .build(&k)
                    .key("volume"),
            )
            .child(
                NumberInput::new(s.copies)
                    .min(1.0)
                    .max(9.0)
                    .step(1.0)
                    .suffix("copies")
                    .on_change(|s: &mut App, v| s.copies = v)
                    .build(&k)
                    .key("copies"),
            )
    }

    #[test]
    fn a_slider_draws_a_rail_a_fill_and_a_grip() {
        let mut rt = Runtime::new(App { volume: 25.0, copies: 2.0 }, view, (320.0, 160.0), Env::new(false, 1.0));
        rt.frame(0.0);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key)).cloned();
        for key in ["volume", "slider-rail", "slider-fill", "slider-grip", "slider-value"] {
            assert!(at(key).is_some(), "missing {key}");
        }
        let root = at("volume").unwrap_or_else(|| panic!("no slider"));
        assert_eq!(root.role, "slider");
        assert_eq!(root.label.as_deref(), Some("Volume"));
        assert_eq!(at("slider-value").unwrap_or_else(|| panic!("no value")).text.as_deref(), Some("25"));
        let rail = at("slider-rail").unwrap_or_else(|| panic!("no rail"));
        let grip = at("slider-grip").unwrap_or_else(|| panic!("no grip"));
        assert_eq!(rail.rect[3], 6.0, "the rail is 6 points thick");
        assert_eq!(grip.rect[2], 12.0);
        assert!(
            (grip.rect[0] - (rail.rect[0] + (rail.rect[2] - 12.0) * 0.25)).abs() < 1.5,
            "the grip sits at a quarter"
        );
        assert!(rail.rect[0] <= grip.rect[0] && grip.rect[0] + grip.rect[2] <= rail.rect[0] + rail.rect[2] + 0.5);
    }

    #[test]
    fn a_press_on_the_rail_reports_the_value_under_the_pointer() {
        let mut rt = Runtime::new(App::default(), view, (320.0, 160.0), Env::new(false, 1.0));
        rt.frame(0.0);
        let (rect, _) = rt.presented("slider-track").unwrap_or_else(|| panic!("no track"));
        // The grip's centre travels the width less its own 12 points, half of them either side.
        let x = rect[0] + 6.0 + (rect[2] - 12.0) * 0.75;
        let y = rect[1] + rect[3] * 0.5;
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        assert_eq!(rt.state.volume, 75.0, "a press three quarters along reads 75");
    }

    #[test]
    fn arrow_keys_step_a_slider_that_holds_the_keyboard() {
        let mut rt = Runtime::new(App { volume: 40.0, copies: 2.0 }, view, (320.0, 160.0), Env::new(false, 1.0));
        rt.frame(0.0);
        let (rect, _) = rt.presented("slider-track").unwrap_or_else(|| panic!("no track"));
        rt.pointer_down(rect[0] + rect[2] * 0.5, rect[1] + rect[3] * 0.5);
        rt.pointer_up(rect[0] + rect[2] * 0.5, rect[1] + rect[3] * 0.5);
        rt.frame(0.0);
        rt.key(KeyEvent { key: Key::Right, mods: Mods::default() });
        rt.frame(0.0);
        let stepped = rt.state.volume;
        assert!(stepped > 40.0 && stepped <= 100.0, "Right steps up, got {stepped}");
        rt.key(KeyEvent { key: Key::Home, mods: Mods::default() });
        rt.frame(0.0);
        assert_eq!(rt.state.volume, 0.0, "Home goes to the range's start");
        rt.key(KeyEvent { key: Key::End, mods: Mods::default() });
        rt.frame(0.0);
        assert_eq!(rt.state.volume, 100.0, "End goes to its end");
    }

    #[test]
    fn the_buttons_step_a_number_input_and_clamp_it() {
        let mut rt = Runtime::new(App { volume: 0.0, copies: 9.0 }, view, (320.0, 160.0), Env::new(false, 1.0));
        rt.frame(0.0);
        let (rect, _) = rt.presented("number-plus").unwrap_or_else(|| panic!("no + button"));
        rt.pointer_down(rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0);
        rt.pointer_up(rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0);
        rt.frame(0.0);
        assert_eq!(rt.state.copies, 9.0, "9 is the maximum, so + stays");
        let (rect, _) = rt.presented("number-minus").unwrap_or_else(|| panic!("no − button"));
        rt.pointer_down(rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0);
        rt.pointer_up(rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0);
        rt.frame(0.0);
        assert_eq!(rt.state.copies, 8.0, "− takes one step down");
        let els = rt.elements();
        let text_cell = els.iter().find(|e| e.key.as_deref() == Some("number-text"));
        assert_eq!(text_cell.unwrap_or_else(|| panic!("no value")).text.as_deref(), Some("8"));
        let suffix = els.iter().find(|e| e.key.as_deref() == Some("number-suffix"));
        assert_eq!(suffix.unwrap_or_else(|| panic!("no suffix")).text.as_deref(), Some("copies"));
    }

    #[test]
    fn a_nan_or_inverted_range_still_builds() {
        let mut rt = Runtime::new((), weird_view, (320.0, 120.0), Env::new(false, 1.0));
        rt.frame(0.0);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key)).cloned();
        assert_eq!(at("weird").unwrap_or_else(|| panic!("no slider")).role, "slider");
        assert_eq!(at("input").unwrap_or_else(|| panic!("no input")).role, "spinbutton");
        assert_eq!(
            at("number-text").unwrap_or_else(|| panic!("no value")).text.as_deref(),
            Some("9"),
            "an inverted range is read from its lower end"
        );
    }

    fn weird_view(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::win7(false);
        col()
            .items_start()
            .child(Slider::new(f32::NAN).range(10.0, -10.0).step(-3.0).build(&k).key("weird"))
            .child(NumberInput::new(f32::INFINITY).min(9.0).max(1.0).build(&k).key("input"))
    }

    fn dark_view(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::win7(true);
        col()
            .items_start()
            .gap(12.0)
            .child(Slider::new(0.5).label("Volume").show_value(true).build(&k).key("volume"))
            .child(NumberInput::new(2.0).suffix("copies").build(&k).key("copies"))
    }

    #[test]
    fn the_dark_kit_paints_the_rail_grip_and_box_opaque() {
        let mut rt = Runtime::new((), dark_view, (320.0, 160.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key)).cloned();
        let k = Kit::win7(true);
        let rail = at("slider-rail").unwrap_or_else(|| panic!("no rail"));
        assert_eq!(rail.fill, k.c.layer_02);
        assert_eq!(rail.fill.a, 1.0, "an opaque rail");
        assert_eq!(at("slider-grip").unwrap_or_else(|| panic!("no grip")).fill, k.c.knob);
        let box_ = at("copies").unwrap_or_else(|| panic!("no box"));
        assert_eq!(box_.fill, k.c.bg_base);
        assert_eq!(box_.fill.a, 1.0, "an opaque box");
        assert_eq!(at("number-text").unwrap_or_else(|| panic!("no value")).text.as_deref(), Some("2"));
    }
}
