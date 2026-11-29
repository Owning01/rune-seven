//! Characters that arrive with no key behind them.
//!
//! `SendInput` with `KEYEVENTF_UNICODE` — the on-screen keyboard, speech recognition, an
//! automation tool — types by posting `WM_KEYDOWN` with `VK_PACKET` and then one `WM_CHAR` per
//! UTF-16 code unit. `VK_PACKET` has no virtual key of its own, so `ToUnicode` gives back
//! nothing, and winit reports only the text that path builds: the app typed nothing while the
//! same input wrote "Prueba 123" into Notepad, which reads `WM_CHAR` itself.
//!
//! This subclass takes those character messages off the queue before winit's window procedure
//! sees them, and the host hands them to the runtime as an IME commit, so focus, secure fields
//! and the caret are the IME path's own. Real typing is never touched: its `WM_CHAR` carries the
//! keyboard's scan code in bits 16..23 of `lParam`, and only packet input leaves that field
//! zero. winit needs those messages to finish the `KeyboardInput` event whose key is still down.
//!
//! `WM_UNICHAR` carries a whole code point instead of a UTF-16 unit. Windows 7 posts none for
//! packet input and nothing here depends on it; where it does come, its code point goes into the
//! same UTF-16 buffer.

use std::cell::RefCell;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{RDW_INTERNALPAINT, RedrawWindow};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{WM_CHAR, WM_NCDESTROY, WM_UNICHAR};

const SUBCLASS_ID: usize = 0x5255_4e50; // "RUNP"

thread_local! {
    /// The UTF-16 units taken since the host last drained them, in arrival order.
    static PENDING: RefCell<Vec<u16>> = const { RefCell::new(Vec::new()) };
    /// The windows of this thread that carry the subclass, so `remove` only ever takes back its
    /// own callback and its own id.
    static INSTALLED: RefCell<Vec<isize>> = const { RefCell::new(Vec::new()) };
}

/// Claims `window`'s packet text from here on, once per window. A window already claimed is left
/// as it is.
pub(crate) fn install(window: &winit::window::Window) {
    let Some(hwnd) = super::hwnd(window) else { return };
    INSTALLED.with(|windows| {
        let mut windows = windows.borrow_mut();
        if windows.contains(&(hwnd as isize)) {
            return;
        }
        // SAFETY: the window is alive on this thread, and this module takes the callback back in
        // `remove` or `WM_NCDESTROY` before the window is destroyed.
        if unsafe { SetWindowSubclass(hwnd, Some(subclass), SUBCLASS_ID, 0) } != 0 {
            windows.push(hwnd as isize);
        }
    });
}

/// Gives `window`'s character messages back to winit before the window goes, and does nothing
/// when this module never claimed it.
pub(crate) fn remove(window: &winit::window::Window) {
    let Some(hwnd) = super::hwnd(window) else { return };
    let claimed = INSTALLED.with(|windows| {
        let mut windows = windows.borrow_mut();
        match windows.iter().position(|&w| w == hwnd as isize) {
            Some(at) => {
                windows.swap_remove(at);
                true
            }
            None => false,
        }
    });
    if !claimed {
        return;
    }
    // SAFETY: this thread set this callback and id on the live window in `install`.
    unsafe { RemoveWindowSubclass(hwnd, Some(subclass), SUBCLASS_ID) };
}

