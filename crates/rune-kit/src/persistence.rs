//! Preferences that survive a crash: a flat `clave=valor` file written to a temporary file and
//! renamed over the old one, so a power cut on Windows 7 leaves either the old file or the new
//! one, never half of each.
//!
//! [`AppStorage`] keeps `prefs.cfg` in `%APPDATA%\<app>\` (the current directory when
//! `APPDATA` is missing) and escapes `\n`, `\r`, `\t` and `\\` inside keys and values, so any
//! text round-trips without a dependency on serde.
//!
//! [`WindowPrefs`] is the window's own set of keys: theme, text size, sidebar width and last
//! tab. Load it with [`WindowPrefs::load`] from [`AppStorage::for_app`], change the fields, and
//! write them back with [`WindowPrefs::save`]. [`WindowPrefs::to_kit`] turns the stored names
//! into a themed [`Kit`], so a settings screen can change the window without the app matching
//! strings by hand.
//!
//! Every read is tolerant: a missing file, a key from another version, a value out of range or
//! an unknown accent falls back to the default for that key alone and leaves the rest of the
//! preferences untouched.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::kit::Kit;
use crate::win7::{Density, FontScale, Win7Accent};

/// The file [`AppStorage::for_app`] keeps inside the app's folder.
pub const FILE_NAME: &str = "prefs.cfg";

/// The key [`WindowPrefs::theme`] is stored under.
pub const KEY_THEME: &str = "window.theme";
/// The key [`WindowPrefs::dark`] is stored under.
pub const KEY_DARK: &str = "window.dark";
/// The key [`WindowPrefs::accent`] is stored under.
pub const KEY_ACCENT: &str = "window.accent";
/// The key [`WindowPrefs::density`] is stored under.
pub const KEY_DENSITY: &str = "window.density";
/// The key [`WindowPrefs::font_scale`] is stored under.
pub const KEY_FONT_SCALE: &str = "window.font_scale";
/// The key [`WindowPrefs::sidebar_width`] is stored under.
pub const KEY_SIDEBAR_WIDTH: &str = "window.sidebar_width";
/// The key [`WindowPrefs::last_tab`] is stored under.
pub const KEY_LAST_TAB: &str = "window.last_tab";

/// The sidebar width a window starts with and falls back to.
pub const DEFAULT_SIDEBAR_WIDTH: f32 = 260.0;
/// The narrowest sidebar a stored width is clamped to.
pub const MIN_SIDEBAR_WIDTH: f32 = 160.0;
/// The widest sidebar a stored width is clamped to.
pub const MAX_SIDEBAR_WIDTH: f32 = 960.0;

/// The appearance the user chose: a fixed light or dark window, or whatever the system reports.
///
/// `WindowPrefs::dark` is the appearance in effect and is what [`WindowPrefs::to_kit`] draws;
/// `Theme::System` records that the choice should follow the host and keeps the last resolved
/// value until the app calls [`WindowPrefs::set_theme`] or [`WindowPrefs::sync_theme`] with
/// the system's answer. Windows 7 has no dark mode, so there it resolves to light.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Theme {
    /// The light appearance.
    #[default]
    Light,
    /// The dark appearance.
    Dark,
    /// The host's appearance, resolved by the app.
    System,
}

impl Theme {
    /// The three choices, in the order a settings screen lists them.
    pub const ALL: [Theme; 3] = [Theme::Light, Theme::Dark, Theme::System];

    /// The name the file stores.
    pub const fn name(self) -> &'static str {
        match self {
            Theme::Light => "light",
            Theme::Dark => "dark",
            Theme::System => "system",
        }
    }

    /// The theme a stored name means, in either language. Unknown names give `None`, so a
    /// caller can fall back to the legacy `window.dark` flag.
    pub fn from_name(name: &str) -> Option<Theme> {
        match name.trim().to_lowercase().as_str() {
            "light" | "claro" | "clara" => Some(Theme::Light),
            "dark" | "oscuro" | "oscura" => Some(Theme::Dark),
            "system" | "sistema" | "auto" => Some(Theme::System),
            _ => None,
        }
    }

    /// The theme a boolean appearance means: `true` is dark.
    pub const fn from_dark(dark: bool) -> Theme {
        if dark { Theme::Dark } else { Theme::Light }
    }

    /// The appearance this choice draws, with `system_dark` answering for
    /// [`Theme::System`].
    pub const fn resolve(self, system_dark: bool) -> bool {
        match self {
            Theme::Light => false,
            Theme::Dark => true,
            Theme::System => system_dark,
        }
    }

    /// The choice's position in [`Theme::ALL`], for a segmented control.
    pub const fn index(self) -> usize {
        match self {
            Theme::Light => 0,
            Theme::Dark => 1,
            Theme::System => 2,
        }
    }

    /// The choice at `index` in [`Theme::ALL`]; a position past the end gives the default.
    pub const fn from_index(index: usize) -> Theme {
        match index {
            1 => Theme::Dark,
            2 => Theme::System,
            _ => Theme::Light,
        }
    }
}

