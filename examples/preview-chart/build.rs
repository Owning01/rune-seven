//! Enlazado para Windows 7 SP1 con MSVC. El modo headless con --snap sigue funcionando.

fn main() {
    rune_win7_build::Win7Build::new()
        .app_name("rune-preview-chart")
        .subsystem_windows()
        .dpi_aware(true)
        .version_str(env!("CARGO_PKG_VERSION"))
        .product_name("Rune Chart Preview")
        .file_description("Vista previa de Chart a 96 DPI")
        .company_name("Runew7")
        .copyright("MIT")
        .apply();
}
