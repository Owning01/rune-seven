//! Calendario y selector de fecha con los tokens del kit.
//!
//! La grilla son 7 columnas por 6 filas, con la semana empezando el lunes. Los dias fuera
//! del mes se dejan vacios (mas claros que los dias atenuados del mes vecino). El dia actual
//! lleva un anillo y un punto; el dia elegido lleva el relleno bg_accent y la tinta
//! text_contrast. Las fechas fuera de min/max se pintan al 30 % y no responden.
//!
//! Los manejadores viven en el builder y reciben el estado de la app. La vista dibuja una
//! copia de CalendarState; las flechas y PageUp/PageDown avisan con on_change para que la
//! app actualice su estado, y on_pick entrega la fecha elegida.

use rune::{El, Key, KeyEvent, Tx, col, el, icon, row, text};

use crate::{Date, DateRange, Kit, Weekday, popover};

type Apply = Box<dyn FnOnce(El) -> El>;
type Act = Box<dyn Fn(El) -> El>;

#[derive(Clone, Copy, Debug)]
struct KeyCtx {
    focus: Date,
    min: Option<Date>,
    max: Option<Date>,
}

type KeyFactory = Box<dyn Fn(KeyCtx) -> Apply>;
type MonthFactory = Box<dyn Fn(Date) -> Apply>;
type PickFactory = Box<dyn Fn(&Date) -> Apply>;

/// Estado que dibuja el calendario: mes visible, dia elegido, hoy y limites opcionales.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarState {
    pub visible: Date,
    pub selected: Option<Date>,
    pub today: Date,
    pub min: Option<Date>,
    pub max: Option<Date>,
}

impl CalendarState {
    /// Estado con visible y today en la fecha dada, sin seleccion ni limites.
    pub fn new(today: Date) -> CalendarState {
        CalendarState { visible: today, selected: None, today, min: None, max: None }
    }
}

fn allowed(date: Date, min: Option<Date>, max: Option<Date>) -> bool {
    min.is_none_or(|m| date >= m) && max.is_none_or(|m| date <= m)
}

fn same_month(a: Date, b: Date) -> bool {
    a.year == b.year && a.month == b.month
}

/// Numero ISO de semana: la semana 1 es la que contiene el primer jueves del ano.
fn iso_week(date: Date) -> u8 {
    let thursday = date.add_days(4 - i64::from(date.weekday().index()));
    let jan4 = Date::new(thursday.year, 1, 4).unwrap_or(thursday);
    let monday = jan4.add_days(-i64::from(jan4.weekday().index()));
    ((thursday.days_since_epoch() - monday.days_since_epoch()) / 7 + 1) as u8
}

fn move_date(focus: Date, key: &Key) -> Option<Date> {
    let d = match key {
        Key::Left => -1,
        Key::Right => 1,
        Key::Up => -7,
        Key::Down => 7,
        Key::PageUp | Key::PageDown => {
            let step = if *key == Key::PageUp { -1 } else { 1 };
            return Some(focus.add_months(step));
        }
        Key::Home => -i64::from(focus.weekday().index()),
        Key::End => 6 - i64::from(focus.weekday().index()),
        _ => return None,
    };
    Some(focus.add_days(d))
}

/// Un calendario mensual. Calendar::new(&state) toma una copia para dibujar; los callbacks
/// reciben el estado de la app y devuelven la fecha que esta debe guardar.
pub struct Calendar {
    visible: Date,
    selected: Option<Date>,
    today: Date,
    min: Option<Date>,
    max: Option<Date>,
    focus: Date,
    label: String,
    week_numbers: bool,
    pick: Option<PickFactory>,
    keys: Vec<KeyFactory>,
    months: Vec<MonthFactory>,
    /// Si el calendario pinta su propia superficie. Falso cuando ya vive dentro de un
    /// popover o una tarjeta: dos bordes anidados se leen como un error de dibujo.
    framed: bool,
}

