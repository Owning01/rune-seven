//! Keyboard shortcuts as plain data: one chord, the map from chords to actions, and the rows a
//! help table lists. A settings screen reads [`ShortcutMap::entries`]; a key handler calls
//! [`ShortcutMap::match_event`] and runs what it returns.
//!
//! A map is built by chaining [`ShortcutMap::bind`], one chord and one description per action,
//! and matched per event with [`ShortcutMap::match_event`] or per raw modifier with
//! [`ShortcutMap::match_chord`]. [`ShortcutMap::label_for`] answers what a menu row prints
//! beside an action.

use std::fmt;

use rune::{Key, Mods};

/// A chord: any of Ctrl, Shift and Alt plus one key. [`KeyChord::ctrl`] with "s" is Ctrl+S.
///
/// The key compares case- and alias-insensitively: "S", "s" and "KeyS" are one chord, and so
/// are "Esc" and "Escape". Labels print Ctrl, Shift and Alt before the key.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct KeyChord {
    /// The Ctrl modifier held. A Windows event reports it as `Mods::cmd` too, which
    /// [`KeyChord::from_event`] folds in.
    pub ctrl: bool,
    /// The Shift modifier held.
    pub shift: bool,
    /// The Alt modifier held (Option on macOS).
    pub alt: bool,
    /// The key, by name: a letter, a digit, "f5", "esc", "space", "enter", "left".
    pub key: String,
}

impl KeyChord {
    /// The key without modifiers.
    pub fn key(key: impl Into<String>) -> KeyChord {
        KeyChord { ctrl: false, shift: false, alt: false, key: key.into() }
    }

    /// Ctrl and the key.
    pub fn ctrl(key: impl Into<String>) -> KeyChord {
        KeyChord::key(key).with_ctrl()
    }

    /// Shift and the key.
    pub fn shift(key: impl Into<String>) -> KeyChord {
        KeyChord::key(key).with_shift()
    }

    /// Alt (Option on macOS) and the key.
    pub fn alt(key: impl Into<String>) -> KeyChord {
        KeyChord::key(key).with_alt()
    }

    /// Ctrl, Shift and the key.
    pub fn ctrl_shift(key: impl Into<String>) -> KeyChord {
        KeyChord::key(key).with_ctrl().with_shift()
    }

    /// Ctrl, Alt and the key.
    pub fn ctrl_alt(key: impl Into<String>) -> KeyChord {
        KeyChord::key(key).with_ctrl().with_alt()
    }

    /// The same chord with Ctrl held.
    pub fn with_ctrl(mut self) -> KeyChord {
        self.ctrl = true;
        self
    }

    /// The same chord with Shift held.
    pub fn with_shift(mut self) -> KeyChord {
        self.shift = true;
        self
    }

    /// The same chord with Alt held.
    pub fn with_alt(mut self) -> KeyChord {
        self.alt = true;
        self
    }

    /// The modifiers and key as keycaps, for a `Keybind`: ["Ctrl", "Shift", "S"].
    pub fn keycaps(&self) -> Vec<String> {
        let mut caps = Vec::with_capacity(4);
        for (held, name) in [(self.ctrl, "Ctrl"), (self.shift, "Shift"), (self.alt, "Alt")] {
            if held {
                caps.push(name.to_owned());
            }
        }
        caps.push(key_label(&normalize_key(&self.key)));
        caps
    }

    /// The chord as one label: "Ctrl+Shift+S", or "F5" alone.
    pub fn label(&self) -> String {
        self.keycaps().join("+")
    }

    /// Whether both chords hold the same modifiers and the same key, by [`KeyChord`]'s rules.
    pub fn same(&self, other: &KeyChord) -> bool {
        self.ctrl == other.ctrl
            && self.shift == other.shift
            && self.alt == other.alt
            && normalize_key(&self.key) == normalize_key(&other.key)
    }

