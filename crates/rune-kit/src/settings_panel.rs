//! A settings screen assembled from a description instead of one widget at a time.
//!
//! [`SettingsPanel`] draws the appearance, the text size and a data section with the
//! preferences file's path and a reset button, plus any rows an app adds for its own options.
//! It reads the current values from [`WindowPrefs`] and reports every change as a
//! [`SettingsChange`]; the app applies it with [`SettingsChange::apply_to`], saves the file and
//! rebuilds its kit with [`WindowPrefs::to_kit`]. The panel never writes or stores anything by
//! itself, so it can be mounted from any view.
//!
//! ```ignore
//! let panel = SettingsPanel::new(&prefs)
//!     .storage_path(storage.path().display().to_string())
//!     .system_dark(cx.system_dark())
//!     .section("Aplicación")
//!     .row("Iniciar con Windows", "Al encender el equipo.", switch)
//!     .build::<State>(&kit, |state, change| {
//!         change.apply_to(&mut state.prefs, false);
//!     });
//! ```
//!
//! Rows are one line of title and description on the left and the control on the right, matching
//! Windows' own property sheets. The accent row shows the seven [`Win7Accent`] schemes as
//! swatches painted with the exact colour [`Kit::win7_with_accent`] would apply, so the sample
//! is the result and not an approximation.

use rune::{El, Tx, col, el, icon, row, text};

use crate::kit::Kit;
use crate::persistence::{FILE_NAME, Theme, WindowPrefs, accent_name};
use crate::win7::{Density, FontScale, Win7Accent};
use crate::{Button, ButtonVariant, ControlSize, SegmentedControl};

/// The swatch's diameter in points.
const SWATCH: f32 = 24.0;

/// A change the settings panel asks the app to make.
///
/// Apply it with [`SettingsChange::apply_to`] and then save the preferences. [`Self::Reset`]
/// carries the app's factory values, so an app whose accent is not the framework's default
/// resets to its own look.
#[derive(Clone, Debug, PartialEq)]
pub enum SettingsChange {
    /// The user chose a light, dark or system appearance.
    Theme(Theme),
    /// The user chose one of the seven accent schemes.
    Accent(Win7Accent),
    /// The user chose a row density.
    Density(Density),
    /// The user chose a text scale.
    FontScale(FontScale),
    /// The user pressed "Reset everything"; these are the values to go back to.
    Reset(WindowPrefs),
}

impl SettingsChange {
    /// Writes the change into `prefs` and answers whether anything moved.
    ///
    /// `system_dark` answers for [`Theme::System`], exactly as
    /// [`WindowPrefs::set_theme`] does. A change that asks for the value already stored
    /// answers `false`, so a caller can skip the save and the status line.
    pub fn apply_to(self, prefs: &mut WindowPrefs, system_dark: bool) -> bool {
        match self {
            SettingsChange::Theme(theme) => {
                let before = (prefs.theme, prefs.dark);
                prefs.set_theme(theme, system_dark);
                before != (prefs.theme, prefs.dark)
            }
            SettingsChange::Accent(accent) => {
                let before = prefs.accent_scheme();
                prefs.set_accent_scheme(accent);
                before != accent
            }
            SettingsChange::Density(density) => {
                let before = prefs.density_kind();
                prefs.set_density(density);
                before != density
            }
            SettingsChange::FontScale(scale) => {
                let before = prefs.font_scale_kind();
                prefs.set_font_scale(scale);
                before != scale
            }
            SettingsChange::Reset(factory) => {
                let changed = *prefs != factory;
                *prefs = factory;
                changed
            }
        }
    }
}

/// One row an app adds to the panel.
struct ExtraRow {
    title: String,
    description: String,
    control: El,
}

/// A section an app adds to the panel.
struct ExtraSection {
    title: String,
    rows: Vec<ExtraRow>,
}

