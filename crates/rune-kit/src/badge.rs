//! Badge / tag (`@opencode/ui` data-display/badge), Divider (layout/divider), filter chips, status
//! dots and keyboard keycaps, drawn opaque for Windows 7 at 96 DPI.

use rune::{Color, El, TextStyle, el, icon, row, text};

use crate::{Acts, Kit, press_over};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BadgeVariant {
    #[default]
    Neutral,
    Accent,
    Subtle,
}

/// The semantic colour of a badge, chip or tag. `Neutral` is the quiet chip the kit has always
/// drawn; the others read a state role's `bg`, `fg` and `border`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BadgeTone {
    #[default]
    Neutral,
    Accent,
    Success,
    Warning,
    Danger,
}

impl BadgeTone {
    /// The fill, ink and hairline of the chip, all opaque in a light or dark theme.
    fn colors(self, k: &Kit) -> (Color, Color, Option<Color>) {
        let c = &k.c;
        // A flat kit reads a role as a tint: a solid accent or danger chip shouts louder than
        // the row it labels, and sits beside the tinted success and warning chips as if it
        // were a different kind of thing. A kit that lifts its controls keeps the filled pair.
        let flat = !k.sheen;
        let tint = |fill: Color| crate::over(k.alpha(fill, 0.12), c.bg_base);
        // On a tint, a mid-tone ink loses the contrast a white surface gave it: a flat dark kit
        // reads the role's ink a step toward white.
        let ink = |fill: Color| if flat && k.dark { k.light_on(0.45, fill) } else { fill };
        match self {
            BadgeTone::Neutral => (c.layer_02, c.text_muted, Some(c.border_base)),
            BadgeTone::Accent if flat => (tint(c.bg_accent), ink(c.bg_accent), None),
            BadgeTone::Accent => (c.bg_accent, c.text_contrast, None),
            BadgeTone::Success => (c.success.bg, c.success.fg, Some(c.success.border)),
            BadgeTone::Warning => (c.warning.bg, c.warning.fg, Some(c.warning.border)),
            BadgeTone::Danger if flat => (tint(c.danger.bg), ink(c.danger.bg), None),
            BadgeTone::Danger => (c.danger.bg, c.danger.fg, Some(c.danger.border)),
        }
    }
}

/// How large a badge or a tag is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BadgeSize {
    /// 16 points tall, for a count beside a label.
    #[default]
    Sm,
    /// 20 points tall, for a status of its own.
    Md,
}

pub struct Badge {
    label: String,
    variant: BadgeVariant,
    standard: bool,
    high_contrast: bool,
    tone: Option<BadgeTone>,
    size: BadgeSize,
}

impl Badge {
    pub fn new(label: impl Into<String>) -> Badge {
        Badge {
            label: label.into(),
            variant: BadgeVariant::Neutral,
            standard: false,
            high_contrast: false,
            tone: None,
            size: BadgeSize::Sm,
        }
    }
    pub fn variant(mut self, v: BadgeVariant) -> Self {
        self.variant = v;
        self
    }
    /// The older, larger tag (`appearance="standard"`).
    pub fn standard(mut self) -> Self {
        self.standard = true;
        self
    }
    /// A stronger border (`data-high-contrast`).
    pub fn high_contrast(mut self) -> Self {
        self.high_contrast = true;
        self
    }
    /// A state role's colours; it takes over from [`Self::variant`].
    pub fn tone(mut self, tone: BadgeTone) -> Self {
        self.tone = Some(tone);
        self
    }
    /// [`BadgeSize::Sm`] (16 points) unless set.
    pub fn size(mut self, size: BadgeSize) -> Self {
        self.size = size;
        self
    }

    pub fn build(self, k: &Kit) -> El {
        let c = &k.c;
        let (fill, ink, border) = match self.tone {
            Some(tone) => tone.colors(k),
            None => match self.variant {
                BadgeVariant::Neutral if self.standard => (c.surface_raised_base, c.std_text, Some(c.border_weak)),
                BadgeVariant::Neutral => {
                    (c.layer_02, c.text_muted, Some(if self.high_contrast { c.border_strong } else { c.border_base }))
                }
                BadgeVariant::Accent => (c.bg_accent, c.text_contrast, None),
                BadgeVariant::Subtle => (c.layer_03, c.text_muted, None),
            },
        };
        let (h, px, radius, font) = match (self.standard, self.size) {
            (true, _) => (18.0, 6.0, k.radius.xs, k.ty.text_small_medium),
            (false, BadgeSize::Sm) => (16.0, 4.0, 2.0, TextStyle { line_height: 11.0, ..k.ty.small_medium }),
            (false, BadgeSize::Md) => (20.0, 8.0, k.radius.xs, k.ty.text_xsmall_medium),
        };
        let e = row().role("status").label(self.label.clone()).center().gap(4.0).h(h).px(px).radius(radius).fill(fill);
        // A status: assistive technology announces a change to its label, politely.
        let e = e.child(text(self.label).font(font).color(ink).a11y_hidden());
        match border {
            Some(b) => e.border(0.5, b),
            None => e,
        }
    }
}