    /// The chord an input event stands for, or None for an event no shortcut uses: typed text
    /// longer than one character, an IME commit, a modifier pressed on its own.
    ///
    /// On Windows and Linux the platform reports the command modifier as `mods.cmd`, so it
    /// counts as Ctrl there.
    pub fn from_event(key: &Key, mods: Mods) -> Option<KeyChord> {
        let name = match key {
            Key::Text(text) => {
                if text.chars().count() != 1 {
                    return None;
                }
                text.clone()
            }
            Key::Command(c) => c.to_string(),
            Key::Function(n) => format!("f{n}"),
            Key::Enter => "enter".to_owned(),
            Key::Backspace => "backspace".to_owned(),
            Key::Delete => "delete".to_owned(),
            Key::Left => "left".to_owned(),
            Key::Right => "right".to_owned(),
            Key::Up => "up".to_owned(),
            Key::Down => "down".to_owned(),
            Key::Home => "home".to_owned(),
            Key::End => "end".to_owned(),
            Key::PageUp => "pageup".to_owned(),
            Key::PageDown => "pagedown".to_owned(),
            Key::Insert => "insert".to_owned(),
            Key::PrintScreen => "printscreen".to_owned(),
            Key::ScrollLock => "scrolllock".to_owned(),
            Key::Pause => "pause".to_owned(),
            Key::Escape => "esc".to_owned(),
            Key::Tab => "tab".to_owned(),
            Key::ContextMenu => "contextmenu".to_owned(),
            _ => return None,
        };
        let ctrl = mods.ctrl || (!cfg!(target_os = "macos") && mods.cmd);
        Some(KeyChord { ctrl, shift: mods.shift, alt: mods.alt, key: name })
    }
}

impl fmt::Display for KeyChord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.label())
    }
}

/// One binding: the chord, what it does in words, and the action a handler runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShortcutEntry<Action> {
    /// The chord that triggers the action.
    pub chord: KeyChord,
    /// What the action does ("Save", "Command palette"): the second column of a help table.
    pub description: String,
    /// The app's action, returned by [`ShortcutMap::match_chord`].
    pub action: Action,
}

/// Chords bound to an app's actions. Bind in the order a help table should list them; a chord
/// bound twice returns the first binding.
#[derive(Clone, Debug)]
pub struct ShortcutMap<Action> {
    entries: Vec<ShortcutEntry<Action>>,
}

impl<Action> ShortcutMap<Action> {
    /// A map with no bindings.
    pub fn new() -> ShortcutMap<Action> {
        ShortcutMap { entries: Vec::new() }
    }

    /// The same map with one more binding, for building a map in one chain.
    pub fn bind(mut self, chord: KeyChord, description: impl Into<String>, action: Action) -> ShortcutMap<Action> {
        self.insert(chord, description, action);
        self
    }

    /// Adds a binding in place, for a map the app keeps in its state.
    pub fn insert(&mut self, chord: KeyChord, description: impl Into<String>, action: Action) {
        self.entries.push(ShortcutEntry { chord, description: description.into(), action });
    }

    /// The bindings in the order they were added, for the help table.
    pub fn entries(&self) -> &[ShortcutEntry<Action>] {
        &self.entries
    }

    /// The number of bindings.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether nothing is bound.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The action that `ctrl`, `shift`, `alt` and `key` trigger, if any. The modifiers must
    /// match exactly; the key matches by [`KeyChord`]'s rules.
    pub fn match_chord(&self, ctrl: bool, shift: bool, alt: bool, key: &str) -> Option<&Action> {
        self.find(&KeyChord { ctrl, shift, alt, key: key.to_owned() })
    }

    /// The action an input event triggers, if any. Use this one in a key handler: it reads
    /// rune's events and folds the platform's command modifier into Ctrl.
    pub fn match_event(&self, key: &Key, mods: Mods) -> Option<&Action> {
        self.find(&KeyChord::from_event(key, mods)?)
    }

    /// The chord bound to `action`, as a label for a menu row: "Ctrl+S".
    pub fn label_for(&self, action: &Action) -> Option<String>
    where
        Action: PartialEq,
    {
        self.entries.iter().find(|entry| &entry.action == action).map(|entry| entry.chord.label())
    }

    fn find(&self, probe: &KeyChord) -> Option<&Action> {
        self.entries.iter().find(|entry| entry.chord.same(probe)).map(|entry| &entry.action)
    }
}

