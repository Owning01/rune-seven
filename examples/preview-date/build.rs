//! Enlazado para Windows 7 SP1 con MSVC.

fn main() {
    rune_win7_build::Win7Build::new()
        .app_name("rune-date-preview")
        .subsystem_windows()
        .dpi_aware(true)
        .icon_accent(31, 95, 191)
        .version_str(env!("CARGO_PKG_VERSION"))
        .product_name("Rune Date Preview")
        .file_description("Vista de fecha y calendario de rune-kit")
        .company_name("Runew7")
        .copyright("MIT")
        .apply();
}
