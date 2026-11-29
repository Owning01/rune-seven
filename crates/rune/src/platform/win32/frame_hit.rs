//! Resize borders and the system menu for frameless windows.
//!
//! A borderless winit window still has `WS_THICKFRAME`, but its client area covers the whole
//! window, so `DefWindowProc` answers `HTCLIENT` everywhere and Windows never offers its resize
//! handles. Return the non-client hit codes for an edge band ourselves: the system then runs
//! its native resize loop, with the right cursor and aero snap.
//!
//! Its title bar is content too, so Windows neither sees the right click that opens the system
//! menu nor the `Alt+Space` that asks for it: this subclass shows the window's own menu
//! (`GetSystemMenu` + `TrackPopupMenu`), with Restore, Size and Maximize enabled for the state
//! the window is in, and runs the pick as `WM_SYSCOMMAND`, as a framed window would.

use std::cell::RefCell;
use std::collections::HashMap;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    ClientToScreen, GetMonitorInfoW, MonitorFromWindow, MONITOR_DEFAULTTONEAREST, MONITORINFO, ScreenToClient,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_MENU, VK_SPACE};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnableMenuItem, GWL_STYLE, GetClientRect, GetSystemMenu, GetWindowLongPtrW, HTBOTTOM, HTBOTTOMLEFT,
    HTBOTTOMRIGHT, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, IsZoomed, MF_BYCOMMAND, MF_ENABLED, MF_GRAYED,
    MINMAXINFO, PostMessageW, SC_KEYMENU, SC_MAXIMIZE, SC_MINIMIZE, SC_RESTORE, SC_SIZE, SetForegroundWindow,
    SetWindowLongPtrW, SetWindowPos, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WM_GETMINMAXINFO, WM_NCHITTEST, WM_NULL,
    WM_SYSCOMMAND, WM_SYSKEYDOWN, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_SYSMENU,
};

const SUBCLASS_ID: usize = 0x5255_4e46; // "RUNF"

/// The grab band, in physical pixels, of one frameless window, and whether it resizes: a window
/// that can't still offers its system menu, with the size items grayed out.
struct Border {
    width: i32,
    resizable: bool,
}

thread_local! {
    static BORDERS: RefCell<HashMap<isize, Border>> = RefCell::new(HashMap::new());
}

unsafe extern "system" fn subclass(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    // `Alt+Space` is the system menu. winit takes the key down before `DefWindowProc` turns it
    // into `WM_SYSCOMMAND SC_KEYMENU`, so open the menu here; a command Windows sends itself is
    // taken before it means something else.
    if message == WM_SYSKEYDOWN && wparam == VK_SPACE as WPARAM && alt_down() && known(hwnd) {
        show_menu(hwnd, POINT { x: 0, y: 0 });
        return 0;
    }
    if message == WM_SYSCOMMAND && (wparam & 0xFFF0) as u32 == SC_KEYMENU && (lparam as u16) == VK_SPACE {
        show_menu(hwnd, POINT { x: 0, y: 0 });
        return 0;
    }
    if message == WM_NCHITTEST {
        if let Some(code) = hit(hwnd, lparam) {
            return code as LRESULT;
        }
    }
    if message == WM_GETMINMAXINFO {
        // Let winit fill the minimum and maximum tracking sizes first; only the maximized
        // position and size are ours to set.
        let result = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
        if lparam != 0 {
            // SAFETY: Windows passes a writable MINMAXINFO for WM_GETMINMAXINFO.
            let mmi = unsafe { &mut *(lparam as *mut MINMAXINFO) };
            // SAFETY: Win32 call on a live window owned by this thread.
            let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
            if !monitor.is_null() {
                let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..unsafe { std::mem::zeroed() } };
                // SAFETY: `monitor` is non-null and `info.cbSize` is set.
                if unsafe { GetMonitorInfoW(monitor, &mut info) } != 0 {
                    mmi.ptMaxPosition = POINT { x: info.rcWork.left, y: info.rcWork.top };
                    mmi.ptMaxSize = POINT {
                        x: info.rcWork.right - info.rcWork.left,
                        y: info.rcWork.bottom - info.rcWork.top,
                    };
                }
            }
        }
        return result;
    }
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

fn hit(hwnd: HWND, lparam: LPARAM) -> Option<u32> {
    // Maximised windows have no edges to drag.
    if unsafe { IsZoomed(hwnd) } != 0 {
        return None;
    }
    let width = BORDERS.with(|borders| borders.borrow().get(&(hwnd as isize)).map(|b| b.width))?;
    if width <= 0 {
        return None;
    }
    let mut point = POINT { x: lparam as i16 as i32, y: (lparam >> 16) as i16 as i32 };
    unsafe { ScreenToClient(hwnd, &mut point) };
    let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    if unsafe { GetClientRect(hwnd, &mut rect) } == 0 {
        return None;
    }
    let left = point.x < width;
    let right = point.x >= rect.right - width;
    let top = point.y < width;
    let bottom = point.y >= rect.bottom - width;
    Some(match (left, right, top, bottom) {
        (true, _, true, _) => HTTOPLEFT,
        (_, true, true, _) => HTTOPRIGHT,
        (true, _, _, true) => HTBOTTOMLEFT,
        (_, true, _, true) => HTBOTTOMRIGHT,
        (true, _, _, _) => HTLEFT,
        (_, true, _, _) => HTRIGHT,
        (_, _, true, _) => HTTOP,
        (_, _, _, true) => HTBOTTOM,
        _ => return None,
    })
}