impl<Action> Default for ShortcutMap<Action> {
    fn default() -> ShortcutMap<Action> {
        ShortcutMap::new()
    }
}

/// A key name folded to the one this module compares: "Escape" is "esc", "KeyS" is "s",
/// "F5" is "f5".
fn normalize_key(raw: &str) -> String {
    let lower = raw.trim().to_lowercase();
    for prefix in ["key", "digit"] {
        if let Some(rest) = lower.strip_prefix(prefix) {
            let mut chars = rest.chars();
            if let (Some(c), None) = (chars.next(), chars.next()) {
                return c.to_string();
            }
        }
    }
    match lower.as_str() {
        "escape" | "esc" => "esc".to_owned(),
        "return" | "enter" => "enter".to_owned(),
        "" | " " | "space" | "spacebar" => "space".to_owned(),
        "del" | "delete" => "delete".to_owned(),
        "ins" | "insert" => "insert".to_owned(),
        "pgup" | "pageup" | "prior" => "pageup".to_owned(),
        "pgdn" | "pagedown" | "next" => "pagedown".to_owned(),
        "print" | "printscreen" | "sysrq" => "printscreen".to_owned(),
        "scroll" | "scrolllock" => "scrolllock".to_owned(),
        "break" | "pause" => "pause".to_owned(),
        "arrowleft" | "left" => "left".to_owned(),
        "arrowright" | "right" => "right".to_owned(),
        "arrowup" | "up" => "up".to_owned(),
        "arrowdown" | "down" => "down".to_owned(),
        other => other.to_owned(),
    }
}