/// The declarative settings screen: a builder that reads a preference set and returns an `El`.
///
/// It shows, in order:
/// 1. A header with the title and an optional subtitle.
/// 2. "Apariencia": theme, accent swatches and density.
/// 3. "Texto": the font scale.
/// 4. Any sections the app adds with [`SettingsPanel::section`] and
///    [`SettingsPanel::row`].
/// 5. "Datos": the preferences file's path and the reset button.
///
/// Every row reads its labels, colours, fonts and radii from the kit, so a live theme or font
/// scale change moves the panel itself on the next frame.
pub struct SettingsPanel {
    theme: Theme,
    accent: Win7Accent,
    density: Density,
    font_scale: FontScale,
    system_dark: bool,
    defaults: WindowPrefs,
    storage_path: Option<String>,
    title: String,
    subtitle: Option<String>,
    reset_label: String,
    show_appearance: bool,
    show_typography: bool,
    show_data: bool,
    extras: Vec<ExtraSection>,
    open: Option<usize>,
}

impl SettingsPanel {
    /// A panel with every built-in section on, reading `prefs` for the current values.
    ///
    /// [`WindowPrefs::default`] is the reset target until [`SettingsPanel::defaults`] says
    /// otherwise.
    pub fn new(prefs: &WindowPrefs) -> SettingsPanel {
        SettingsPanel {
            theme: if prefs.theme == Theme::System {
                Theme::System
            } else {
                Theme::from_dark(prefs.dark)
            },
            accent: prefs.accent_scheme(),
            density: prefs.density_kind(),
            font_scale: prefs.font_scale_kind(),
            system_dark: false,
            defaults: WindowPrefs::default(),
            storage_path: None,
            title: "Configuración".to_owned(),
            subtitle: None,
            reset_label: "Restablecer todo".to_owned(),
            show_appearance: true,
            show_typography: true,
            show_data: true,
            extras: Vec::new(),
            open: None,
        }
    }

