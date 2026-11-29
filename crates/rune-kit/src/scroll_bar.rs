//! A scroll bar over a vertical scroll viewport's right edge: a thin thumb that shows how far
//! it has scrolled while its content overflows. It follows the system "Show scroll bars"
//! preference ([`rune::ScrollBars`]): always shown when overflowing under `Always` (or `Automatic`
//! with a mouse), and overlaid while scrolling then faded out at rest under `WhenScrolling` (or
//! `Automatic` with a trackpad, and always on iOS). Dragging the thumb scrolls it, and pressing
//! the track above or below pages toward the press, again and again while it's held, or jumps
//! there under the "Click in the scroll bar to" preference ([`rune::system_scroller_jumps`];
//! Option-click does the other). When the content grows or shrinks the thumb glides to its new
//! length. All of it runs through live values, so scrolling never rebuilds the view.
//! [`ScrollBarStyle`] sets the thumb's colour and width, at rest and under the pointer.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::panic::Location;
use std::rc::Rc;
use std::time::Duration;

use rune::{Color, El, Live, Phase, PointerEvent, ScrollPos, Spring, col, el};

use crate::Kit;

/// The strip along the right edge that takes presses: wider than the thumb, for an easier aim,
/// and wide enough for the thumb under the pointer (wider still for a wider styled thumb).
const TRACK: f32 = 14.0;
/// The thumb's gap from the viewport's right edge.
const EDGE: f32 = 2.0;
const THUMB: f32 = 6.0;
/// How wide the thumb grows while the pointer is over the bar or holds it.
const THUMB_HOVER: f32 = 10.0;
/// How far in from the right edge the pointer reveals an overlay bar.
const REVEAL: f32 = 20.0;
/// The track's gap from the viewport's top and bottom.
const INSET: f32 = 2.0;
/// The shortest the thumb gets, however long the content.
const MIN_THUMB: f32 = 24.0;
/// How long an overlay scroll bar stays up after the last scroll, thumb release or the pointer
/// leaving its edge.
const HOLD: Duration = Duration::from_millis(750);
const ENTER: Spring = Spring::new(0.14, 0.0);
const LEAVE: Spring = Spring::new(0.28, 0.0);
/// The thumb widening and changing colour under the pointer, and gliding to a new length when the content's changes.
const WIDEN: Spring = Spring::new(0.12, 0.0);
const PULSE_SPAN: f64 = 0.75 + 0.35;
/// How long a length glide runs, through which the scrolls that follow it (a feed keeping to its
/// end) glide too rather than cutting it short.
const GLIDE_SPAN: f64 = 0.5;
/// How long a held track press waits before paging again, then how often it pages.
const PAGE_DELAY: Duration = Duration::from_millis(300);
const PAGE_EVERY: Duration = Duration::from_millis(60);

/// The most scroll bars kept between views; past it they're all dropped, and each comes back on
/// its next commit.
const KEPT: usize = 256;

/// How a scroll bar's thumb looks, at rest and while the pointer is over the bar or holds the
/// thumb: `viewport.scroll_bar_styled(ScrollBarStyle::from_kit(&k).thumb_hover(k.c.border_hover))`.
/// Built from a kit by [`ScrollBarStyle::from_kit`], or without one by
/// [`ScrollBarStyle::neutral`]; each builder overrides one thing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollBarStyle {
    thumb: Color,
    thumb_hover: Color,
    width: f32,
    hover_width: f32,
    always_visible: bool,
    track: Color,
    track_border: Color,
}

impl ScrollBarStyle {
    /// The kit's thumb: `border_base` and 6 points wide at rest, `border_strong` and 10 points
    /// under the pointer.
    pub fn from_kit(k: &Kit) -> Self {
        Self {
            thumb: k.c.border_base,
            thumb_hover: k.c.border_strong,
            width: THUMB,
            hover_width: THUMB_HOVER,
            always_visible: false,
            track: Color::TRANSPARENT,
            track_border: Color::TRANSPARENT,
        }
    }

    /// The kit's thumb on Rune's neutral light or dark tokens, for apps without a kit.
    pub fn neutral(dark: bool) -> Self {
        Self::from_kit(&Kit::neutral(dark))
    }

    /// The thumb's colour at rest.
    pub fn thumb(mut self, c: Color) -> Self {
        self.thumb = c;
        self
    }

    /// The thumb's colour while the pointer is over the bar or holds the thumb.
    pub fn thumb_hover(mut self, c: Color) -> Self {
        self.thumb_hover = c;
        self
    }

