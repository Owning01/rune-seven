//! Determinate progress bars and steppers for a Windows 7 window at 96 DPI: opaque fills,
//! hairline borders and no motion of their own, so a 1x software rasteriser draws crisp rows.
//!
//! ```ignore
//! ProgressBar::new(0.42).label("Uploading").show_percent(true).build(&kit);
//! Stepper::new()
//!     .step(StepIndicator::new("Cart").completed())
//!     .step(StepIndicator::new("Payment").active())
//!     .step(StepIndicator::new("Done"))
//!     .build(&kit);
//! ```

use rune::{Align, Color, El, col, el, icon, row, spacer, text};

use crate::Kit;

/// The colour role of a [`ProgressBar`]'s fill.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ProgressTone {
    #[default]
    Accent,
    Success,
    Warning,
    Danger,
}

impl ProgressTone {
    /// The bar's ink: an opaque colour that reads against the track in both appearances.
    fn ink(self, k: &Kit) -> Color {
        let c = &k.c;
        match self {
            ProgressTone::Accent => c.bg_accent,
            ProgressTone::Success => c.success.icon,
            ProgressTone::Warning => c.warning.icon,
            // A theme whose danger surface carries light ink (Windows 7's red) paints the bar
            // with that surface; a theme whose danger surface is a wash paints it with the role.
            ProgressTone::Danger => {
                if c.danger.bg.luminance() < 0.3 {
                    c.danger.bg
                } else {
                    c.danger.icon
                }
            }
        }
    }
}

/// A determinate progress bar: a caption row, then a track with a fill.
///
/// ```ignore
/// ProgressBar::new(done as f32 / total as f32)
///     .label("Importing")
///     .show_percent(true)
///     .tone(ProgressTone::Success)
///     .build(&Kit::win7(false));
/// ```
pub struct ProgressBar {
    value: f32,
    height: f32,
    tone: ProgressTone,
    label: Option<String>,
    show_percent: bool,
}

impl ProgressBar {
    /// A bar at `value`, in `0.0..=1.0`; anything outside that range is clamped.
    pub fn new(value: f32) -> ProgressBar {
        ProgressBar { value, height: 8.0, tone: ProgressTone::default(), label: None, show_percent: false }
    }
    /// The track's height in points (default 8, the Windows 7 bar's own).
    pub fn height(mut self, h: f32) -> Self {
        self.height = h;
        self
    }
    /// The fill's colour role (default [`ProgressTone::Accent`]).
    pub fn tone(mut self, tone: ProgressTone) -> Self {
        self.tone = tone;
        self
    }
    /// A caption above the track; it also names the bar for assistive technology.
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
    /// A percentage at the right end of the caption row.
    pub fn show_percent(mut self, on: bool) -> Self {
        self.show_percent = on;
        self
    }

    /// The fraction drawn: clamped to `0.0..=1.0`, `NaN` read as 0.
    fn fraction(&self) -> f32 {
        let v = self.value;
        if v.is_nan() || v < 0.0 {
            0.0
        } else if v > 1.0 {
            1.0
        } else {
            v
        }
    }

    pub fn build(self, k: &Kit) -> El {
        let c = &k.c;
        let fraction = self.fraction();
        let height = if self.height.is_finite() { self.height.max(4.0) } else { 8.0 };
        let radius = (height / 2.0).max(1.0);
        let percent = (fraction * 100.0).round() as i32;
        let name = self.label.clone().unwrap_or_else(|| "Progress".to_owned());

        let mut root = col()
            .key("progress")
            .role("progressbar")
            .label(name)
            .range_value(f64::from(fraction), 0.0, 1.0)
            .a11y_value(format!("{percent}%"))
            .w_full()
            .gap(4.0);
        if self.label.is_some() || self.show_percent {
            let mut header = row().key("progress-header").h(16.0).gap(8.0).center_y().a11y_hidden();
            if let Some(label) = &self.label {
                header = header.child(
                    text(label.clone())
                        .key("progress-label")
                        .font(k.ty.small)
                        .color(c.text_muted)
                        .truncate()
                        .shrink()
                        .min_w(0.0),
                );
            }
            if self.show_percent {
                header = header.child(spacer()).child(
                    text(format!("{percent}%")).key("progress-percent").font(k.ty.small_medium).color(c.text_muted),
                );
            }
            root = root.child(header);
        }
        let ink = self.tone.ink(k);
        let fill = el()
            .key("progress-fill")
            .h_full()
            .w_frac(fraction)
            .radius((radius - 1.0).max(1.0))
            .fill(ink)
            .gradient(k.light_on(0.35, ink), ink);
        let track = row()
            .key("progress-track")
            .w_full()
            .h(height)
            .radius(radius)
            .fill(c.layer_02)
            .border(1.0, c.border_muted)
            .clip_soft(0.0)
            .a11y_hidden()
            .child(fill);
        root.child(track)
    }
}