/// The key as one keycap: "esc" is "Esc", "f5" is "F5", "s" is "S".
fn key_label(key: &str) -> String {
    match key {
        "esc" => "Esc".to_owned(),
        "enter" => "Enter".to_owned(),
        "space" => "Space".to_owned(),
        "tab" => "Tab".to_owned(),
        "backspace" => "Backspace".to_owned(),
        "delete" => "Del".to_owned(),
        "insert" => "Ins".to_owned(),
        "pageup" => "PgUp".to_owned(),
        "pagedown" => "PgDn".to_owned(),
        "printscreen" => "Print".to_owned(),
        "scrolllock" => "Scroll".to_owned(),
        "pause" => "Pause".to_owned(),
        "contextmenu" => "Menu".to_owned(),
        "left" => "Left".to_owned(),
        "right" => "Right".to_owned(),
        "up" => "Up".to_owned(),
        "down" => "Down".to_owned(),
        "home" => "Home".to_owned(),
        "end" => "End".to_owned(),
        other => {
            let mut chars = other.chars();
            let Some(first) = chars.next() else {
                return String::new();
            };
            let upper = first.to_uppercase().collect::<String>();
            // Only when it maps back: Turkish "i" would draw as "I", another key.
            if upper.to_lowercase() == first.to_string() { upper + chars.as_str() } else { other.to_owned() }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Action {
        Save,
        Palette,
        Refresh,
    }

    fn map() -> ShortcutMap<Action> {
        ShortcutMap::new()
            .bind(KeyChord::ctrl("s"), "Save", Action::Save)
            .bind(KeyChord::ctrl_shift("p"), "Command palette", Action::Palette)
            .bind(KeyChord::key("F5"), "Refresh", Action::Refresh)
    }

    #[test]
    fn labels_and_keycaps() {
        assert_eq!(KeyChord::ctrl("s").label(), "Ctrl+S");
        assert_eq!(KeyChord::ctrl_shift("p").label(), "Ctrl+Shift+P");
        assert_eq!(KeyChord::alt("F4").label(), "Alt+F4");
        assert_eq!(KeyChord::key("esc").label(), "Esc");
        assert_eq!(KeyChord::key("escape").label(), "Esc");
        assert_eq!(KeyChord::ctrl("s").keycaps(), ["Ctrl", "S"]);
        assert_eq!(KeyChord::ctrl_shift("space").keycaps(), ["Ctrl", "Shift", "Space"]);
        assert_eq!(format!("{}", KeyChord::ctrl_alt("enter")), "Ctrl+Alt+Enter");
    }

    #[test]
    fn keys_match_case_and_aliases() {
        assert_eq!(map().match_chord(true, false, false, "S"), Some(&Action::Save));
        assert_eq!(map().match_chord(true, false, false, "KeyS"), Some(&Action::Save));
        assert_eq!(map().match_chord(false, false, false, "F5"), Some(&Action::Refresh));
        assert_eq!(map().match_chord(false, false, false, "f5"), Some(&Action::Refresh));
        assert_eq!(map().match_chord(false, false, false, "Esc"), None);
    }

    #[test]
    fn modifiers_must_match_exactly() {
        assert_eq!(map().match_chord(false, false, false, "s"), None);
        assert_eq!(map().match_chord(true, true, false, "s"), None);
        assert_eq!(map().match_chord(true, false, false, "p"), None);
        assert_eq!(map().match_chord(true, true, false, "p"), Some(&Action::Palette));
        assert!(KeyChord::ctrl("escape").same(&KeyChord::ctrl("Esc")));
        assert!(!KeyChord::ctrl("escape").same(&KeyChord::shift("escape")));
    }

    #[test]
    fn events_stand_for_chords() {
        let typed = KeyChord::from_event(&Key::Text("s".into()), Mods { ctrl: true, ..Mods::default() });
        assert_eq!(typed.map(|chord| chord.ctrl), Some(true));

        let function = KeyChord::from_event(&Key::Function(5), Mods::default());
        assert_eq!(function.map(|chord| chord.key), Some("f5".to_owned()));

        let escape = KeyChord::from_event(&Key::Escape, Mods::default());
        assert_eq!(escape.map(|chord| chord.label()), Some("Esc".to_owned()));

        // Ctrl arrives as `cmd` off macOS; on macOS Command is its own key.
        let command = KeyChord::from_event(&Key::Command('s'), Mods { cmd: true, ..Mods::default() });
        assert_eq!(command.map(|chord| chord.ctrl), Some(!cfg!(target_os = "macos")));

        assert_eq!(KeyChord::from_event(&Key::Text("paste".into()), Mods::default()), None);
        let shift = Key::Modifier { modifier: rune::Modifier::ShiftLeft, pressed: true };
        assert_eq!(KeyChord::from_event(&shift, Mods { shift: true, ..Mods::default() }), None);
    }

    #[test]
    fn events_run_the_bound_action() {
        let event = KeyChord::from_event(&Key::Text("s".into()), Mods { ctrl: true, ..Mods::default() });
        let mut matched = None;
        if let Some(chord) = &event {
            matched = map().match_chord(chord.ctrl, chord.shift, chord.alt, &chord.key).copied();
        }
        assert_eq!(matched, Some(Action::Save));

        // A bare key the map does not bind.
        assert_eq!(map().match_event(&Key::Text("z".into()), Mods { ctrl: true, ..Mods::default() }), None);
        assert_eq!(map().match_event(&Key::Function(5), Mods::default()), Some(&Action::Refresh));
    }

    #[test]
    fn entries_drive_a_help_table() {
        let keys = map();
        let labels: Vec<String> = keys.entries().iter().map(|entry| entry.chord.label()).collect();
        assert_eq!(labels, ["Ctrl+S", "Ctrl+Shift+P", "F5"]);
        assert_eq!(keys.entries()[1].description, "Command palette");
        assert_eq!(keys.len(), 3);
        assert!(!keys.is_empty());
        assert_eq!(keys.label_for(&Action::Refresh), Some("F5".to_owned()));
        assert_eq!(keys.label_for(&Action::Save), Some("Ctrl+S".to_owned()));
    }

    #[test]
    fn insert_adds_to_an_existing_map() {
        let mut keys = map();
        keys.insert(KeyChord::alt("F4"), "Close", Action::Palette);
        assert_eq!(keys.match_chord(false, false, true, "F4"), Some(&Action::Palette));
        assert_eq!(keys.len(), 4);
        assert_eq!(ShortcutMap::<Action>::new().len(), 0);
    }
}