/// Keeps the system menu and the minimize/maximize styles on a frameless, opaque window.
/// Windows 7's classic theme draws no buttons in a frameless title bar, but the taskbar,
/// Win+Arrow, `set_minimized` and `set_maximized` need these styles. Transparent overlays opt
/// out: they are tools, not app windows.
pub(crate) fn configure_styles(window: &winit::window::Window, borderless: bool, transparent: bool, resizable: bool) {
    if !borderless || transparent { return; }
    let Some(hwnd) = hwnd(window) else { return };
    let wanted = (WS_SYSMENU | WS_MINIMIZEBOX | if resizable { WS_MAXIMIZEBOX } else { 0 }) as isize;
    // SAFETY: a live window owned by this thread; the style change is followed by a frame
    // update so Windows recalculates its non-client area.
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        if style & wanted != wanted {
            SetWindowLongPtrW(hwnd, GWL_STYLE, style | wanted);
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                0, 0, 0, 0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }
}

/// Gives a borderless window the resize band Windows would draw for a framed one, and its
/// system menu on a right click over the drag region or `Alt+Space`. `scale` is the window's
/// scale factor; the band is eight points wide. A window that can't resize gets no band but
/// keeps the menu, with Size and Maximize grayed out.
pub(crate) fn install(window: &winit::window::Window, borderless: bool, resizable: bool, transparent: bool, scale: f32) {
    if !borderless || transparent {
        return;
    }
    let Some(hwnd) = hwnd(window) else { return };
    let width = if resizable { (8.0 * scale).round().max(4.0) as i32 } else { 0 };
    BORDERS.with(|borders| borders.borrow_mut().insert(hwnd as isize, Border { width, resizable }));
    // SAFETY: a live window owned by this thread; the callback outlives it until `remove`.
    unsafe { SetWindowSubclass(hwnd, Some(subclass), SUBCLASS_ID, 0) };
}

/// Shows a borderless window's system menu at `at`, a point in its content in window points
/// (where the right press landed), or at its top-left corner. Does nothing on a window with no
/// system menu.
pub(crate) fn show_system_menu(window: &winit::window::Window, at: Option<(f32, f32)>) {
    let Some(hwnd) = hwnd(window) else { return };
    let scale = window.scale_factor() as f32;
    let at = at.map_or(POINT { x: 0, y: 0 }, |(x, y)| POINT { x: (x * scale) as i32, y: (y * scale) as i32 });
    show_menu(hwnd, at);
}

/// Whether this window has a band, so it is one of ours.
fn known(hwnd: HWND) -> bool {
    BORDERS.with(|borders| borders.borrow().contains_key(&(hwnd as isize)))
}

/// Whether Alt is held, in the message being handled.
fn alt_down() -> bool {
    // SAFETY: reads this thread's key state; no pointers involved.
    let state = unsafe { GetKeyState(i32::from(VK_MENU)) };
    state < 0
}

/// Shows `hwnd`'s system menu at `at`, a point in its content in physical pixels, with Restore,
/// Size, Maximize and Minimize enabled or grayed out for the state and styles the window has now,
/// and runs the command picked as `WM_SYSCOMMAND`, as its own frame's menu would.
fn show_menu(hwnd: HWND, at: POINT) {
    // SAFETY: Win32 calls on a live window owned by this thread, from its window procedure.
    unsafe {
        // Windows keeps the items grayed out from the last time: start from its own copy.
        GetSystemMenu(hwnd, 1);
        let menu = GetSystemMenu(hwnd, 0);
        if menu.is_null() {
            return;
        }
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let zoomed = IsZoomed(hwnd) != 0;
        let resizable = BORDERS.with(|borders| borders.borrow().get(&(hwnd as isize)).is_some_and(|b| b.resizable));
        let enable = |command: u32, enabled: bool| {
            EnableMenuItem(menu, command, MF_BYCOMMAND | if enabled { MF_ENABLED } else { MF_GRAYED });
        };
        enable(SC_RESTORE, zoomed);
        enable(SC_SIZE, !zoomed && resizable);
        enable(SC_MAXIMIZE, !zoomed && resizable && style & WS_MAXIMIZEBOX != 0);
        enable(SC_MINIMIZE, style & WS_MINIMIZEBOX != 0);
        let mut at = at;
        if ClientToScreen(hwnd, &mut at) == 0 {
            return;
        }
        // Without the foreground the menu stays open until the user clicks a second time.
        SetForegroundWindow(hwnd);
        let picked = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            at.x,
            at.y,
            0,
            hwnd,
            std::ptr::null(),
        );
        PostMessageW(hwnd, WM_NULL, 0, 0);
        if picked != 0 {
            PostMessageW(hwnd, WM_SYSCOMMAND, picked as usize, 0);
        }
    }
}

/// Removes the resize band before the window is destroyed.
pub(crate) fn remove(window: &winit::window::Window) {
    let Some(hwnd) = hwnd(window) else { return };
    BORDERS.with(|borders| borders.borrow_mut().remove(&(hwnd as isize)));
    // SAFETY: the window is still alive; removing an absent subclass is harmless.
    unsafe { RemoveWindowSubclass(hwnd, Some(subclass), SUBCLASS_ID) };
}

fn hwnd(window: &winit::window::Window) -> Option<HWND> {
    let RawWindowHandle::Win32(h) = window.window_handle().ok()?.as_raw() else { return None };
    Some(h.hwnd.get() as HWND)
}
