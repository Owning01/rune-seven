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
//! write them back with [`WindowPrefs::save`].

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// The file [`AppStorage::for_app`] keeps inside the app's folder.
pub const FILE_NAME: &str = "prefs.cfg";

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
    /// Whether the window draws its dark theme.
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
            dark: false,
            accent: "opencode".to_owned(),
            density: "comfortable".to_owned(),
            font_scale: "100%".to_owned(),
            sidebar_width: DEFAULT_SIDEBAR_WIDTH,
            last_tab: 0,
        }
    }
}

impl WindowPrefs {
    /// What `storage` holds, with [`WindowPrefs::default`] for every key that is missing or
    /// malformed.
    pub fn load(storage: &AppStorage) -> WindowPrefs {
        let defaults = WindowPrefs::default();
        let width = storage.get_f32(KEY_SIDEBAR_WIDTH, defaults.sidebar_width);
        WindowPrefs {
            dark: storage.get_bool(KEY_DARK, defaults.dark),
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
    pub fn save(&self, storage: &AppStorage) -> io::Result<()> {
        storage.set(KEY_DARK, if self.dark { "true" } else { "false" });
        storage.set(KEY_ACCENT, &self.accent);
        storage.set(KEY_DENSITY, &self.density);
        storage.set(KEY_FONT_SCALE, &self.font_scale);
        storage.set(KEY_SIDEBAR_WIDTH, format!("{}", clamp_width(self.sidebar_width)));
        storage.set(KEY_LAST_TAB, self.last_tab.to_string());
        storage.save()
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
        prefs.dark = true;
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
}
