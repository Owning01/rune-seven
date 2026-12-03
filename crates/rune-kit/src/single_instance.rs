//! Una sola instancia de la app por sesión de Windows.
//!
//! `claim` crea un mutex con nombre en la sesión del usuario. Si ya existe,
//! devuelve `None`: la app puede llamar a `focus` para traer al frente la
//! ventana que ya corre y salir. El mutex no deja archivos ni puertos: si el
//! proceso muere, Windows lo libera solo.
//!
//! ```ignore
//! match rune_kit::claim_instance("mi-app") {
//!     Some(_instance) => app.run(),
//!     None => {
//!         rune_kit::focus_instance("Mi App");
//!     }
//! }
//! ```

/// Es dueño del mutex mientras vive. Soltarlo libera la instancia.
#[derive(Debug)]
pub struct Instance {
    #[cfg(windows)]
    handle: *mut core::ffi::c_void,
}

#[cfg(windows)]
impl Drop for Instance {
    fn drop(&mut self) {
        // SAFETY: el handle lo devolvió CreateMutexW y no se usa en otro lado.
        unsafe {
            CloseHandle(self.handle);
        }
    }
}

/// Reclama la instancia `name`. Devuelve `None` si otra ya la tiene.
///
/// El nombre se prefija con `Local\` cuando no trae prefijo: la instancia es
/// por sesión, no por equipo. Dos usuarios con la misma app abierta no se
/// pisan.
pub fn claim_instance(name: &str) -> Option<Instance> {
    #[cfg(windows)]
    {
        let full = if name.contains('\\') { name.to_string() } else { format!("Local\\runew7-{name}") };
        let wide = wide(&full);
        // SAFETY: `wide` es UTF-16 terminado en cero y vive hasta el final de la llamada.
        let handle = unsafe { CreateMutexW(std::ptr::null(), 0, wide.as_ptr()) };
        if handle.is_null() {
            return None;
        }
        // SAFETY: el error se lee justo después de la llamada que lo fija.
        let already = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        if already {
            // SAFETY: el handle es válido y esta copia no se guarda.
            unsafe {
                CloseHandle(handle);
            }
            return None;
        }
        Some(Instance { handle })
    }
    #[cfg(not(windows))]
    {
        let _ = name;
        Some(Instance {})
    }
}

/// Trae al frente la ventana cuyo título es `title` y devuelve si la encontró.
///
/// Windows 7 solo deja robar el foco al proceso que ya lo tiene, así que el
/// resultado puede ser `true` con la ventana restaurada pero sin foco. Es lo
/// mismo que hace cualquier app de escritorio sin un atajo global.
pub fn focus_instance(title: &str) -> bool {
    #[cfg(windows)]
    {
        let wide = wide(title);
        // SAFETY: el título es UTF-16 terminado en cero.
        let hwnd = unsafe { FindWindowW(std::ptr::null(), wide.as_ptr()) };
        if hwnd.is_null() {
            return false;
        }
        // SAFETY: el handle lo devolvió FindWindowW y sigue siendo válido.
        unsafe {
            ShowWindow(hwnd, SW_RESTORE);
            SetForegroundWindow(hwnd) != 0
        }
    }
    #[cfg(not(windows))]
    {
        let _ = title;
        false
    }
}

#[cfg(windows)]
fn wide(text: &str) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    std::ffi::OsStr::new(text).encode_wide().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
const ERROR_ALREADY_EXISTS: u32 = 183;
#[cfg(windows)]
const SW_RESTORE: i32 = 9;

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateMutexW(attributes: *const core::ffi::c_void, owner: i32, name: *const u16) -> *mut core::ffi::c_void;
    fn CloseHandle(handle: *mut core::ffi::c_void) -> i32;
    fn GetLastError() -> u32;
    fn FindWindowW(class: *const u16, title: *const u16) -> *mut core::ffi::c_void;
    fn ShowWindow(window: *mut core::ffi::c_void, command: i32) -> i32;
    fn SetForegroundWindow(window: *mut core::ffi::c_void) -> i32;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_claim_fails_while_the_first_lives() {
        let name = format!("test-{}", std::process::id());
        let first = claim_instance(&name).expect("primera instancia");
        assert!(claim_instance(&name).is_none(), "la segunda tiene que fallar");
        drop(first);
        assert!(claim_instance(&name).is_some(), "al soltarla se puede reclamar otra vez");
    }

    #[test]
    fn an_unknown_title_is_not_found() {
        assert!(!focus_instance("runew7-ventana-que-no-existe-0123456789"));
    }
}