    /// The thumb's width at rest, in points.
    pub fn width(mut self, w: f32) -> Self {
        self.width = w.max(1.0);
        self
    }

    /// The thumb's width while the pointer is over the bar or holds the thumb; the same as
    /// [`Self::width`] for a thumb that doesn't widen.
    pub fn hover_width(mut self, w: f32) -> Self {
        self.hover_width = w.max(1.0);
        self
    }

    /// Keeps the bar up whenever the content overflows, whatever the system "Show scroll bars"
    /// preference says and whatever the app's trackpad reports: a desktop with a mouse, where a
    /// bar that hides leaves no hint of how much content is left. A style with this on never
    /// becomes an overlay bar.
    pub fn always_visible(mut self, on: bool) -> Self {
        self.always_visible = on;
        self
    }

    /// The trough's fill: the strip the thumb runs in. Transparent (the default) leaves the
    /// content showing through, as an overlay bar does.
    pub fn track(mut self, c: Color) -> Self {
        self.track = c;
        self
    }

    /// A 1 point border around the trough, drawn inside it, for a bar that reads as a well.
    pub fn track_border(mut self, c: Color) -> Self {
        self.track_border = c;
        self
    }

    /// Windows 7 desktop: a bar that stays up while the content overflows, in a trough of
    /// `layer_02` with a 1 point `border_weak` rim, and an 8 point thumb in `text_faint` that
    /// darkens to `text_muted` under the pointer. The thumb's own contrast (rather than a
    /// near-invisible wash) keeps it legible at 96 DPI, where the kit's 6 point default
    /// `border_base` thumb blends into the rule behind it.
    ///
    /// ```ignore
    /// viewport.scroll_bar_styled(ScrollBarStyle::win7(&k))
    /// ```
    pub fn win7(k: &Kit) -> Self {
        Self::from_kit(k)
            .thumb(k.c.text_faint)
            .thumb_hover(k.c.text_muted)
            .width(8.0)
            .hover_width(10.0)
            .always_visible(true)
            .track(k.c.layer_02)
            .track_border(k.c.border_weak)
    }

    /// The widest the thumb gets.
    fn widest(&self) -> f32 {
        self.width.max(self.hover_width)
    }

