//! El aviso de actualizacion en sus dos estados: disponible (claro) y con error (oscuro).
//!
//!     cargo run --profile win7-fast -p preview-update -- --snap update-preview.png --scale 1

use rune::{AppSpec, Cx, El, WindowOptions, col, text};
use rune_kit::{Kit, PackageKind, StatusBar, UpdateManifest, UpdateNotice, UpdateState, WindowTitlebar};

const WINDOW: (f32, f32) = (760.0, 520.0);

struct State {
    available: UpdateState,
    downloading: UpdateState,
    ready: UpdateState,
    failed: UpdateState,
    last: &'static str,
}

fn manifest() -> UpdateManifest {
    UpdateManifest {
        version: "1.4.2".to_owned(),
        url: "https://ejemplo.com/facturas/facturas-1.4.2.exe".to_owned(),
        sha256: "9f2c1f4b6e8a0d3c5b7e9f1a2c4d6e8f0a1b3c5d7e9f1a2b4c6d8e0f1a3b5c7d".to_owned(),
        notes: "Corrige el cierre al imprimir tickets largos y agrega el resumen diario de caja sin perder el turno abierto.".to_owned(),
        mandatory: false,
        size: 13_291_008,
        kind: PackageKind::Exe,
    }
}

fn init() -> State {
    State {
        available: UpdateState::Available(manifest()),
        downloading: UpdateState::Downloading { version: "1.4.2".to_owned(), percent: Some(63), mandatory: false },
        ready: UpdateState::Ready { version: "1.4.2".to_owned(), mandatory: false },
        failed: UpdateState::Failed("No hay conexion con el servidor de actualizaciones.".to_owned()),
        last: "Sin acciones",
    }
}

fn section(title: &str, k: &Kit) -> El {
    text(title).key(format!("section-{title}")).font(k.ty.small).color(k.c.text_muted)
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    let light = Kit::modern(false);
    let dark = Kit::win7(true);

    let notice = |which: &UpdateState, k: &Kit| {
        UpdateNotice::new(which)
            .on_install(|s: &mut State| s.last = "Instalar")
            .on_check(|s: &mut State| s.last = "Comprobar")
            .on_later(|s: &mut State| s.last = "Despues")
            .build(k)
    };

    col()
        .key("root")
        .w_full()
        .h_full()
        .fill(light.c.page)
        .border(1.0, light.c.border_strong)
        .child(
            WindowTitlebar::new("Rune Update Notice")
                .subtitle("Manifiesto, aviso y actualizacion en milisegundos")
                .badge("Win7 SP1")
                .build_for::<State>(&light),
        )
        .child(
            col()
                .key("body")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(
                    col()
                        .key("light-half")
                        .w_full()
                        .grow(1.0)
                        .gap(10.0)
                        .padding(16.0)
                        .fill(light.c.page)
                        .child(section("Disponible · zip, lo baja update.ps1", &light))
                        .child(notice(&state.available, &light))
                        .child(section("Descargando · kind=exe en segundo plano", &light))
                        .child(notice(&state.downloading, &light))
                        .child(
                            text("La banda mide una linea: titulo, notas o porcentaje, y acciones. En Idle no dibuja nada.")
                                .font(light.ty.small)
                                .color(light.c.text_muted)
                                .wrap(),
                        ),
                )
                .child(
                    col()
                        .key("dark-half")
                        .w_full()
                        .grow(1.0)
                        .gap(10.0)
                        .padding(16.0)
                        .fill(dark.c.page)
                        .child(section("Lista · el paquete ya esta en disco", &dark))
                        .child(notice(&state.ready, &dark))
                        .child(section("Fallo · Kit::win7(true)", &dark))
                        .child(notice(&state.failed, &dark))
                        .child(
                            text("Win7 dibuja el borde de 1 punto; modern no. El reintento usa la superficie de contraste para no competir con el rojo.")
                                .font(dark.ty.small)
                                .color(dark.c.text_muted)
                                .wrap(),
                        ),
                ),
        )
        .child(
            StatusBar::new()
                .left(format!("Ultima accion: {}", state.last))
                .right("update-notice · update-install · update-later · update-error")
                .build(&light),
        )
}

fn main() {
    rune::App::new(AppSpec { scenes: &[], ..AppSpec::new("Rune Update Notice", WINDOW, init, view) })
        .window_options(WindowOptions { borderless: true, resizable: true, ..Default::default() })
        .run();
}
