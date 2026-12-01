//! Preset billing: facturación simple con comprobantes en centavos.
//!
//! Tabla de número, fecha, cliente, neto, IVA 21 %, total y estado (borrador,
//! emitida, pagada). "Emitir" y "Cobrar" avanzan el estado del comprobante
//! seleccionado. Los totales del período se calculan con i64: ningún importe
//! pasa por f32 ni f64. Filtro por estado, tema claro/oscuro y escala de 13 pt.

use std::borrow::Cow;

use rune::{Align, App, AppSpec, Cx, El, PerfProfile, Tx, WindowOptions, col, row, text};
use rune_kit::{
    Badge, BadgeTone, Button, ButtonVariant, Cell, ControlSize, Kit, SegmentedControl, StatCard,
    StatusBar, Table, TableColumn, TableState, TableStyle, TextScale, Win7Accent, WindowTitlebar,
    fmt_number_es, fmt_percent,
};

const WINDOW: (f32, f32) = (1000.0, 700.0);
const ACCENT: Win7Accent = Win7Accent::Cobalt;
const FILTROS: [&str; 4] = ["Todos", "Borradores", "Emitidas", "Pagadas"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Estado { Borrador, Emitida, Pagada }

impl Estado {
    fn label(self) -> &'static str {
        match self { Self::Borrador => "Borrador", Self::Emitida => "Emitida", Self::Pagada => "Pagada" }
    }
    fn tone(self) -> BadgeTone {
        match self { Self::Borrador => BadgeTone::Neutral, Self::Emitida => BadgeTone::Warning, Self::Pagada => BadgeTone::Success }
    }
}

struct Comprobante {
    numero: &'static str,
    fecha: &'static str,
    cliente: &'static str,
    /// Neto en centavos. El IVA y el total se derivan, nunca se guardan.
    neto: i64,
    estado: Estado,
}

impl Comprobante {
    /// 21 % redondeado al centavo más cercano, con enteros.
    fn iva(&self) -> i64 { (self.neto * 21 + 50) / 100 }
    fn total(&self) -> i64 { self.neto + self.iva() }
}

struct State {
    dark: bool,
    filtro: usize,
    actual: usize,
    tabla: TableState,
    comprobantes: Vec<Comprobante>,
    aviso: String,
}

impl Default for State {
    fn default() -> Self {
        Self {
            dark: false,
            filtro: 0,
            actual: 0,
            tabla: TableState::new().key("billing-table"),
            comprobantes: vec![
                Comprobante { numero: "FC-0001", fecha: "02/11/2026", cliente: "Distribuidora Norte", neto: 18450000, estado: Estado::Pagada },
                Comprobante { numero: "FC-0002", fecha: "05/11/2026", cliente: "Estudio Márquez", neto: 8750000, estado: Estado::Pagada },
                Comprobante { numero: "FC-0003", fecha: "09/11/2026", cliente: "Supermercado El Ahorro", neto: 34200000, estado: Estado::Emitida },
                Comprobante { numero: "FC-0004", fecha: "11/11/2026", cliente: "Transportes Río", neto: 12890000, estado: Estado::Pagada },
                Comprobante { numero: "FC-0005", fecha: "14/11/2026", cliente: "Farmacia Central", neto: 9640000, estado: Estado::Emitida },
                Comprobante { numero: "FC-0006", fecha: "17/11/2026", cliente: "Ingeniería Fénix", neto: 47600000, estado: Estado::Emitida },
                Comprobante { numero: "FC-0007", fecha: "19/11/2026", cliente: "Cafetería Las Rosas", neto: 4125000, estado: Estado::Borrador },
                Comprobante { numero: "FC-0008", fecha: "21/11/2026", cliente: "Editorial del Sur", neto: 21800000, estado: Estado::Borrador },
                Comprobante { numero: "FC-0009", fecha: "24/11/2026", cliente: "Laboratorio Vida", neto: 15300000, estado: Estado::Pagada },
                Comprobante { numero: "FC-0010", fecha: "27/11/2026", cliente: "Constructora Avenida", neto: 62900000, estado: Estado::Borrador },
            ],
            aviso: "Período: noviembre 2026".to_owned(),
        }
    }
}

impl State {
    fn visibles(&self) -> Vec<usize> {
        (0..self.comprobantes.len())
            .filter(|&i| match self.filtro {
                1 => self.comprobantes[i].estado == Estado::Borrador,
                2 => self.comprobantes[i].estado == Estado::Emitida,
                3 => self.comprobantes[i].estado == Estado::Pagada,
                _ => true,
            })
            .collect()
    }