/// A filter chip: text in a bordered capsule, with an optional `×` that removes it. The chip
/// reports itself as a list item, so it belongs in a list ("Filtros").
///
/// ```ignore
/// Tag::new("Open").on_remove(|s: &mut Filters| s.drop("open")).build(&kit)
/// ```
pub struct Tag {
    label: String,
    tone: BadgeTone,
    removable: bool,
    acts: Acts,
}

impl Tag {
    pub fn new(label: impl Into<String>) -> Tag {
        Tag { label: label.into(), tone: BadgeTone::Neutral, removable: false, acts: Acts::default() }
    }
    /// The chip's colour role (default [`BadgeTone::Neutral`]).
    pub fn tone(mut self, tone: BadgeTone) -> Self {
        self.tone = tone;
        self
    }
    /// Draws the `×` and calls `f` when it is pressed.
    pub fn on_remove<S: 'static>(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.removable = true;
        self.acts.press(f);
        self
    }

    pub fn build(self, k: &Kit) -> El {
        let c = &k.c;
        let (fill, ink, border) = self.tone.colors(k);
        let mut root = row()
            .key("tag")
            .role("listitem")
            .label(self.label.clone())
            .h(22.0)
            .pl(8.0)
            .pr(if self.removable { 4.0 } else { 8.0 })
            .gap(4.0)
            .center_y()
            .radius(k.radius.sm)
            .fill(fill);
        if let Some(border) = border {
            root = root.border(1.0, border);
        }
        root = root.child(text(self.label).key("tag-label").font(k.ty.text_xsmall).color(ink).a11y_hidden());
        if self.removable {
            let remove = row()
                .key("tag-remove")
                .role("button")
                .label("Remove")
                .help("Remove")
                .focusable(true)
                .focus_ring(2.0, 1.0, c.border_focus)
                .size(16.0, 16.0)
                .center()
                .radius(k.radius.xs)
                .hover(c.hover)
                .press(press_over(c.hover, c.pressed))
                .child(icon(k.glyph.close, 9.0).color(ink).a11y_hidden());
            root = root.child(self.acts.apply(remove, true));
        }
        root
    }
}

/// What a [`StatusDot`] reports.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DotStatus {
    #[default]
    Online,
    Idle,
    Busy,
    Offline,
}

impl DotStatus {
    /// The word the dot reports when it has no label of its own.
    pub fn word(self) -> &'static str {
        match self {
            DotStatus::Online => "Online",
            DotStatus::Idle => "Idle",
            DotStatus::Busy => "Busy",
            DotStatus::Offline => "Offline",
        }
    }
    /// The disc's ink, opaque in both appearances.
    fn ink(self, k: &Kit) -> Color {
        let c = &k.c;
        match self {
            DotStatus::Online => c.success.icon,
            DotStatus::Idle => c.warning.icon,
            DotStatus::Busy => c.danger.icon,
            DotStatus::Offline => c.icon_faint,
        }
    }
}

/// A status disc with an optional label beside it: `StatusDot::new(DotStatus::Online).label("Server").build(&k)`.
pub struct StatusDot {
    status: DotStatus,
    label: Option<String>,
    size: f32,
}

impl StatusDot {
    pub fn new(status: DotStatus) -> StatusDot {
        StatusDot { status, label: None, size: 8.0 }
    }
    /// A label to the right of the disc; it also names the dot for assistive technology.
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
    /// The disc's diameter in points (default 8).
    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    pub fn build(self, k: &Kit) -> El {
        let c = &k.c;
        let size = if self.size.is_finite() { self.size.max(4.0) } else { 8.0 };
        let ink = self.status.ink(k);
        let dot = el()
            .key("status-disc")
            .size(size, size)
            .radius(size / 2.0)
            .fill(ink)
            .gradient(k.light_on(0.4, ink), ink)
            .a11y_hidden();
        let name = self.label.clone().unwrap_or_else(|| self.status.word().to_owned());
        let mut root = row().key("status-dot").role("status").label(name).gap(6.0).center_y().child(dot);
        if let Some(label) = self.label {
            root = root.child(text(label).key("status-label").font(k.ty.small).color(c.text_muted).a11y_hidden());
        }
        root
    }
}

