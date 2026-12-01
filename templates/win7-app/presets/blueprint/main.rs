//! App declarativa para Windows 7 SP1 y equipos viejos.
//!
//! Toda la app vive en `app.rs`: entidades con sus campos y una lista de pantallas. Este
//! archivo no se toca. El motor dibuja y guarda todo lo demás.
//!
//! ```text
//! .\scripts\new-win7-app.ps1 -Name facturas -Preset blueprint
//! .\scripts\dev-win7.ps1     -Package facturas -Snap snap\facturas.png
//! .\scripts\ship-win7.ps1    -Package facturas -Zip
//! ```

mod app;

fn main() {
    // Si este proceso es el relanzador de una actualización, espera al proceso viejo y
    // abre la app nueva. Devuelve enseguida en un arranque normal.
    rune_kit::handle_relaunch();
    rune_kit::blueprint::run(app::app());
}