    /// (emitido, cobrado, por cobrar), todo en centavos y solo sobre no borradores.
    fn totales(&self) -> (i64, i64, i64) {
        let emitido: i64 = self.comprobantes.iter().filter(|c| c.estado != Estado::Borrador).map(Comprobante::total).sum();
        let cobrado: i64 = self.comprobantes.iter().filter(|c| c.estado == Estado::Pagada).map(Comprobante::total).sum();
        (emitido, cobrado, emitido - cobrado)
    }

    fn emitir(&mut self) {
        if let Some(c) = self.comprobantes.get_mut(self.actual) {
            if c.estado == Estado::Borrador {
                c.estado = Estado::Emitida;
                self.aviso = format!("{} emitida por {}", c.numero, money(c.total()));
            }
        }
    }

    fn cobrar(&mut self) {
        if let Some(c) = self.comprobantes.get_mut(self.actual) {
            if c.estado == Estado::Emitida {
                c.estado = Estado::Pagada;
                self.aviso = format!("{} cobrada: {}", c.numero, money(c.total()));
            }
        }
    }

    fn seleccionar(&mut self, fila: &str) {
        if let Some(i) = self.comprobantes.iter().position(|c| c.numero == fila) {
            self.actual = i;
        }
    }
}

fn money(cents: i64) -> String {
    let n = cents.unsigned_abs();
    let signo = if cents < 0 { "-" } else { "" };
    format!("{signo}$ {},{:02}", fmt_number_es((n / 100) as i64), n % 100)
}

/// IVA en texto es-AR: la coma decimal y un espacio antes del signo.
fn iva_texto() -> String {
    fmt_percent(0.21, 1).replace('.', ",").replace('%', " %")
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
    s.visibles().get(i).and_then(|&idx| s.comprobantes.get(idx)).map_or(Cow::Borrowed(""), |c| Cow::Borrowed(c.numero))
}

