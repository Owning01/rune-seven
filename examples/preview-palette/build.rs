//! Enlazado para Windows 7 SP1, igual que el ejemplo win7-verify.
fn main() {
    rune_win7_build::Win7Build::new()
        .app_name("preview-palette")
        .subsystem_windows()
        .dpi_aware(true)
        .icon_accent(31, 95, 191)
        .version_str(env!("CARGO_PKG_VERSION"))
        .product_name("Rune Palette Preview")
        .file_description("Vista previa de CommandPalette y Wizard")
        .company_name("Runew7")
        .copyright("MIT")
        .apply();
}