    /// The header's title; an empty title removes the header.
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }

    /// A quiet line under the title.
    pub fn subtitle(mut self, subtitle: impl Into<String>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    /// The preferences file shown in the data section. Without it the panel shows
    /// [`FILE_NAME`], the name [`crate::AppStorage`] writes.
    pub fn storage_path(mut self, path: impl Into<String>) -> Self {
        self.storage_path = Some(path.into());
        self
    }

    /// What "Reset everything" goes back to. Pass the app's factory values, accent included.
    pub fn defaults(mut self, prefs: WindowPrefs) -> Self {
        self.defaults = prefs;
        self
    }

    /// What the host's dark appearance is, for [`Theme::System`]. The app reads it from
    /// [`rune::Cx::system_dark`] once per view.
    pub fn system_dark(mut self, dark: bool) -> Self {
        self.system_dark = dark;
        self
    }

    /// The selected theme, when the app keeps it outside [`WindowPrefs`].
    pub fn theme(mut self, theme: Theme) -> Self {
        self.theme = theme;
        self
    }

    /// The selected accent scheme.
    pub fn accent(mut self, accent: Win7Accent) -> Self {
        self.accent = accent;
        self
    }

    /// The selected row density.
    pub fn density(mut self, density: Density) -> Self {
        self.density = density;
        self
    }

    /// The selected font scale.
    pub fn font_scale(mut self, scale: FontScale) -> Self {
        self.font_scale = scale;
        self
    }

    /// The reset button's label.
    pub fn reset_label(mut self, label: impl Into<String>) -> Self {
        self.reset_label = label.into();
        self
    }

    /// Leaves out the theme, accent and density rows.
    pub fn without_appearance(mut self) -> Self {
        self.show_appearance = false;
        self
    }

    /// Leaves out the font scale row.
    pub fn without_typography(mut self) -> Self {
        self.show_typography = false;
        self
    }

    /// Leaves out the preferences path and the reset button.
    pub fn without_data(mut self) -> Self {
        self.show_data = false;
        self
    }

    /// Opens a section for the app's own rows. [`SettingsPanel::row`] adds to it.
    pub fn section(mut self, title: impl Into<String>) -> Self {
        self.extras.push(ExtraSection { title: title.into(), rows: Vec::new() });
        self.open = Some(self.extras.len() - 1);
        self
    }

    /// Adds a row with a title, a short description and a built control. Without a previous
    /// [`SettingsPanel::section`], the row goes into a section named "Aplicación".
    pub fn row(mut self, title: impl Into<String>, description: impl Into<String>, control: El) -> Self {
        if self.open.is_none() {
            self.extras.push(ExtraSection { title: "Aplicación".to_owned(), rows: Vec::new() });
            self.open = Some(self.extras.len() - 1);
        }
        if let Some(open) = self.open
            && let Some(section) = self.extras.get_mut(open)
        {
            section.rows.push(ExtraRow {
                title: title.into(),
                description: description.into(),
                control,
            });
        }
        self
    }

    /// The panel, with every press wired to `on_change` for the app's own state type.
    ///
    /// `on_change` is cloned once per interactive row. Handlers are attached only when the
    /// panel is built, so a control an app adds with [`SettingsPanel::row`] keeps whatever the
    /// app wired on it.
    pub fn build<S: 'static>(
        self,
        k: &Kit,
        on_change: impl Fn(&mut S, SettingsChange) + Clone + 'static,
    ) -> El {
        let SettingsPanel {
            theme,
            accent,
            density,
            font_scale,
            system_dark,
            defaults,
            storage_path,
            title,
            subtitle,
            reset_label,
            show_appearance,
            show_typography,
            show_data,
            extras,
            ..
        } = self;

        let mut root = col()
            .key("settings-panel")
            .role("group")
            .label(title.clone())
            .w_full()
            .gap(18.0);

        if !title.is_empty() {
            let mut header = col()
                .key("settings-header")
                .gap(2.0)
                .child(k.heading(title).key("settings-title"));
            if let Some(subtitle) = subtitle {
                header = header.child(k.muted(subtitle).key("settings-subtitle"));
            }
            root = root.child(header);
        }

        if show_appearance {
            let effective = if theme.resolve(system_dark) { "oscuro" } else { "claro" };
            let theme_hint =
                format!("Claro, oscuro o el que use Windows. Ahora: {effective}.");
            let theme = theme_control(k, theme, &on_change);
            let accent = accent_control(k, accent, &on_change);
            let density = density_control(k, density, &on_change);
            let rows = vec![
                setting_row(
                    k,
                    "settings-row-theme",
                    "Tema",
                    &theme_hint,
                    theme,
                    false,
                ),
                setting_row(
                    k,
                    "settings-row-accent",
                    "Acento",
                    "El color de los botones, los focos y los enlaces.",
                    accent,
                    false,
                ),
                setting_row(
                    k,
                    "settings-row-density",
                    "Densidad",
                    "Compacta junta filas y radios; cómoda los separa.",
                    density,
                    true,
                ),
            ];
            root = root.child(section(k, "settings-section-appearance", "Apariencia", rows));
        }

        if show_typography {
            let scale = font_scale_control(k, font_scale, &on_change);
            let rows = vec![setting_row(
                k,
                "settings-row-font-scale",
                "Tamaño del texto",
                "Escala toda la tipografía sin cambiar el tamaño de la ventana.",
                scale,
                true,
            )];
            root = root.child(section(k, "settings-section-text", "Texto", rows));
        }

        for (index, extra) in extras.into_iter().enumerate() {
            let count = extra.rows.len();
            let mut rows = Vec::with_capacity(count);
            for (position, row) in extra.rows.into_iter().enumerate() {
                rows.push(setting_row(
                    k,
                    &format!("settings-row-extra-{index}-{position}"),
                    &row.title,
                    &row.description,
                    row.control,
                    position + 1 == count,
                ));
            }
            let key = format!("settings-section-extra-{index}");
            root = root.child(section(k, &key, &extra.title, rows));
        }

        if show_data {
            let path = storage_path.unwrap_or_else(|| FILE_NAME.to_owned());
            let hint = text(path.clone())
                .key("settings-storage")
                .font(k.ty.mono)
                .color(k.c.text_muted)
                .truncate()
                .max_w(300.0)
                .help(path);
            let reset = {
                let change = on_change.clone();
                let factory = defaults;
                Button::new(reset_label)
                    .control_size(ControlSize::Small)
                    .variant(ButtonVariant::Neutral)
                    .on_press(move |s: &mut S| change(s, SettingsChange::Reset(factory.clone())))
                    .build(k)
                    .key("settings-reset")
            };
            let rows = vec![
                setting_row(
                    k,
                    "settings-row-storage",
                    "Archivo de preferencias",
                    "Se escribe con un temporal y un rename. Borrarlo devuelve los valores de fábrica.",
                    hint,
                    false,
                ),
                setting_row(
                    k,
                    "settings-row-reset",
                    "Restablecer todo",
                    "Vuelve tema, acento, densidad y texto a su valor de fábrica.",
                    reset,
                    true,
                ),
            ];
            root = root.child(section(k, "settings-section-data", "Datos", rows));
        }

        root
    }
}

