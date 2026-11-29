//! Keeps a window off screen until its first frame lands. Windows shows a window before
//! anything presents into it, and DWM fills that empty client area white for a frame or more
//! (Hex #850). Cloaked, DWM composes the window and it takes paints and presents, but nothing
//! of it reaches the screen.
//!
//! `DWMWA_CLOAK` arrived with Windows 8. On Windows 7 the software backend paints the first
//! frame into its DIB before the window is shown, so there is nothing to hide and the cloak is
//! a clean no-op.

use std::cell::Cell;
use std::sync::OnceLock;
use std::time::Instant;

use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAK, DwmIsCompositionEnabled, DwmSetWindowAttribute};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};

/// The Win32 `RTL_OSVERSIONINFOW` layout. Defined here so the `SystemInformation` feature isn't
/// needed just to ask `ntdll!RtlGetVersion` for the real OS version.
#[repr(C)]
struct OsVersionInfoW {
    size: u32,
    major: u32,
    minor: u32,
    build: u32,
    platform: u32,
    csd_version: [u16; 128],
}

/// Whether DWM can cloak a window on this OS: composition is on and the real version is 6.2
/// (Windows 8) or newer. `GetVersionExW` lies without a matching manifest, so ask ntdll.
fn supports_cloak() -> bool {
    static ANSWER: OnceLock<bool> = OnceLock::new();
    *ANSWER.get_or_init(|| {
        let mut composed = 0i32;
        // SAFETY: `DwmIsCompositionEnabled` writes one BOOL into `composed`.
        if unsafe { DwmIsCompositionEnabled(&mut composed) } < 0 || composed == 0 {
            return false;
        }
        // SAFETY: `GetModuleHandleW` takes a null-terminated UTF-16 literal; ntdll is always
        // loaded, and the returned handle is used only for the lookup below.
        let ntdll = unsafe { GetModuleHandleW(windows_sys::w!("ntdll.dll")) };
        if ntdll.is_null() {
            return false;
        }
        // SAFETY: `GetProcAddress` returns a pointer valid while ntdll is loaded, which is for
        // the lifetime of the process. We check it before calling.
        let Some(address) = (unsafe { GetProcAddress(ntdll, windows_sys::s!("RtlGetVersion")) }) else {
            return false;
        };
        type RtlGetVersion = unsafe extern "system" fn(*mut OsVersionInfoW) -> i32;
        // SAFETY: `RtlGetVersion` has this exact signature in ntdll on every Windows version;
        // the cast from Win32's generic FARPROC is how the API is meant to be used.
        let rtl_get_version: RtlGetVersion = unsafe { std::mem::transmute(address) };
        // SAFETY: `info` is a plain data struct whose size is set before the call, as
        // `RtlGetVersion` requires.
        let mut info: OsVersionInfoW = unsafe { std::mem::zeroed() };
        info.size = std::mem::size_of::<OsVersionInfoW>() as u32;
        // SAFETY: ntdll fills `info`, whose size field says which struct it is.
        if unsafe { rtl_get_version(&mut info) } != 0 {
            return false;
        }
        info.major > 6 || (info.major == 6 && info.minor >= 2)
    })
}

/// A cloaked window's give-up time: one whose frame never comes still shows by then.
#[derive(Default)]
pub(crate) struct Cloak {
    until: Cell<Option<Instant>>,
}

impl Cloak {
    /// Cloaks the window until `lift`, or `until` at the latest. A no-op on Windows 7, where
    /// `DWMWA_CLOAK` isn't supported.
    pub(crate) fn hold(&self, window: &winit::window::Window, until: Instant) {
        if supports_cloak() && set(window, true) {
            self.until.set(Some(until));
        }
    }

    pub(crate) fn held(&self) -> bool { self.until.get().is_some() }

    /// Moves a held cloak's deadline, as when making the GPU took part of it.
    pub(crate) fn extend(&self, until: Instant) {
        if self.held() { self.until.set(Some(until)); }
    }

    /// When the cloak gives up on a frame.
    pub(crate) fn deadline(&self) -> Option<Instant> { self.until.get() }

    /// Uncloaks: its frame landed, or `now` is past the deadline.
    pub(crate) fn lift(&self, window: &winit::window::Window) {
        if self.until.take().is_some() { set(window, false); }
    }

    pub(crate) fn lift_if_due(&self, window: &winit::window::Window, now: Instant) {
        if self.until.get().is_some_and(|until| until <= now) { self.lift(window); }
    }
}

fn set(window: &winit::window::Window, cloaked: bool) -> bool {
    let Some(hwnd) = super::hwnd(window) else { return false };
    let value = i32::from(cloaked);
    // SAFETY: DWMWA_CLOAK reads one BOOL from `value` for a window this thread owns. Reached
    // only after `supports_cloak` says the OS understands the attribute.
    unsafe { DwmSetWindowAttribute(hwnd, DWMWA_CLOAK as u32, (&raw const value).cast(), 4) >= 0 }
}