unsafe extern "system" fn subclass(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    // Windows destroys the window with the callback still on it: forget it here too, so a late
    // `remove` is a no-op rather than a call on a handle that may be reused.
    if message == WM_NCDESTROY {
        INSTALLED.with(|windows| windows.borrow_mut().retain(|&w| w != hwnd as isize));
    }
    if let Some(result) = take(message, wparam, lparam) {
        // A character with no key behind it has no other event to ride on: the paint this asks
        // for is when the host drains the buffer and draws the text. Same call winit's
        // `request_redraw` makes.
        // SAFETY: a Win32 call on a live window owned by this thread.
        unsafe { RedrawWindow(hwnd, std::ptr::null(), std::ptr::null_mut(), RDW_INTERNALPAINT) };
        return result;
    }
    // SAFETY: forwards to the next window procedure.
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

/// The subclass's whole decision: `Some(0)` takes a character message that carries packet text,
/// `None` leaves every other message — typed characters included — to winit.
fn take(message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    if !packet_character(message, lparam) {
        return None;
    }
    if message == WM_UNICHAR {
        // A code point, not a unit: it joins the buffer as the one or two units UTF-16 gives it.
        let mut units = [0u16; 2];
        let len = char::from_u32(wparam as u32).map(|c| c.encode_utf16(&mut units).len())?;
        PENDING.with(|pending| pending.borrow_mut().extend_from_slice(&units[..len]));
    } else {
        PENDING.with(|pending| pending.borrow_mut().push(wparam as u16));
    }
    Some(0)
}

/// Whether this message is a character no key on this keyboard produced. `lParam` bits 16..23 are
/// the scan code of the key that was pressed: a real key always reports one, and `VK_PACKET` —
/// above all `SendInput` with `KEYEVENTF_UNICODE` — leaves it zero.
fn packet_character(message: u32, lparam: LPARAM) -> bool {
    matches!(message, WM_CHAR | WM_UNICHAR) && scan_code(lparam) == 0
}

/// The keyboard scan code in a key message's `lParam`, bits 16..23.
fn scan_code(lparam: LPARAM) -> u8 {
    ((lparam >> 16) & 0xFF) as u8
}

/// What the subclass took since the last frame, as text; `None` when it took nothing. A
/// character outside the BMP arrives as two units and is joined here. A unit whose partner never
/// came is dropped rather than drawn as a replacement glyph, and the rest of the text survives.
pub(crate) fn take_pending() -> Option<String> {
    PENDING.with(|pending| {
        let units = std::mem::take(&mut *pending.borrow_mut());
        let text: String = char::decode_utf16(units).filter_map(Result::ok).collect();
        (!text.is_empty()).then_some(text)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `WM_CHAR` `lParam` for one press of a key whose scan code is `scan`.
    fn char_lparam(scan: i32) -> LPARAM {
        ((scan as isize) << 16) | 1
    }

    #[test]
    fn packet_text_takes_characters_whose_scancode_is_zero() {
        take_pending();
        assert_eq!(take(WM_CHAR, 'h' as WPARAM, char_lparam(0)), Some(0));
        assert_eq!(take(WM_CHAR, 'i' as WPARAM, char_lparam(0)), Some(0));
        assert_eq!(take_pending().as_deref(), Some("hi"));
    }

    #[test]
    fn a_typed_character_with_a_real_scancode_is_left_for_winit() {
        take_pending();
        // 'h' on a US keyboard: scan code 0x23.
        assert_eq!(take(WM_CHAR, 'h' as WPARAM, char_lparam(0x23)), None);
        assert_eq!(take_pending(), None, "a typed character must stay in winit's hands");
        // The extended flag (bit 24) rides along with a real scan code and changes nothing.
        assert_eq!(take(WM_CHAR, 'h' as WPARAM, char_lparam(0xE0) | (1 << 24)), None);
        assert_eq!(take(WM_CHAR, '\r' as WPARAM, char_lparam(0x1C)), None);
        assert_eq!(take_pending(), None);
    }

    #[test]
    fn messages_that_are_not_characters_are_left_alone() {
        take_pending();
        // A key down is not a character even when nothing gave it a scan code.
        assert_eq!(take(0x0100, 'h' as WPARAM, char_lparam(0)), None);
        assert_eq!(take(WM_UNICHAR, 'A' as WPARAM, char_lparam(0x1E)), None);
        assert_eq!(take_pending(), None);
    }

    #[test]
    fn packet_text_joins_a_surrogate_pair_and_drops_a_lone_unit() {
        take_pending();
        // U+1F600 arrives as a high and a low surrogate, each its own `WM_CHAR`, and both are
        // taken before the paint that drains them.
        assert_eq!(take(WM_CHAR, 0xD83D, char_lparam(0)), Some(0));
        assert_eq!(take(WM_CHAR, 0xDE00, char_lparam(0)), Some(0));
        assert_eq!(take_pending().as_deref(), Some("\u{1F600}"));
        // A lone surrogate has no partner: it is dropped, without losing the text around it.
        assert_eq!(take(WM_CHAR, 0xDE00, char_lparam(0)), Some(0));
        assert_eq!(take(WM_CHAR, 'a' as WPARAM, char_lparam(0)), Some(0));
        assert_eq!(take_pending().as_deref(), Some("a"));
    }

    #[test]
    fn a_unichar_code_point_becomes_utf16() {
        take_pending();
        assert_eq!(take(WM_UNICHAR, 'A' as WPARAM, char_lparam(0)), Some(0));
        assert_eq!(take(WM_UNICHAR, 0x1F600, char_lparam(0)), Some(0));
        assert_eq!(take_pending().as_deref(), Some("A\u{1F600}"));
    }
}