impl Calendar {
    /// Copia los campos visibles de state. El dia con el teclado es la seleccion si cae en
    /// el mes visible, o el dia de hoy si cae; si no, el primero del mes visible.
    pub fn new(state: &CalendarState) -> Calendar {
        let mut cal = Calendar {
            visible: state.visible,
            selected: state.selected,
            today: state.today,
            min: state.min,
            max: state.max,
            focus: state.visible,
            label: "Calendario".to_owned(),
            week_numbers: false,
            pick: None,
            keys: Vec::new(),
            months: Vec::new(),
            framed: true,
        };
        cal.focus = state
            .selected
            .filter(|d| same_month(*d, state.visible))
            .or_else(|| Some(state.today).filter(|d| same_month(*d, state.visible)))
            .unwrap_or(Date::new(state.visible.year, state.visible.month, 1).unwrap_or(state.visible));
        cal
    }

    /// Deja de pintar la superficie propia. Lo usa DatePicker, que ya vive dentro de un
    /// popover; un calendario suelto la conserva.
    pub fn framed(mut self, on: bool) -> Calendar {
        self.framed = on;
        self
    }

    /// Cambia los campos visibles sin tocar los manejadores ya registrados.
    pub fn with_state(mut self, state: &CalendarState) -> Calendar {
        self.visible = state.visible;
        self.selected = state.selected;
        self.today = state.today;
        self.min = state.min;
        self.max = state.max;
        self.focus = state
            .selected
            .filter(|d| same_month(*d, state.visible))
            .or_else(|| Some(state.today).filter(|d| same_month(*d, state.visible)))
            .unwrap_or(Date::new(state.visible.year, state.visible.month, 1).unwrap_or(state.visible));
        self
    }

    /// Dia sobre el que empieza el teclado. Sin esto, se usa la seleccion o el hoy.
    pub fn focus(mut self, date: Date) -> Calendar {
        self.focus = date;
        self
    }

    /// Limite inferior. Las fechas anteriores se deshabilitan.
    pub fn min(mut self, date: Date) -> Calendar {
        self.min = Some(date);
        self
    }

    /// Limite superior. Las fechas posteriores se deshabilitan.
    pub fn max(mut self, date: Date) -> Calendar {
        self.max = Some(date);
        self
    }

    /// Ambos limites a la vez.
    pub fn bounds(mut self, range: DateRange) -> Calendar {
        self.min = Some(range.start);
        self.max = Some(range.end);
        self
    }

    /// Muestra el numero ISO de semana a la izquierda de cada fila.
    pub fn week_numbers(mut self, on: bool) -> Calendar {
        self.week_numbers = on;
        self
    }

    /// Nombre accesible del calendario.
    pub fn label(mut self, label: impl Into<String>) -> Calendar {
        self.label = label.into();
        self
    }

