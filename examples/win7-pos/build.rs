//! Enlazado para Windows 7 SP1 con MSVC.
//!
//! Usamos `subsystem_console()` para que `--snap` y `--tree` funcionen en CI sin escritorio.
//! Para despliegue final sin consola, cambiar por `.subsystem_windows()`:
//!
//! ```rust,ignore
//! rune_win7_build::Win7Build::new()
//!     .app_name("rune-win7-pos")
//!     .subsystem_windows()
//!     .dpi_aware(true)
//!     .apply();
//! ```

fn main() {
    rune_win7_build::Win7Build::new()
        .app_name("rune-win7-pos")
        .subsystem_console()
        .dpi_aware(true)
        .apply();
}
