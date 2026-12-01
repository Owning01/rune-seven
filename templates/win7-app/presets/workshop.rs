//! Preset workshop: ordenes de reparacion de un taller con ciclo de estados.
//!
//! Tabla de numero, cliente, equipo, falla, estado, ingreso y presupuesto.
//! La accion "Avanzar estado" recorre el ciclo ingresado -> en reparacion ->
//! esperando repuesto -> listo -> entregado. Cinco KPIs, uno por estado.
//! Busqueda por texto, tema claro/oscuro y escala de 13 pt. Sin unwrap.
use std::borrow::Cow;
use rune::{Align, App, AppSpec, Cx, El, PerfProfile, TextEdit, Tx, WindowOptions, col, row, text};
use rune_kit::{
    Badge, BadgeTone, Button, ButtonVariant, Cell, ControlSize, Kit, StatCard, StatusBar, Table,
    TableColumn, TableState, TableStyle, TextInput, TextScale, Win7Accent, WindowTitlebar,
    fmt_number_es,
};
const WINDOW: (f32, f32) = (1040.0, 700.0);
const ACCENT: Win7Accent = Win7Accent::Cobalt;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Estado { Ingresado, Reparacion, Repuesto, Listo, Entregado }

impl Estado {
    const TODOS: [Estado; 5] = [Self::Ingresado, Self::Reparacion, Self::Repuesto, Self::Listo, Self::Entregado];
    fn label(self) -> &'static str {
        match self {
            Self::Ingresado => "Ingresado",
            Self::Reparacion => "En reparación",
            Self::Repuesto => "Espera repuesto",
            Self::Listo => "Listo",
            Self::Entregado => "Entregado",
        }
    }
    fn tone(self) -> BadgeTone {
        match self {
            Self::Ingresado => BadgeTone::Neutral,
            Self::Reparacion => BadgeTone::Accent,
            Self::Repuesto => BadgeTone::Warning,
            Self::Listo => BadgeTone::Success,
            Self::Entregado => BadgeTone::Neutral,
        }
    }
    fn next(self) -> Estado {
        match self {
            Self::Ingresado => Self::Reparacion,
            Self::Reparacion => Self::Repuesto,
            Self::Repuesto => Self::Listo,
            Self::Listo => Self::Entregado,
            Self::Entregado => Self::Entregado,
        }
    }
}
struct Orden {
    numero: &'static str,
    cliente: &'static str,
    equipo: &'static str,
    falla: &'static str,
    estado: Estado,
    ingreso: &'static str,
    /// Presupuesto en centavos.
    presupuesto: i64,
}
struct State {
    dark: bool,
    query: TextEdit,
    actual: usize,
    tabla: TableState,
    ordenes: Vec<Orden>,
    aviso: String,
}

impl Default for State {
    fn default() -> Self {
        Self {
            dark: false,
            query: TextEdit::default(),
            actual: 0,
            tabla: TableState::new().key("work-table"),
            ordenes: vec![
                Orden { numero: "OT-2041", cliente: "Panadería Don Pepe", equipo: "Horno eléctrico 4 bandejas", falla: "No calienta", estado: Estado::Reparacion, ingreso: "12/11", presupuesto: 4850000 },
                Orden { numero: "OT-2042", cliente: "Clínica del Sur", equipo: "Autoclave 21 L", falla: "Fuga de vapor", estado: Estado::Repuesto, ingreso: "13/11", presupuesto: 3125000 },
                Orden { numero: "OT-2043", cliente: "María Elena Ruiz", equipo: "Lavarropas automático", falla: "No centrifuga", estado: Estado::Ingresado, ingreso: "17/11", presupuesto: 1290000 },
                Orden { numero: "OT-2044", cliente: "Ferretería La Esquina", equipo: "Compresor 250 L", falla: "Pierde aire", estado: Estado::Listo, ingreso: "10/11", presupuesto: 6740000 },
                Orden { numero: "OT-2045", cliente: "Hotel Miramar", equipo: "Aire acondicionado split", falla: "No enfría", estado: Estado::Reparacion, ingreso: "16/11", presupuesto: 2380000 },
                Orden { numero: "OT-2046", cliente: "Carlos Mazzitelli", equipo: "Heladera con freezer", falla: "Ruido excesivo", estado: Estado::Entregado, ingreso: "03/11", presupuesto: 1560000 },
                Orden { numero: "OT-2047", cliente: "Imprenta Grafos", equipo: "Impresora láser A3", falla: "Atasco de papel", estado: Estado::Ingresado, ingreso: "18/11", presupuesto: 890000 },
                Orden { numero: "OT-2048", cliente: "Gimnasio Vital", equipo: "Cinta de correr", falla: "Motor se detiene", estado: Estado::Repuesto, ingreso: "14/11", presupuesto: 2750000 },
                Orden { numero: "OT-2049", cliente: "Escuela San Martín", equipo: "Proyector de aula", falla: "Sin imagen", estado: Estado::Listo, ingreso: "11/11", presupuesto: 1980000 },
                Orden { numero: "OT-2050", cliente: "Restaurante El Olivo", equipo: "Freidora industrial", falla: "Termostato falla", estado: Estado::Ingresado, ingreso: "19/11", presupuesto: 3490000 },
            ],
            aviso: "Taller mecánico - órdenes abiertas".to_owned(),
        }
    }
}

