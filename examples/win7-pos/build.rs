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
        // Icono con acento verde caja e información de versión: el Explorador de Win7
        // muestra ambos en las propiedades del .exe.
        .icon_accent(22, 128, 96)
        .version_str(env!("CARGO_PKG_VERSION"))
        .product_name("Rune POS Win7")
        .file_description("Punto de venta Rune para Windows 7 SP1")
        .company_name("Runew7")
        .copyright("MIT")
        .apply();
}
