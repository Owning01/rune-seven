//! The type system: one modular scale behind every text token.
//!
//! A theme picks a body size; this module generates the twelve semantic tokens from it, with
//! their line heights, weights and optical tracking, and hands the older flat token set back
//! through `Type::from_scale`. Components read `kit.ty.scale()` and stop guessing between
//! `ui`, `body`, `text_small` and `text_xsmall`, which measured almost the same thing.
//!
//! # The scale
//!
//! Twelve tokens on one ratio, a minor third (`RATIO` = 1.2). The body size is the anchor and
//! every step is `body × 1.2^n`, snapped to whole points:
//!
//! | token | size | line | weight | tracking | use |
//! | --- | --- | --- | --- | --- | --- |
//! | `display` | 29 | 33 | 600 | -0.58 | The one number or word a screen is about. |
//! | `title` | 24 | 28 | 600 | -0.48 | A dialog or page title. |
//! | `heading` | 20 | 24 | 600 | -0.40 | A section inside a page. |
//! | `subheading` | 17 | 22 | 600 | 0.00 | A card or panel title, a group header. |
//! | `body` | 14 | 21 | 400 | 0.00 | Running text: paragraphs, list rows, field text. |
//! | `body_strong` | 14 | 21 | 600 | 0.00 | An emphasised run, a button label. |
//! | `label` | 12 | 17 | 400 | 0.00 | The name of a field or of a row. |
//! | `label_strong` | 12 | 17 | 600 | 0.00 | A label that must win against body text. |
//! | `mono` | 12 | 18 | 400 | 0.00 | Code, paths, ids. |
//! | `caption` | 11 | 16 | 400 | 0.22 | Help text under a field, a file's size. |
//! | `overline` | 11 | 16 | 600 | 0.77 | A kicker above a title, set in caps by the component. |
//! | `mono_small` | 11 | 16 | 400 | 0.00 | Inline code inside a caption or a table cell. |
//!
//! A smaller or larger body moves every row together: a 12-point body gives 25 / 21 / 17 / 14 /
//! 12 / 11, and a 16-point body gives 33 / 28 / 23 / 19 / 16 / 13.
//!
//! # Whole points, always
//!
//! At 96 DPI a point is a pixel. A 19.5-point line height (the older `text_small`) drops the
//! baseline half a row, so every row of the column lands on a different subpixel phase and the
//! text looks dirty next to a whole-point one. Sizes and line heights here round to whole
//! points, and `Type::line_of` rounds a hand-written style the same way.
//!
//! # Optical tracking
//!
//! Tracking is proportional to the size, in ems: -0.02 for display and title, 0 for body and
//! label, +0.02 for captions and +0.07 for overlines. Proportional, not a fixed point value, so
//! it survives the kit's font scale instead of only fitting 14-point text. Large text tightens
//! (a 29-point `display` is 0.58 points tight); small text opens (an 11-point `overline` opens
//! 0.77, about what a caps kicker needs).
//!
//! # Weights
//!
//! Two: 400 and 600. Windows 7's Segoe UI ships Light, Regular, Semibold and Bold, and a 500
//! request lands on Regular, which is why the older `_medium` tokens do not look medium on the
//! target. The headings, `body_strong`, `label_strong` and `overline` are 600.

use rune::{Family, TextStyle};

use crate::kit::Type;

/// The body size the built-in themes lay text out at, in points.
pub const BASE: f32 = 14.0;

/// The ratio between two neighbouring steps: a minor third, the tightest jump that still reads
/// as a jump at 96 DPI.
pub const RATIO: f32 = 1.2;

/// The smallest size the scale produces, in points. Under eleven, a 96 DPI grid leaves Segoe
/// UI too few pixels for the small roles to gain anything, so `caption`, `overline` and
/// `mono_small` stop here on a small body.
pub const MIN_SIZE: f32 = 11.0;

/// Regular: running text.
pub const REGULAR: f32 = 400.0;

/// Semibold: headings, labels that must win, button labels.
pub const STRONG: f32 = 600.0;

/// The smallest body a theme can anchor the scale at, in points.
const MIN_BASE: f32 = 9.0;

