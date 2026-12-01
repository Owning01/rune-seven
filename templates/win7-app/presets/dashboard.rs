//! Preset `dashboard`: panel KPI con tabla de actividad para Windows 7 SP1.
//!
//! Usa solo APIs verificadas de `rune` y `rune-kit`: `WindowTitlebar`, tres `StatCard`,
//! `SegmentedControl`, `Table` y `StatusBar`. Sin `unwrap` en el codigo de la app.

use std::borrow::Cow;

use rune::{
    Align, App, AppSpec, Cx, El, PerfProfile, WindowOptions, col, row, text,
};
use rune_kit::{
    Cell, Kit, SegmentedControl, StatCard, StatusBar, Table, TableColumn, TableState,
    Win7Accent, WindowTitlebar,
};

/// Acento del kit: `cobalt`, `emerald`, `amber`, `crimson`, `slate`, `violet` o `teal`.
/// `new-win7-app.ps1 -Accent` reescribe esta línea.
const ACCENT: Win7Accent = Win7Accent::Cobalt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum Range {
    #[default]
    Hoy,
    Semana,
    Mes,
}

struct Job {
    id: &'static str,
    name: &'static str,
    status: &'static str,
    ms: u32,
}

struct State {
    dark: bool,
    range: Range,
    table: TableState,
    jobs: Vec<Job>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            dark: false,
            range: Range::Hoy,
            table: TableState::new().key("activity-table"),
            jobs: vec![
                Job { id: "j1", name: "Copiar plantilla", status: "Hecho", ms: 42 },
                Job { id: "j2", name: "Compilar Win7", status: "Activo", ms: 128 },
                Job { id: "j3", name: "Auditar exe", status: "En cola", ms: 0 },
                Job { id: "j4", name: "Probar en VM", status: "En cola", ms: 0 },
                Job { id: "j5", name: "Publicar build", status: "Hecho", ms: 76 },
            ],
        }
    }
}

fn range_index(range: Range) -> usize {
    match range {
        Range::Hoy => 0,
        Range::Semana => 1,
        Range::Mes => 2,
    }
}

fn range_label(range: Range) -> &'static str {
    match range {
        Range::Hoy => "Hoy",
        Range::Semana => "Semana",
        Range::Mes => "Mes",
    }
}

/// (etiqueta, valor, subtitulo, delta) por rango. Todo texto estatico.
fn kpis(range: Range) -> [(&'static str, &'static str, &'static str, &'static str); 3] {
    match range {
        Range::Hoy => [
            ("Trabajos activos", "128", "de 240 en cola", "+12%"),
            ("Tiempo medio", "42 ms", "objetivo < 60 ms", "-3 ms"),
            ("Auditorias", "16", "sin errores", "OK"),
        ],
        Range::Semana => [
            ("Trabajos activos", "612", "de 940 en cola", "+8%"),
            ("Tiempo medio", "51 ms", "objetivo < 60 ms", "+2 ms"),
            ("Auditorias", "74", "2 advertencias", "OK"),
        ],
        Range::Mes => [
            ("Trabajos activos", "2.480", "de 3.100 en cola", "+19%"),
            ("Tiempo medio", "47 ms", "objetivo < 60 ms", "-1 ms"),
            ("Auditorias", "301", "sin errores", "OK"),
        ],
    }
}

/// `Kit::modern` con el acento de `ACCENT`: hue y chroma del esquema, luminosidad OKLCH
/// calibrada a WCAG AA por modo (5.2:1 con la tinta del modo claro y 4.6:1 con la del oscuro),
/// así que cambiar de acento nunca rompe el contraste de un botón, un switch, un foco ni un enlace.
fn kit(dark: bool) -> Kit {
    Kit::modern_with_accent(dark, ACCENT)
}

fn table_state(s: &State) -> &TableState {
    &s.table
}

fn table_state_mut(s: &mut State) -> &mut TableState {
    &mut s.table
}

fn row_count(s: &State) -> usize {
    s.jobs.len()
}

fn row_id(s: &State, i: usize) -> Cow<'_, str> {
    s.jobs[i].id.into()
}