    /// Dia elegido con clic o con Enter. S es el tipo del estado de la app.
    pub fn on_pick<S: 'static>(mut self, f: impl Fn(&mut S, Date) + Clone + 'static) -> Calendar {
        let pick_f = f.clone();
        self.pick = Some(Box::new(move |date: &Date| {
            let (f, date) = (pick_f.clone(), *date);
            Box::new(move |e: El| e.on_press_tx(move |s: &mut S, _tx: &mut Tx| f(s, date)))
        }));
        self.keys.push(Box::new(move |ctx: KeyCtx| {
            let f = f.clone();
            let ok = allowed(ctx.focus, ctx.min, ctx.max);
            Box::new(move |e: El| {
                e.on_key(move |s: &mut S, ev: &KeyEvent, _tx: &mut Tx| {
                    if ev.key != Key::Enter {
                        return false;
                    }
                    if ok && !ev.mods.ctrl && !ev.mods.alt && !ev.mods.logo {
                        f(s, ctx.focus);
                    }
                    true
                })
            })
        }));
        self
    }

    /// Las flechas mueven un dia (arriba y abajo una semana), PageUp/PageDown cambian de mes
    /// y Home/End saltan al principio y al final de la semana. Recibe la nueva fecha de foco.
    pub fn on_change<S: 'static>(mut self, f: impl Fn(&mut S, Date) + Clone + 'static) -> Calendar {
        let key_f = f.clone();
        self.keys.push(Box::new(move |ctx: KeyCtx| {
            let f = key_f.clone();
            Box::new(move |e: El| {
                e.on_key(move |s: &mut S, ev: &KeyEvent, _tx: &mut Tx| {
                    if ev.mods.alt || ev.mods.logo || ev.mods.cmd || ev.mods.ctrl || ev.mods.shift {
                        return false;
                    }
                    if let Some(next) = move_date(ctx.focus, &ev.key) {
                        f(s, next);
                        return true;
                    }
                    false
                })
            })
        }));
        let month_f = f;
        self.months.push(Box::new(move |date: Date| {
            let f = month_f.clone();
            Box::new(move |e: El| e.on_press(move |s: &mut S| f(s, date)))
        }));
        self
    }

    /// Escape cierra el calendario (o el selector que lo contiene).
    pub fn on_close<S: 'static>(mut self, f: impl Fn(&mut S) + Clone + 'static) -> Calendar {
        self.keys.push(Box::new(move |_ctx: KeyCtx| {
            let f = f.clone();
            Box::new(move |e: El| {
                e.on_key(move |s: &mut S, ev: &KeyEvent, _tx: &mut Tx| {
                    if ev.key == Key::Escape {
                        f(s);
                        return true;
                    }
                    false
                })
            })
        }));
        self
    }

    /// Grilla pura de 42 celdas, con la semana empezando el lunes. first_weekday es el dia
    /// de la semana del dia 1; las celdas anteriores y posteriores al mes son None.
    pub fn month_grid(year: i32, month: u8, first_weekday: Weekday) -> Vec<Option<Date>> {
        let offset = i32::from(first_weekday.index());
        let last = i32::from(Date::days_in_month(year, month));
        (0..42)
            .map(|i| {
                let day = i - offset + 1;
                if (1..=last).contains(&day) {
                    Date::new(year, month, day as u8)
                } else {
                    None
                }
            })
            .collect()
    }

    fn content(&self, k: &Kit, ctx: KeyCtx, framed: bool) -> El {
        let c = &k.c;
        let mut prev = row()
            .key("cal-prev")
            .role("button")
            .label("Mes anterior")
            .size(24.0, 24.0)
            .center()
            .radius(k.radius.xs)
            .focusable(true)
            .focus_ring(2.0, 0.0, c.border_focus)
            .hover(c.hover)
            .press(crate::press_over(c.hover, c.pressed))
            .child(text("<").key("cal-prev-glyph").font(k.ty.ui_medium).color(c.text_base).a11y_hidden());
        for factory in &self.months {
            prev = factory(self.visible.add_months(-1))(prev);
        }
        let mut next = row()
            .key("cal-next")
            .role("button")
            .label("Mes siguiente")
            .size(24.0, 24.0)
            .center()
            .radius(k.radius.xs)
            .focusable(true)
            .focus_ring(2.0, 0.0, c.border_focus)
            .hover(c.hover)
            .press(crate::press_over(c.hover, c.pressed))
            .child(text(">").key("cal-next-glyph").font(k.ty.ui_medium).color(c.text_base).a11y_hidden());
        for factory in &self.months {
            next = factory(self.visible.add_months(1))(next);
        }
        let header = row()
            .key("cal-header")
            .w_full()
            .h(24.0)
            .gap(4.0)
            .center_y()
            .child(prev)
            .child(
                text(format!("{} {}", Date::month_name_es(self.visible.month), self.visible.year))
                    .key("cal-title")
                    .font(k.ty.ui_medium)
                    .color(c.text_base)
                    .grow(1.0)
                    .shrink()
                    .center(),
            )
            .child(next);

        // Lunes primero; las iniciales son las de uso comun en espanol.
        let mut weekdays = row().key("cal-weekdays").w_full().h(16.0).equal_columns(7).center_y();
        for (i, name) in ["L", "M", "X", "J", "V", "S", "D"].into_iter().enumerate() {
            weekdays = weekdays.child(
                text(name)
                    .key(format!("cal-weekday-{i}"))
                    .font(k.ty.small_medium)
                    .color(c.text_muted)
                    .center()
                    .a11y_hidden(),
            );
        }
        if self.week_numbers {
            weekdays = weekdays.child(el().w(0.0).a11y_hidden());
        }

        let first = Date::new(self.visible.year, self.visible.month, 1).unwrap_or(self.visible);
        let grid_dates = Calendar::month_grid(self.visible.year, self.visible.month, first.weekday());
        let mut grid = col()
            .key("cal-grid")
            .role("grid")
            .label(self.label.clone())
            .focusable(true)
            .focus_ring(2.0, 0.0, c.border_focus)
            .gap(2.0)
            .items_center();
        for (row_index, chunk) in grid_dates.chunks(7).enumerate() {
            let mut line = row()
                .key(format!("cal-row-{row_index}"))
                .w_full()
                .h(28.0)
                .gap(2.0)
                .center();
            if self.week_numbers {
                let week = chunk.iter().find_map(|d| *d).map_or(String::new(), |d| iso_week(d).to_string());
                line = line.child(
                    text(week)
                        .key(format!("cal-week-{row_index}"))
                        .w(18.0)
                        .font(k.ty.small)
                        .color(c.text_faint)
                        .center()
                        .a11y_hidden(),
                );
            }
            for (col_index, slot) in chunk.iter().enumerate() {
                let i = row_index * 7 + col_index;
                let Some(date) = *slot else {
                    line = line.child(el().key(format!("cal-cell-{i}")).role("gridcell").size(32.0, 28.0).a11y_hidden());
                    continue;
                };
                let enabled = allowed(date, ctx.min, ctx.max);
                let selected = self.selected == Some(date);
                let is_today = date == self.today;
                let ink = if selected { c.text_contrast } else { c.text_base };
                let mut cell = el()
                    .key(format!("cal-cell-{i}"))
                    .role("gridcell")
                    .label(date.format_es())
                    .position_in_set(i + 1, 42)
                    .size(32.0, 28.0)
                    .center()
                    .radius(k.radius.xs)
                    .focusable(enabled)
                    .focus_selected(selected)
                    .focus_ring(2.0, 0.0, c.border_focus)
                    .child(
                        text(date.day.to_string())
                            .key(format!("cal-daynum-{i}"))
                            .font(if selected || is_today { k.ty.ui_medium } else { k.ty.ui })
                            .color(ink)
                            .a11y_hidden(),
                    );
                if selected {
                    cell = cell.fill(c.bg_accent);
                } else {
                    cell = k.interactive(cell);
                }
                if is_today {
                    cell = cell
                        .border(1.5, if selected { c.text_contrast } else { c.border_focus })
                        .child(
                            el()
                                .key(format!("cal-today-dot-{i}"))
                                .size(3.0, 3.0)
                                .radius(1.5)
                                .fill(if selected { c.text_contrast } else { c.bg_accent })
                                .a11y_hidden(),
                        );
                }
                if !enabled {
                    cell = cell.opacity(0.3).disabled(true);
                } else if let Some(pick) = &self.pick {
                    cell = pick(&date)(cell);
                }
                line = line.child(cell);
            }
            grid = grid.child(line);
        }
        let mut content = col()
            .key("cal-content")
            .w(320.0)
            .h(300.0)
            .padding(10.0)
            .gap(6.0)
            .radius(k.radius.md);
        if framed {
            // Un kit esculpido se lee por el borde; uno plano, por la superficie.
            content = content.fill(if k.sheen { c.layer_01 } else { c.bg_base });
            if k.sheen {
                content = content.border(1.0, c.border_base);
            }
        }
        content.child(header).child(weekdays).child(grid)
    }

    /// Arma el arbol. Los manejadores de teclado se anidan sobre el contenido: cada uno
    /// consume solo las teclas que le tocan y deja pasar las demas.
    pub fn build(&self, k: &Kit) -> El {
        self.build_with(k, self.framed)
    }

    /// Igual que build, sin superficie propia: para cuando el calendario ya esta dentro
    /// de un popover o una tarjeta.
    pub fn build_unframed(&self, k: &Kit) -> El {
        self.build_with(k, false)
    }

    fn build_with(&self, k: &Kit, framed: bool) -> El {
        let ctx = KeyCtx { focus: self.focus, min: self.min, max: self.max };
        let mut view = self.content(k, ctx, framed);
        for (i, factory) in self.keys.iter().enumerate() {
            view = factory(ctx)(el().key(format!("cal-keys-{i}")).child(view));
        }
        view
    }
}

