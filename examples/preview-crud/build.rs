//! Enlazado para Windows 7 SP1 con MSVC.
//!
//! Este ejemplo usa el subsistema gráfico: la ventana es la interfaz principal y
//! `--snap` sigue funcionando como herramienta headless.

fn main() {
    rune_win7_build::Win7Build::new()
        .app_name("rune-win7-verify")
        .subsystem_windows()
        .dpi_aware(true)
        // Icono con acento cobalto e información de versión: el Explorador de Win7
        // muestra ambos en las propiedades del .exe.
        .icon_accent(31, 95, 191)
        .version_str(env!("CARGO_PKG_VERSION"))
        .product_name("Rune Win7 Verify")
        .file_description("Verificación y galería de componentes Rune sobre Windows 7 SP1")
        .company_name("Runew7")
        .copyright("MIT")
        .apply();
}