    /// The press strip: [`TRACK`], or wider for a thumb too wide to sit in it.
    fn strip(&self) -> f32 {
        TRACK.max(self.widest() + 2.0 * EDGE)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BarState {
    Uninit,
    NoOverflow,
    Always,
    Overlay,
}

/// What one scroll bar keeps across rebuilds: where its viewport stands, its visibility state,
/// where the pointer is, and the live rects and opacity that follow them. Kept per
/// `(runtime_id, area)` so a rebuild hands the same live sources to the new view without
/// disturbing in-flight pulses.
struct Bar {
    pos: Cell<ScrollPos>,
    state: Cell<BarState>,
    dragging: Cell<bool>,
    /// A held track press pages up (-1) or down (1); 0 otherwise.
    paging: Cell<i32>,
    /// The pointer is near the right edge, where it reveals an overlay bar.
    near: Cell<bool>,
    /// The pointer is over the track.
    over: Cell<bool>,
    pulse_until: Cell<f64>,
    glide_until: Cell<f64>,
    /// The style the last view built the bar with; `None` until the first.
    style: Cell<Option<ScrollBarStyle>>,
    last_now: Cell<f64>,
    track: Live<[f32; 4]>,
    /// Where the thumb runs on the track, as wide as it gets. It glides with the thumb's length,
    /// on the same spring, so the thumb stays in it.
    slot: Live<[f32; 4]>,
    /// The thumb drawn in its slot, against the slot's right edge.
    thumb: Live<[f32; 4]>,
    fill: Live<Color>,
    opacity: Live<f32>,
}

thread_local! {
    static BARS: RefCell<HashMap<(u64, String), Rc<Bar>>> = RefCell::new(HashMap::new());
}

fn kept(area: &str) -> Rc<Bar> {
    let id = (rune::current_runtime_id(), area.to_owned());
    BARS.with(|bars| {
        let mut bars = bars.borrow_mut();
        if bars.len() >= KEPT && !bars.contains_key(&id) {
            bars.clear();
        }
        bars.entry(id)
            .or_insert_with(|| {
                Rc::new(Bar {
                    pos: Cell::new(ScrollPos::default()),
                    state: Cell::new(BarState::Uninit),
                    dragging: Cell::new(false),
                    paging: Cell::new(0),
                    near: Cell::new(false),
                    over: Cell::new(false),
                    pulse_until: Cell::new(-1.0),
                    glide_until: Cell::new(-1.0),
                    style: Cell::new(None),
                    last_now: Cell::new(0.0),
                    track: Live::new([0.0; 4]),
                    slot: Live::new([0.0; 4]),
                    thumb: Live::new([0.0; 4]),
                    fill: Live::new(Color::TRANSPARENT),
                    opacity: Live::new(1.0),
                })
            })
            .clone()
    })
}

/// The thumb's top and length on a track `track` points long, for a viewport scrolled to `at`.
fn thumb(at: ScrollPos, track: f32) -> (f32, f32) {
    let (shown, max) = (at.viewport[1], at.max[1]);
    let len = (track * shown / (shown + max).max(1.0)).max(MIN_THUMB).min(track);
    let top = if max > 0.0 { (track - len) * (at.offset[1] / max).clamp(0.0, 1.0) } else { 0.0 };
    (top, len)
}

/// The content offset that puts the thumb's top at `top` on the track, clamped to the ends.
fn offset_at(at: ScrollPos, track: f32, top: f32) -> f32 {
    let travel = track - thumb(at, track).1;
    if travel <= 0.0 {
        return at.offset[1];
    }
    (top / travel * at.max[1]).clamp(0.0, at.max[1])
}

/// The track's length for a viewport at `at`, and whether a bar shows on it at all.
fn track_len(at: ScrollPos) -> (f32, bool) {
    let len = at.viewport[1] - 2.0 * INSET;
    (len, at.max[1] > 0.5 && len >= MIN_THUMB)
}

impl Bar {
    fn wide(&self) -> bool {
        self.over.get() || self.dragging.get()
    }

    fn style(&self) -> ScrollBarStyle {
        self.style.get().unwrap_or_else(|| ScrollBarStyle::neutral(true))
    }

    /// The thumb as wide as the pointer makes it, `h` long.
    fn thumb_rect(&self, h: f32) -> [f32; 4] {
        let style = self.style();
        let w = if self.wide() { style.hover_width } else { style.width };
        [style.widest() - w, 0.0, w, h]
    }

    fn thumb_fill(&self) -> Color {
        let style = self.style();
        if self.wide() { style.thumb_hover } else { style.thumb }
    }

    /// Widens or narrows the thumb, and changes its colour, after the pointer or a press changed.
    fn widen(&self) {
        self.thumb.set(self.thumb_rect(self.thumb.get()[3]));
        self.fill.set(self.thumb_fill());
    }

    /// Takes the style a view built the bar with; a new one lands at once.
    fn restyle(&self, style: ScrollBarStyle) {
        if self.style.replace(Some(style)) == Some(style) {
            return;
        }
        self.fill.snap(self.thumb_fill());
        let at = self.pos.get();
        let (len, shows) = track_len(at);
        let (top, h) = thumb(at, len.max(0.0));
        let h = if shows { h } else { 0.0 };
        self.track.snap([at.viewport[0] - style.strip(), INSET, style.strip(), if shows { len } else { 0.0 }]);
        self.slot.snap(self.slot_rect(top, h));
        self.thumb.snap(self.thumb_rect(h));
    }

    /// Where a thumb at `top`, `h` long, runs on the track.
    fn slot_rect(&self, top: f32, h: f32) -> [f32; 4] {
        let style = self.style();
        [style.strip() - EDGE - style.widest(), top, style.widest(), h]
    }

    /// An overlay bar stays up while the thumb is held or the pointer is at its edge.
    fn hold(&self) {
        if self.state.get() == BarState::Overlay {
            self.opacity.set(1.0);
            self.pulse_until.set(f64::INFINITY);
        }
    }

    /// Once neither holds it, an overlay bar fades out after [`HOLD`].
    fn let_go(&self) {
        if self.state.get() == BarState::Overlay && !self.dragging.get() && !self.near.get() {
            self.opacity.pulse(1.0, 0.0, HOLD);
            self.pulse_until.set(self.last_now.get() + PULSE_SPAN);
        }
    }

    /// The pointer at `p` in the bar's area, or gone from it.
    fn point(&self, p: Option<PointerEvent>) {
        let at = self.pos.get();
        let (len, shows) = track_len(at);
        let (w, strip) = (at.viewport[0], self.style().strip());
        let near = shows
            && p.is_some_and(|p| p.x >= w - REVEAL.max(strip) && p.x <= w && (INSET..=INSET + len).contains(&p.y));
        let over = near && p.is_some_and(|p| p.x >= w - strip);
        if self.over.replace(over) != over {
            self.widen();
        }
        match (self.near.replace(near), near) {
            (false, true) => self.hold(),
            (true, false) => self.let_go(),
            _ => {}
        }
    }

    /// Follows the viewport to `at`, from its `on_scroll_offset`, at the size it's drawn at, so
    /// the track keeps to it every frame a layout spring resizes it.
    fn follow(&self, mut at: ScrollPos, overlay: bool) {
        at.viewport = at.drawn;
        let prev_at = self.pos.replace(at);
        let (scrolled, instant, now) = rune::scroll_watch_state();
        self.last_now.set(now);
        let (len, shows) = track_len(at);
        let strip = self.style().strip();
        self.track.set([at.viewport[0] - strip, INSET, strip, if shows { len } else { 0.0 }]);
        let (top, h) = thumb(at, len.max(0.0));
        let h = if shows { h } else { 0.0 };
        let (state, opacity, pulse_until) = (&self.state, &self.opacity, &self.pulse_until);
        let prev = state.get();
        // A shown bar glides when its content changes length; the hand, an instant change, a
        // resize or a bar appearing moves it at once, and so does a hidden overlay bar, whose
        // glide nobody would see.
        let resized = (prev_at.viewport[1] - at.viewport[1]).abs() > 0.5;
        let lengthened = !resized && (prev_at.max[1] - at.max[1]).abs() > 0.5;
        let gliding = now < self.glide_until.get();
        let seen = match prev {
            BarState::Always => true,
            BarState::Overlay => now < self.pulse_until.get(),
            _ => false,
        };
        let glides = shows && !scrolled && !instant && !resized && (lengthened || gliding) && seen;
        if glides && lengthened {
            self.glide_until.set(now + GLIDE_SPAN);
        }
        let cut = gliding && !glides;
        if cut {
            self.glide_until.set(-1.0);
        }
        let slot = self.slot_rect(top, h);
        let to = |live: &Live<[f32; 4]>, rect| if glides { live.set(rect) } else { live.snap(rect) };
        to(&self.slot, slot);
        // A scroll leaves the thumb's width alone, so it doesn't cut a widening short.
        if cut || self.thumb.get()[3] != h {
            to(&self.thumb, self.thumb_rect(h));
        }

        if !shows {
            if prev != BarState::NoOverflow || pulse_until.get() >= 0.0 {
                opacity.snap(1.0);
                pulse_until.set(-1.0);
                state.set(BarState::NoOverflow);
            }
            return;
        }
        if !overlay {
            if prev == BarState::Overlay && !instant {
                opacity.set(1.0);
            } else if prev != BarState::Always {
                opacity.snap(1.0);
            }
            pulse_until.set(-1.0);
            state.set(BarState::Always);
            return;
        }
        state.set(BarState::Overlay);
        if self.dragging.get() || self.near.get() {
            self.hold();
            return;
        }
        if prev == BarState::Always {
            if scrolled && !instant {
                opacity.pulse(1.0, 0.0, HOLD);
                pulse_until.set(now + PULSE_SPAN);
            } else if instant {
                opacity.snap(0.0);
                pulse_until.set(-1.0);
            } else {
                opacity.set(0.0);
                pulse_until.set(-1.0);
            }
            return;
        }
        if prev != BarState::Overlay {
            if scrolled && !instant {
                opacity.pulse(1.0, 0.0, HOLD);
                pulse_until.set(now + PULSE_SPAN);
            } else {
                opacity.snap(0.0);
                pulse_until.set(-1.0);
            }
            return;
        }
        let extent_changed =
            (prev_at.max[1] - at.max[1]).abs() > 0.5 || (prev_at.viewport[1] - at.viewport[1]).abs() > 0.5;
        // A scroll pulses it, and so does content that changes length under a bar still up from
        // the last pulse (a feed appending while the view lands): one body for both.
        let pulses = (scrolled && !instant) || ((scrolled || extent_changed) && instant && now < pulse_until.get());
        if pulses {
            opacity.pulse(1.0, 0.0, HOLD);
            pulse_until.set(now + PULSE_SPAN);
        }
    }

    /// The thumb or track pressed, dragged or released; `target` is the viewport's path, and
    /// `jumps` says a track press jumps to the spot rather than paging toward it.
    fn drag(&self, target: &str, jumps: bool, d: &mut rune::Drag, tx: &mut rune::Tx) {
        tx.live_only();
        let at = self.pos.get();
        let (len, shows) = track_len(at);
        if !shows {
            self.paging.set(0);
            if self.dragging.replace(false) {
                self.widen();
            }
            return;
        }
        let (top, h) = thumb(at, len);
        if d.phase == Phase::Down {
            self.dragging.set(true);
            self.hold();
            self.widen();
            let on_thumb = (top..=top + h).contains(&d.y);
            // A track press pages toward itself, or with Option (or the preference) jumps there.
            if !on_thumb && jumps == tx.mods().alt {
                let toward = if d.y < top { -1 } else { 1 };
                self.paging.set(toward);
                tx.scroll_page(target, toward);
                tx.drag_repeat_after(PAGE_DELAY);
                return;
            }
            // A press on the thumb holds it where it was caught; a jump centres it there.
            d.data = if on_thumb { d.y - top } else { h / 2.0 };
        }
        if d.phase == Phase::Up {
            self.paging.set(0);
            if self.dragging.replace(false) {
                self.widen();
                self.let_go();
            }
            return;
        }
        let toward = self.paging.get();
        if toward != 0 {
            // Paging goes on while held, until the thumb reaches the pointer.
            if tx.drag_repeat() {
                tx.drag_repeat_after(PAGE_EVERY);
                if (toward < 0 && d.y < top) || (toward > 0 && d.y > top + h) {
                    tx.scroll_page(target, toward);
                }
            }
            return;
        }
        tx.scroll_to_instant(target, at.offset[0], offset_at(at, len, d.y - d.data));
    }
}

/// Opts any vertical scroll viewport ([`El::scroll`]) into a `rune-kit` scroll bar in one call:
/// `viewport.scroll_bar(&k)` (or `k.scroll_bar(viewport)`).
///
/// The wrapper takes the viewport's outer sizing and placement so it drops straight into the
/// parent layout, keeps the viewport's key and existing [`El::on_scroll_offset`] handler, and
/// drives the indicator through live values with zero view commits per scroll frame. The thumb
/// widens while the pointer is over the bar, and the pointer at the right edge brings up an
/// overlay bar. A clip or fade set on what it returns (`clip_fade_linear`) reaches the viewport,
/// and the bar draws whole above it.
pub trait ScrollBar {
    #[track_caller]
    fn scroll_bar(self, k: &Kit) -> El;

    /// [`ScrollBar::scroll_bar`] with the thumb drawn in `style`.
    #[track_caller]
    fn scroll_bar_styled(self, style: ScrollBarStyle) -> El;
}

impl ScrollBar for El {
    #[track_caller]
    fn scroll_bar(self, k: &Kit) -> El {
        wrap(ScrollBarStyle::from_kit(k), self, Location::caller())
    }

    #[track_caller]
    fn scroll_bar_styled(self, style: ScrollBarStyle) -> El {
        wrap(style, self, Location::caller())
    }
}

pub(crate) fn wrap(style: ScrollBarStyle, viewport: El, site: &'static Location<'static>) -> El {
    let (area, key, outer, viewport) = viewport.wrap_scroll_area((site.file(), site.line(), site.column()));
    attach(style, &area, &key, outer, viewport)
}

/// `scroll_bar(&k, "rows-area", "scroll", viewport)`: `viewport`, a vertical scroll viewport
/// ([`El::scroll`]) with key `key`, in a column keyed `area` with a scroll bar over its right
/// edge. Size the column as the viewport would be sized, and let the viewport fill it
/// (`.grow(1.0)` or `.shrink()` with `.min_h(0.0)`), or call [`ScrollBar::scroll_bar`] /
/// [`Kit::scroll_bar`] directly on the sized viewport.
pub fn scroll_bar(k: &Kit, area: &str, key: &str, viewport: El) -> El {
    attach(ScrollBarStyle::from_kit(k), area, key, col().key(area), viewport.key(key))
}

fn attach(style: ScrollBarStyle, area: &str, key: &str, outer: El, viewport: El) -> El {
    // A bar told to stay up never overlays, whatever the system and the app's trackpad say.
    let overlay =
        !style.always_visible && rune::system_scroll_bars().is_overlay(rune::system_scroller_overlay());
    let jumps = rune::system_scroller_jumps();
    let bar = kept(area);
    bar.restyle(style);
    let target = format!("{area}/{key}");
    let (watch, moved, left, drag) = (bar.clone(), bar.clone(), bar.clone(), bar.clone());
    outer
        .on_pointer_move_any(move |p, tx| {
            tx.live_only();
            moved.point(Some(p));
        })
        .on_hover_change_any(move |inside, tx| {
            tx.live_only();
            if !inside {
                left.point(None);
            }
        })
        .child(viewport.chain_scroll_offset(move |at| watch.follow(at, overlay)))
        .child({
            let mut strip = el()
                .key("scroll-bar")
                .absolute(0.0, 0.0)
                .live_rect(&bar.track)
                .fill(style.track);
            if style.track_border.a > 0.0 {
                strip = strip.border(1.0, style.track_border);
            }
            strip
                .live_opacity(bar.opacity.smooth(ENTER).rest(LEAVE))
                .on_drag_any(move |d, tx| drag.drag(&target, jumps, d, tx))
                // The scroll view it drags already scrolls for assistive technology.
                .a11y_hidden()
                .child(
                    el().key("thumb-slot").absolute(0.0, 0.0).live_rect(bar.slot.smooth(WIDEN)).child(
                        el().key("thumb")
                            .absolute(0.0, 0.0)
                            .live_rect(bar.thumb.smooth(WIDEN))
                            .radius(style.widest() / 2.0)
                            .live_fill(bar.fill.smooth(WIDEN)),
                    ),
                )
        })
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod desktop {
    use super::*;
    use rune::ScrollBars;

    fn view(win7: &bool, _: &mut rune::Cx<bool>) -> El {
        let k = Kit::neutral(false);
        let style = if *win7 { ScrollBarStyle::win7(&k) } else { ScrollBarStyle::from_kit(&k) };
        col().size(200.0, 100.0).child(
            col()
                .key("scroll")
                .w_full()
                .h(100.0)
                .scroll(rune::ScrollSpec { stick_bottom: false })
                .child(col().children((0..20).map(|i| el().key(format!("row{i}")).w_full().h(20.0))))
                .scroll_bar_styled(style),
        )
    }

    fn info<S>(rt: &rune::Runtime<S>, key: &str) -> rune::ElementInfo {
        rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).expect("a keyed element")
    }

    #[test]
    fn the_win7_preset_keeps_a_visible_trough_and_a_thumb_that_reads_at_96_dpi() {
        let k = Kit::neutral(false);
        let style = ScrollBarStyle::win7(&k);
        assert!(style.always_visible, "a desktop bar stays up over its content");
        assert!(style.track.a > 0.0 && style.track_border.a > 0.0, "a trough and its 1 point rim");
        assert_eq!((style.width, style.hover_width), (8.0, 10.0), "wider than the 6 point default");
        assert_ne!(style.thumb, style.thumb_hover, "the pointer darkens it");
        assert!(style.thumb.a >= 0.5, "at 96 DPI the default border_base thumb all but vanishes");
        assert_eq!(style.strip(), TRACK, "the 8 point thumb stays inside the press strip");
        let plain = ScrollBarStyle::from_kit(&k);
        assert!(!plain.always_visible && plain.track == Color::TRANSPARENT, "the default bar overlays");
    }

    #[test]
    fn a_bar_that_stays_up_ignores_the_system_preference_and_shows_its_trough() {
        let shown = |win7: bool| {
            let mut rt = rune::Runtime::new(win7, view, (200.0, 100.0), rune::Env::new(false, 1.0));
            // A trackpad with overlay bars: the bars an app must not depend on.
            rt.set_system_scroll_bars(ScrollBars::WhenScrolling);
            rt.set_system_scroller_overlay(true);
            rt.frame(0.0);
            rt.frame(1.0 / 60.0);
            rt
        };
        let rt = shown(true);
        let style = ScrollBarStyle::win7(&Kit::neutral(false));
        let (bar, thumb) = (info(&rt, "scroll-bar"), info(&rt, "thumb"));
        assert_eq!(bar.opacity, 1.0, "up at rest, with no scroll to bring it out");
        assert_eq!(bar.fill, style.track, "the trough is drawn");
        assert_eq!((thumb.rect[2], thumb.rect[3]), (8.0, 24.0), "an 8 point thumb, a quarter of the track");
        assert_eq!(thumb.fill, style.thumb);
        let hidden = info(&shown(false), "scroll-bar");
        assert_eq!(hidden.opacity, 0.0, "the plain style still waits for a scroll");
        assert_eq!(hidden.fill, Color::TRANSPARENT, "and its trough with it");
    }
}
