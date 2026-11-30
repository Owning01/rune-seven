//! Tres graficos de ventas con un solo color de acento, a 96 DPI.
//!
//!     cargo run --profile win7-fast -p preview-chart -- --snap chart-preview.png --scale 1
//!     cargo run --profile win7-fast -p preview-chart -- --scene dark --snap chart-dark.png --scale 1

use rune::{AppSpec, Cx, El, WindowOptions, col, text};
use rune_kit::{Chart, ChartKind, ChartPoint, Kit, StatusBar, WindowTitlebar};

const WINDOW: (f32, f32) = (760.0, 600.0);

#[derive(Default)]
struct State {
    dark: bool,
}

fn monthly() -> Vec<ChartPoint> {
    [
        ("Ene", 42.0), ("Feb", 58.0), ("Mar", 51.0),
        ("Abr", 74.0), ("May", 63.0), ("Jun", 90.0),
    ]
    .into_iter()
    .map(|(label, value)| ChartPoint::new(label, value))
    .collect()
}

fn regions() -> Vec<ChartPoint> {
    [
        ("Norte", 82.0), ("Sur", 46.0), ("Este", 63.0), ("Oeste", 35.0),
    ]
    .into_iter()
    .map(|(label, value)| ChartPoint::new(label, value))
    .collect()
}

fn weekly() -> Vec<ChartPoint> {
    [
        ("Lun", 28.0), ("Mar", 35.0), ("Mie", 31.0), ("Jue", 48.0),
        ("Vie", 55.0), ("Sab", 44.0), ("Dom", 62.0),
    ]
    .into_iter()
    .map(|(label, value)| ChartPoint::new(label, value))
    .collect()
}

fn card(title: &str, chart: El, k: &Kit) -> El {
    col()
        .key(format!("card-{title}"))
        .w_full()
        .gap(4.0)
        .px(14.0)
        .py(8.0)
        .radius(k.radius.md)
        .fill(k.c.bg_base)
        .border(1.0, k.c.border_base)
        .child(text(title).font(k.ty.small).color(k.c.text_muted))
        .child(chart)
}

fn view(s: &State, _: &mut Cx<State>) -> El {
    let k = if s.dark { Kit::win7(true) } else { Kit::win7(false) };
    let body = col()
        .key("charts")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(10.0)
        .px(16.0)
        .py(10.0)
        .child(card(
            "Ventas mensuales",
            Chart::new(ChartKind::Bars, &monthly()).height(116.0).build(&k),
            &k,
        ))
        .child(card(
            "Ventas por region",
            Chart::new(ChartKind::BarsHorizontal, &regions()).height(116.0).build(&k),
            &k,
        ))
        .child(card(
            "Tendencia semanal",
            Chart::new(ChartKind::Line, &weekly()).height(116.0).build(&k),
            &k,
        ));
    col()
        .key("root")
        .w_full()
        .h_full()
        .fill(k.c.page)
        .border(1.0, k.c.border_strong)
        .child(
            WindowTitlebar::new("Rune Chart Preview")
                .subtitle("Ventas - 96 DPI")
                .badge("Win7 SP1")
                .build_for::<State>(&k),
        )
        .child(body)
        .child(
            StatusBar::new()
                .left(if s.dark { "Tema oscuro" } else { "Tema claro" })
                .right("Barras - Horizontal - Linea | un acento")
                .build(&k),
        )
}

fn dark(s: &mut State) {
    s.dark = true;
}

fn main() {
    rune::App::new(AppSpec {
        scenes: &[("dark", dark)],
        ..AppSpec::new("Rune Chart Preview", WINDOW, State::default, view)
    })
    .window_options(WindowOptions {
        borderless: true,
        resizable: true,
        ..Default::default()
    })
    .run();
}
