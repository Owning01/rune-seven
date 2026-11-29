//! Envoltorios Win32: captura GDI, inventario de ventanas y síntesis de
//! teclado/ratón. Todas las API usadas existen en Windows 7 SP1.

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr;
use std::thread::sleep;
use std::time::Duration;

use serde::Serialize;
use windows_sys::Win32::Foundation::{BOOL, LPARAM, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BitBlt, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, GetDC, HDC, HBITMAP, HGDIOBJ, RGBQUAD, ReleaseDC, SRCCOPY, SelectObject,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP,
    KEYEVENTF_UNICODE, KEYBDINPUT, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_RIGHTDOWN,
    MOUSEEVENTF_RIGHTUP, MOUSE_EVENT_FLAGS, MOUSEINPUT, SendInput,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetSystemMetrics, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, IsWindowVisible, SetCursorPos, SM_CXSCREEN, SM_CYSCREEN,
};

/// Lado máximo admitido para un DIB. Evita asignaciones desbordadas.
const MAX_DIMENSION: i32 = 16_384;

/// Imagen capturada en RGB, con `width * height * 3` bytes.
#[derive(Debug, Clone)]
pub struct CapturedImage {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

/// Devuelve las dimensiones del escritorio principal.
pub fn screen_size() -> (u32, u32) {
    // SAFETY: GetSystemMetrics solo consulta un índice constante y no modifica estado.
    let width = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    // SAFETY: GetSystemMetrics solo consulta un índice constante y no modifica estado.
    let height = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    (clamp_dimension(width), clamp_dimension(height))
}

fn clamp_dimension(value: i32) -> u32 {
    if value <= 0 {
        0
    } else if value > MAX_DIMENSION {
        MAX_DIMENSION as u32
    } else {
        value as u32
    }
}

/// Mantiene vivos los objetos GDI hasta que la captura termina, incluso en
/// rutas de error. `screen_dc` se obtiene con `GetDC(0)` y se libera con
/// `ReleaseDC(0, ...)`.
struct ScreenGuard {
    screen_dc: HDC,
    mem_dc: HDC,
    bitmap: HBITMAP,
    old_bitmap: HGDIOBJ,
    owns_mem_dc: bool,
    owns_bitmap: bool,
    selected: bool,
}

impl ScreenGuard {
    fn new(screen_dc: HDC) -> Self {
        Self {
            screen_dc,
            mem_dc: ptr::null_mut(),
            bitmap: ptr::null_mut(),
            old_bitmap: ptr::null_mut(),
            owns_mem_dc: false,
            owns_bitmap: false,
            selected: false,
        }
    }
}

impl Drop for ScreenGuard {
    fn drop(&mut self) {
        if self.selected {
            // SAFETY: `old_bitmap` es el objeto que ocupaba `mem_dc` antes de
            // seleccionar nuestro bitmap; solo restauramos si la selección tuvo éxito.
            unsafe { SelectObject(self.mem_dc, self.old_bitmap) };
        }
        if self.owns_bitmap {
            // SAFETY: el bitmap fue creado por CreateDIBSection en esta función y ya
            // no está seleccionado en ningún DC.
            unsafe { DeleteObject(self.bitmap) };
        }
        if self.owns_mem_dc {
            // SAFETY: el DC de memoria fue creado por CreateCompatibleDC aquí.
            unsafe { DeleteDC(self.mem_dc) };
        }
        // SAFETY: `screen_dc` se obtuvo de GetDC(0) en esta llamada y nadie más lo liberó.
        unsafe { ReleaseDC(ptr::null_mut(), self.screen_dc) };
    }
}

/// Captura el escritorio completo con GDI y devuelve píxeles RGB top-down.
pub fn capture_screen() -> Result<CapturedImage, String> {
    let (width, height) = screen_size();
    if width == 0 || height == 0 {
        return Err("resolución de pantalla no disponible".to_string());
    }

    // SAFETY: un HWND nulo pide el DC de toda la pantalla; ScreenGuard lo libera.
    let screen_dc = unsafe { GetDC(ptr::null_mut()) };
    if screen_dc.is_null() {
        return Err("GetDC(0) falló".to_string());
    }
    let mut guard = ScreenGuard::new(screen_dc);

    // SAFETY: `screen_dc` es un HDC válido devuelto por GetDC.
    guard.mem_dc = unsafe { CreateCompatibleDC(screen_dc) };
    if guard.mem_dc.is_null() {
        return Err("CreateCompatibleDC falló".to_string());
    }
    guard.owns_mem_dc = true;

    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            // Altura negativa: DIB top-down, la fila 0 es la fila superior.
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
        bmiColors: [RGBQUAD {
            rgbBlue: 0,
            rgbGreen: 0,
            rgbRed: 0,
            rgbReserved: 0,
        }],
    };
    let mut bits: *mut c_void = ptr::null_mut();
    // SAFETY: `info` describe un DIB 32bpp BI_RGB válido; `bits` recibe el
    // puntero propiedad de GDI y no se entrega ningún handle de sección.
    guard.bitmap = unsafe {
        CreateDIBSection(
            guard.mem_dc,
            &info,
            DIB_RGB_COLORS,
            &mut bits,
            ptr::null_mut(),
            0,
        )
    };
    if guard.bitmap.is_null() || bits.is_null() {
        return Err("CreateDIBSection falló".to_string());
    }
    guard.owns_bitmap = true;