/// Un campo de solo lectura con un boton que abre el calendario debajo.
///
/// state se copia para dibujar: los cambios los hace la app en sus callbacks (on_pick,
/// on_change, on_toggle, on_close). La texto del campo se toma del estado TextEdit,
/// o del dia elegido cuando hay uno.
pub struct DatePicker {
    key: String,
    field: rune::TextEdit,
    label: String,
    width: f32,
    open: bool,
    state: CalendarState,
    calendar: Calendar,
    toggle: Vec<Act>,
}

impl DatePicker {
    /// Campo con el texto inicial; rune::TextEdit::new("30/11/2026").
    pub fn new(field: &rune::TextEdit) -> DatePicker {
        let state = CalendarState::new(Date::today());
        DatePicker {
            key: "date-picker".to_owned(),
            field: field.clone(),
            label: "Fecha".to_owned(),
            width: 220.0,
            open: false,
            calendar: Calendar::new(&state),
            state,
            toggle: Vec::new(),
        }
    }

    /// Copia el estado visible y lo aplica al calendario interior.
    pub fn state(mut self, state: &mut CalendarState) -> DatePicker {
        self.state = state.clone();
        self.calendar = self.calendar.with_state(state);
        self
    }

    /// Si el popover esta abierto.
    pub fn open(mut self, open: bool) -> DatePicker {
        self.open = open;
        self
    }

