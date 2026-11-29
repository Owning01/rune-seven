//! Configuración de Windows 7 en una función.
//!
//! El helper solo actúa con destino Windows + MSVC en x64 o x86. En otros destinos no
//! emite directivas y la compilación sigue igual.
//!
//! Qué empotra `rune_win7_build` en este exe:
//! - Manifiesto `RT_MANIFEST`: compatibilidad con Windows 7 y ComCtl32 v6.
//! - Icono `RT_ICON` + `RT_GROUP_ICON`: 48x48, 32x32 y 16x16 generados en Rust puro
//!   (o tu `assets/app.ico`, si existe), sin rc.exe ni cvtres.exe.
//! - `RT_VERSION` con VS_VERSION_INFO: ProductName, FileDescription, CompanyName,
//!   FileVersion y LegalCopyright para el diálogo Propiedades del .exe.
//! - YY-Thunks, subsistema y versión de OS 6.01, `/OPT:REF`, `/OPT:ICF`.

/// Nombre del paquete y del producto en el manifiesto.
const APP_NAME: &str = "mi-app-win7";
/// Nombre visible en Propiedades > Detalles.
const PRODUCT: &str = "Mi App Win7";
/// Descripción de una línea; también es el FileDescription del recurso de versión.
const DESCRIPTION: &str = "Mi App Win7 · Windows 7 SP1 · CPU + GDI";
/// Compañía del VS_VERSION_INFO. Vacío: no se escribe la cadena.
const COMPANY: &str = "";
/// Licencia del LegalCopyright. Vacío: no se escribe la cadena.
const COPYRIGHT: &str = "MIT";
/// Color del icono generado, RGB. `new-win7-app.ps1 -Accent` reescribe esta línea.
const ACCENT: (u8, u8, u8) = (37, 99, 235); // cobalt

fn main() {
    // La versión del archivo sale siempre de `[package] version`.
    let mut build = rune_win7_build::Win7Build::new()
        // El manifiesto usa el nombre del paquete (sin espacios); el producto va aparte.
        .app_name(APP_NAME)
        .product_name(PRODUCT)
        .file_description(DESCRIPTION)
        .version_str(env!("CARGO_PKG_VERSION"))
        .subsystem_windows()
        .dpi_aware(true)
        .icon_accent(ACCENT.0, ACCENT.1, ACCENT.2);

    if !COMPANY.trim().is_empty() {
        build = build.company_name(COMPANY);
    }
    if !COPYRIGHT.trim().is_empty() {
        build = build.copyright(COPYRIGHT);
    }

    // Icono propio: alcanza con dejar el archivo en `assets/app.ico`.
    let ico = std::path::Path::new("assets/app.ico");
    if ico.is_file() {
        build = build.icon_ico(ico);
    }

    build.apply();
}