fn view(s: &State, _: &mut Cx<State>) -> El {
    let k = kit(s.dark);
    let c = &k.c;

    let filter = SegmentedControl::new(&["Hoy", "Semana", "Mes"], Some(range_index(s.range)))
        .fit()
        .label("Rango de actividad")
        .on_pick(|st: &mut State, i, _| {
            st.range = match i {
                0 => Range::Hoy,
                1 => Range::Semana,
                _ => Range::Mes,
            };
        })
        .build(&k);
    let bar = WindowTitlebar::new("Mi App Win7")
        .subtitle("Panel KPI · Win7 SP1")
        .badge("v0.1")
        .trailing(filter)
        .build_for::<State>(&k);

    let mut cards = row().key("kpis").gap(10.0);
    for (i, (label, value, subtitle, delta)) in kpis(s.range).into_iter().enumerate() {
        let card = StatCard::new(label, value)
            .subtitle(subtitle)
            .delta(delta)
            .delta_color(k.c.success.icon)
            .build(&k)
            .key(format!("stat-{i}"));
        cards = cards.child(card.grow(1.0));
    }

    let table = Table::new(table_state, table_state_mut, row_count, row_id)
        .name("Actividad reciente")
        .column(TableColumn::new("job", "Trabajo").flex(2.0).min(120.0).sortable())
        .column(TableColumn::new("status", "Estado").width(110.0).sortable())
        .column(TableColumn::new("ms", "Tiempo").width(90.0).align(Align::End).sortable())
        .zebra(true)
        .cell(|s: &State, i, col| match col {
            "job" => Cell::text(s.jobs[i].name),
            "status" => Cell::text(s.jobs[i].status).muted(),
            _ => Cell::text(format!("{} ms", s.jobs[i].ms)).mono(),
        })
        .on_sort(|s: &mut State, col, dir, _| {
            s.jobs.sort_by(|a, b| {
                let ord = match col {
                    "job" => a.name.cmp(b.name),
                    "status" => a.status.cmp(b.status),
                    _ => a.ms.cmp(&b.ms),
                };
                dir.apply(ord)
            });
        })
        .build(s, &k)
        .grow(1.0);

    let status = StatusBar::new()
        .left(format!("Rango: {} · {} filas", range_label(s.range), s.jobs.len()))
        .badge("Software", k.c.success)
        .right("win7-audit PASS · 96 DPI")
        .build(&k)
        .key("status-bar");

    col().key("root").w_full().h_full().padding(16.0).gap(10.0).fill(c.page)
        .child(bar)
        .child(text("Actividad reciente").font(k.ty.ui_medium).color(c.text_muted))
        .child(cards)
        .child(table)
        .child(status)
}

fn main() {
    // Si este proceso es el relanzador de una actualizacion, espera al proceso viejo y
    // abre la app nueva. Devuelve enseguida en un arranque normal.
    rune_kit::handle_relaunch();
    App::new(AppSpec::new("Mi App Win7", (820.0, 560.0), State::default, view))
        .window_options(WindowOptions { borderless: true, ..Default::default() })
        .perf_profile(PerfProfile::Balanced)
        .run();
}

#[cfg(test)]
mod tests {
    use rune::{Env, Runtime};

    use super::*;

    fn runtime() -> Runtime<State> {
        let mut rt = Runtime::new(State::default(), view, (820.0, 560.0), Env::new(false, 1.0));
        rt.frame(0.0);
        rt
    }

    fn tap(rt: &mut Runtime<State>, key: &str) {
        let [x, y, w, h] = rt.presented(key).unwrap_or_else(|| panic!("sin elemento {key}")).0;
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        rt.pointer_move(cx, cy);
        rt.pointer_down(cx, cy);
        rt.pointer_up(cx, cy);
        rt.frame(0.0);
    }

    #[test]
    fn el_panel_tiene_kpis_tabla_y_barra_de_estado() {
        let rt = runtime();
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key));
        for key in [
            "win-titlebar", "win-close", "kpis", "stat-0", "stat-1", "stat-2",
            "activity-table", "status-bar", "root",
        ] {
            assert!(at(key).is_some(), "falta {key}");
        }
        assert_eq!(at("status-bar").map(|e| e.role), Some("status"));
        assert_eq!(at("activity-table").map(|e| e.role), Some("grid"));
        let value = els.iter().find(|e| e.key.as_deref() == Some("value"));
        assert_eq!(value.and_then(|e| e.text.as_deref()), Some("128"));
        assert!(els.iter().any(|e| e.text.as_deref() == Some("Copiar plantilla")));
    }

    #[test]
    fn el_filtro_cambia_el_rango_y_el_view_redibuja() {
        let mut rt = runtime();
        assert_eq!(rt.state.range, Range::Hoy);
        tap(&mut rt, "segment1");
        assert_eq!(rt.state.range, Range::Semana);
        let els = rt.elements();
        let value = els.iter().find(|e| e.key.as_deref() == Some("value"));
        assert_eq!(value.and_then(|e| e.text.as_deref()), Some("612"));
    }
}