impl State {
    fn visibles(&self) -> Vec<usize> {
        let q = self.query.text.to_lowercase();
        (0..self.ordenes.len())
            .filter(|&i| {
                let o = &self.ordenes[i];
                q.is_empty()
                    || o.numero.to_lowercase().contains(&q)
                    || o.cliente.to_lowercase().contains(&q)
                    || o.equipo.to_lowercase().contains(&q)
            })
            .collect()
    }

    /// Cantidad de ordenes por estado, en el orden de Estado::TODOS.
    fn kpis(&self) -> [usize; 5] {
        let mut out = [0; 5];
        for o in &self.ordenes {
            out[Estado::TODOS.iter().position(|&e| e == o.estado).unwrap_or(0)] += 1;
        }
        out
    }

    fn avanzar(&mut self) {
        if let Some(o) = self.ordenes.get_mut(self.actual) {
            let anterior = o.estado;
            o.estado = anterior.next();
            self.aviso = format!("{}: {} → {}", o.numero, anterior.label(), o.estado.label());
        }
    }

    fn seleccionar(&mut self, fila: &str) {
        if let Some(i) = self.ordenes.iter().position(|o| o.numero == fila) {
            self.actual = i;
        }
    }
}

fn money(cents: i64) -> String {
    let n = cents.unsigned_abs();
    // El signo importa: un presupuesto negativo se leia como positivo.
    let signo = if cents < 0 { "-" } else { "" };
    format!("{signo}$ {},{:02}", fmt_number_es((n / 100) as i64), n % 100)
}

fn kit(dark: bool) -> Kit { Kit::modern_with_accent(dark, ACCENT) }
fn type13() -> TextScale { TextScale::new(13.0, 1.2) }

fn table_style(k: &Kit) -> TableStyle {
    let t = type13();
    let mut s = TableStyle::from_kit(k);
    s.font = t.body;
    s.mono = t.mono;
    s.header_font = t.body_strong;
    s
}

fn tabla_state(s: &State) -> &TableState { &s.tabla }
fn tabla_state_mut(s: &mut State) -> &mut TableState { &mut s.tabla }
fn num_filas(s: &State) -> usize { s.visibles().len() }
fn id_fila(s: &State, i: usize) -> Cow<'_, str> {
    s.visibles().get(i).and_then(|&idx| s.ordenes.get(idx)).map_or(Cow::Borrowed(""), |o| Cow::Borrowed(o.numero))
}

