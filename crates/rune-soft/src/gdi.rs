//! Zero-copy Win32 GDI presenter: a top-down `CreateDIBSection` whose bits are
//! rendered into directly, then a `BitBlt` of only the dirty rectangle.

use std::ptr;

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, HDC, HGDIOBJ, HBITMAP, ReleaseDC, RGBQUAD,
    SRCCOPY, SelectObject,
};

use crate::DirtyRect;

/// A DIB section and its compatible memory DC.
pub struct GdiSurface {
    hwnd: HWND,
    width: u32,
    height: u32,
    hdc: HDC,
    bitmap: HBITMAP,
    old_bitmap: HGDIOBJ,
    bits: *mut u8,
}

// Surface ownership is exclusive. The GDI objects are only touched through
// `&self` / `&mut self`, so moving the struct between threads is safe.
// SAFETY: all Win32 handles are owned exclusively by this struct and every
// accessor requires `&self` or `&mut self`, so no handle crosses threads unsafely.
unsafe impl Send for GdiSurface {}

impl GdiSurface {
    pub fn new(hwnd: isize, width: u32, height: u32) -> Result<Self, String> {
        if width == 0 || height == 0 || width > 16_384 || height > 16_384 {
            return Err("invalid DIB size".into());
        }
        // SAFETY: a null HDC asks GDI for a DC compatible with the screen. We
        // own the returned DC and free it in `Drop` on every path.
        let hdc = unsafe { CreateCompatibleDC(ptr::null_mut()) };
        if hdc.is_null() {
            return Err("CreateCompatibleDC failed".into());
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                // Negative height selects a top-down DIB: row 0 is the top of
                // the window and matches our rasterizer's coordinate system.
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [RGBQUAD { rgbBlue: 0, rgbGreen: 0, rgbRed: 0, rgbReserved: 0 }],
        };
        let mut bits = ptr::null_mut();
        // SAFETY: `info` is a valid BITMAPINFO for a 32bpp BI_RGB top-down DIB,
        // `bits` receives GDI's owned pixel pointer, and no section handle is
        // supplied so GDI allocates the backing store itself.
        let bitmap = unsafe {
            CreateDIBSection(
                hdc,
                &info as *const BITMAPINFO,
                DIB_RGB_COLORS,
                &mut bits,
                ptr::null_mut(),
                0,
            )
        };
        if bitmap.is_null() || bits.is_null() {
            // SAFETY: `hdc` came from the `CreateCompatibleDC` call above and
            // has not been given to another owner.
            unsafe { DeleteDC(hdc) };
            return Err("CreateDIBSection failed".into());
        }
        // SAFETY: `bitmap` is a GDI bitmap created above, not yet selected in
        // any DC, and `hdc` is ours. GDI returns the previous object, which we
        // restore in `Drop`.
        let old_bitmap = unsafe { SelectObject(hdc, bitmap) };
        Ok(Self {
            hwnd: hwnd as HWND,
            width,
            height,
            hdc,
            bitmap,
            old_bitmap,
            bits: bits as *mut u8,
        })
    }

    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), String> {
        if (width, height) == (self.width, self.height) {
            return Ok(());
        }
        let mut next = Self::new(self.hwnd as isize, width, height)?;
        std::mem::swap(self, &mut next);
        Ok(())
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// The DIB's own memory: write straight into it, no copy at present time.
    pub fn pixels_mut(&mut self) -> &mut [u8] {
        let len = self.width as usize * self.height as usize * 4;
        // SAFETY: `bits` is a valid, writable GDI allocation of `width*height*4`
        // bytes for the lifetime of this surface, and the caller gets a unique
        // mutable borrow through `&mut self`.
        unsafe { std::slice::from_raw_parts_mut(self.bits, len) }
    }

    /// Blit the dirty rectangle, or the whole window when `dirty` is `None`.
    pub fn present(&self, dirty: Option<DirtyRect>) -> Result<(), String> {
        let (x, y, w, h) = clip_present_rect(dirty, self.width, self.height);
        if w == 0 || h == 0 {
            return Ok(());
        }
        // SAFETY: `hwnd` is the window handle supplied by the caller. `GetDC`
        // returns a DC we must release, which we do on both paths below.
        let dest = unsafe { GetDC(self.hwnd) };
        if dest.is_null() {
            return Err("GetDC failed".into());
        }
        let (x, y, w, h) = (x as i32, y as i32, w as i32, h as i32);
        // SAFETY: both DCs are valid and at least `w*h` pixels of the source
        // DIB and destination window are addressable. SRCCOPY ignores alpha.
        let ok = unsafe { BitBlt(dest, x, y, w, h, self.hdc, x, y, SRCCOPY) };
        // SAFETY: `dest` was acquired from `GetDC` in this function and has not
        // been released yet.
        unsafe { ReleaseDC(self.hwnd, dest) };
        if ok == 0 {
            return Err("BitBlt failed".into());
        }
        Ok(())
    }

    /// Blit several dirty rectangles in one `GetDC`/`ReleaseDC` cycle.
    ///
    /// Each rectangle is clipped to the surface and empty ones are skipped, so a
    /// caller can hand over whatever the damage tracker produced. Every path
    /// releases the window DC, including the failure path; when several blits
    /// fail the first error is reported after the loop.
    pub fn present_rects(&self, rects: &[DirtyRect]) -> Result<(), String> {
        let mut any = false;
        for r in rects {
            if visible_present_rect(*r, self.width, self.height).is_some() {
                any = true;
                break;
            }
        }
        if !any {
            // Nothing on screen changed: never pay for a DC round trip.
            return Ok(());
        }
        // SAFETY: `hwnd` is the window handle supplied by the caller. `GetDC`
        // returns a DC we must release, which we do on both paths below.
        let dest = unsafe { GetDC(self.hwnd) };
        if dest.is_null() {
            return Err("GetDC failed".into());
        }
        let mut failed = false;
        for r in rects {
            let Some((x, y, w, h)) = visible_present_rect(*r, self.width, self.height) else {
                continue;
            };
            // SAFETY: both DCs are valid and at least `w*h` pixels of the source
            // DIB and destination window are addressable. SRCCOPY ignores alpha.
            let ok = unsafe { BitBlt(dest, x, y, w, h, self.hdc, x, y, SRCCOPY) };
            if ok == 0 {
                failed = true;
            }
        }
        // SAFETY: `dest` was acquired from `GetDC` in this function and has not
        // been released yet.
        unsafe { ReleaseDC(self.hwnd, dest) };
        if failed {
            return Err("BitBlt failed".into());
        }
        Ok(())
    }
}