impl Default for ProgressBar {
    fn default() -> Self {
        ProgressBar::new(0.0)
    }
}

/// How far one step of a [`Stepper`] has got.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum StepState {
    /// Done: a filled disc with a check.
    Completed,
    /// The step the user is on: a two point accent ring around its number.
    Active,
    /// Not reached yet: a quiet disc with its number.
    #[default]
    Pending,
}

impl StepState {
    /// The word assistive technology reads after the step's name.
    pub fn word(self) -> &'static str {
        match self {
            StepState::Completed => "completed",
            StepState::Active => "current",
            StepState::Pending => "pending",
        }
    }
}

/// One step of a [`Stepper`]: its name, its state and an optional line of context.
pub struct StepIndicator {
    label: String,
    description: Option<String>,
    state: StepState,
}

impl StepIndicator {
    pub fn new(label: impl Into<String>) -> StepIndicator {
        StepIndicator { label: label.into(), description: None, state: StepState::Pending }
    }
    pub fn state(mut self, state: StepState) -> Self {
        self.state = state;
        self
    }
    /// Short for `.state(StepState::Completed)`.
    pub fn completed(self) -> Self {
        self.state(StepState::Completed)
    }
    /// Short for `.state(StepState::Active)`.
    pub fn active(self) -> Self {
        self.state(StepState::Active)
    }
    /// Short for `.state(StepState::Pending)`.
    pub fn pending(self) -> Self {
        self.state(StepState::Pending)
    }
    /// A quiet line under the name, e.g. `"2 of 3 files"`.
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }
}

/// Steps laid out in one row, joined by 2 point connectors level with the discs' centres.
pub struct Stepper {
    steps: Vec<StepIndicator>,
}

/// The disc's diameter in points.
const DISC: f32 = 20.0;
/// The connector's thickness in points.
const CONNECTOR: f32 = 2.0;

impl Stepper {
    pub fn new() -> Stepper {
        Stepper { steps: Vec::new() }
    }
    pub fn step(mut self, step: StepIndicator) -> Self {
        self.steps.push(step);
        self
    }
    /// Every step of `steps`, after the ones already added.
    pub fn steps<I: IntoIterator<Item = StepIndicator>>(mut self, steps: I) -> Self {
        self.steps.extend(steps);
        self
    }

    pub fn build(self, k: &Kit) -> El {
        let c = &k.c;
        let n = self.steps.len();
        let mut root = row().key("stepper").role("list").label("Steps").w_full().gap(8.0).items_start();
        for (i, step) in self.steps.into_iter().enumerate() {
            if i > 0 {
                // A connector reads as reached when the step it leads to has been reached.
                let reached = step.state != StepState::Pending;
                root = root.child(
                    el().key(format!("connector{i}"))
                        .h(CONNECTOR)
                        .grow(1.0)
                        .min_w(12.0)
                        // Level with the disc's centre: (20 / 2) - (2 / 2).
                        .mt((DISC - CONNECTOR) / 2.0)
                        .fill(if reached { c.bg_accent } else { c.border_muted })
                        .a11y_hidden(),
                );
            }
            let (fill, border, ink, width) = match step.state {
                StepState::Completed => (c.bg_accent, c.bg_accent, c.text_contrast, 1.0),
                StepState::Active => (c.bg_base, c.bg_accent, c.text_accent, 2.0),
                StepState::Pending => (c.layer_02, c.border_muted, c.text_muted, 1.0),
            };
            let disc = row()
                .key(format!("disc{i}"))
                .size(DISC, DISC)
                .center()
                .radius(DISC / 2.0)
                .fill(fill)
                .border(width, border)
                .child(match step.state {
                    StepState::Completed => icon(k.glyph.check_small, 10.0).color(ink).a11y_hidden(),
                    _ => text(format!("{}", i + 1)).font(k.ty.small_medium).color(ink).a11y_hidden(),
                });
            let name_ink = if step.state == StepState::Pending { c.text_muted } else { c.text_base };
            let mut block = col()
                .key(format!("step{i}"))
                .role("listitem")
                .label(format!("Step {} of {n}: {}, {}", i + 1, step.label, step.state.word()))
                .position_in_set(i + 1, n)
                .items_center()
                .gap(4.0)
                .child(disc)
                .child(
                    text(step.label)
                        .key(format!("step-label{i}"))
                        .font(k.ty.text_xsmall_medium)
                        .color(name_ink)
                        .align(Align::Center)
                        .a11y_hidden(),
                );
            if let Some(description) = step.description {
                block = block.child(
                    text(description)
                        .key(format!("step-note{i}"))
                        .font(k.ty.small)
                        .color(c.text_muted)
                        .align(Align::Center)
                        .a11y_hidden(),
                );
            }
            root = root.child(block);
        }
        root
    }
}

