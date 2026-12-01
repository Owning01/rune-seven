//! Preset appointments: agenda de un consultorio para un día de 09:00 a 18:00.
//!
//! Tabla de turnos con hora, paciente, teléfono, motivo y estado (pendiente,
//! atendido, ausente). "Siguiente" marca el turno actual como atendido y mueve
//! el foco al próximo pendiente. KPIs: turnos del día, atendidos y ausentes.
//! Filtro por estado, tema claro/oscuro y escala de texto de 13 pt. Sin unwrap.

use std::borrow::Cow;

use rune::{App, AppSpec, Cx, El, PerfProfile, Tx, WindowOptions, col, row, text};
use rune_kit::{
    Badge, BadgeTone, Button, ButtonVariant, Cell, ControlSize, Kit, SegmentedControl, StatCard,
    StatusBar, Table, TableColumn, TableState, TableStyle, TextScale, Win7Accent, WindowTitlebar,
};

const WINDOW: (f32, f32) = (940.0, 740.0);
const ACCENT: Win7Accent = Win7Accent::Cobalt;
const FILTROS: [&str; 4] = ["Todos", "Pendientes", "Atendidos", "Ausentes"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Estado { Pendiente, Atendido, Ausente }

impl Estado {
    fn label(self) -> &'static str {
        match self { Self::Pendiente => "Pendiente", Self::Atendido => "Atendido", Self::Ausente => "Ausente" }
    }
    fn tone(self) -> BadgeTone {
        match self { Self::Pendiente => BadgeTone::Warning, Self::Atendido => BadgeTone::Success, Self::Ausente => BadgeTone::Danger }
    }
}

struct Turno {
    hora: &'static str,
    paciente: &'static str,
    telefono: &'static str,
    motivo: &'static str,
    estado: Estado,
}

struct State {
    dark: bool,
    filtro: usize,
    actual: usize,
    tabla: TableState,
    turnos: Vec<Turno>,
    aviso: String,
}

impl Default for State {
    fn default() -> Self {
        Self {
            dark: false,
            filtro: 0,
            actual: 0,
            tabla: TableState::new().key("turnos-table"),
            turnos: vec![
                Turno { hora: "09:00", paciente: "María Fernández", telefono: "11 4567-2210", motivo: "Control de presión", estado: Estado::Pendiente },
                Turno { hora: "09:30", paciente: "Jorge Tolosa", telefono: "11 6123-9904", motivo: "Dolor lumbar", estado: Estado::Atendido },
                Turno { hora: "10:00", paciente: "Ana Rivas", telefono: "11 2233-7781", motivo: "Certificado médico", estado: Estado::Pendiente },
                Turno { hora: "10:30", paciente: "Carlos Pereyra", telefono: "11 5555-1032", motivo: "Consulta general", estado: Estado::Ausente },
                Turno { hora: "11:00", paciente: "Lucía Gómez", telefono: "11 4098-7764", motivo: "Control prenatal", estado: Estado::Pendiente },
                Turno { hora: "11:30", paciente: "Martín Acosta", telefono: "11 6777-1234", motivo: "Renovación de receta", estado: Estado::Atendido },
                Turno { hora: "12:00", paciente: "Rosa Villalba", telefono: "11 3321-8876", motivo: "Dolor de cabeza", estado: Estado::Pendiente },
                Turno { hora: "13:00", paciente: "Diego Santucho", telefono: "11 7890-4451", motivo: "Control de diabetes", estado: Estado::Pendiente },
                Turno { hora: "14:30", paciente: "Nora Bustos", telefono: "11 2210-6654", motivo: "Extracción de sangre", estado: Estado::Atendido },
                Turno { hora: "15:00", paciente: "Pablo Echevarría", telefono: "11 6654-2231", motivo: "Consulta de alergias", estado: Estado::Ausente },
                Turno { hora: "16:00", paciente: "Sandra Molina", telefono: "11 4432-1109", motivo: "Control postoperatorio", estado: Estado::Pendiente },
                Turno { hora: "17:00", paciente: "Hugo Ramírez", telefono: "11 8899-3410", motivo: "Certificado de aptitud", estado: Estado::Pendiente },
            ],
            aviso: "Consultorio 3 - turnos de hoy".to_owned(),
        }
    }
}

impl State {
    fn visibles(&self) -> Vec<usize> {
        (0..self.turnos.len())
            .filter(|&i| match self.filtro {
                1 => self.turnos[i].estado == Estado::Pendiente,
                2 => self.turnos[i].estado == Estado::Atendido,
                3 => self.turnos[i].estado == Estado::Ausente,
                _ => true,
            })
            .collect()
    }