/// The stored name of an accent scheme, for [`WindowPrefs::accent`].
pub const fn accent_name(accent: Win7Accent) -> &'static str {
    match accent {
        Win7Accent::Cobalt => "cobalt",
        Win7Accent::Emerald => "emerald",
        Win7Accent::Amber => "amber",
        Win7Accent::Crimson => "crimson",
        Win7Accent::Slate => "slate",
        Win7Accent::Violet => "violet",
        Win7Accent::Teal => "teal",
    }
}

/// The accent scheme a stored name means; an unknown name gives `None`.
pub fn accent_from_name(name: &str) -> Option<Win7Accent> {
    let name = name.trim().to_lowercase();
    Win7Accent::ALL.into_iter().find(|accent| accent_name(*accent) == name)
}

/// The stored name of a density, for [`WindowPrefs::density`].
pub const fn density_name(density: Density) -> &'static str {
    match density {
        Density::Compact => "compact",
        Density::Standard => "standard",
        Density::Comfortable => "comfortable",
    }
}

/// The density a stored name means, in either language; an unknown name gives `None`.
pub fn density_from_name(name: &str) -> Option<Density> {
    match name.trim().to_lowercase().as_str() {
        "compact" | "compacta" | "compacto" | "densa" => Some(Density::Compact),
        "comfortable" | "comoda" | "cómoda" | "comodo" | "cómodo" | "amplia" => {
            Some(Density::Comfortable)
        }
        "standard" | "estandar" | "estándar" | "normal" => Some(Density::Standard),
        _ => None,
    }
}

/// The stored name of a font scale, for [`WindowPrefs::font_scale`].
pub const fn font_scale_name(scale: FontScale) -> &'static str {
    match scale {
        FontScale::Small => "92%",
        FontScale::Normal => "100%",
        FontScale::Large => "115%",
    }
}

/// The font scale a stored name means, in either language; an unknown name gives `None`.
pub fn font_scale_from_name(name: &str) -> Option<FontScale> {
    match name.trim().to_lowercase().as_str() {
        "92%" | "90%" | "small" | "pequeno" | "pequeño" | "chico" | "chica" => {
            Some(FontScale::Small)
        }
        "100%" | "normal" | "standard" | "estandar" | "estándar" => Some(FontScale::Normal),
        "115%" | "large" | "grande" => Some(FontScale::Large),
        _ => None,
    }
}

/// A flat map of preferences, read once from a file and written atomically.
///
/// Reads and writes take `&self` and the map lives behind a [`RefCell`]: a view can hold the
/// store and change it from a handler. A second window writing at the same time wins with its
/// own map, so keep one store per app.
#[derive(Debug)]
pub struct AppStorage {
    path: PathBuf,
    entries: RefCell<BTreeMap<String, String>>,
}

impl AppStorage {
    /// The store at `<APPDATA>\<app>\prefs.cfg`, falling back to `.\<app>\prefs.cfg` when
    /// `APPDATA` is not set. `app` is reduced to one folder name; nothing is written until
    /// [`AppStorage::save`].
    pub fn for_app(app: impl AsRef<str>) -> AppStorage {
        let base = match std::env::var_os("APPDATA").map(PathBuf::from) {
            Some(path) if !path.as_os_str().is_empty() => path,
            _ => std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
        };
        AppStorage::at_path(base.join(folder_name(app.as_ref())).join(FILE_NAME))
    }

    /// The store at `path`, with whatever that file already holds. A missing or unreadable file
    /// is an empty store, so a first launch needs no special case.
    pub fn at_path(path: impl Into<PathBuf>) -> AppStorage {
        let path = path.into();
        let entries = read_file(&path);
        AppStorage { path, entries: RefCell::new(entries) }
    }