    /// Ancho del campo, 220 puntos por omision.
    pub fn width(mut self, width: f32) -> DatePicker {
        self.width = width;
        self
    }

    /// Nombre accesible del campo.
    pub fn label(mut self, label: impl Into<String>) -> DatePicker {
        self.label = label.into();
        self
    }

    /// Clave del campo, util cuando hay varios selectores en la misma vista.
    pub fn key(mut self, key: impl Into<String>) -> DatePicker {
        self.key = key.into();
        self
    }

    /// Limite inferior del calendario interior.
    pub fn min(mut self, date: Date) -> DatePicker {
        self.calendar = self.calendar.min(date);
        self
    }

    /// Limite superior del calendario interior.
    pub fn max(mut self, date: Date) -> DatePicker {
        self.calendar = self.calendar.max(date);
        self
    }

    /// Muestra los numeros de semana.
    pub fn week_numbers(mut self, on: bool) -> DatePicker {
        self.calendar = self.calendar.week_numbers(on);
        self
    }

    /// El dia elegido. La app debe actualizar el TextEdit y el CalendarState.
    pub fn on_pick<S: 'static>(mut self, f: impl Fn(&mut S, Date) + Clone + 'static) -> DatePicker {
        self.calendar = self.calendar.on_pick(f);
        self
    }

    /// Flechas y paginas del calendario interior.
    pub fn on_change<S: 'static>(mut self, f: impl Fn(&mut S, Date) + Clone + 'static) -> DatePicker {
        self.calendar = self.calendar.on_change(f);
        self
    }

    /// Escape cierra el popover.
    pub fn on_close<S: 'static>(mut self, f: impl Fn(&mut S) + Clone + 'static) -> DatePicker {
        self.calendar = self.calendar.on_close(f.clone());
        self.toggle.push(Box::new(move |e: El| {
            let f = f.clone();
            e.on_key(move |s: &mut S, ev: &KeyEvent, _tx: &mut Tx| {
                if ev.key == Key::Escape {
                    f(s);
                    return true;
                }
                false
            })
        }));
        self
    }

    /// El boton del campo (y el propio campo) invierten open.
    pub fn on_toggle<S: 'static>(mut self, f: impl Fn(&mut S) + Clone + 'static) -> DatePicker {
        self.toggle.push(Box::new(move |e: El| {
            let f = f.clone();
            e.on_press(move |s: &mut S| f(s))
        }));
        self
    }

    pub fn build(&self, k: &Kit) -> El {
        let c = &k.c;
        let mut edit = self.field.clone();
        if let Some(date) = self.state.selected {
            edit.replace_text(date.format_es());
        }
        // El Glyphs del kit no tiene ranura de calendario: usamos el chevron, como indica
        // el contrato del componente.
        let mut button = row()
            .key(format!("{}-toggle", self.key))
            .role("button")
            .label("Elegir fecha")
            .size(22.0, 22.0)
            .center()
            .radius(k.radius.xs)
            .focusable(true)
            .focus_ring(2.0, 0.0, c.border_focus)
            .hover(c.hover)
            .press(crate::press_over(c.hover, c.pressed))
            .child(icon(k.glyph.chevron_down, 16.0).color(c.icon_muted).a11y_hidden());
        for act in &self.toggle {
            button = act(button);
        }
        // TextInput ya pinta el campo de Win7 con su sheen, y en un kit plano (!k.sheen)
        // dibuja el borde de un punto que separa el campo del fondo.
        let mut field = crate::TextInput::new(&edit)
            .label(self.label.clone())
            .width(None)
            .height(28.0)
            .trailing(button)
            .build(k)
            .read_only(true)
            .key(format!("{}-field", self.key));
        for act in &self.toggle {
            field = act(field);
        }
        let mut root = col()
            .key(&self.key)
            .role("group")
            .label(self.label.clone())
            .w(self.width)
            .gap(4.0)
            .items_start()
            .child(field);
        if self.open {
            let surface = popover::raised(k, self.calendar.build_unframed(k).padding(4.0), k.radius.md)
                .key(format!("{}-popover", self.key))
                .opacity_motion(k.motion.control);
            root = root.child(surface);
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use rune::{Color, Cx, El, Env, Mods, Runtime, col};

    use super::*;

    const W: f32 = 320.0;
    const H: f32 = 300.0;

    #[derive(Clone)]
    struct App {
        cal: CalendarState,
        focus: Date,
        picked: Vec<Date>,
        changed: Vec<Date>,
        closed: usize,
    }

    impl App {
        fn new(visible: Date) -> App {
            App {
                cal: CalendarState { visible, selected: None, today: visible, min: None, max: None },
                focus: visible,
                picked: Vec::new(),
                changed: Vec::new(),
                closed: 0,
            }
        }
    }

    fn date(y: i32, m: u8, d: u8) -> Date {
        Date::new(y, m, d).unwrap_or_else(|| panic!("fecha de prueba valida"))
    }

    fn change(s: &mut App, d: Date) {
        s.changed.push(d);
        s.focus = d;
        if !same_month(d, s.cal.visible) {
            s.cal.visible = date(d.year, d.month, 1);
        }
    }

    fn view(s: &App, _: &mut Cx<App>) -> El {
        let k = Kit::win7(false);
        col().items_start().child(
            Calendar::new(&s.cal)
                .focus(s.focus)
                .on_change::<App>(change)
                .on_pick::<App>(|s: &mut App, d| s.picked.push(d))
                .on_close::<App>(|s: &mut App| s.closed += 1)
                .build(&k),
        )
    }

    fn range_view(s: &App, _: &mut Cx<App>) -> El {
        let k = Kit::win7(false);
        col().items_start().child(
            Calendar::new(&s.cal)
                .focus(s.focus)
                .min(date(2024, 2, 10))
                .max(date(2024, 2, 20))
                .on_pick::<App>(|s: &mut App, d| s.picked.push(d))
                .build(&k),
        )
    }

    fn mounted(app: App) -> Runtime<App> {
        let mut rt = Runtime::new(app, view, (W, H), Env::new(false, 1.0));
        rt.frame(0.0);
        rt
    }

    fn key(rt: &mut Runtime<App>, k: Key) {
        rt.key(KeyEvent { key: k, mods: Mods::default() });
        rt.frame(0.0);
    }

    fn at(rt: &Runtime<App>, key: &str) -> rune::ElementInfo {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("sin elemento {key}"))
    }

    #[test]
    fn month_grid_is_42_cells_and_february_2024_starts_on_thursday() {
        let grid = Calendar::month_grid(2024, 2, Weekday::Thu);
        assert_eq!(grid.len(), 42);
        assert_eq!(grid.iter().filter(|d| d.is_some()).count(), 29);
        assert_eq!(grid[0], None);
        assert_eq!(grid[2], None);
        assert_eq!(grid[3], Some(date(2024, 2, 1)));
        assert_eq!(grid[31], Some(date(2024, 2, 29)));
        assert_eq!(grid[32], None);
        assert_eq!(date(2024, 2, 1).weekday(), Weekday::Thu);
    }

    #[test]
    fn arrow_keys_move_one_day_and_cross_the_month() {
        let mut rt = mounted(App::new(date(2024, 2, 28)));
        let (x, y) = rt.find("cal-cell-1").unwrap_or_else(|| panic!("sin celda"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        key(&mut rt, Key::Right);
        assert_eq!(rt.state.changed.last().copied(), Some(date(2024, 2, 29)));
        key(&mut rt, Key::Right);
        assert_eq!(rt.state.changed.last().copied(), Some(date(2024, 3, 1)), "cruza el mes");
        assert_eq!(rt.state.cal.visible, date(2024, 3, 1));
        key(&mut rt, Key::Down);
        assert_eq!(rt.state.changed.last().copied(), Some(date(2024, 3, 8)));
        key(&mut rt, Key::PageUp);
        assert_eq!(rt.state.changed.last().copied(), Some(date(2024, 2, 8)));
        key(&mut rt, Key::End);
        assert_eq!(rt.state.changed.last().copied(), Some(date(2024, 2, 11)));
        key(&mut rt, Key::Home);
        assert_eq!(rt.state.changed.last().copied(), Some(date(2024, 2, 5)));
    }

    #[test]
    fn enter_selects_the_focused_day_and_escape_closes() {
        let mut rt = mounted(App::new(date(2024, 2, 1)));
        rt.state.focus = date(2024, 2, 2);
        rt.frame(0.0);
        // Una celda vacia solo entrega el foco a la grilla; no elige nada.
        let (x, y) = rt.find("cal-cell-0").unwrap_or_else(|| panic!("sin celda"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        key(&mut rt, Key::Enter);
        assert_eq!(rt.state.picked, vec![date(2024, 2, 2)]);
        key(&mut rt, Key::Escape);
        assert_eq!(rt.state.closed, 1);
    }

    #[test]
    fn disabled_dates_cannot_be_picked() {
        let mut rt = Runtime::new(App::new(date(2024, 2, 1)), range_view, (W, H), Env::new(false, 1.0));
        rt.frame(0.0);
        let out = at(&rt, "cal-cell-3");
        assert!((out.opacity - 0.3).abs() < 0.01, "opacidad {op}", op = out.opacity);
        let (x, y) = rt.find("cal-cell-3").unwrap_or_else(|| panic!("sin celda"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        assert!(rt.state.picked.is_empty(), "fecha anterior al minimo no selecciona");
        key(&mut rt, Key::Enter);
        assert!(rt.state.picked.is_empty(), "Enter tampoco la selecciona");
    }

    #[test]
    fn render_has_42_cells_and_the_selected_one_uses_bg_accent() {
        let mut app = App::new(date(2024, 2, 1));
        app.cal.selected = Some(date(2024, 2, 1));
        let mut rt = Runtime::new(app, |s: &App, _: &mut Cx<App>| {
            let k = Kit::win7(false);
            col().items_start().child(Calendar::new(&s.cal).build(&k))
        }, (W, H), Env::new(false, 1.0));
        rt.frame(0.0);
        let els = rt.elements();
        let cells: Vec<_> = els.iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("cal-cell-"))).collect();
        assert_eq!(cells.len(), 42);
        assert!(at(&rt, "cal-header").rect[3] <= 24.0);
        assert_eq!(at(&rt, "cal-title").text.as_deref(), Some("Febrero 2024"));
        assert_eq!(at(&rt, "cal-grid").role, "grid");
        let k = Kit::win7(false);
        let selected = at(&rt, "cal-cell-3");
        assert_eq!(selected.fill, k.c.bg_accent);
        assert!(!selected.inert);
        let number = at(&rt, "cal-daynum-3");
        assert_eq!(number.text.as_deref(), Some("1"));
        assert_eq!(number.text_color, Some(k.c.text_contrast));
        assert!(els.iter().any(|e| e.key.as_deref() == Some("cal-today-dot-3")), "hoy lleva punto");
        let empty = at(&rt, "cal-cell-0");
        assert_eq!(empty.fill, Color::TRANSPARENT);
    }
}