    /// (turnos del día, atendidos, ausentes).
    fn kpis(&self) -> (usize, usize, usize) {
        let atendidos = self.turnos.iter().filter(|t| t.estado == Estado::Atendido).count();
        let ausentes = self.turnos.iter().filter(|t| t.estado == Estado::Ausente).count();
        (self.turnos.len(), atendidos, ausentes)
    }

    /// Atiende el turno actual y enfoca el próximo pendiente, con vuelta al principio.
    fn siguiente(&mut self) {
        let n = self.turnos.len();
        let Some(i) = (self.actual..n).chain(0..self.actual)
            .find(|&i| self.turnos[i].estado == Estado::Pendiente) else {
            self.aviso = "No quedan turnos pendientes".to_owned();
            return;
        };
        self.turnos[i].estado = Estado::Atendido;
        self.aviso = format!("{} atendido: {}", self.turnos[i].hora, self.turnos[i].paciente);
        let proximo = (i + 1..n).chain(0..=i)
            .find(|&j| self.turnos[j].estado == Estado::Pendiente);
        if let Some(j) = proximo {
            self.actual = j;
            self.tabla.focus_cell(self.turnos[j].hora, "paciente");
        }
    }

    fn ausente(&mut self) {
        if let Some(t) = self.turnos.get_mut(self.actual) {
            if t.estado == Estado::Pendiente {
                t.estado = Estado::Ausente;
                self.aviso = format!("{} marcado ausente", t.paciente);
            }
        }
    }

    fn seleccionar(&mut self, fila: &str) {
        if let Some(i) = self.turnos.iter().position(|t| t.hora == fila) {
            self.actual = i;
        }
    }
}

fn kit(dark: bool) -> Kit { Kit::modern_with_accent(dark, ACCENT) }

/// 13 pt en todas las celdas; el título de sección usa el corte de peso 600.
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
    s.visibles().get(i).and_then(|&idx| s.turnos.get(idx)).map_or(Cow::Borrowed(""), |t| Cow::Borrowed(t.hora))
}