impl Default for Stepper {
    fn default() -> Self {
        Stepper::new()
    }
}

#[cfg(test)]
mod tests {
    use rune::{Cx, El, Env, Runtime, col};

    use super::*;

    fn view(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::win7(false);
        let bar = ProgressBar::new(1.7)
            .label("Importing")
            .show_percent(true)
            .tone(ProgressTone::Success)
            .build(&k)
            .key("bar");
        let stepper = Stepper::new()
            .step(StepIndicator::new("Cart").completed())
            .step(StepIndicator::new("Payment").active())
            .step(StepIndicator::new("Done"))
            .build(&k)
            .key("stepper");
        col().items_start().gap(12.0).child(bar).child(stepper)
    }

    #[test]
    fn a_progress_bar_clamps_its_value_and_reports_it() {
        let mut rt = Runtime::new((), view, (400.0, 120.0), Env::new(false, 1.0));
        rt.frame(0.0);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key)).cloned();
        let bar = at("bar").unwrap_or_else(|| panic!("no bar"));
        assert_eq!(bar.role, "progressbar");
        assert_eq!(bar.label.as_deref(), Some("Importing"));
        let percent = at("progress-percent").unwrap_or_else(|| panic!("no percent"));
        assert_eq!(percent.text.as_deref(), Some("100%"), "1.7 is clamped to a full bar");
        let track = at("progress-track").unwrap_or_else(|| panic!("no track"));
        let fill = at("progress-fill").unwrap_or_else(|| panic!("no fill"));
        assert_eq!(fill.rect[2], track.rect[2], "a full fill takes the track's width");
        assert_eq!(track.rect[3], 8.0, "the bar is 8 points tall by default");
        let k = Kit::win7(false);
        assert_eq!(fill.fill, k.c.success.icon, "the tone inks the fill");
        assert_eq!(bar.fill, rune::Color::TRANSPARENT, "the bar itself paints nothing; its track does");
    }

    #[test]
    fn a_stepper_draws_discs_and_connectors_in_order() {
        let mut rt = Runtime::new((), view, (400.0, 120.0), Env::new(false, 1.0));
        rt.frame(0.0);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key)).cloned();
        for key in ["stepper", "step0", "step1", "step2", "disc0", "disc1", "disc2", "connector1", "connector2"] {
            assert!(at(key).is_some(), "missing {key}");
        }
        let stepper = at("stepper").unwrap_or_else(|| panic!("no stepper"));
        assert_eq!(stepper.role, "list");
        let connector = at("connector1").unwrap_or_else(|| panic!("no connector"));
        let after = at("step2").unwrap_or_else(|| panic!("no step")).rect[0];
        assert!(connector.rect[0] < after, "the connector sits before the step it leads to");
        assert_eq!(connector.rect[3], 2.0, "a connector is a 2 point rule");
        let disc = at("disc1").unwrap_or_else(|| panic!("no disc"));
        assert_eq!(disc.rect[2], 20.0);
        assert!(
            connector.rect[1] >= disc.rect[1] && connector.rect[1] + 2.0 <= disc.rect[1] + disc.rect[3],
            "level with the disc"
        );
        let k = Kit::win7(false);
        assert_eq!(connector.fill, k.c.bg_accent, "a reached step joins in the accent");
        assert_eq!(
            at("connector2").unwrap_or_else(|| panic!("no connector")).fill,
            k.c.border_muted,
            "a pending step stays quiet"
        );
        assert_eq!(
            at("step1").unwrap_or_else(|| panic!("no step")).label.as_deref(),
            Some("Step 2 of 3: Payment, current")
        );
    }

    fn dark_view(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::win7(true);
        col()
            .items_start()
            .child(
                ProgressBar::new(0.5)
                    .label("Loading")
                    .show_percent(true)
                    .tone(ProgressTone::Danger)
                    .build(&k)
                    .key("bar"),
            )
            .child(Stepper::new().step(StepIndicator::new("One").active()).build(&k).key("stepper"))
    }

    #[test]
    fn the_dark_kit_paints_opaque_bars() {
        let mut rt = Runtime::new((), dark_view, (400.0, 120.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key)).cloned();
        let k = Kit::win7(true);
        assert_eq!(at("progress-track").unwrap_or_else(|| panic!("no track")).fill.a, 1.0, "an opaque track");
        assert_eq!(at("progress-fill").unwrap_or_else(|| panic!("no fill")).fill, k.c.danger.bg);
        assert_eq!(at("progress-percent").unwrap_or_else(|| panic!("no percent")).text.as_deref(), Some("50%"));
        assert_eq!(at("step-label0").unwrap_or_else(|| panic!("no label")).text_color, Some(k.c.text_base));
    }
}