fn view(s: &State, _cx: &mut Cx<State>) -> El {
    let k = kit(s.dark);
    let c = &k.c;
    let tema = Button::new(if s.dark { "Claro" } else { "Oscuro" })
        .control_size(ControlSize::Mini).variant(ButtonVariant::Ghost)
        .on_press(|st: &mut State| st.dark = !st.dark).build(&k).key("theme");
    let barra = WindowTitlebar::new("Taller Rune")
        .subtitle("Órdenes de reparación").badge("v1.0")
        .trailing(row().key("theme-wrap").center_y().child(tema)).build_for::<State>(&k);

    let counts = s.kpis();
    let mut kpis = row().key("kpis").w_full().gap(6.0);
    for (i, estado) in Estado::TODOS.iter().enumerate() {
        let card = StatCard::new(estado.label(), counts[i].to_string())
            .subtitle("ordenes").build(&k).key(format!("stat-{i}"));
        kpis = kpis.child(card.grow(1.0));
    }

    let buscar = TextInput::new(&s.query)
        .placeholder("Buscar orden, cliente o equipo").label("Buscar orden")
        .clear_button().width(None)
        .on_edit(|st: &mut State| &mut st.query)
        .on_change(|_: &mut State, _: &mut Tx| {})
        .build(&k).key("search");
    let avanzar = Button::new("Avanzar estado").control_size(ControlSize::Small)
        .variant(ButtonVariant::Accent).on_press(|st: &mut State| st.avanzar())
        .build(&k).key("advance");

    let cell_kit = k.clone();
    let tabla = Table::new(tabla_state, tabla_state_mut, num_filas, id_fila)
        .name("Órdenes del taller")
        .column(TableColumn::new("numero", "Número").width(80.0).sortable())
        .column(TableColumn::new("cliente", "Cliente").flex(1.3).min(112.0).sortable())
        .column(TableColumn::new("equipo", "Equipo").flex(1.3).min(112.0))
        .column(TableColumn::new("falla", "Falla").flex(1.4).min(104.0))
        .column(TableColumn::new("estado", "Estado").width(122.0))
        .column(TableColumn::new("ingreso", "Ingreso").width(86.0).align(Align::End))
        .column(TableColumn::new("presupuesto", "Presupuesto").width(108.0).align(Align::End))
        .striped(true).empty_message("Sin órdenes con esa búsqueda").style(table_style(&k))
        .cell(move |st: &State, i: usize, col: &str| {
            let Some(o) = st.visibles().get(i).and_then(|&idx| st.ordenes.get(idx)) else { return Cell::text(""); };
            match col {
                "numero" => Cell::text(o.numero).mono(),
                "cliente" => Cell::text(o.cliente),
                "equipo" => Cell::text(o.equipo).muted(),
                "falla" => Cell::text(o.falla).muted(),
                "estado" => Cell::el(Badge::new(o.estado.label()).tone(o.estado.tone()).build(&cell_kit).key(format!("badge-{}", o.numero))),
                "ingreso" => Cell::text(o.ingreso).mono(),
                _ => Cell::text(money(o.presupuesto)).mono(),
            }
        })
        .on_select(|st: &mut State, fila: &str, _: &mut Tx| st.seleccionar(fila))
        .on_sort(|st: &mut State, col: &str, dir: rune_kit::SortDir, _: &mut Tx| {
            st.ordenes.sort_by(|a, b| {
                let ord = if col == "cliente" { a.cliente.cmp(b.cliente) } else { a.numero.cmp(b.numero) };
                dir.apply(ord)
            });
        })
        .build(s, &k).grow(1.0);

    let status = StatusBar::new().left(s.aviso.clone())
        .badge(if s.dark { "Oscuro" } else { "Claro" }, c.success)
        .right(format!("{} de {} órdenes", s.visibles().len(), s.ordenes.len()))
        .build(&k).key("status-bar");

    col().key("root").w_full().h_full().padding(12.0).gap(8.0).fill(c.page)
        .child(barra)
        .child(text("Órdenes de reparación").key("section-title").font(type13().body_strong).color(c.text_base))
        .child(kpis)
        .child(row().key("toolbar").w_full().gap(8.0).center_y()
            .child(row().key("search-wrap").grow(1.0).shrink().min_w(120.0).child(buscar.w_full())).child(avanzar))
        .child(tabla)
        .child(status)
}

pub fn app(title: &'static str) {
    let spec = AppSpec::new(title, WINDOW, State::default, view);
    App::new(spec)
        .window_options(WindowOptions { borderless: true, ..Default::default() })
        .perf_profile(PerfProfile::Balanced)
        .run();
}