fn view(s: &State, _cx: &mut Cx<State>) -> El {
    let k = kit(s.dark);
    let c = &k.c;
    let tema = Button::new(if s.dark { "Claro" } else { "Oscuro" })
        .control_size(ControlSize::Mini).variant(ButtonVariant::Ghost)
        .on_press(|st: &mut State| st.dark = !st.dark).build(&k).key("theme");
    let barra = WindowTitlebar::new("Facturación Rune")
        .subtitle("Comprobantes de noviembre").badge("v1.0")
        .trailing(row().key("theme-wrap").center_y().child(tema)).build_for::<State>(&k);

    let (emitido, cobrado, pendiente) = s.totales();
    let kpis = row().key("kpis").w_full().gap(10.0)
        .child(StatCard::new("Emitido", money(emitido)).subtitle("neto más IVA").build(&k).key("stat-0").grow(1.0))
        .child(StatCard::new("Cobrado", money(cobrado)).subtitle("comprobantes pagados").accent(c.success.icon).build(&k).key("stat-1").grow(1.0))
        .child(StatCard::new("Por cobrar", money(pendiente)).subtitle("emitidas sin pago").accent(c.warning.icon).build(&k).key("stat-2").grow(1.0));

    let filtro = SegmentedControl::new(&FILTROS, Some(s.filtro)).fit().label("Filtrar por estado")
        .on_pick(|st: &mut State, i, _: &mut Tx| st.filtro = i).build(&k).key("filter");
    let emitir = Button::new("Emitir").control_size(ControlSize::Small).variant(ButtonVariant::Accent)
        .on_press(|st: &mut State| st.emitir()).build(&k).key("issue");
    let cobrar = Button::new("Cobrar").control_size(ControlSize::Small).variant(ButtonVariant::Submit)
        .on_press(|st: &mut State| st.cobrar()).build(&k).key("collect");

    let cell_kit = k.clone();
    let tabla = Table::new(tabla_state, tabla_state_mut, num_filas, id_fila)
        .name("Comprobantes del período")
        .column(TableColumn::new("numero", "Número").width(84.0).sortable())
        .column(TableColumn::new("fecha", "Fecha").width(94.0))
        .column(TableColumn::new("cliente", "Cliente").flex(1.5).min(130.0).sortable())
        .column(TableColumn::new("neto", "Neto").width(108.0).align(Align::End))
        .column(TableColumn::new("iva", format!("IVA {}", iva_texto())).width(102.0).align(Align::End))
        .column(TableColumn::new("total", "Total").width(112.0).align(Align::End))
        .column(TableColumn::new("estado", "Estado").width(96.0))
        .striped(true).empty_message("Sin comprobantes con este estado").style(table_style(&k))
        .cell(move |st: &State, i: usize, col: &str| {
            let Some(cp) = st.visibles().get(i).and_then(|&idx| st.comprobantes.get(idx)) else { return Cell::text(""); };
            match col {
                "numero" => Cell::text(cp.numero).mono(),
                "fecha" => Cell::text(cp.fecha).muted(),
                "cliente" => Cell::text(cp.cliente),
                "neto" => Cell::text(money(cp.neto)).mono(),
                "iva" => Cell::text(money(cp.iva())).muted().mono(),
                "total" => Cell::text(money(cp.total())).mono(),
                _ => Cell::el(Badge::new(cp.estado.label()).tone(cp.estado.tone()).build(&cell_kit).key(format!("badge-{}", cp.numero))),
            }
        })
        .on_select(|st: &mut State, fila: &str, _: &mut Tx| st.seleccionar(fila))
        .on_sort(|st: &mut State, col: &str, dir: rune_kit::SortDir, _: &mut Tx| {
            st.comprobantes.sort_by(|a, b| {
                let ord = if col == "cliente" { a.cliente.cmp(b.cliente) } else { a.numero.cmp(b.numero) };
                dir.apply(ord)
            });
        })
        .build(s, &k).grow(1.0);

    let status = StatusBar::new().left(s.aviso.clone())
        .badge(if s.dark { "Oscuro" } else { "Claro" }, c.success)
        .right(format!("{} de {} comprobantes", s.visibles().len(), s.comprobantes.len()))
        .build(&k).key("status-bar");

    col().key("root").w_full().h_full().padding(12.0).gap(8.0).fill(c.page)
        .child(barra)
        .child(text("Facturación del período").key("section-title").font(type13().body_strong).color(c.text_base))
        .child(kpis)
        .child(row().key("toolbar").w_full().gap(8.0).center_y().child(filtro).child(emitir).child(cobrar))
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
    fn los_totales_del_periodo_estan_en_centavos() {
        let rt = runtime(WINDOW);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key));
        for key in ["root", "win-titlebar", "theme", "section-title", "kpis", "stat-0", "stat-1", "stat-2", "filter", "issue", "collect", "billing-table", "status-bar"] {
            assert!(at(key).is_some(), "falta {key}");
        }
        assert_eq!((type13().body_strong.size, type13().body_strong.weight), (13.0, 600.0));
        assert_eq!(iva_texto(), "21,0 %");
        assert!(els.iter().any(|e| e.text.as_deref() == Some("IVA 21,0 %")));
        let cp = &rt.state.comprobantes[0];
        assert_eq!(cp.iva(), 3874500);
        assert_eq!(cp.total(), 22324500);
        assert_eq!(money(cp.total()), "$ 223.245,00");
        let (emitido, cobrado, pendiente) = rt.state.totales();
        assert_eq!(emitido, cobrado + pendiente);
        assert!(pendiente > 0);
    }

    #[test]
    fn el_filtro_por_estado_reduce_las_filas() {
        let mut rt = runtime(WINDOW);
        assert_eq!(num_filas(&rt.state), 10);
        tap(&mut rt, "segment1");
        assert_eq!(num_filas(&rt.state), 3);
        tap(&mut rt, "segment2");
        assert_eq!(num_filas(&rt.state), 3);
        tap(&mut rt, "segment3");
        assert_eq!(num_filas(&rt.state), 4);
    }

    #[test]
    fn emitir_y_cobrar_actualizan_el_estado_y_los_totales() {
        let mut rt = runtime(WINDOW);
        rt.state.seleccionar("FC-0007");
        let antes = rt.state.totales();
        tap(&mut rt, "issue");
        assert_eq!(rt.state.comprobantes[6].estado, Estado::Emitida);
        let emitida = rt.state.totales();
        assert_eq!(emitida.0, antes.0 + rt.state.comprobantes[6].total());
        tap(&mut rt, "collect");
        assert_eq!(rt.state.comprobantes[6].estado, Estado::Pagada);
        let cobrada = rt.state.totales();
        assert_eq!(cobrada.1, emitida.1 + rt.state.comprobantes[6].total());
        assert_eq!(cobrada.2, cobrada.0 - cobrada.1);
    }

    #[test]
    fn el_modo_oscuro_y_el_layout_entran_en_800x600() {
        let mut rt = runtime((800.0, 600.0));
        tap(&mut rt, "theme");
        assert!(rt.state.dark);
        let els = rt.elements();
        for key in ["root", "win-titlebar", "section-title", "kpis", "stat-0", "stat-2", "toolbar", "filter", "issue", "collect", "billing-table", "status-bar"] {
            let e = els.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("sin {key}"));
            let [x, y, w, h] = e.rect;
            assert!(x >= -0.5 && y >= -0.5 && x + w <= 800.5 && y + h <= 600.5, "{key} se sale: {:?}", e.rect);
            let [vx, vy, vw, vh] = e.visible;
            assert!((vx - x).abs() <= 0.5 && (vy - y).abs() <= 0.5 && (vw - w).abs() <= 0.5 && (vh - h).abs() <= 0.5, "{key} recortado");
        }
    }
}