    /// The file the store reads and writes.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The value stored under `key`, if there is one.
    pub fn get(&self, key: &str) -> Option<String> {
        self.entries.borrow().get(key).cloned()
    }

    /// The value stored under `key`, or `fallback` when it is missing or empty.
    pub fn get_or(&self, key: &str, fallback: &str) -> String {
        self.get(key).filter(|value| !value.is_empty()).unwrap_or_else(|| fallback.to_owned())
    }

    /// A stored flag. `1`, `true`, `yes` and `on` read as true, in any case.
    pub fn get_bool(&self, key: &str, fallback: bool) -> bool {
        match self.get(key).map(|value| value.trim().to_ascii_lowercase()) {
            Some(value) => matches!(value.as_str(), "1" | "true" | "yes" | "on"),
            None => fallback,
        }
    }

    /// A stored number. A missing value or one that is not a finite number gives `fallback`.
    pub fn get_f32(&self, key: &str, fallback: f32) -> f32 {
        match self.get(key).and_then(|value| value.trim().parse::<f32>().ok()) {
            Some(value) if value.is_finite() => value,
            _ => fallback,
        }
    }

    /// A stored count. A missing value, a negative one or one that is not a number gives
    /// `fallback`.
    pub fn get_usize(&self, key: &str, fallback: usize) -> usize {
        self.get(key).and_then(|value| value.trim().parse::<usize>().ok()).unwrap_or(fallback)
    }

    /// Records a value in memory. Nothing reaches the disk until [`AppStorage::save`].
    pub fn set(&self, key: impl AsRef<str>, value: impl AsRef<str>) {
        self.entries.borrow_mut().insert(key.as_ref().to_owned(), value.as_ref().to_owned());
    }

    /// Drops a key from memory and returns what it held.
    pub fn remove(&self, key: &str) -> Option<String> {
        self.entries.borrow_mut().remove(key)
    }

    /// Whether `key` holds a value.
    pub fn contains(&self, key: &str) -> bool {
        self.entries.borrow().contains_key(key)
    }

    /// The number of keys.
    pub fn len(&self) -> usize {
        self.entries.borrow().len()
    }

    /// Whether the store holds no keys.
    pub fn is_empty(&self) -> bool {
        self.entries.borrow().is_empty()
    }

    /// The keys in sorted order, which is also the order the file lists them.
    pub fn keys(&self) -> Vec<String> {
        self.entries.borrow().keys().cloned().collect()
    }

    /// Writes every entry, creating the folder. The file goes to `prefs.cfg.tmp` first, is
    /// flushed to the disk and then renamed over `prefs.cfg`, so a power cut leaves one whole
    /// file and never a truncated `prefs.cfg`.
    pub fn save(&self) -> io::Result<()> {
        let raw = {
            let entries = self.entries.borrow();
            let mut raw = String::with_capacity(entries.len() * 32);
            for (key, value) in entries.iter() {
                raw.push_str(&escape(key));
                raw.push('=');
                raw.push_str(&escape(value));
                raw.push('\n');
            }
            raw
        };
        write_atomic(&self.path, &raw)
    }

    /// Re-reads the file, replacing what is in memory. A missing or unreadable file empties the
    /// store.
    pub fn reload(&self) {
        *self.entries.borrow_mut() = read_file(&self.path);
    }
}

/// The window's own preferences: theme, text size, sidebar width and the tab it opens on.
#[derive(Clone, Debug, PartialEq)]
pub struct WindowPrefs {
    /// The appearance the user chose. [`WindowPrefs::dark`] is the one in effect.
    pub theme: Theme,
    /// Whether the window draws its dark theme. This is what [`WindowPrefs::to_kit`] reads;
    /// [`WindowPrefs::set_theme`] and [`WindowPrefs::load`] keep it in step with
    /// [`WindowPrefs::theme`].
    pub dark: bool,
    /// The accent colour, by the name the theme gives it.
    pub accent: String,
    /// The row density, such as `"comfortable"` or `"compact"`.
    pub density: String,
    /// The text scale as the settings screen shows it, such as `"100%"`.
    pub font_scale: String,
    /// The sidebar's width in points. [`WindowPrefs::load`] clamps it to
    /// [`MIN_SIDEBAR_WIDTH`]..=[`MAX_SIDEBAR_WIDTH`].
    pub sidebar_width: f32,
    /// The index of the tab the window opens on.
    pub last_tab: usize,
}