/// The largest body a theme can anchor the scale at, in points.
const MAX_BASE: f32 = 96.0;

/// The tightest ratio a theme can pick.
const MIN_RATIO: f32 = 1.05;

/// The loosest ratio a theme can pick.
const MAX_RATIO: f32 = 1.6;

/// A capital's height as a fraction of the point size, for `Type::cap_height`.
const CAP_HEIGHT: f32 = 0.72;

/// The line height of a control's body text, as a fraction of its size (a 14-point field text
/// on a 16-point line hides in a 28-point input).
const COMPACT_LEADING: f32 = 1.15;

/// How much a token tightens or opens, in ems. The point value is this times the size.
#[derive(Clone, Copy, Debug)]
enum Track {
    /// Display, title, heading: negative, because large text set at 0 looks loose.
    Tight,
    /// Body and label: the font's own spacing.
    Neutral,
    /// Caption: barely open.
    Open,
    /// Overline: open enough to read as a kicker in caps.
    Wide,
}

impl Track {
    /// The tracking in ems for this role.
    const fn em(self) -> f32 {
        match self {
            Track::Tight => -0.02,
            Track::Neutral => 0.0,
            Track::Open => 0.02,
            Track::Wide => 0.07,
        }
    }

    /// The tracking in points at `size`: the em value times the size, to two decimals (enough
    /// to move a glyph, small enough to read in a diff).
    fn points(self, size: f32) -> f32 {
        (size * self.em() * 100.0).round() / 100.0
    }
}

/// One token's recipe: its distance from the body in scale steps, its weight, its leading as a
/// fraction of the size, its tracking role and its family.
#[derive(Clone, Copy, Debug)]
struct Slot {
    steps: f32,
    weight: f32,
    leading: f32,
    track: Track,
    mono: bool,
}

/// `Slot` as a const, so the twelve recipes read as a table.
const fn slot(steps: f32, weight: f32, leading: f32, track: Track, mono: bool) -> Slot {
    Slot { steps, weight, leading, track, mono }
}

/// The twelve semantic type tokens, generated from one ratio.
///
/// Build one with `TextScale::new` or read a kit's with `Type::scale`; every field is a ready
/// `TextStyle` whose size, line height, weight and tracking are already solved, so a component
/// never does typographic arithmetic.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextScale {
    /// The one number or word a screen is about: 29 / 33 at the built-in body.
    pub display: TextStyle,
    /// A dialog or page title: 24 / 28.
    pub title: TextStyle,
    /// A section inside a page: 20 / 24.
    pub heading: TextStyle,
    /// A card or panel title, a group header: 17 / 22.
    pub subheading: TextStyle,
    /// Running text: paragraphs, list rows, field text: 14 / 21.
    pub body: TextStyle,
    /// `Self::body` at 600: an emphasised run, a button label.
    pub body_strong: TextStyle,
    /// The name of a field or of a row: 12 / 17.
    pub label: TextStyle,
    /// `Self::label` at 600: a label that must win against body text.
    pub label_strong: TextStyle,
    /// Code, paths, ids: 12 / 18, in the mono family.
    pub mono: TextStyle,
    /// Help text under a field, a file's size: 11 / 16, barely open.
    pub caption: TextStyle,
    /// A kicker above a title: 11 / 16, 600, open. The component sets it in caps.
    pub overline: TextStyle,
    /// Inline code inside a caption or a table cell: 11 / 16, in the mono family.
    pub mono_small: TextStyle,
}