fn view(s: &State, _cx: &mut Cx<State>) -> El {
    let k = kit(s.dark);
    let c = &k.c;
    let tema = Button::new(if s.dark { "Claro" } else { "Oscuro" })
        .control_size(ControlSize::Mini).variant(ButtonVariant::Ghost)
        .on_press(|st: &mut State| st.dark = !st.dark).build(&k).key("theme");
    let barra = WindowTitlebar::new("Consultorio Rune")
        .subtitle("Turnos de hoy · 09:00 a 18:00").badge("v1.0")
        .trailing(row().key("theme-wrap").center_y().child(tema)).build_for::<State>(&k);

    let (total, atendidos, ausentes) = s.kpis();
    let kpis = row().key("kpis").w_full().gap(10.0)
        .child(StatCard::new("Turnos del día", total.to_string()).subtitle("09:00 a 18:00").build(&k).key("stat-0").grow(1.0))
        .child(StatCard::new("Atendidos", atendidos.to_string()).subtitle("ya pasaron por consulta").accent(c.success.icon).build(&k).key("stat-1").grow(1.0))
        .child(StatCard::new("Ausentes", ausentes.to_string()).subtitle("sin comparecer").accent(c.danger.icon).build(&k).key("stat-2").grow(1.0));

    let filtro = SegmentedControl::new(&FILTROS, Some(s.filtro)).fit().label("Filtrar por estado")
        .on_pick(|st: &mut State, i, _: &mut Tx| st.filtro = i).build(&k).key("filter");
    let siguiente = Button::new("Siguiente").control_size(ControlSize::Small).variant(ButtonVariant::Accent)
        .on_press(|st: &mut State| st.siguiente()).build(&k).key("next");
    let falta = Button::new("Marcar ausente").control_size(ControlSize::Small).variant(ButtonVariant::Neutral)
        .on_press(|st: &mut State| st.ausente()).build(&k).key("absent");

    let cell_kit = k.clone();
    let tabla = Table::new(tabla_state, tabla_state_mut, num_filas, id_fila)
        .name("Turnos del consultorio")
        .column(TableColumn::new("hora", "Hora").width(72.0).sortable())
        .column(TableColumn::new("paciente", "Paciente").flex(1.6).min(120.0).sortable())
        .column(TableColumn::new("telefono", "Teléfono").width(116.0))
        .column(TableColumn::new("motivo", "Motivo").flex(1.4).min(110.0))
        .column(TableColumn::new("estado", "Estado").width(100.0))
        .striped(true).empty_message("Sin turnos con este estado").style(table_style(&k))
        .cell(move |st: &State, i: usize, col: &str| {
            let Some(t) = st.visibles().get(i).and_then(|&idx| st.turnos.get(idx)) else { return Cell::text(""); };
            match col {
                "hora" => Cell::text(t.hora).mono(),
                "paciente" => Cell::text(t.paciente),
                "telefono" => Cell::text(t.telefono).muted(),
                "motivo" => Cell::text(t.motivo).muted(),
                _ => Cell::el(Badge::new(t.estado.label()).tone(t.estado.tone()).build(&cell_kit).key(format!("badge-{}", t.hora))),
            }
        })
        .on_select(|st: &mut State, fila: &str, _: &mut Tx| st.seleccionar(fila))
        .on_sort(|st: &mut State, col: &str, dir: rune_kit::SortDir, _: &mut Tx| {
            st.turnos.sort_by(|a, b| {
                let ord = if col == "paciente" { a.paciente.cmp(b.paciente) } else { a.hora.cmp(b.hora) };
                dir.apply(ord)
            });
        })
        .build(s, &k).grow(1.0);

    let status = StatusBar::new().left(s.aviso.clone())
        .badge(if s.dark { "Oscuro" } else { "Claro" }, c.success)
        .right(format!("{} de {} turnos", s.visibles().len(), s.turnos.len()))
        .build(&k).key("status-bar");

    col().key("root").w_full().h_full().padding(12.0).gap(8.0).fill(c.page)
        .child(barra)
        .child(text("Agenda del día").key("section-title").font(type13().body_strong).color(c.text_base))
        .child(kpis)
        .child(row().key("toolbar").w_full().gap(8.0).center_y().child(filtro).child(siguiente).child(falta))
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
    fn la_agenda_tiene_kpis_tabla_y_acciones() {
        let rt = runtime(WINDOW);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key));
        for key in ["root", "win-titlebar", "theme", "section-title", "kpis", "stat-0", "stat-1", "stat-2", "filter", "next", "absent", "turnos-table", "status-bar"] {
            assert!(at(key).is_some(), "falta {key}");
        }
        assert_eq!(at("turnos-table").map(|e| e.role), Some("grid"));
        assert_eq!((type13().body_strong.size, type13().body_strong.weight), (13.0, 600.0));
        assert_eq!(rt.state.kpis(), (12, 3, 2));
    }

    #[test]
    fn el_filtro_por_estado_reduce_las_filas() {
        let mut rt = runtime(WINDOW);
        assert_eq!(num_filas(&rt.state), 12);
        tap(&mut rt, "segment1");
        assert_eq!(rt.state.filtro, 1);
        assert_eq!(num_filas(&rt.state), 7);
        tap(&mut rt, "segment3");
        assert_eq!(num_filas(&rt.state), 2);
    }

    #[test]
    fn siguiente_atiende_y_pasa_al_proximo_pendiente() {
        let mut rt = runtime(WINDOW);
        tap(&mut rt, "next");
        assert_eq!(rt.state.turnos[0].estado, Estado::Atendido);
        assert_eq!(rt.state.actual, 2, "el foco pasa a Ana Rivas");
        assert_eq!(rt.state.kpis().1, 4);
        assert!(rt.state.aviso.contains(" María Fernández"));
        rt.state.seleccionar("16:00");
        rt.state.ausente();
        assert_eq!(rt.state.turnos[10].estado, Estado::Ausente);
        assert_eq!(rt.state.kpis().2, 3);
    }

    #[test]
    fn el_modo_oscuro_y_el_layout_entran_en_800x600() {
        let mut rt = runtime((800.0, 600.0));
        tap(&mut rt, "theme");
        assert!(rt.state.dark);
        let els = rt.elements();
        for key in ["root", "win-titlebar", "section-title", "kpis", "stat-0", "stat-1", "stat-2", "toolbar", "filter", "next", "absent", "turnos-table", "status-bar"] {
            let e = els.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("sin {key}"));
            let [x, y, w, h] = e.rect;
            assert!(x >= -0.5 && y >= -0.5 && x + w <= 800.5 && y + h <= 600.5, "{key} se sale: {:?}", e.rect);
            let [vx, vy, vw, vh] = e.visible;
            assert!((vx - x).abs() <= 0.5 && (vy - y).abs() <= 0.5 && (vw - w).abs() <= 0.5 && (vh - h).abs() <= 0.5, "{key} recortado");
        }
    }
}
