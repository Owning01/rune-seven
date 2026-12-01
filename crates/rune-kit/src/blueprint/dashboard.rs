//! Pantalla de indicadores: metricas calculadas sobre las tablas y un grafico por mes.

use std::collections::BTreeMap;

use rune::{El, col, row, text};

use crate::{ChartKind, ChartPoint, Kit, Metric};

use super::{AppState, DashboardScreen};

/// La pantalla: una fila de tarjetas y, si se declaro, el grafico.
pub fn view(state: &AppState, dash: &DashboardScreen, k: &Kit) -> El {
    let mut cards = row().key("bp-metrics").w_full().gap(12.0).items_start();
    for (label, metric) in &dash.metrics {
        cards = cards.child(card(k, label, &value_of(state, metric), metric_note(metric)));
    }

    let mut body = col().key("bp-dashboard").w_full().h_full().gap(18.0).px(16.0).py(14.0);

    if dash.metrics.is_empty() && dash.chart.is_none() {
        body = body.child(
            text("Esta pantalla no tiene indicadores declarados.")
                .font(k.ty.ui)
                .color(k.c.text_faint)
                .wrap(),
        );
    }

    if !dash.metrics.is_empty() {
        body = body.child(cards);
    }

    if let Some(chart) = &dash.chart {
        let points = chart_points(state, chart);
        let title = format!(
            "{} por mes",
            state
                .blueprint
                .entity_named(chart.entity())
                .and_then(|e| e.field_named(chart.value_field()))
                .map(|f| f.label)
                .unwrap_or("Total")
        );
        let mut panel = col().key("bp-chart-panel").w_full().gap(10.0).py(4.0);
        panel = panel.child(text(title).font(k.ty.ui_medium).color(k.c.text_base));
        panel = if points.is_empty() {
            panel.child(
                text("Todavía no hay fechas cargadas.")
                    .font(k.ty.small)
                    .color(k.c.text_faint)
                    .wrap(),
            )
        } else {
            let top = points.iter().map(|p| p.value).fold(0.0f32, f32::max);
            panel.child(
                crate::Chart::new(ChartKind::Bars, &points)
                    .height(260.0)
                    .max(nice_top(top))
                    .show_values(true)
                    .format(compact_money)
                    .build(k)
                    .key("bp-chart"),
            )
        };
        body = body.child(panel);
    }

    body
}

fn card(k: &Kit, label: &str, value: &str, note: &str) -> El {
    let big = rune::TextStyle { size: 26.0, weight: 600.0, line_height: 30.0, tracking: -0.4, ..k.ty.ui };
    col()
        .key(format!("bp-metric-{}", slug(label)))
        .gap(4.0)
        .grow(1.0)
        .min_w(0.0)
        .px(16.0)
        .py(14.0)
        .h(104.0)
        .radius(k.radius.lg)
        .fill(k.c.layer_02)
        .child(text(label.to_owned()).font(k.ty.caption()).color(k.c.text_muted).truncate())
        .child(text(value.to_owned()).font(big).color(k.c.text_base).truncate())
        .child(text(note.to_owned()).font(k.ty.small).color(k.c.text_faint).truncate())
}

fn slug(label: &str) -> String {
    label
        .chars()
        .map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .collect()
}

fn metric_note(metric: &Metric) -> &'static str {
    match metric {
        Metric::Count { .. } | Metric::Sum { .. } => "",
        Metric::Average { .. } => "promedio",
        Metric::CountWhere { .. } => "coinciden",
    }
}

/// Un importe corto para el eje: 212750 son "212 k" y no una etiqueta que no entra.
fn compact_money(value: f32) -> String {
    let cents = (value * 100.0).round() as i64;
    let abs = cents.unsigned_abs() as f64 / 100.0;
    if abs >= 1_000_000.0 {
        format!("{:.1}M", abs / 1_000_000.0).replace('.', ",")
    } else if abs >= 10_000.0 {
        format!("{:.0}k", abs / 1000.0)
    } else if abs >= 1_000.0 {
        format!("{:.1}k", abs / 1000.0).replace('.', ",")
    } else {
        crate::to_money(cents)
    }
}

