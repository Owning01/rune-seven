//! The app's Dock icon from image bytes, so an app needs no AppKit glue of its own.

#[cfg(any(target_os = "macos", target_os = "windows"))]
use std::sync::Mutex;
#[cfg(target_os = "macos")]
use std::sync::atomic::{AtomicBool, Ordering};

/// The icon waiting for the main thread, newest wins.
#[cfg(target_os = "macos")]
static PENDING: Mutex<Option<Vec<u8>>> = Mutex::new(None);
/// Windows: the decoded RGBA icon waiting for the next window, newest wins.
#[cfg(target_os = "windows")]
static PENDING_WIN: Mutex<Option<(Vec<u8>, u32, u32)>> = Mutex::new(None);
/// The event loop has started, so AppKit is ours to call.
#[cfg(target_os = "macos")]
static LAUNCHED: AtomicBool = AtomicBool::new(false);

/// Shows `bytes` as the app icon while it runs. macOS: an `.icns`, PNG, TIFF or anything else
/// `NSImage` reads becomes the Dock and app-switcher icon in place of the bundle's. Windows: a
/// PNG or JPEG becomes each window's icon, in place of the one embedded in the `.exe` by
/// `rune-win7-build`. Call from any thread before `run`: Rune applies it when the window opens.
/// A headless run sets nothing. Fails when the bytes aren't an image. Does nothing elsewhere.
/// (`AppHandle::set_dock_icon` shows or hides the Dock icon instead.)
pub fn set_app_icon(bytes: impl Into<Vec<u8>>) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let bytes = bytes.into();
        if decode(&bytes).is_none() { return Err("set_app_icon: the bytes aren't an image AppKit reads".into()); }
        *PENDING.lock().unwrap_or_else(|e| e.into_inner()) = Some(bytes);
        if LAUNCHED.load(Ordering::Acquire) { crate::platform::main_queue::on_main(apply); }
    }
    #[cfg(target_os = "windows")]
    {
        let bytes = bytes.into();
        let image = image::load_from_memory(&bytes).map_err(|e| format!("set_app_icon: {e}"))?.into_rgba8();
        let (w, h) = (image.width(), image.height());
        *PENDING_WIN.lock().unwrap_or_else(|e| e.into_inner()) = Some((image.into_raw(), w, h));
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let _ = bytes;
    Ok(())
}

/// Applies the icon [`set_app_icon`] set to a window Rune is creating. Without a call, Windows
/// uses the icon embedded in the executable, and this is a no-op. The pending icon stays for
/// later windows; a bad size or an unsuitable image leaves the current icon in place.
#[cfg(target_os = "windows")]
pub(crate) fn apply_window_icon(window: &winit::window::Window) {
    let icon = PENDING_WIN.lock().unwrap_or_else(|e| e.into_inner()).as_ref().cloned();
    let Some((rgba, w, h)) = icon else { return };
    let Ok(icon) = winit::window::Icon::from_rgba(rgba, w, h) else { return };
    window.set_window_icon(Some(icon));
}

/// The event loop exists: sets an icon asked for before `run` once the main queue drains, which
/// is after AppKit finishes launching (it would show the bundle's icon over an earlier one).
#[cfg(target_os = "macos")]
pub(crate) fn launched() {
    LAUNCHED.store(true, Ordering::Release);
    crate::platform::main_queue::on_main(apply);
}

#[cfg(target_os = "macos")]
fn decode(bytes: &[u8]) -> Option<objc2::rc::Retained<objc2_app_kit::NSImage>> {
    use objc2::ClassType;
    use objc2_app_kit::NSImage;
    use objc2_foundation::NSData;
    // NSImage may be created and read on any thread; it's nil for data it can't read.
    let image = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(bytes))?;
    // An image with no readable representation has no size.
    // SAFETY: a plain getter on an image this thread owns.
    let size = unsafe { image.size() };
    (size.width > 0.0 && size.height > 0.0).then_some(image)
}

#[cfg(target_os = "macos")]
fn apply() {
    let Some(mtm) = objc2_foundation::MainThreadMarker::new() else { return };
    let Some(bytes) = PENDING.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
    let Some(image) = decode(&bytes) else { return };
    let app = objc2_app_kit::NSApplication::sharedApplication(mtm);
    // SAFETY: on the main thread, with an image AppKit decoded.
    unsafe { app.setApplicationIconImage(Some(&image)) };
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    fn png() -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(16, 16, image::Rgba([40, 120, 220, 255])).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn an_icon_must_be_an_image_and_waits_for_launch() {
        assert!(set_app_icon(b"not an image".to_vec()).is_err());
        assert!(set_app_icon(png()).is_ok());
        // Without an event loop nothing touches NSApplication, so a headless run stays windowless.
        assert!(!LAUNCHED.load(Ordering::Acquire));
        assert!(PENDING.lock().unwrap().is_some());
    }
}

#[cfg(all(test, target_os = "windows"))]
mod win_tests {
    use super::*;

    fn png() -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(16, 16, image::Rgba([40, 120, 220, 255])).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn an_icon_must_be_an_image_and_waits_for_a_window() {
        assert!(set_app_icon(b"not an image".to_vec()).is_err());
        assert!(set_app_icon(png()).is_ok());
        let icon = PENDING_WIN.lock().unwrap().as_ref().cloned().unwrap();
        assert_eq!((icon.1, icon.2), (16, 16));
        assert_eq!(icon.0.len(), 16 * 16 * 4);
    }
}
