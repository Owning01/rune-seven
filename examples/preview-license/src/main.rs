//! Vista del aviso de licencia: por vencer en el kit claro y vencida en el oscuro.
//!
//!     cargo run --profile win7-fast -p preview-license -- --snap license-preview.png --scale 1

use rune::{AppSpec, Cx, El, WindowOptions, col, row, text};
use rune_kit::{Kit, LicenseNotice, LicenseStatus, StatusBar, WindowTitlebar};

const WINDOW: (f32, f32) = (780.0, 260.0);

struct State {
    last: &'static str,
}

fn init() -> State {
    State { last: "Listo" }
}

fn panel(title: &str, hint: &str, k: &Kit, notice: El) -> El {
    col()
        .key(format!("panel-{title}"))
        .grow(1.0)
        .min_w(0.0)
        .gap(6.0)
        .padding(16.0)
        .radius(k.radius.md)
        .fill(k.c.bg_base)
        .border(1.0, k.c.border_base)
        .child(text(title).font(k.ty.ui_medium).color(k.c.text_base))
        .child(text(hint).font(k.ty.caption()).color(k.c.text_muted).wrap())
        .child(notice)
}

fn view(s: &State, _: &mut Cx<State>) -> El {
    let light = Kit::win7(false);
    let dark = Kit::win7(true);
    let soon = LicenseStatus::ExpiringSoon { edition: "Estudio Rune".to_owned(), days_left: 12 };
    let expired = LicenseStatus::Expired { days_ago: 3 };
    let soon_notice = LicenseNotice::new(&soon)
        .on_activate(|s: &mut State| s.last = "Renovar: abrir el formulario de renovación")
        .build(&light);
    let expired_notice = LicenseNotice::new(&expired)
        .on_activate(|s: &mut State| s.last = "Activar: pedir el archivo de licencia")
        .build(&dark);
    col()
        .key("root")
        .w_full()
        .h_full()
        .fill(light.c.page)
        .border(1.0, light.c.border_strong)
        .child(
            WindowTitlebar::new("Rune License Preview")
                .subtitle("Aviso de licencia")
                .badge("Win7 SP1")
                .build_for::<State>(&light),
        )
        .child(
            row()
                .key("stage")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .gap(16.0)
                .padding(16.0)
                .items_start()
                .child(panel(
                    "Plan por vencer",
                    "La app sigue funcionando; renová antes del vencimiento.",
                    &light,
                    soon_notice,
                ))
                .child(panel(
                    "Licencia vencida",
                    "La app queda bloqueada hasta activar otra licencia.",
                    &dark,
                    expired_notice,
                )),
        )
        .child(StatusBar::new().left(s.last).right("Renovar - Activar - Win7").build(&light))
}

fn main() {
    rune::App::new(AppSpec::new("Rune License Preview", WINDOW, init, view))
        .window_options(WindowOptions {
            borderless: true,
            resizable: true,
            ..Default::default()
        })
        .run();
}
