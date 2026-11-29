//! What handlers and updates ask of the window itself, carried out by `Host::shell`:
//! minimizing and maximizing it, and showing the title they set.
use super::*;

fn minimize_ignored(what: &str) {
    if cfg!(debug_assertions) { eprintln!("rune: minimize ignored: {what} can't minimize"); }
}

fn maximize_ignored(what: &str) {
    if cfg!(debug_assertions) { eprintln!("rune: maximize ignored: {what} can't maximize"); }
}

impl<S: 'static> Host<S> {
    /// `Tx::minimize` and `AppHandle::minimize`: miniaturize on macOS, `set_minimized`
    /// elsewhere. A hidden window, a panel or launcher, and a window that can't minimize
    /// ignore it. Borderless windows minimize off macOS.
    pub(super) fn minimize(&mut self) {
        #[cfg(target_os = "macos")]
        let launcher = self.launcher();
        let Some(w) = self.win.as_mut().filter(|w| w.visible) else { return minimize_ignored("a hidden window") };
        #[cfg(target_os = "macos")]
        if w.native.panel.is_some() || launcher { return minimize_ignored("a panel"); }
        // Off macOS winit reports a minimize button on a borderless window too, and
        // `set_minimized(true)` works on it. On macOS it doesn't.
        if !w.window.enabled_buttons().contains(winit::window::WindowButtons::MINIMIZE) {
            return minimize_ignored("a window without a minimize button");
        }
        #[cfg(target_os = "macos")]
        { w.native.prime = 0; }
        w.window.set_minimized(true);
    }

    /// `Tx::toggle_maximize`, `Tx::set_maximized` and their `AppHandle` counterparts.
    /// `Some(None)` toggles; `Some(Some(true/false))` sets the state; `None` is no request. A
    /// hidden window, a panel or launcher, and a window that can't resize ignore it.
    pub(super) fn set_maximized(&mut self, value: Option<Option<bool>>) {
        #[cfg(target_os = "macos")]
        let launcher = self.launcher();
        let Some(w) = self.win.as_mut().filter(|w| w.visible) else { return maximize_ignored("a hidden window") };
        #[cfg(target_os = "macos")]
        if w.native.panel.is_some() || launcher { return maximize_ignored("a panel"); }
        if !self.options.resizable { return maximize_ignored("a window that can't resize"); }
        let maximized = match value {
            Some(Some(maximized)) => maximized,
            Some(None) => !w.window.is_maximized(),
            None => return,
        };
        w.window.set_maximized(maximized);
        // The resize this causes reports it too; set it now so the glyph is right even on a
        // platform that only reports the new size later.
        self.rt.set_maximized(w.window.is_maximized());
    }

    /// `Tx::set_title`: shows a title set since the window last showed one, hidden or covered
    /// as it may be. A window created later opens with the current title (`try_create`).
    pub(super) fn show_title(&mut self) {
        if let Some(title) = self.rt.window_title.take_change() && let Some(w) = &self.win { w.window.set_title(title); }
    }
}