/// A section: its title and rows, sharing a group label for assistive technology.
fn section(k: &Kit, key: &str, title: &str, rows: Vec<El>) -> El {
    let mut section = col()
        .key(key)
        .role("group")
        .label(title.to_owned())
        .w_full()
        .child(
            text(title.to_owned())
                .font(k.ty.small_medium)
                .color(k.c.text_faint)
                .pb(2.0),
        );
    for row in rows {
        section = section.child(row);
    }
    section
}

/// One row: the title and description on the left, the control on the right, a hairline under
/// it unless it is the last of its section.
fn setting_row(k: &Kit, key: &str, title: &str, description: &str, control: El, last: bool) -> El {
    let words = col()
        .grow(1.0)
        .shrink()
        .gap(2.0)
        .child(text(title.to_owned()).font(k.ty.ui).color(k.c.text_base))
        .child(text(description.to_owned()).font(k.ty.caption()).color(k.c.text_muted).wrap());
    let line = row()
        .w_full()
        .gap(16.0)
        .center_y()
        .py(10.0)
        .child(words)
        .child(row().shrink().center_y().child(control));
    let mut root = col()
        .key(key)
        .role("group")
        .label(title.to_owned())
        .w_full()
        .child(line);
    if !last {
        root = root.child(
            el()
                .key("rule")
                .w_full()
                .h(1.0)
                .fill(k.c.border_muted)
                .a11y_hidden(),
        );
    }
    root
}

/// The theme's three segments, in [`Theme::ALL`] order.
fn theme_control<S: 'static>(
    k: &Kit,
    current: Theme,
    on_change: &(impl Fn(&mut S, SettingsChange) + Clone + 'static),
) -> El {
    let change = on_change.clone();
    SegmentedControl::new(&["Claro", "Oscuro", "Sistema"], Some(current.index()))
        .fit()
        .label("Tema")
        .on_pick(move |s: &mut S, index, _: &mut Tx| {
            change(s, SettingsChange::Theme(Theme::from_index(index)));
        })
        .build(k)
        .key("settings-theme")
}

/// The accent's seven swatches, each painted with the colour the kit would apply.
fn accent_control<S: 'static>(
    k: &Kit,
    current: Win7Accent,
    on_change: &(impl Fn(&mut S, SettingsChange) + Clone + 'static),
) -> El {
    let mut group = row()
        .key("settings-accent")
        .role("radiogroup")
        .label("Acento")
        .gap(6.0)
        .center_y();
    for accent in Win7Accent::ALL {
        let change = on_change.clone();
        let selected = accent == current;
        let mut swatch = el()
            .key(format!("settings-accent-{}", accent_name(accent)))
            .size(SWATCH, SWATCH)
            .radius(SWATCH / 2.0)
            .fill(accent_sample(k, accent))
            .border(
                if selected { 2.0 } else { 1.0 },
                if selected { k.c.text_base } else { k.alpha(k.c.text_base, 0.35) },
            )
            .role("radio")
            .label(accent_label(accent))
            .focusable(true)
            .focus_selected(selected)
            .focus_ring(2.0, 1.0, k.c.border_focus)
            .press_scale(0.9)
            .on_press(move |s: &mut S| change(s, SettingsChange::Accent(accent)));
        if selected {
            swatch = swatch
                .center()
                .child(icon(k.glyph.check, 12.0).color(k.c.text_contrast));
        }
        group = group.child(swatch);
    }
    group
}

/// The density's three segments, tight to loose.
fn density_control<S: 'static>(
    k: &Kit,
    current: Density,
    on_change: &(impl Fn(&mut S, SettingsChange) + Clone + 'static),
) -> El {
    let labels = ["Compacta", "Normal", "Cómoda"];
    let change = on_change.clone();
    SegmentedControl::new(&labels, Some(density_index(current)))
        .fit()
        .label("Densidad")
        .on_pick(move |s: &mut S, index, _: &mut Tx| {
            change(s, SettingsChange::Density(density_at(index)));
        })
        .build(k)
        .key("settings-density")
}