fn main() {
    // Si este proceso es el relanzador de una actualizacion, espera al proceso viejo y
    // abre la app nueva. Devuelve enseguida en un arranque normal.
    rune_kit::handle_relaunch();
    app("Mi App Win7"); }

#[cfg(test)]
mod tests {
    use rune::{Env, Runtime};
    use super::*;

    fn runtime(size: (f32, f32)) -> Runtime<State> {
        let mut rt = Runtime::new(State::default(), view, size, Env::new(false, 1.0));
        rt.frame(0.0);
        rt
    }

    fn tap(rt: &mut Runtime<State>, key: &str) {
        let [x, y, w, h] = rt.presented(key).unwrap_or_else(|| panic!("sin elemento {key}")).0;
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        rt.pointer_move(cx, cy);
        rt.pointer_down(cx, cy);
        rt.pointer_up(cx, cy);
        for _ in 0..8 { rt.frame(1.0 / 60.0); }
    }

    #[test]
    fn el_taller_muestra_kpis_por_estado_y_la_tabla() {
        let rt = runtime(WINDOW);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key));
        for key in ["root", "win-titlebar", "theme", "section-title", "kpis", "stat-0", "stat-1", "stat-2", "stat-3", "stat-4", "search", "advance", "work-table", "status-bar"] {
            assert!(at(key).is_some(), "falta {key}");
        }
        assert_eq!(at("work-table").map(|e| e.role), Some("grid"));
        assert_eq!((type13().body_strong.size, type13().body_strong.weight), (13.0, 600.0));
        assert_eq!(rt.state.kpis(), [3, 2, 2, 2, 1]);
    }

    #[test]
    fn la_busqueda_filtra_por_cliente_y_orden() {
        let mut rt = runtime(WINDOW);
        assert_eq!(num_filas(&rt.state), 10);
        rt.state.query.text = "panadería".to_owned();
        rt.frame(0.0);
        assert_eq!(num_filas(&rt.state), 1);
        rt.state.query.text = "OT-204".to_owned();
        rt.frame(0.0);
        assert_eq!(num_filas(&rt.state), 9);
    }

    #[test]
    fn avanzar_recorre_el_ciclo_de_estados() {
        let mut rt = runtime(WINDOW);
        rt.state.seleccionar("OT-2043");
        assert_eq!(rt.state.ordenes[2].estado, Estado::Ingresado);
        tap(&mut rt, "advance");
        assert_eq!(rt.state.ordenes[2].estado, Estado::Reparacion);
        tap(&mut rt, "advance");
        assert_eq!(rt.state.ordenes[2].estado, Estado::Repuesto);
        tap(&mut rt, "advance");
        assert_eq!(rt.state.ordenes[2].estado, Estado::Listo);
        tap(&mut rt, "advance");
        assert_eq!(rt.state.ordenes[2].estado, Estado::Entregado);
        assert_eq!(rt.state.kpis(), [2, 2, 2, 2, 2]);
        assert_eq!(money(rt.state.ordenes[2].presupuesto), "$ 12.900,00");
    }

    #[test]
    fn el_modo_oscuro_y_el_layout_entran_en_800x600() {
        let mut rt = runtime((800.0, 600.0));
        tap(&mut rt, "theme");
        assert!(rt.state.dark);
        let els = rt.elements();
        for key in ["root", "win-titlebar", "section-title", "kpis", "stat-0", "stat-4", "toolbar", "search", "advance", "work-table", "status-bar"] {
            let e = els.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("sin {key}"));
            let [x, y, w, h] = e.rect;
            assert!(x >= -0.5 && y >= -0.5 && x + w <= 800.5 && y + h <= 600.5, "{key} se sale: {:?}", e.rect);
            let [vx, vy, vw, vh] = e.visible;
            assert!((vx - x).abs() <= 0.5 && (vy - y).abs() <= 0.5 && (vw - w).abs() <= 0.5 && (vh - h).abs() <= 0.5, "{key} recortado");
        }
    }
}
