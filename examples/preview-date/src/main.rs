//! Vista minima de fecha: calendario Win7 claro y DatePicker moderno oscuro.
//!
//! cargo run --profile win7-fast -p preview-date -- --snap cal-date.png --scale 1

use rune::{AppSpec, Cx, El, TextEdit, WindowOptions, col, row, text};
use rune_kit::{Calendar, CalendarState, Date, DatePicker, Kit};

const WINDOW: (f32, f32) = (760.0, 480.0);

struct State {
    cal: CalendarState,
    picker: CalendarState,
    field: TextEdit,
    focus: Date,
    open: bool,
    last: String,
}

fn initial_date() -> Date {
    Date::new(2026, 11, 30).unwrap_or_else(Date::today)
}

fn init() -> State {
    let today = initial_date();
    let mut field = TextEdit::new(today.format_es());
    field.focus = 0;
    field.anchor = 0;
    let selected = Some(today);
    State {
        cal: CalendarState { visible: today, selected, today, min: None, max: None },
        picker: CalendarState { visible: today, selected, today, min: None, max: None },
        field,
        focus: today,
        open: true,
        last: "Listo".to_owned(),
    }
}

fn pick(s: &mut State, d: Date) {
    s.cal.selected = Some(d);
    s.picker.selected = Some(d);
    s.cal.visible = Date::new(d.year, d.month, 1).unwrap_or(s.cal.visible);
    s.picker.visible = s.cal.visible;
    s.field.replace_text(d.format_es());
    s.focus = d;
    s.last = format!("Elegido: {}", d.format_es());
}

fn change(s: &mut State, d: Date) {
    s.focus = d;
    if d.year != s.cal.visible.year || d.month != s.cal.visible.month {
        let first = Date::new(d.year, d.month, 1).unwrap_or(s.cal.visible);
        s.cal.visible = first;
        s.picker.visible = first;
    }
    s.last = format!("Foco: {}", d.format_es());
}

fn toggle(s: &mut State) {
    s.open = !s.open;
    s.last = if s.open { "Abierto" } else { "Cerrado" }.to_owned();
}

fn close(s: &mut State) {
    s.open = false;
    s.last = "Cerrado con Escape".to_owned();
}

fn view(s: &State, _cx: &mut Cx<State>) -> El {
    let light = Kit::win7(false);
    let dark = Kit::modern(true);
    let scale = light.ty.scale();
    let calendar = Calendar::new(&s.cal)
        .focus(s.focus)
        .on_pick::<State>(pick)
        .on_change::<State>(change)
        .build(&light);
    let picker = DatePicker::new(&s.field)
        .state(&mut s.picker.clone())
        .key("demo-picker")
        .label("Fecha de entrega")
        .width(220.0)
        .open(s.open)
        .on_pick::<State>(pick)
        .on_change::<State>(change)
        .on_toggle::<State>(toggle)
        .on_close::<State>(close)
        .build(&dark);
    col()
        .key("root")
        .w_full()
        .h_full()
        .fill(light.c.page)
        .padding(16.0)
        .gap(12.0)
        .child(
            text("Rune · Fechas sin dependencias")
                .key("headline")
                .font(scale.heading)
                .color(light.c.text_base),
        )
        .child(
            row()
                .key("stage")
                .w_full()
                .gap(16.0)
                .items_start()
                .child(
                    col()
                        .key("light-card")
                        .gap(8.0)
                        .items_start()
                        .child(
                            text("Calendario · Win7 claro")
                                .key("light-label")
                                .font(scale.body_strong)
                                .color(light.c.text_muted),
                        )
                        .child(calendar.key("light-calendar")),
                )
                .child(
                    col()
                        .key("dark-card")
                        .w(360.0)
                        .min_h(380.0)
                        .padding(12.0)
                        .gap(8.0)
                        .items_start()
                        .fill(dark.c.page)
                        .radius(dark.radius.md)
                        .child(
                            text("DatePicker · Modern oscuro")
                                .key("dark-label")
                                .font(dark.ty.scale().body_strong)
                                .color(dark.c.text_base),
                        )
                        .child(picker)
                        .child(
                            text(s.last.clone())
                                .key("last-action")
                                .font(dark.ty.caption())
                                .color(dark.c.text_muted),
                        ),
                ),
        )
}

static SCENES: &[(&str, fn(&mut State))] = &[];

fn main() {
    let spec = AppSpec { scenes: SCENES, ..AppSpec::new("Rune Date Preview", WINDOW, init, view) };
    rune::App::new(spec)
        .window_options(WindowOptions { borderless: true, resizable: true, ..Default::default() })
        .run();
}