impl Default for WindowPrefs {
    fn default() -> WindowPrefs {
        WindowPrefs {
            theme: Theme::Light,
            dark: false,
            accent: "opencode".to_owned(),
            density: "standard".to_owned(),
            font_scale: "100%".to_owned(),
            sidebar_width: DEFAULT_SIDEBAR_WIDTH,
            last_tab: 0,
        }
    }
}

impl WindowPrefs {
    /// What `storage` holds, with [`WindowPrefs::default`] for every key that is missing or
    /// malformed.
    ///
    /// `window.dark` is the appearance in effect, so a file written before `window.theme`
    /// existed keeps its theme. `window.theme` only adds the [`Theme::System`] choice; a
    /// light or dark name there is ignored in favour of the effective flag, which is what the
    /// window actually drew.
    pub fn load(storage: &AppStorage) -> WindowPrefs {
        let defaults = WindowPrefs::default();
        let width = storage.get_f32(KEY_SIDEBAR_WIDTH, defaults.sidebar_width);
        let dark = storage.get_bool(KEY_DARK, defaults.dark);
        let theme = match storage.get(KEY_THEME).as_deref().and_then(Theme::from_name) {
            Some(Theme::System) => Theme::System,
            _ => Theme::from_dark(dark),
        };
        WindowPrefs {
            theme,
            dark,
            accent: storage.get_or(KEY_ACCENT, &defaults.accent),
            density: storage.get_or(KEY_DENSITY, &defaults.density),
            font_scale: storage.get_or(KEY_FONT_SCALE, &defaults.font_scale),
            sidebar_width: if width.is_finite() {
                width.clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH)
            } else {
                defaults.sidebar_width
            },
            last_tab: storage.get_usize(KEY_LAST_TAB, defaults.last_tab),
        }
    }

    /// Records every field in `storage` and writes the file.
    ///
    /// Keys this struct does not know — one from an older or newer version of the app — stay
    /// in the store and are written back unchanged. The theme is stored as the appearance in
    /// effect, so a caller that only changes [`WindowPrefs::dark`] still loads the same
    /// appearance next time.
    pub fn save(&self, storage: &AppStorage) -> io::Result<()> {
        let theme = if self.theme == Theme::System {
            Theme::System
        } else {
            Theme::from_dark(self.dark)
        };
        storage.set(KEY_THEME, theme.name());
        storage.set(KEY_DARK, if self.dark { "true" } else { "false" });
        storage.set(KEY_ACCENT, &self.accent);
        storage.set(KEY_DENSITY, &self.density);
        storage.set(KEY_FONT_SCALE, &self.font_scale);
        storage.set(KEY_SIDEBAR_WIDTH, format!("{}", clamp_width(self.sidebar_width)));
        storage.set(KEY_LAST_TAB, self.last_tab.to_string());
        storage.save()
    }

    /// The accent scheme [`WindowPrefs::accent`] names, or [`Win7Accent::default`] when the
    /// string is empty or not a scheme this build knows.
    pub fn accent_scheme(&self) -> Win7Accent {
        accent_from_name(&self.accent).unwrap_or_default()
    }

    /// Whether [`WindowPrefs::accent`] names a scheme this build knows. An app uses it to
    /// replace a value written by another version with its own factory accent instead of
    /// silently drawing [`Win7Accent::default`].
    pub fn has_known_accent(&self) -> bool {
        accent_from_name(&self.accent).is_some()
    }

    /// The density [`WindowPrefs::density`] names, or [`Density::default`] when the string
    /// is empty or unknown.
    pub fn density_kind(&self) -> Density {
        density_from_name(&self.density).unwrap_or_default()
    }

    /// The font scale [`WindowPrefs::font_scale`] names, or [`FontScale::default`] when the
    /// string is empty or unknown. A legacy percentage such as `"150%"` reads as the default:
    /// the three steps are the only sizes the preset draws.
    pub fn font_scale_kind(&self) -> FontScale {
        font_scale_from_name(&self.font_scale).unwrap_or_default()
    }

    /// Writes an accent scheme into [`WindowPrefs::accent`] under its stored name.
    pub fn set_accent_scheme(&mut self, accent: Win7Accent) {
        self.accent = accent_name(accent).to_owned();
    }

    /// Writes a density into [`WindowPrefs::density`] under its stored name.
    pub fn set_density(&mut self, density: Density) {
        self.density = density_name(density).to_owned();
    }

    /// Writes a font scale into [`WindowPrefs::font_scale`] under its stored name.
    pub fn set_font_scale(&mut self, scale: FontScale) {
        self.font_scale = font_scale_name(scale).to_owned();
    }

    /// Chooses a theme and resolves [`WindowPrefs::dark`] from it: `system_dark` answers
    /// for [`Theme::System`].
    pub fn set_theme(&mut self, theme: Theme, system_dark: bool) {
        self.theme = theme;
        self.dark = theme.resolve(system_dark);
    }

    /// Re-resolves [`WindowPrefs::dark`] from the chosen theme, for a [`Theme::System`]
    /// preference after the host's appearance changed. Other themes keep their fixed look.
    pub fn sync_theme(&mut self, system_dark: bool) {
        self.dark = self.theme.resolve(system_dark);
    }

    /// The theme this preference set draws: [`Kit::win7_with_accent`] for the effective
    /// appearance and the stored accent, then the stored font scale and density.
    ///
    /// Unknown names in the file never fail here: each falls back to its default on its own,
    /// so a corrupt accent still keeps a valid density and font size.
    pub fn to_kit(&self) -> Kit {
        Kit::win7_with_accent(self.dark, self.accent_scheme())
            .with_font_scale(self.font_scale_kind())
            .with_density(self.density_kind())
    }

    /// Applies the font scale and density to a kit the app built itself — one whose appearance
    /// and accent came from somewhere else. The accent and the appearance live inside the
    /// kit already, so [`WindowPrefs::to_kit`] is the one-call version for a window that owns
    /// all three.
    pub fn apply(&self, kit: Kit) -> Kit {
        kit.with_font_scale(self.font_scale_kind()).with_density(self.density_kind())
    }
}

