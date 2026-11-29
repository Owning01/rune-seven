//! Configuración de enlazado para Windows 7 SP1.
//!
//! Fija el subsistema de consola, embebe el manifiesto con el GUID de Windows 7
//! y ComCtl32 v6, y enlaza YY-Thunks para que el CRT estático funcione en Win7.

fn main() {
    rune_win7_build::Win7Build::new()
        .app_name("win7-guest-mcp")
        .subsystem_console()
        .dpi_aware(true)
        .apply();
}