/// The font scale's three segments.
fn font_scale_control<S: 'static>(
    k: &Kit,
    current: FontScale,
    on_change: &(impl Fn(&mut S, SettingsChange) + Clone + 'static),
) -> El {
    let labels = ["Pequeño", "Normal", "Grande"];
    let change = on_change.clone();
    SegmentedControl::new(&labels, Some(font_scale_index(current)))
        .fit()
        .label("Tamaño del texto")
        .on_pick(move |s: &mut S, index, _: &mut Tx| {
            change(s, SettingsChange::FontScale(font_scale_at(index)));
        })
        .build(k)
        .key("settings-font-scale")
}

/// The position of `density` in [`Density::Compact`], [`Density::Standard`],
/// [`Density::Comfortable`].
const fn density_index(density: Density) -> usize {
    match density {
        Density::Compact => 0,
        Density::Standard => 1,
        Density::Comfortable => 2,
    }
}

/// The density at a segment position; past the end gives the default.
const fn density_at(index: usize) -> Density {
    match index {
        0 => Density::Compact,
        2 => Density::Comfortable,
        _ => Density::Standard,
    }
}

/// The position of `scale` in [`FontScale::Small`], [`FontScale::Normal`],
/// [`FontScale::Large`].
const fn font_scale_index(scale: FontScale) -> usize {
    match scale {
        FontScale::Small => 0,
        FontScale::Normal => 1,
        FontScale::Large => 2,
    }
}

/// The font scale at a segment position; past the end gives the default.
const fn font_scale_at(index: usize) -> FontScale {
    match index {
        0 => FontScale::Small,
        2 => FontScale::Large,
        _ => FontScale::Normal,
    }
}

/// The Spanish name of a scheme, for its accessible label.
fn accent_label(accent: Win7Accent) -> &'static str {
    match accent {
        Win7Accent::Cobalt => "Cobalto",
        Win7Accent::Emerald => "Esmeralda",
        Win7Accent::Amber => "Ámbar",
        Win7Accent::Crimson => "Carmesí",
        Win7Accent::Slate => "Pizarra",
        Win7Accent::Violet => "Violeta",
        Win7Accent::Teal => "Verde azulado",
    }
}

/// The colour the preset applies for `accent` in the kit's appearance.
///
/// It asks [`Kit::win7_with_accent`] itself instead of re-deriving the OKLCH calibration: the
/// preset solves lightness against the accent's ink and the surfaces it sits on, and a copy of
/// that search in the panel would drift the first time the preset changed a target. A settings
/// screen is one frame with seven small swatches, so seven palette solves cost less than a
/// colour that lies about the result.
fn accent_sample(k: &Kit, accent: Win7Accent) -> rune::Color {
    Kit::win7_with_accent(k.dark, accent).c.bg_accent
}

#[cfg(test)]
mod tests {
    use std::fs;

    use rune::{Cx, Env, Runtime};

    use super::*;
    use crate::Switch;

    const PATH: &str = "C:\\Users\\ana\\AppData\\Roaming\\mi-app\\prefs.cfg";

    #[derive(Default)]
    struct Demo {
        prefs: WindowPrefs,
        system_dark: bool,
        autostart: bool,
    }

    impl Demo {
        fn at(prefs: WindowPrefs) -> Demo {
            Demo { prefs, ..Demo::default() }
        }

        fn apply(&mut self, change: SettingsChange) {
            change.apply_to(&mut self.prefs, self.system_dark);
        }
    }

    fn panel(k: &Kit, s: &Demo) -> El {
        SettingsPanel::new(&s.prefs)
            .system_dark(s.system_dark)
            .storage_path(PATH)
            .build::<Demo>(k, |st, change| st.apply(change))
    }

    fn panel_view(s: &Demo, _: &mut Cx<Demo>) -> El {
        let k = s.prefs.to_kit();
        col()
            .key("root")
            .w_full()
            .h_full()
            .padding(16.0)
            .fill(k.c.page)
            .child(panel(&k, s))
    }