impl TextScale {
    /// The scale anchored at `base` body points, stepping by `ratio`.
    ///
    /// `base` is clamped to 9-96 points and `ratio` to 1.05-1.6, and a non-finite value falls
    /// back to `BASE` and `RATIO`, so a size computed by a theme never produces a NaN, a
    /// zero-sized run or a runaway display. Sizes snap to whole points; line heights too.
    pub fn new(base: f32, ratio: f32) -> TextScale {
        let base = sane(base, MIN_BASE, MAX_BASE, BASE);
        let ratio = sane(ratio, MIN_RATIO, MAX_RATIO, RATIO);
        let token = |slot: Slot| {
            let size = size_at(base, ratio, slot.steps);
            let family = if slot.mono { Family::Mono } else { Family::Sans };
            TextStyle::new(size, slot.weight)
                .family(family)
                .lh((size * slot.leading).round())
                .tracking(slot.track.points(size))
        };
        TextScale {
            display: token(slot(4.0, STRONG, 1.15, Track::Tight, false)),
            title: token(slot(3.0, STRONG, 1.18, Track::Tight, false)),
            heading: token(slot(2.0, STRONG, 1.22, Track::Tight, false)),
            subheading: token(slot(1.0, STRONG, 1.28, Track::Neutral, false)),
            body: token(slot(0.0, REGULAR, 1.5, Track::Neutral, false)),
            body_strong: token(slot(0.0, STRONG, 1.5, Track::Neutral, false)),
            label: token(slot(-1.0, REGULAR, 1.4, Track::Neutral, false)),
            label_strong: token(slot(-1.0, STRONG, 1.4, Track::Neutral, false)),
            mono: token(slot(-1.0, REGULAR, 1.5, Track::Neutral, true)),
            caption: token(slot(-2.0, REGULAR, 1.45, Track::Open, false)),
            overline: token(slot(-2.0, STRONG, 1.45, Track::Wide, false)),
            mono_small: token(slot(-2.0, REGULAR, 1.45, Track::Neutral, true)),
        }
    }

    /// Every token, largest first, named: a storybook or a test can walk the whole scale.
    pub fn by_size(&self) -> [(&'static str, TextStyle); 12] {
        [
            ("display", self.display),
            ("title", self.title),
            ("heading", self.heading),
            ("subheading", self.subheading),
            ("body", self.body),
            ("body_strong", self.body_strong),
            ("label", self.label),
            ("label_strong", self.label_strong),
            ("mono", self.mono),
            ("caption", self.caption),
            ("overline", self.overline),
            ("mono_small", self.mono_small),
        ]
    }
}

impl Type {
    /// The semantic scale this type's `body` anchors.
    ///
    /// `body` is the anchor, so a kit that scaled its sizes keeps one answer: a Windows 7 kit
    /// at `FontScale::Large` reports a 16-point `body` and a `display` at 33. The ratio is the
    /// standard `RATIO`; a theme that built its tokens with another ratio through
    /// `type_scale` still gets the standard grid here, anchored at its body size.
    pub fn scale(&self) -> TextScale {
        TextScale::new(self.body.size, RATIO)
    }

    /// The older flat tokens, generated from `scale`: the compatibility set the components
    /// were written against, with no second source of truth.
    ///
    /// `ui` and `body` are the semantic `body`, their `_medium` cuts are `body_strong`, `small`
    /// is `caption`, `text_small` and `text_xsmall` are `label`, and `mono` is `mono`.
    /// `ui_compact` is the body on a `COMPACT_LEADING` line, for controls whose height is
    /// fixed.
    pub fn from_scale(scale: TextScale) -> Type {
        let body = scale.body;
        Type {
            ui: body,
            ui_medium: scale.body_strong,
            ui_compact: body.lh((body.size * COMPACT_LEADING).round()),
            small: scale.caption,
            small_medium: TextStyle { weight: STRONG, ..scale.caption },
            body,
            body_medium: scale.body_strong,
            text_small: scale.label,
            text_small_medium: scale.label_strong,
            text_xsmall: scale.label,
            text_xsmall_medium: scale.label_strong,
            mono: scale.mono,
        }
    }

    /// `style`'s baseline-to-baseline distance in whole points: its line height when the theme
    /// set one, 1.25 x size otherwise, rounded so a hand-written 19.5 never lands between two
    /// pixel rows.
    pub fn line_of(style: TextStyle) -> f32 {
        style.line_px().round()
    }