    // SAFETY: el bitmap recién creado no está seleccionado en otro DC y
    // `mem_dc` es propiedad exclusiva de esta función.
    let old = unsafe { SelectObject(guard.mem_dc, guard.bitmap) };
    guard.old_bitmap = old;
    guard.selected = !old.is_null();

    // SAFETY: ambos DC son válidos, el bitmap de destino tiene width*height
    // píxeles y SRCCOPY no lee memoria fuera de la superficie de origen.
    let copied = unsafe {
        BitBlt(
            guard.mem_dc,
            0,
            0,
            width as i32,
            height as i32,
            screen_dc,
            0,
            0,
            SRCCOPY,
        )
    };
    if copied == 0 {
        return Err("BitBlt falló".to_string());
    }

    let pixels = (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| "tamaño de imagen desbordado".to_string())?;
    let bgra_len = pixels
        .checked_mul(4)
        .ok_or_else(|| "tamaño de imagen desbordado".to_string())?;
    // SAFETY: GDI asignó `pixels * 4` bytes legibles en `bits` y el bitmap sigue
    // seleccionado mientras `guard` esté vivo.
    let bgra = unsafe { std::slice::from_raw_parts(bits.cast::<u8>(), bgra_len) };
    let mut rgb = Vec::with_capacity(pixels * 3);
    for pixel in bgra.as_chunks::<4>().0 {
        rgb.push(pixel[2]);
        rgb.push(pixel[1]);
        rgb.push(pixel[0]);
    }
    Ok(CapturedImage {
        width,
        height,
        rgb,
    })
}

/// Ventana visible del escritorio.
#[derive(Debug, Clone, Serialize)]
pub struct WindowInfo {
    pub hwnd: usize,
    pub title: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub pid: u32,
}

/// Enumeración de ventanas visibles. El puntero de `lparam` apunta a un
/// `Vec<WindowInfo>` que permanece vivo durante la llamada sincrónica.
unsafe extern "system" fn enum_window(hwnd: windows_sys::Win32::Foundation::HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: `hwnd` es un handle válido entregado por EnumWindows.
    if unsafe { IsWindowVisible(hwnd) } == 0 {
        return 1;
    }
    let windows = lparam as *mut Vec<WindowInfo>;
    if windows.is_null() {
        return 0;
    }

    let mut title_buffer = [0u16; 512];
    // SAFETY: GetWindowTextLengthW solo consulta el texto de una ventana válida.
    let length = unsafe { GetWindowTextLengthW(hwnd) };
    let copied = if length > 0 {
        let capacity = title_buffer.len() - 1;
        let wanted = (length as usize).min(capacity) as i32;
        // SAFETY: el búfer tiene 512 u16 y `wanted + 1` no excede esa capacidad.
        (unsafe { GetWindowTextW(hwnd, title_buffer.as_mut_ptr(), wanted + 1) }) as usize
    } else {
        0
    };
    let title = String::from_utf16_lossy(&title_buffer[..copied.min(title_buffer.len())]);

    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: `rect` es una estructura en la pila con dirección válida y `hwnd` es válido.
    let has_rect = unsafe { GetWindowRect(hwnd, &mut rect) } != 0;
    let (x, y, w, h) = if has_rect {
        (
            rect.left,
            rect.top,
            rect.right.saturating_sub(rect.left),
            rect.bottom.saturating_sub(rect.top),
        )
    } else {
        (0, 0, 0, 0)
    };

    let mut pid = 0u32;
    // SAFETY: `pid` es un u32 en la pila con dirección válida y `hwnd` es válido.
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };

    // SAFETY: EnumWindows es sincrónica y `lparam` apunta al Vec creado por
    // `list_windows`, que sigue vivo y es accedido por un solo hilo aquí.
    unsafe {
        (*windows).push(WindowInfo {
            hwnd: hwnd as usize,
            title,
            x,
            y,
            w,
            h,
            pid,
        });
    }
    1
}