/// A shortcut drawn as Windows 7 keycaps: `Kbd::new("Ctrl+S")` draws Ctrl and S, joined by `+`.
pub struct Kbd {
    keys: String,
}

impl Kbd {
    /// The shortcut as it is written in menus and help text (`"Ctrl+Shift+S"`, `"F5"`).
    pub fn new(keys: impl Into<String>) -> Kbd {
        Kbd { keys: keys.into() }
    }

    /// The parts of the shortcut, trimmed and without empties, at most four.
    fn parts(&self) -> Vec<&str> {
        let mut parts: Vec<&str> = self.keys.split('+').map(str::trim).filter(|p| !p.is_empty()).take(4).collect();
        if parts.is_empty() && !self.keys.is_empty() {
            parts.push(self.keys.trim());
        }
        parts
    }

    pub fn build(self, k: &Kit) -> El {
        let c = &k.c;
        let font = TextStyle { size: 11.0, line_height: 14.0, ..k.ty.mono };
        let mut root = row().key("kbd").role("group").label(self.keys.clone()).gap(2.0).center_y();
        for (i, part) in self.parts().into_iter().enumerate() {
            if i > 0 {
                root = root
                    .child(text("+").key(format!("kbd-join{i}")).font(k.ty.small).color(c.text_faint).a11y_hidden());
            }
            let fill = c.bg_button_neutral;
            root = root.child(
                row()
                    .key(format!("kbd-key{i}"))
                    .h(18.0)
                    .min_w(18.0)
                    .px(5.0)
                    .center()
                    .radius(k.radius.xs)
                    .fill(fill)
                    .gradient(k.light_on(0.35, fill), fill)
                    .border(1.0, c.border_base)
                    .child(text(part).font(font).color(c.text_base).a11y_hidden()),
            );
        }
        root
    }
}

/// A 1 point rule (`Divider`), horizontal unless `vertical`.
pub struct Divider {
    vertical: bool,
}

impl Divider {
    pub fn horizontal() -> Divider {
        Divider { vertical: false }
    }
    pub fn vertical() -> Divider {
        Divider { vertical: true }
    }
    pub fn build(self, k: &Kit) -> El {
        let e = el().role("separator").fill(k.c.border_base);
        if self.vertical { e.w(1.0).h_full() } else { e.h(1.0).w_full() }
    }
}

#[cfg(test)]
mod tests {
    use rune::{Cx, El, Env, Runtime, col};

    use super::*;

    fn view(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::win7(false);
        col()
            .items_start()
            .gap(8.0)
            .child(Badge::new("12").tone(BadgeTone::Success).size(BadgeSize::Md).build(&k).key("badge"))
            .child(Tag::new("Open").tone(BadgeTone::Accent).on_remove(|_: &mut ()| {}).build(&k).key("tag"))
            .child(StatusDot::new(DotStatus::Busy).label("Indexing").build(&k).key("dot"))
            .child(Kbd::new("Ctrl+Shift+S").build(&k).key("kbd"))
    }