/// El texto de la tarjeta. Los importes se muestran como dinero; el resto, como entero.
fn value_of(state: &AppState, metric: &Metric) -> String {
    let Some(entity) = state.blueprint.entity_index(metric.entity()) else {
        return "—".to_owned();
    };
    let rows = &state.tables[entity].rows;
    let column = metric.field().and_then(|f| state.blueprint.entities[entity].index_of(f));
    match metric {
        Metric::Count { .. } => crate::fmt_number_es(rows.len() as i64),
        Metric::CountWhere { value, .. } => {
            let Some(column) = column else {
                return "—".to_owned();
            };
            let count = rows.iter().filter(|r| r.get(column).map(String::as_str) == Some(*value)).count();
            crate::fmt_number_es(count as i64)
        }
        Metric::Sum { .. } => {
            let Some(column) = column else {
                return "—".to_owned();
            };
            let total: i64 = rows.iter().filter_map(|r| r.get(column)).filter_map(|v| crate::parse_money(v)).sum();
            crate::to_money(total)
        }
        Metric::Average { .. } => {
            let Some(column) = column else {
                return "—".to_owned();
            };
            let values: Vec<i64> = rows.iter().filter_map(|r| r.get(column)).filter_map(|v| crate::parse_money(v)).collect();
            if values.is_empty() {
                return crate::to_money(0);
            }
            let total: i64 = values.iter().sum();
            crate::to_money(total / values.len() as i64)
        }
    }
}

/// Suma por mes del campo de importe, con la fecha de la entidad.
fn chart_points(state: &AppState, chart: &super::ChartSpec) -> Vec<ChartPoint> {
    let Some(entity_index) = state.blueprint.entity_index(chart.entity()) else {
        return Vec::new();
    };
    let entity = &state.blueprint.entities[entity_index];
    let (Some(value_column), Some(date_column)) =
        (entity.index_of(chart.value_field()), date_column(entity, chart))
    else {
        return Vec::new();
    };
    let mut months: BTreeMap<String, i64> = BTreeMap::new();
    for row in &state.tables[entity_index].rows {
        let Some(date) = row.get(date_column) else {
            continue;
        };
        if date.len() < 7 {
            continue;
        }
        let cents = row.get(value_column).and_then(|v| crate::parse_money(v)).unwrap_or(0);
        *months.entry(date[..7].to_owned()).or_default() += cents;
    }
    months
        .into_iter()
        .map(|(month, cents)| ChartPoint::new(month_label(&month), cents as f32 / 100.0))
        .collect()
}

const MONTHS: [&str; 12] = ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic"];

/// "2026-03" se dibuja como "mar 26": corto y sin repetir el ano en cada barra.
fn month_label(month: &str) -> String {
    let parts: Vec<&str> = month.split('-').collect();
    if parts.len() != 2 {
        return month.to_owned();
    }
    let index: usize = parts[1].parse().unwrap_or(0);
    let name = MONTHS.get(index.saturating_sub(1)).copied().unwrap_or("?");
    let year = parts[0].get(2..).unwrap_or("");
    format!("{name} {year}")
}

fn date_column(entity: &crate::Entity, chart: &super::ChartSpec) -> Option<usize> {
    let mut date = chart.date_field().and_then(|f| entity.index_of(f));
    if date.is_none() {
        date = entity.fields.iter().position(|f| f.kind == crate::FieldType::Date);
    }
    date
}

/// Un tope redondo por encima del mayor valor, para que las barras usen el alto del panel.
fn nice_top(max: f32) -> f32 {
    if max <= 0.0 {
        return 1.0;
    }
    let step = 10f32.powf(max.log10().floor());
    for factor in [1.0, 1.2, 1.5, 2.0, 2.5, 3.0, 4.0, 5.0, 6.0, 8.0, 10.0] {
        let top = step * factor;
        if top >= max {
            return top;
        }
    }
    max
}