/// The width kept in [`MIN_SIDEBAR_WIDTH`]..=[`MAX_SIDEBAR_WIDTH`]; a NaN keeps the default.
fn clamp_width(width: f32) -> f32 {
    if width.is_finite() { width.clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH) } else { DEFAULT_SIDEBAR_WIDTH }
}

/// The file as one value per line, skipping blank lines, `#` and `;` comments, lines without
/// `=` and keys that come out empty.
fn read_file(path: &Path) -> BTreeMap<String, String> {
    let mut entries = BTreeMap::new();
    let Ok(bytes) = fs::read(path) else {
        return entries;
    };
    let text = String::from_utf8_lossy(&bytes);
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line).trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = unescape(key.trim());
        if key.is_empty() {
            continue;
        }
        entries.insert(key, unescape(value.trim()));
    }
    entries
}

/// Writes `raw` to `path` through a sibling temporary file, then renames it into place.
fn write_atomic(path: &Path, raw: &str) -> io::Result<()> {
    if let Some(dir) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
        fs::create_dir_all(dir)?;
    }
    let tmp = temp_path(path);
    {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(raw.as_bytes())?;
        // Flushing before the rename is what keeps a cut-off write from replacing good prefs
        // on Windows 7, which has no create-with-write-through here.
        file.sync_all()?;
    }
    if fs::rename(&tmp, path).is_ok() {
        return Ok(());
    }
    // An open handle (the indexer, an antivirus) blocks the rename on Windows; copy over the
    // file instead and drop the temporary one.
    let copied = fs::copy(&tmp, path);
    fs::remove_file(&tmp).ok();
    copied.map(|_| ())
}

/// `prefs.cfg` becomes `prefs.cfg.tmp`, in the same folder so the rename stays on one volume.
fn temp_path(path: &Path) -> PathBuf {
    match path.file_name() {
        Some(name) => {
            let mut name = name.to_os_string();
            name.push(".tmp");
            path.with_file_name(name)
        }
        None => path.with_extension("tmp"),
    }
}

/// One folder name out of an app name: path separators and Windows' forbidden characters
/// become `_`, and an empty or dot name becomes `app`.
fn folder_name(app: &str) -> String {
    let name: String = app
        .trim()
        .chars()
        .map(|c| if c.is_control() || "\\/:*?\"<>|".contains(c) { '_' } else { c })
        .collect();
    if name.is_empty() || name == "." || name == ".." { "app".to_owned() } else { name }
}

/// `\` becomes `\\`, so a newline, a tab or a backslash fits in one `clave=valor` line.
fn escape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for c in raw.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out
}