    #[test]
    fn a_tone_badge_paints_its_roles_colours_opaque() {
        let mut rt = Runtime::new((), view, (320.0, 160.0), Env::new(false, 1.0));
        rt.frame(0.0);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key)).cloned();
        let k = Kit::win7(false);
        let badge = at("badge").unwrap_or_else(|| panic!("no badge"));
        assert_eq!(badge.role, "status");
        assert_eq!(badge.fill, k.c.success.bg);
        assert_eq!(badge.rect[3], 20.0, "a medium badge is 20 points tall");
        assert_eq!(badge.fill.a, 1.0, "Windows 7 draws opaque chips");
    }

    #[test]
    fn a_tag_with_a_remove_button_puts_it_after_the_label() {
        let mut rt = Runtime::new((), view, (320.0, 160.0), Env::new(false, 1.0));
        rt.frame(0.0);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key)).cloned();
        let tag = at("tag").unwrap_or_else(|| panic!("no tag"));
        assert_eq!(tag.role, "listitem");
        assert_eq!(tag.label.as_deref(), Some("Open"));
        let label = at("tag-label").unwrap_or_else(|| panic!("no label"));
        let remove = at("tag-remove").unwrap_or_else(|| panic!("no remove"));
        assert_eq!(remove.role, "button");
        assert!(remove.rect[0] >= label.rect[0] + label.rect[2], "the × follows the text");
        assert!(remove.rect[0] + remove.rect[2] <= tag.rect[0] + tag.rect[2], "and stays inside the chip");
    }

    #[test]
    fn a_status_dot_reads_its_role_and_keeps_its_label() {
        let mut rt = Runtime::new((), view, (320.0, 160.0), Env::new(false, 1.0));
        rt.frame(0.0);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key)).cloned();
        let k = Kit::win7(false);
        let dot = at("dot").unwrap_or_else(|| panic!("no dot"));
        assert_eq!(dot.role, "status");
        assert_eq!(dot.label.as_deref(), Some("Indexing"));
        assert_eq!(at("status-disc").unwrap_or_else(|| panic!("no disc")).fill, k.c.danger.icon);
        let label = at("status-label").unwrap_or_else(|| panic!("no label"));
        assert_eq!(label.text.as_deref(), Some("Indexing"));
        assert!(label.rect[0] > dot.rect[0], "the label follows the disc");
    }

    #[test]
    fn a_shortcut_draws_one_keycap_per_key() {
        let mut rt = Runtime::new((), view, (320.0, 160.0), Env::new(false, 1.0));
        rt.frame(0.0);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key)).cloned();
        let keys: Vec<_> = (0..3).filter_map(|i| at(&format!("kbd-key{i}"))).collect();
        assert_eq!(keys.len(), 3, "Ctrl, Shift and S each get a cap");
        let k = Kit::win7(false);
        assert_eq!(keys[0].fill, k.c.bg_button_neutral);
        assert_eq!(keys[0].rect[3], 18.0);
        assert!(keys[1].rect[0] > keys[0].rect[0] + keys[0].rect[2] - 1.0, "caps sit side by side");
        assert_eq!(at("kbd").unwrap_or_else(|| panic!("no kbd")).label.as_deref(), Some("Ctrl+Shift+S"));
    }

    fn dark_view(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::win7(true);
        col()
            .items_start()
            .gap(8.0)
            .child(Tag::new("Open").tone(BadgeTone::Neutral).build(&k).key("tag"))
            .child(Kbd::new("F5").build(&k).key("kbd"))
            .child(StatusDot::new(DotStatus::Offline).build(&k).key("dot"))
    }

    #[test]
    fn the_dark_kit_keeps_chips_and_caps_opaque() {
        let mut rt = Runtime::new((), dark_view, (320.0, 160.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key)).cloned();
        let k = Kit::win7(true);
        let tag = at("tag").unwrap_or_else(|| panic!("no tag"));
        assert_eq!(tag.fill.a, 1.0, "the chip is opaque on a dark window");
        assert_eq!(tag.fill, k.c.layer_02);
        let cap = at("kbd-key0").unwrap_or_else(|| panic!("no cap"));
        assert_eq!(cap.fill, k.c.bg_button_neutral);
        assert_eq!(cap.fill.a, 1.0);
        assert_eq!(at("status-disc").unwrap_or_else(|| panic!("no disc")).fill, k.c.icon_faint);
    }

    /// WCAG contrast of two opaque colours.
    fn ratio(a: Color, b: Color) -> f32 {
        let (x, y) = (a.luminance(), b.luminance());
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn los_chips_modernos_son_tintes_y_se_leen() {
        let tones = [BadgeTone::Accent, BadgeTone::Success, BadgeTone::Warning, BadgeTone::Danger];
        for dark in [false, true] {
            let k = Kit::modern(dark);
            for tone in tones {
                let (fill, ink, _) = tone.colors(&k);
                let r = ratio(fill, ink);
                assert!(r >= 4.5, "{tone:?} dark={dark}: the chip ink is {r:.2}:1");
                assert_eq!(fill.a, 1.0, "{tone:?} dark={dark}: the tint stays opaque");
            }
            // The two roles that are solid in the palette read as tints in a flat kit.
            assert_ne!(BadgeTone::Accent.colors(&k).0, k.c.bg_accent, "dark={dark}: accent is a tint");
            assert_ne!(BadgeTone::Danger.colors(&k).0, k.c.danger.bg, "dark={dark}: danger is a tint");
        }
        // The lifted kit keeps the filled pair it has always painted.
        let w = Kit::win7(false);
        assert_eq!(BadgeTone::Accent.colors(&w).0, w.c.bg_accent);
        assert_eq!(BadgeTone::Danger.colors(&w).1, w.c.danger.fg);
    }
}