/// Lista las ventanas visibles del escritorio actual.
pub fn list_windows() -> Result<Vec<WindowInfo>, String> {
    let mut windows: Vec<WindowInfo> = Vec::new();
    let parameter = &mut windows as *mut Vec<WindowInfo> as LPARAM;
    // SAFETY: `parameter` apunta a `windows`, vivo durante toda la llamada; la
    // devolución de 1 en el callback hace que EnumWindows recorra todas las ventanas.
    let ok = unsafe { EnumWindows(Some(enum_window), parameter) };
    if ok == 0 {
        return Err("EnumWindows falló".to_string());
    }
    Ok(windows)
}

/// Botón del ratón para `click`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Right,
}

impl MouseButton {
    fn parse(value: Option<&str>) -> Result<Self, String> {
        match value.unwrap_or("left").to_ascii_lowercase().as_str() {
            "left" => Ok(Self::Left),
            "right" => Ok(Self::Right),
            other => Err(format!("botón desconocido: {other}")),
        }
    }

    fn flags(self) -> (MOUSE_EVENT_FLAGS, MOUSE_EVENT_FLAGS) {
        match self {
            Self::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
            Self::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
        }
    }
}

fn mouse_input(flags: MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn keyboard_input(vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn send_inputs(inputs: &[INPUT]) -> Result<(), String> {
    let count = inputs.len();
    if count == 0 {
        return Ok(());
    }
    // SAFETY: `inputs` contiene `count` estructuras INPUT inicializadas y el
    // tercer argumento es el tamaño real de INPUT en esta arquitectura.
    let sent = unsafe { SendInput(count as u32, inputs.as_ptr(), size_of::<INPUT>() as i32) };
    if sent as usize != count {
        return Err(format!("SendInput envió {sent} de {count} eventos"));
    }
    Ok(())
}

/// Mueve el cursor y pulsa (o pulsa dos veces) el botón indicado.
pub fn click(x: i32, y: i32, button: Option<&str>, double: bool) -> Result<(), String> {
    let button = MouseButton::parse(button)?;
    // SAFETY: SetCursorPos acepta coordenadas de pantalla; un valor fuera de
    // pantalla devuelve 0 y se convierte en error.
    if unsafe { SetCursorPos(x, y) } == 0 {
        return Err(format!("SetCursorPos falló en ({x}, {y})"));
    }
    let (down, up) = button.flags();
    let clicks = if double { 2 } else { 1 };
    for index in 0..clicks {
        if index > 0 {
            sleep(Duration::from_millis(80));
        }
        send_inputs(&[mouse_input(down), mouse_input(up)])?;
    }
    Ok(())
}

/// Escribe texto Unicode mediante eventos `KEYEVENTF_UNICODE`.
///
/// Devuelve el número de unidades UTF-16 enviadas.
pub fn type_text(text: &str) -> Result<usize, String> {
    let units: Vec<u16> = text.encode_utf16().collect();
    for chunk in units.chunks(256) {
        let mut inputs = Vec::with_capacity(chunk.len() * 2);
        for unit in chunk {
            inputs.push(keyboard_input(0, *unit, KEYEVENTF_UNICODE));
            inputs.push(keyboard_input(
                0,
                *unit,
                KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
            ));
        }
        send_inputs(&inputs)?;
    }
    Ok(units.len())
}

/// Pulsa y suelta una tecla por su código virtual (VK).
pub fn press_key(vk: u16) -> Result<(), String> {
    send_inputs(&[
        keyboard_input(vk, 0, 0),
        keyboard_input(vk, 0, KEYEVENTF_KEYUP),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_size_is_usable_on_windows() {
        let (width, height) = screen_size();
        assert!(width > 0, "ancho de pantalla inválido: {width}");
        assert!(height > 0, "alto de pantalla inválido: {height}");
        assert!(width <= MAX_DIMENSION as u32);
        assert!(height <= MAX_DIMENSION as u32);
    }

    #[test]
    fn captures_full_desktop_as_top_down_rgb() {
        let image = match capture_screen() {
            Ok(image) => image,
            Err(error) => {
                eprintln!("captura no disponible en esta sesión: {error}");
                return;
            }
        };
        assert!(image.width > 0 && image.height > 0);
        assert_eq!(
            image.rgb.len(),
            image.width as usize * image.height as usize * 3
        );
    }

    #[test]
    fn lists_visible_windows_with_sane_fields() {
        let windows = list_windows();
        assert!(windows.is_ok(), "{}", windows.err().unwrap_or_default());
        for window in windows.unwrap_or_default() {
            assert!(window.w >= 0 && window.h >= 0);
            assert!(window.hwnd != 0);
        }
    }

    #[test]
    fn parses_mouse_buttons() {
        assert_eq!(MouseButton::parse(None), Ok(MouseButton::Left));
        assert_eq!(MouseButton::parse(Some("right")), Ok(MouseButton::Right));
        assert_eq!(MouseButton::parse(Some("RIGHT")), Ok(MouseButton::Right));
        assert!(MouseButton::parse(Some("middle")).is_err());
    }
}
