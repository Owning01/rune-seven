//! Abre una ventana Win32 y la pinta con D3D11: prueba de humo del pintor sin el motor.
//!
//! `cargo run -p rune-soft --example d3d11_clear --features d3d11`
//!
//! Cierra sola despues de `FRAMES` frames e informa la GPU y el resultado. En una maquina sin
//! GPU reporta la caida a CPU en vez de fallar.

use std::time::Instant;

use rune_soft::d3d11::{decide, BackendChoice, D3d11Surface};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, MSG, PM_REMOVE,
    PeekMessageW, PostQuitMessage, RegisterClassW, CW_USEDEFAULT, WM_DESTROY,
    WM_QUIT, WNDCLASSW, WINDOW_EX_STYLE, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
};

const FRAMES: usize = 120;

unsafe extern "system" fn wndproc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if message == WM_DESTROY {
        // SAFETY: posts the quit message to this thread's queue.
        unsafe { PostQuitMessage(0) };
        return LRESULT(0);
    }
    // SAFETY: the default handler owns every other message.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

fn main() {
    // SAFETY: a single-threaded Win32 program registering its own class and window.
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else {
            eprintln!("GetModuleHandleW fallo");
            return;
        };
        let class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: module.into(),
            lpszClassName: w!("rune-d3d11-clear"),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            eprintln!("RegisterClassW fallo");
            return;
        }
        let window = match CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("rune-d3d11-clear"),
            w!("rune-soft · D3D11"),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            900,
            620,
            None,
            None,
            Some(module.into()),
            None,
        ) {
            Ok(window) => window,
            Err(error) => {
                eprintln!("CreateWindowExW fallo: {error}");
                return;
            }
        };

        let painter = decide(BackendChoice::Auto);
        println!("{}", painter.summary());
        if !painter.is_gpu() {
            println!("sin GPU: este ejemplo no dibuja; la app usaria rune-soft");
            DestroyWindow(window).ok();
            return;
        }

        // The swap chain wants the client area, not the frame.
        let mut client = RECT::default();
        GetClientRect(window, &mut client).ok();
        let width = (client.right - client.left).max(1) as u32;
        let height = (client.bottom - client.top).max(1) as u32;

        let surface = match D3d11Surface::new(window.0 as isize, width, height) {
            Ok(surface) => surface,
            Err(error) => {
                println!("D3D11 fallo y la app caeria a CPU: {error}");
                DestroyWindow(window).ok();
                return;
            }
        };
        println!("superficie {width}x{height}");

        let start = Instant::now();
        let mut presented = 0usize;
        let mut message = MSG::default();
        for frame in 0..FRAMES {
            // SAFETY: standard non-blocking message pump.
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                if message.message == WM_QUIT {
                    break;
                }
                // No keyboard here, so WM_CHAR translation has nothing to do; the window
                // procedure only needs the dispatched messages.
                DispatchMessageW(&message);
            }
            let t = frame as f32 / FRAMES as f32;
            let colour = [0.10 + 0.55 * t, 0.16 + 0.20 * (1.0 - t), 0.22, 1.0];
            if let Err(error) = surface.clear(colour, false) {
                println!("Present fallo en el frame {frame}: {error}");
                break;
            }
            presented += 1;
            if surface.device_lost() {
                println!("el driver se reinicio en el frame {frame}: la app cambiaria a CPU");
                break;
            }
        }
        let elapsed = start.elapsed();
        println!(
            "{presented} de {FRAMES} frames presentados en {:.0} ms ({:.0} fps)",
            elapsed.as_secs_f64() * 1000.0,
            presented as f64 / elapsed.as_secs_f64().max(0.001),
        );
        drop(surface);
        DestroyWindow(window).ok();
    }
}