/// The inverse of `escape`. An escape this module never writes keeps both characters, so a hand
/// edited file loses nothing.
fn unescape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder in the temp directory that no other test uses, emptied first.
    fn scratch(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rune-kit-prefs-{}-{label}", std::process::id()));
        fs::remove_dir_all(&dir).ok();
        dir
    }

    #[test]
    fn values_round_trip_through_the_file() {
        let dir = scratch("round-trip");
        let path = dir.join(FILE_NAME);
        let text = "Linea 1\nsegunda\\linea\ty fin";
        {
            let storage = AppStorage::at_path(&path);
            assert!(storage.is_empty(), "a file that is not there reads as empty");
            storage.set("job.name", text);
            storage.set("job.count", "12");
            storage.set("job.finished", "yes");
            assert_eq!(storage.len(), 3);
            assert!(storage.save().is_ok());
            assert_eq!(storage.get("job.name").as_deref(), Some(text));
        }
        assert!(!temp_path(&path).exists(), "the temporary file is gone after a save");
        let again = AppStorage::at_path(&path);
        assert_eq!(again.get("job.name").as_deref(), Some(text));
        assert_eq!(again.get_usize("job.count", 0), 12);
        assert!(again.get_bool("job.finished", false));
        assert_eq!(again.get("job.missing"), None);
        assert_eq!(again.get_or("job.missing", "fallback"), "fallback");
        assert_eq!(again.keys(), ["job.count", "job.finished", "job.name"]);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn saves_replace_the_previous_file() {
        let dir = scratch("replace");
        let path = dir.join(FILE_NAME);
        let storage = AppStorage::at_path(&path);
        storage.set("a", "1");
        storage.set("b", "2");
        assert!(storage.save().is_ok());
        assert_eq!(storage.remove("b").as_deref(), Some("2"));
        storage.set("c", "3");
        assert!(storage.save().is_ok());
        let again = AppStorage::at_path(&path);
        assert_eq!(again.keys(), ["a", "c"]);
        assert_eq!(again.get("a").as_deref(), Some("1"));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn window_prefs_round_trip() {
        let dir = scratch("window");
        let path = dir.join(FILE_NAME);
        let storage = AppStorage::at_path(&path);
        let mut prefs = WindowPrefs::load(&storage);
        assert_eq!(prefs, WindowPrefs::default());
        prefs.set_theme(Theme::Dark, false);
        prefs.accent = "blue".to_owned();
        prefs.density = "compact".to_owned();
        prefs.font_scale = "125%".to_owned();
        prefs.sidebar_width = 324.5;
        prefs.last_tab = 3;
        assert!(prefs.save(&storage).is_ok());
        let read_back = WindowPrefs::load(&AppStorage::at_path(&path));
        assert_eq!(read_back, prefs);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn malformed_lines_are_skipped_and_the_width_is_clamped() {
        let dir = scratch("malformed");
        assert!(fs::create_dir_all(&dir).is_ok());
        let path = dir.join(FILE_NAME);
        let text = "# a comment\n\nno-equals-here\n=empty key\nwindow.dark=ON\nwindow.sidebar_width=9000\nwindow.last_tab=-2\nwindow.accent=\n; another comment\nwindow.font_scale=150%\n";
        assert!(fs::write(&path, text).is_ok());
        let prefs = WindowPrefs::load(&AppStorage::at_path(&path));
        assert!(prefs.dark);
        assert_eq!(prefs.sidebar_width, MAX_SIDEBAR_WIDTH);
        assert_eq!(prefs.last_tab, 0);
        assert_eq!(prefs.accent, WindowPrefs::default().accent);
        assert_eq!(prefs.font_scale, "150%");
        assert_eq!(AppStorage::at_path(&path).len(), 5);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn for_app_puts_the_file_under_the_app_folder() {
        let path = AppStorage::for_app("mi-app").path().to_path_buf();
        assert_eq!(path.file_name().and_then(|name| name.to_str()), Some(FILE_NAME));
        assert_eq!(path.parent().and_then(Path::file_name).and_then(|name| name.to_str()), Some("mi-app"));
        let escaped = AppStorage::for_app("../escape").path().to_path_buf();
        assert_eq!(escaped.parent().and_then(Path::file_name).and_then(|name| name.to_str()), Some(".._escape"));
        assert_eq!(folder_name("   "), "app");
        assert_eq!(folder_name(".."), "app");
    }

    #[test]
    fn to_kit_applies_theme_accent_density_and_scale() {
        let mut prefs = WindowPrefs::default();
        let plain = prefs.to_kit();
        assert_eq!(plain.c.bg_accent, Kit::win7(false).c.bg_accent);
        assert_eq!(plain.ty.ui.size, 14.0);
        assert_eq!(plain.radius.md, 6.0);

        prefs.set_theme(Theme::Dark, false);
        prefs.set_accent_scheme(Win7Accent::Emerald);
        prefs.set_density(Density::Compact);
        prefs.set_font_scale(FontScale::Large);
        let k = prefs.to_kit();
        let expected = Kit::win7_with_accent(true, Win7Accent::Emerald)
            .with_font_scale(FontScale::Large)
            .with_density(Density::Compact);
        assert!(k.dark);
        assert_eq!(k.c.bg_accent, expected.c.bg_accent);
        assert_eq!(k.ty.ui.line_height, expected.ty.ui.line_height);
        assert_eq!(k.radius.md, expected.radius.md);
        assert!(k.radius.md < Kit::win7(true).radius.md, "Compact shrinks the radii");
        assert!(k.ty.ui.size > Kit::win7(true).ty.ui.size, "Large grows the type scale");

        let applied = prefs.apply(Kit::win7_with_accent(true, Win7Accent::Emerald));
        assert_eq!(applied.c.bg_accent, Kit::win7_with_accent(true, Win7Accent::Emerald).c.bg_accent);
        assert_eq!(applied.ty.ui.size, k.ty.ui.size);
        assert_eq!(applied.radius.md, k.radius.md);
    }

    #[test]
    fn unknown_and_out_of_range_values_keep_defaults_and_the_rest() {
        let dir = scratch("tolerant");
        assert!(fs::create_dir_all(&dir).is_ok());
        let path = dir.join(FILE_NAME);
        let text = "window.dark=yes\nwindow.accent=chartreuse\nwindow.density=wide\nwindow.font_scale=150%\nwindow.sidebar_width=-5\nwindow.last_tab=3\nfuture.flag=on\nwindow.other=not-a-number\n";
        assert!(fs::write(&path, text).is_ok());
        let prefs = WindowPrefs::load(&AppStorage::at_path(&path));
        assert!(prefs.dark);
        assert_eq!(prefs.theme, Theme::Dark);
        assert_eq!(prefs.accent, "chartreuse", "the unknown name is kept for a newer build");
        assert_eq!(prefs.accent_scheme(), Win7Accent::default(), "a bad accent falls back alone");
        assert_eq!(prefs.density_kind(), Density::Standard);
        assert_eq!(prefs.font_scale_kind(), FontScale::Normal);
        assert_eq!(prefs.sidebar_width, MIN_SIDEBAR_WIDTH, "a negative width is clamped");
        assert_eq!(prefs.last_tab, 3, "the valid keys survive the bad ones");
        assert_eq!(AppStorage::at_path(&path).get("future.flag").as_deref(), Some("on"));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_empty_or_binary_file_reads_as_defaults() {
        let dir = scratch("corrupt");
        assert!(fs::create_dir_all(&dir).is_ok());
        let path = dir.join(FILE_NAME);
        assert!(fs::write(&path, "").is_ok());
        assert_eq!(WindowPrefs::load(&AppStorage::at_path(&path)), WindowPrefs::default());

        assert!(fs::write(&path, [0xff, 0xfe, 0x00, b'\n', b'=', 0x80, b'\n']).is_ok());
        assert_eq!(WindowPrefs::load(&AppStorage::at_path(&path)), WindowPrefs::default());

        assert!(fs::write(&path, "basura sin formato\r\nwindow.dark\r\n###\r\n").is_ok());
        assert_eq!(WindowPrefs::load(&AppStorage::at_path(&path)), WindowPrefs::default());
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn theme_of_another_version_migrates_from_the_dark_flag() {
        let dir = scratch("theme-migrate");
        assert!(fs::create_dir_all(&dir).is_ok());
        let path = dir.join(FILE_NAME);

        // A file written before "window.theme" existed keeps its appearance.
        assert!(fs::write(&path, "window.dark=true\n").is_ok());
        let prefs = WindowPrefs::load(&AppStorage::at_path(&path));
        assert_eq!(prefs.theme, Theme::Dark);
        assert!(prefs.dark);

        // The effective flag wins over a contradictory light/dark name.
        assert!(fs::write(&path, "window.dark=false\nwindow.theme=dark\n").is_ok());
        let prefs = WindowPrefs::load(&AppStorage::at_path(&path));
        assert_eq!(prefs.theme, Theme::Light);
        assert!(!prefs.dark);

        // System is the one choice the flag cannot express, so it is kept.
        assert!(fs::write(&path, "window.dark=true\nwindow.theme=system\n").is_ok());
        let prefs = WindowPrefs::load(&AppStorage::at_path(&path));
        assert_eq!(prefs.theme, Theme::System);
        assert!(prefs.dark, "the last resolved appearance is kept until the app syncs");
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn set_theme_resolves_system_and_round_trips_it() {
        let dir = scratch("theme-system");
        let path = dir.join(FILE_NAME);
        let mut prefs = WindowPrefs::default();
        prefs.set_theme(Theme::System, true);
        assert_eq!(prefs.theme, Theme::System);
        assert!(prefs.dark);
        prefs.sync_theme(false);
        assert!(!prefs.dark, "the system's answer moves the effective appearance");
        prefs.sync_theme(true);
        assert!(prefs.save(&AppStorage::at_path(&path)).is_ok());
        let read_back = WindowPrefs::load(&AppStorage::at_path(&path));
        assert_eq!(read_back.theme, Theme::System);
        assert!(read_back.dark);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn unknown_keys_survive_a_load_and_save() {
        let dir = scratch("unknown-keys");
        assert!(fs::create_dir_all(&dir).is_ok());
        let path = dir.join(FILE_NAME);
        assert!(fs::write(&path, "ui.version=2\nwindow.mystery=x\nwindow.density=compact\n").is_ok());
        let storage = AppStorage::at_path(&path);
        let mut prefs = WindowPrefs::load(&storage);
        prefs.set_font_scale(FontScale::Large);
        assert!(prefs.save(&storage).is_ok());
        let again = AppStorage::at_path(&path);
        assert_eq!(again.get("ui.version").as_deref(), Some("2"));
        assert_eq!(again.get("window.mystery").as_deref(), Some("x"));
        assert_eq!(again.get(KEY_FONT_SCALE).as_deref(), Some("115%"));
        assert_eq!(WindowPrefs::load(&again), prefs);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn duplicate_keys_keep_the_last_value() {
        let dir = scratch("duplicates");
        assert!(fs::create_dir_all(&dir).is_ok());
        let path = dir.join(FILE_NAME);
        let text = "window.accent=teal\nwindow.accent=emerald\nwindow.last_tab=1\nwindow.last_tab=4\n";
        assert!(fs::write(&path, text).is_ok());
        let prefs = WindowPrefs::load(&AppStorage::at_path(&path));
        assert_eq!(prefs.accent, "emerald");
        assert_eq!(prefs.last_tab, 4);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn names_round_trip_for_every_scheme() {
        let mut prefs = WindowPrefs::default();
        assert!(!prefs.has_known_accent(), "the framework default is not a Win7 scheme");
        prefs.set_accent_scheme(Win7Accent::Teal);
        assert!(prefs.has_known_accent());
        for accent in Win7Accent::ALL {
            assert_eq!(accent_from_name(accent_name(accent)), Some(accent));
            assert_eq!(accent_from_name(&format!("  {}  ", accent_name(accent).to_uppercase())), Some(accent));
        }
        for density in [Density::Compact, Density::Standard, Density::Comfortable] {
            assert_eq!(density_from_name(density_name(density)), Some(density));
        }
        for scale in [FontScale::Small, FontScale::Normal, FontScale::Large] {
            assert_eq!(font_scale_from_name(font_scale_name(scale)), Some(scale));
        }
        for theme in Theme::ALL {
            assert_eq!(Theme::from_name(theme.name()), Some(theme));
            assert_eq!(Theme::from_index(theme.index()), theme);
        }
        assert_eq!(Theme::from_name("sistema"), Some(Theme::System));
        assert_eq!(Theme::from_name("otro"), None);
        assert_eq!(accent_from_name("otro"), None);
        assert_eq!(density_from_name("otra"), None);
        assert_eq!(font_scale_from_name("otra"), None);
        assert_eq!(Theme::from_index(99), Theme::Light);
        assert_eq!(Theme::from_dark(true), Theme::Dark);
        assert!(Theme::System.resolve(true));
        assert!(!Theme::System.resolve(false));
    }
}