    fn runtime(demo: Demo) -> Runtime<Demo> {
        let mut rt = Runtime::new(demo, panel_view, (760.0, 1000.0), Env::new(false, 1.0));
        rt.frame(0.0);
        rt
    }

    /// A press at the centre of the element keyed `key` (a key path works), then twelve frames
    /// so the handler runs, the new kit lays out and the what just mounted is clickable.
    fn tap(rt: &mut Runtime<Demo>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("sin elemento {key}"));
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for _ in 0..12 {
            rt.frame(1.0 / 60.0);
        }
    }

    fn swatch_count(rt: &Runtime<Demo>) -> usize {
        rt.elements()
            .iter()
            .filter(|e| e.key.as_deref().is_some_and(|key| key.starts_with("settings-accent-")))
            .count()
    }

    #[test]
    fn the_panel_renders_every_built_in_section_and_row() {
        let rt = runtime(Demo::default());
        let els = rt.elements();
        for key in [
            "settings-panel",
            "settings-header",
            "settings-title",
            "settings-section-appearance",
            "settings-row-theme",
            "settings-row-accent",
            "settings-row-density",
            "settings-section-text",
            "settings-row-font-scale",
            "settings-section-data",
            "settings-row-storage",
            "settings-row-reset",
            "settings-theme",
            "settings-accent",
            "settings-density",
            "settings-font-scale",
            "settings-storage",
            "settings-reset",
        ] {
            assert!(els.iter().any(|e| e.key.as_deref() == Some(key)), "falta {key}");
        }
        let at = |key: &str| {
            els.iter()
                .find(|e| e.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("sin {key}"))
        };
        assert_eq!(at("settings-title").text.as_deref(), Some("Configuración"));
        assert_eq!(at("settings-panel").role, "group");
        assert_eq!(at("settings-section-appearance").role, "group");
        assert_eq!(at("settings-section-appearance").label.as_deref(), Some("Apariencia"));
        assert_eq!(at("settings-section-text").label.as_deref(), Some("Texto"));
        assert_eq!(at("settings-section-data").label.as_deref(), Some("Datos"));
        assert_eq!(at("settings-storage").text.as_deref(), Some(PATH));
        assert_eq!(at("settings-storage").help.as_deref(), Some(PATH));
        assert_eq!(swatch_count(&rt), Win7Accent::ALL.len());
    }

    #[test]
    fn the_swatches_match_the_kits_accent() {
        for dark in [false, true] {
            let mut prefs = WindowPrefs::default();
            prefs.set_theme(Theme::from_dark(dark), false);
            let rt = runtime(Demo::at(prefs));
            let els = rt.elements();
            for accent in Win7Accent::ALL {
                let key = format!("settings-accent-{}", accent_name(accent));
                let swatch = els
                    .iter()
                    .find(|e| e.key.as_deref() == Some(key.as_str()))
                    .unwrap_or_else(|| panic!("falta {key}"));
                let expected = Kit::win7_with_accent(dark, accent).c.bg_accent;
                assert_eq!(swatch.fill, expected, "{accent:?} dark={dark}");
                assert_eq!(swatch.role, "radio");
                assert_eq!(swatch.radius, SWATCH / 2.0);
                assert_eq!(swatch.label.as_deref(), Some(accent_label(accent)));
            }
        }
    }

    #[test]
    fn clicking_an_accent_applies_it_to_the_prefs_and_the_kit() {
        let mut rt = runtime(Demo::default());
        tap(&mut rt, "settings-accent-emerald");
        assert_eq!(rt.state.prefs.accent, "emerald");
        assert_eq!(
            rt.state.prefs.to_kit().c.bg_accent,
            Kit::win7_with_accent(false, Win7Accent::Emerald).c.bg_accent
        );
        let selected = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("settings-accent-emerald"))
            .unwrap_or_else(|| panic!("sin el acento elegido"));
        assert!(selected.item_selected, "el acento elegido queda marcado");
    }

    #[test]
    fn clicking_a_theme_segment_changes_the_whole_window() {
        let mut rt = runtime(Demo::default());
        tap(&mut rt, "settings-theme/segment1");
        assert_eq!(rt.state.prefs.theme, Theme::Dark);
        assert!(rt.state.prefs.dark);
        let root = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("root"))
            .unwrap_or_else(|| panic!("sin root"));
        assert!(
            root.fill.luminance() < Kit::win7(false).c.page.luminance() * 0.2,
            "la ventana entera se oscurece: {:?}",
            root.fill
        );

        tap(&mut rt, "settings-theme/segment0");
        assert_eq!(rt.state.prefs.theme, Theme::Light);
        assert!(!rt.state.prefs.dark);
    }

    #[test]
    fn the_system_theme_follows_the_environment() {
        let mut demo = Demo::default();
        demo.system_dark = true;
        let mut rt = runtime(demo);
        tap(&mut rt, "settings-theme/segment2");
        assert_eq!(rt.state.prefs.theme, Theme::System);
        assert!(rt.state.prefs.dark);
        let segment = rt
            .elements()
            .into_iter()
            .find(|e| e.path.ends_with("settings-theme/segment2"))
            .unwrap_or_else(|| panic!("sin el segmento Sistema"));
        assert!(segment.item_selected, "el segmento Sistema queda marcado");
    }

    #[test]
    fn density_and_font_scale_reach_the_kit() {
        let mut rt = runtime(Demo::default());
        tap(&mut rt, "settings-density/segment0");
        assert_eq!(rt.state.prefs.density, "compact");
        assert_eq!(rt.state.prefs.to_kit().radius.md, 4.5);

        tap(&mut rt, "settings-font-scale/segment2");
        assert_eq!(rt.state.prefs.font_scale, "115%");
        assert!(rt.state.prefs.to_kit().ty.ui.size > Kit::win7(false).ty.ui.size);
    }

    #[test]
    fn reset_returns_the_factory_values() {
        let mut prefs = WindowPrefs::default();
        prefs.set_theme(Theme::Dark, false);
        prefs.set_accent_scheme(Win7Accent::Violet);
        prefs.set_density(Density::Compact);
        prefs.set_font_scale(FontScale::Large);
        let mut rt = runtime(Demo::at(prefs));
        tap(&mut rt, "settings-reset");
        assert_eq!(rt.state.prefs, WindowPrefs::default());
        let k = rt.state.prefs.to_kit();
        assert_eq!(k.c.bg_accent, Kit::win7(false).c.bg_accent);
        assert_eq!(k.radius.md, Kit::win7(false).radius.md);
        assert_eq!(k.ty.ui.size, Kit::win7(false).ty.ui.size);
    }

    fn factory_panel_view(s: &Demo, _: &mut Cx<Demo>) -> El {
        let k = s.prefs.to_kit();
        let mut factory = WindowPrefs::default();
        factory.set_accent_scheme(Win7Accent::Teal);
        col()
            .key("root")
            .w_full()
            .h_full()
            .padding(16.0)
            .fill(k.c.page)
            .child(
                SettingsPanel::new(&s.prefs)
                    .storage_path(PATH)
                    .defaults(factory)
                    .build::<Demo>(&k, |st, change| st.apply(change)),
            )
    }

    #[test]
    fn reset_uses_the_apps_factory_prefs() {
        let mut prefs = WindowPrefs::default();
        prefs.set_accent_scheme(Win7Accent::Amber);
        let mut rt = Runtime::new(Demo::at(prefs), factory_panel_view, (760.0, 1000.0), Env::new(false, 1.0));
        rt.frame(0.0);
        tap(&mut rt, "settings-reset");
        assert_eq!(rt.state.prefs.accent, "teal");
        assert_eq!(rt.state.prefs.accent_scheme(), Win7Accent::Teal);
    }

    #[test]
    fn a_corrupt_prefs_file_still_renders_the_panel() {
        let dir = std::env::temp_dir().join(format!("rune-kit-panel-{}", std::process::id()));
        fs::remove_dir_all(&dir).ok();
        assert!(fs::create_dir_all(&dir).is_ok());
        let path = dir.join("prefs.cfg");
        let text = "window.dark=maybe\nwindow.accent=chartreuse\nwindow.density=wide\nwindow.font_scale=150%\nwindow.theme=otro\nwindow.sidebar_width=NaN\nwindow.last_tab=-1\nwindow.mystery=1\n";
        assert!(fs::write(&path, text).is_ok());
        let prefs = WindowPrefs::load(&crate::AppStorage::at_path(&path));
        assert_eq!(prefs.theme, Theme::Light);
        assert_eq!(prefs.accent_scheme(), Win7Accent::default());
        assert_eq!(prefs.density_kind(), Density::Standard);
        assert_eq!(prefs.font_scale_kind(), FontScale::Normal);
        assert_eq!(prefs.sidebar_width, crate::persistence::DEFAULT_SIDEBAR_WIDTH);
        let rt = runtime(Demo::at(prefs));
        assert!(rt.find("settings-panel").is_some(), "el panel se monta igual");
        assert_eq!(swatch_count(&rt), Win7Accent::ALL.len());
        fs::remove_dir_all(&dir).ok();
    }

    fn extras_view(s: &Demo, _: &mut Cx<Demo>) -> El {
        let k = s.prefs.to_kit();
        let autostart = Switch::new(s.autostart)
            .label("Iniciar con Windows")
            .on_toggle(|st: &mut Demo| st.autostart = !st.autostart)
            .build(&k)
            .key("extra-autostart");
        col()
            .key("root")
            .w_full()
            .h_full()
            .padding(16.0)
            .fill(k.c.page)
            .child(
                SettingsPanel::new(&s.prefs)
                    .storage_path(PATH)
                    .section("Aplicación")
                    .row("Iniciar con Windows", "Al encender el equipo.", autostart)
                    .build::<Demo>(&k, |st, change| st.apply(change)),
            )
    }

    #[test]
    fn extra_rows_mount_in_their_own_section() {
        let mut rt = Runtime::new(Demo::default(), extras_view, (760.0, 1000.0), Env::new(false, 1.0));
        rt.frame(0.0);
        let els = rt.elements();
        assert!(els.iter().any(|e| e.key.as_deref() == Some("settings-section-extra-0")));
        assert!(els.iter().any(|e| e.text.as_deref() == Some("Aplicación")));
        assert!(els.iter().any(|e| e.key.as_deref() == Some("settings-row-extra-0-0")));
        assert!(els.iter().any(|e| e.key.as_deref() == Some("extra-autostart")));
        drop(els);

        tap(&mut rt, "extra-autostart");
        assert!(rt.state.autostart, "el control de la app conserva su handler");
    }

    fn bare_view(s: &Demo, _: &mut Cx<Demo>) -> El {
        let k = s.prefs.to_kit();
        col()
            .key("root")
            .w_full()
            .h_full()
            .padding(16.0)
            .fill(k.c.page)
            .child(
                SettingsPanel::new(&s.prefs)
                    .title("")
                    .without_typography()
                    .without_data()
                    .build::<Demo>(&k, |st, change| st.apply(change)),
            )
    }

    #[test]
    fn the_builder_can_leave_sections_out() {
        let mut rt = Runtime::new(Demo::default(), bare_view, (760.0, 600.0), Env::new(false, 1.0));
        rt.frame(0.0);
        let els = rt.elements();
        for key in ["settings-section-appearance", "settings-row-theme", "settings-row-accent"] {
            assert!(els.iter().any(|e| e.key.as_deref() == Some(key)), "falta {key}");
        }
        for key in ["settings-title", "settings-section-text", "settings-section-data", "settings-reset"] {
            assert!(els.iter().all(|e| e.key.as_deref() != Some(key)), "no debería estar {key}");
        }
    }

    #[test]
    fn a_change_that_repeats_the_value_reports_no_change() {
        let mut prefs = WindowPrefs::default();
        assert!(!SettingsChange::Accent(Win7Accent::default()).apply_to(&mut prefs, false));
        assert!(SettingsChange::Accent(Win7Accent::Violet).apply_to(&mut prefs, false));
        assert!(SettingsChange::Theme(Theme::Dark).apply_to(&mut prefs, false));
        assert!(!SettingsChange::Theme(Theme::Dark).apply_to(&mut prefs, false));
        assert!(!SettingsChange::Density(Density::Standard).apply_to(&mut prefs, false));
        assert!(SettingsChange::Density(Density::Compact).apply_to(&mut prefs, false));
        assert!(SettingsChange::Reset(WindowPrefs::default()).apply_to(&mut prefs, false));
        assert!(!SettingsChange::Reset(WindowPrefs::default()).apply_to(&mut prefs, false));
    }
}