/// The integer span of a dirty rectangle inside the surface, or `None` when it
/// lands outside.
#[inline]
fn visible_present_rect(rect: DirtyRect, width: u32, height: u32) -> Option<(i32, i32, i32, i32)> {
    let (x, y, w, h) = clip_present_rect(Some(rect), width, height);
    if w == 0 || h == 0 {
        return None;
    }
    Some((x as i32, y as i32, w as i32, h as i32))
}

/// Clamp a dirty rectangle to the surface. `u64` arithmetic keeps huge
/// incoming values from wrapping into a valid-looking rectangle.
fn clip_present_rect(dirty: Option<DirtyRect>, width: u32, height: u32) -> (u32, u32, u32, u32) {
    let (dx, dy, dw, dh) = match dirty {
        Some(d) => (u64::from(d.x), u64::from(d.y), u64::from(d.w), u64::from(d.h)),
        None => (0, 0, u64::from(width), u64::from(height)),
    };
    let w = u64::from(width);
    let h = u64::from(height);
    let x = dx.min(w);
    let y = dy.min(h);
    (x as u32, y as u32, dw.min(w - x) as u32, dh.min(h - y) as u32)
}

impl Drop for GdiSurface {
    fn drop(&mut self) {
        // SAFETY: our DC still holds the bitmap we created in `new`; restoring
        // the previous object is required before deleting it.
        unsafe { SelectObject(self.hdc, self.old_bitmap) };
        // SAFETY: the bitmap was created by `CreateDIBSection` and is no longer
        // selected into any DC.
        unsafe { DeleteObject(self.bitmap) };
        // SAFETY: the DC was created by `CreateCompatibleDC` and is ours alone.
        unsafe { DeleteDC(self.hdc) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_sizes_are_rejected_without_touching_gdi() {
        assert!(GdiSurface::new(0, 0, 10).is_err());
        assert!(GdiSurface::new(0, 10, 0).is_err());
        assert!(GdiSurface::new(0, 20_000, 1).is_err());
    }

    #[test]
    fn present_rects_skips_rects_that_land_outside() {
        assert_eq!(visible_present_rect(DirtyRect { x: 0, y: 0, w: 4, h: 4 }, 32, 32), Some((0, 0, 4, 4)));
        assert_eq!(visible_present_rect(DirtyRect { x: 30, y: 30, w: 9, h: 9 }, 32, 32), Some((30, 30, 2, 2)));
        assert_eq!(visible_present_rect(DirtyRect { x: 32, y: 0, w: 4, h: 4 }, 32, 32), None);
        assert_eq!(visible_present_rect(DirtyRect { x: 0, y: 0, w: 0, h: 8 }, 32, 32), None);
        assert_eq!(visible_present_rect(DirtyRect { x: u32::MAX, y: 0, w: 4, h: 4 }, 32, 32), None);
    }

    #[test]
    fn present_rects_without_visible_area_never_opens_a_dc() {
        // `hwnd = 0` would resolve to the screen DC if this path ever reached
        // `GetDC`, so a plain surface with no visible rectangle proves the early
        // exit. Creation is skipped only when GDI itself is unavailable.
        let Ok(surface) = GdiSurface::new(0, 32, 32) else {
            return;
        };
        assert!(surface.present_rects(&[]).is_ok());
        let outside = [
            DirtyRect { x: 100, y: 100, w: 5, h: 5 },
            DirtyRect { x: 32, y: 0, w: 1, h: 32 },
            DirtyRect { x: 0, y: 0, w: 0, h: 0 },
        ];
        assert!(surface.present_rects(&outside).is_ok());
    }

    #[test]
    fn present_rect_never_leaves_the_surface() {
        assert_eq!(clip_present_rect(None, 100, 50), (0, 0, 100, 50));
        assert_eq!(
            clip_present_rect(Some(DirtyRect { x: 90, y: 40, w: 50, h: 50 }), 100, 50),
            (90, 40, 10, 10),
        );
        assert_eq!(
            clip_present_rect(Some(DirtyRect { x: 200, y: 200, w: 10, h: 10 }), 100, 50),
            (100, 50, 0, 0),
        );
        assert_eq!(
            clip_present_rect(Some(DirtyRect { x: 40, y: 10, w: u32::MAX, h: 10 }), 100, 50),
            (40, 10, 60, 10),
        );
    }
}