    /// The height of a capital in `style`, about 0.72 em to half a point. Size an icon to it and
    /// the icon and the text beside it sit on the same optical line.
    pub fn cap_height(style: TextStyle) -> f32 {
        (style.size * CAP_HEIGHT * 2.0).round() / 2.0
    }
}

/// The scale at `base` body points and `ratio`, as the older flat token set: the one call that
/// builds a whole `Type` from a body size.
///
/// `type_scale(14.0, RATIO)` is the built-in look; a dense tool asks for 12 or 13 and a
/// large-font kit for 16. The tokens are `TextScale::new`'s, so the sizes and line heights stay
/// whole points.
pub fn type_scale(base: f32, ratio: f32) -> Type {
    Type::from_scale(TextScale::new(base, ratio))
}

/// `value` clamped to `min..=max`, or `fallback` when it is not a finite number (a clamp would
/// pass a NaN through).
fn sane(value: f32, min: f32, max: f32, fallback: f32) -> f32 {
    if value.is_finite() { value.clamp(min, max) } else { fallback }
}

/// `base × ratio^steps`, snapped to a whole point and floored at `MIN_SIZE`.
fn size_at(base: f32, ratio: f32, steps: f32) -> f32 {
    (base * ratio.powf(steps)).round().max(MIN_SIZE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Kit;

    /// The scale at the built-in body: every expected number in these tests starts here.
    fn tokens() -> TextScale {
        TextScale::new(BASE, RATIO)
    }

    #[test]
    fn every_line_height_is_a_whole_number_of_points() {
        for base in [11.0, 12.0, 13.0, 14.0, 15.5, 16.0, 18.0, 24.0] {
            for ratio in [1.15, 1.2, 1.25] {
                for (name, style) in TextScale::new(base, ratio).by_size() {
                    assert_eq!(style.size, style.size.round(), "{name} at {base}: size {} is whole", style.size);
                    assert!(style.size >= MIN_SIZE, "{name} at {base}: size {} is at least {MIN_SIZE}", style.size);
                    let line = style.line_px();
                    assert_eq!(line, line.round(), "{name} at {base} x {ratio}: line {line} is whole");
                    assert!(line > style.size, "{name} at {base}: line {line} clears size {}", style.size);
                }
            }
        }
    }

    #[test]
    fn the_scale_is_monotonic_and_anchored_at_the_body() {
        let s = tokens();
        assert_eq!(s.body.size, BASE);
        for pair in s.by_size().windows(2) {
            assert!(
                pair[0].1.size >= pair[1].1.size,
                "{} {} comes before {} {}",
                pair[0].0,
                pair[0].1.size,
                pair[1].0,
                pair[1].1.size
            );
        }
        // Each named jump is a real one at the default body.
        assert!(s.display.size > s.title.size && s.title.size > s.heading.size);
        assert!(s.heading.size > s.subheading.size && s.subheading.size > s.body.size);
        assert!(s.body.size > s.label.size && s.label.size > s.caption.size);
        // The headings back it with weight, so a 17 is a title and not body text.
        for strong in [s.display, s.title, s.heading, s.subheading, s.body_strong] {
            assert!(strong.weight > s.body.weight);
        }
    }

    #[test]
    fn large_text_tracks_tight_and_small_text_tracks_open() {
        let s = tokens();
        assert!(s.display.tracking < s.title.tracking, "display is tightest");
        assert!(s.title.tracking < s.heading.tracking && s.heading.tracking < 0.0);
        assert_eq!(s.body.tracking, 0.0);
        assert_eq!(s.label.tracking, 0.0);
        assert!(s.caption.tracking > 0.0, "a caption opens a little");
        assert!(s.overline.tracking > s.caption.tracking, "an overline opens more");
        assert_eq!(s.mono.tracking, 0.0, "code keeps the font's spacing");
    }

    #[test]
    fn tracking_is_proportional_to_the_size_it_is_set_at() {
        let small = TextScale::new(12.0, RATIO);
        let large = TextScale::new(24.0, RATIO);
        // A 12-point body gives a 25-point display: -0.02 em is -0.5 points.
        assert_eq!(small.display.size, 25.0);
        assert_eq!(small.display.tracking, -0.5);
        assert_eq!(large.display.size, 50.0);
        assert_eq!(large.display.tracking, -1.0);
        // The open roles scale the same way, +0.07 em.
        assert_eq!(small.overline.size, MIN_SIZE);
        assert_eq!(small.overline.tracking, 0.77);
        assert!(large.overline.size > small.overline.size);
        assert!(large.overline.tracking > small.overline.tracking);
    }

    #[test]
    fn the_thirteen_older_fields_survive_with_their_own_meaning() {
        let ty = type_scale(BASE, RATIO);
        assert_eq!(ty.ui.size, ty.body.size, "ui and body are the same text");
        assert_eq!(ty.ui_medium.weight, STRONG);
        assert_eq!(ty.ui_compact.size, ty.ui.size, "a compact row keeps the size");
        assert_eq!(ty.ui_compact.line_px(), 16.0, "a 14-point control text on a 16 line");
        assert_eq!(ty.small.size, 11.0, "small is the caption");
        assert_eq!(ty.small.line_px(), 16.0);
        assert_eq!(ty.small_medium.weight, STRONG);
        assert_eq!(ty.body.line_px(), 21.0);
        assert_eq!(ty.body_medium.weight, STRONG);
        assert_eq!(ty.text_small.size, 12.0, "text_small is the label");
        assert_eq!(ty.text_small_medium.weight, STRONG);
        assert_eq!(ty.text_xsmall.size, ty.text_small.size, "the duplicate collapses onto label");
        assert_eq!(ty.text_xsmall_medium.weight, STRONG);
        assert_eq!(ty.mono.family, Family::Mono);
        assert_eq!(ty.mono.size, ty.text_small.size);
        // Round-tripping through the anchor returns the same thirteen values.
        assert_eq!(Type::from_scale(ty.scale()), ty);
    }

    #[test]
    fn compact_and_strong_cuts_keep_the_meaning_of_their_names() {
        let ty = type_scale(BASE, RATIO);
        assert!(ty.ui_compact.line_px() < ty.ui.line_px(), "compact is the shorter line");
        for (regular, strong) in [
            (ty.ui, ty.ui_medium),
            (ty.body, ty.body_medium),
            (ty.small, ty.small_medium),
            (ty.text_small, ty.text_small_medium),
            (ty.text_xsmall, ty.text_xsmall_medium),
        ] {
            assert_eq!(regular.size, strong.size, "a medium cut shares its size");
            assert_eq!(regular.line_px(), strong.line_px(), "and its line");
            assert!(strong.weight > regular.weight, "and is heavier");
        }
    }

    #[test]
    fn mono_tokens_are_monospaced_and_smaller_than_body() {
        let s = tokens();
        assert_eq!(s.mono.family, Family::Mono);
        assert_eq!(s.mono_small.family, Family::Mono);
        assert!(s.mono.size < s.body.size, "code sits one step under body");
        assert!(s.mono_small.size < s.mono.size, "inline code sits one step under code");
        assert_eq!(s.mono.size, s.label.size, "code lines sit on the label step");
    }

    #[test]
    fn body_is_the_anchor_so_the_scale_round_trips() {
        for base in [12.0, 13.0, 14.0, 16.0, 18.0] {
            let ty = type_scale(base, RATIO);
            assert_eq!(ty.body.size, base, "the body keeps the size it was asked for");
            assert_eq!(ty.scale().body, TextScale::new(base, RATIO).body);
            assert_eq!(ty.scale().display, TextScale::new(base, RATIO).display);
        }
        // A hand-built Type anchors on its own body; there is no second copy to keep in sync.
        let ty = Type { body: TextStyle::new(21.0, REGULAR).lh(28.0), ..type_scale(BASE, RATIO) };
        assert_eq!(ty.scale().body.size, 21.0);
        assert_eq!(ty.scale().display.size, 44.0, "21 x 1.2^4 rounds to 44");
    }

    #[test]
    fn captions_stop_at_the_minimum_size() {
        for base in [9.0, 10.0, 11.0, 12.0, 13.0, 14.0] {
            let s = TextScale::new(base, RATIO);
            for (name, style) in [("caption", s.caption), ("overline", s.overline), ("mono_small", s.mono_small)] {
                assert!(style.size >= MIN_SIZE, "{name} at base {base} is {}", style.size);
            }
            assert!(s.caption.size <= s.label.size, "a caption never outgrows a label at base {base}");
        }
    }

    #[test]
    fn the_built_in_kits_still_hand_out_whole_type() {
        for dark in [false, true] {
            let ty = Kit::neutral(dark).ty;
            assert_eq!(ty.mono.family, Family::Mono, "the neutral kit keeps its code font");
            assert!(ty.body.size >= ty.small.size, "body is not smaller than a caption");
            assert!(ty.ui.size >= MIN_SIZE && ty.body.size <= 20.0, "the kit stays on a UI scale");
            // The semantic layer is generated for any kit, whichever theme filled its tokens.
            assert_eq!(ty.scale().body.size, ty.body.size);
        }
        let large = Kit::win7(false).with_font_scale(crate::FontScale::Large).ty;
        assert!(large.scale().display.size > large.scale().body.size, "a scaled kit scales its scale");
    }

    #[test]
    fn the_default_scale_matches_the_documented_table() {
        let s = tokens();
        let table = [
            ("display", 29.0, 33.0, 600.0, -0.58),
            ("title", 24.0, 28.0, 600.0, -0.48),
            ("heading", 20.0, 24.0, 600.0, -0.4),
            ("subheading", 17.0, 22.0, 600.0, 0.0),
            ("body", 14.0, 21.0, 400.0, 0.0),
            ("body_strong", 14.0, 21.0, 600.0, 0.0),
            ("label", 12.0, 17.0, 400.0, 0.0),
            ("label_strong", 12.0, 17.0, 600.0, 0.0),
            ("mono", 12.0, 18.0, 400.0, 0.0),
            ("caption", 11.0, 16.0, 400.0, 0.22),
            ("overline", 11.0, 16.0, 600.0, 0.77),
            ("mono_small", 11.0, 16.0, 400.0, 0.0),
        ];
        for (name, size, line, weight, tracking) in table {
            let found = s.by_size().into_iter().find(|(token, _)| *token == name);
            let Some((_, style)) = found else { panic!("the scale has no {name}") };
            assert_eq!(style.size, size, "{name}: size");
            assert_eq!(style.line_px(), line, "{name}: line");
            assert_eq!(style.weight, weight, "{name}: weight");
            assert_eq!(style.tracking, tracking, "{name}: tracking");
        }
    }

    #[test]
    fn measure_helpers_round_to_the_pixel_grid() {
        let s = tokens();
        assert_eq!(Type::line_of(s.body), 21.0);
        assert_eq!(Type::cap_height(s.body), 10.0);
        let hand = TextStyle::new(13.0, REGULAR).lh(19.5);
        assert_eq!(Type::line_of(hand), 20.0, "a half-point line measures the whole point");
        assert_eq!(Type::cap_height(hand), 9.5);
    }

    #[test]
    fn the_caption_method_never_collapses_the_line() {
        // A large-font kit puts the caption at 17: the method must not keep the 16-point line.
        let ty = type_scale(24.0, RATIO);
        let caption = ty.caption();
        assert_eq!(caption.size, ty.small.size);
        assert!(caption.line_px() >= caption.size, "a caption line is at least its size");
        assert!(caption.line_px() >= 16.0, "and at least sixteen points");
        // The built-in themes never moved: 11 on a 16-point line.
        assert_eq!(Kit::neutral(false).ty.caption().line_px(), 16.0);
        assert_eq!(Kit::neutral(false).ty.caption().size, 11.0);
    }

    #[test]
    fn hostile_bases_and_ratios_stay_on_the_grid() {
        let inputs =
            [(0.0, 0.0), (-4.0, 1.0), (f32::NAN, f32::NAN), (f32::INFINITY, 9.0), (10_000.0, 1.2), (14.0, -3.0)];
        for (base, ratio) in inputs {
            let s = TextScale::new(base, ratio);
            for (name, style) in s.by_size() {
                assert!(style.size.is_finite() && style.size >= MIN_SIZE, "{name} at {base}: {}", style.size);
                let line = style.line_px();
                assert!(line.is_finite(), "{name} at {base}: line {line}");
                assert_eq!(line, line.round(), "{name} at {base}: line {line} is whole");
            }
            assert!(Type::from_scale(s).body.size.is_finite());
        }
    }
}
