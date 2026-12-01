//! Chart: gráficos de barras verticales, barras horizontales y línea para dashboards.
//!
//! Sin dependencias nuevas: cada marca sale de tokens de Kit y de geometría pura, así que
//! el mismo componente sirve al look modern y al win7 a 96 DPI.
//!
//!     Chart::new(ChartKind::Bars, &[ChartPoint::new("Lun", 12.0)])
//!         .height(160.0)
//!         .build(&Kit::modern(false))
//!
//! Los valores negativos se recortan a cero: no se dibuja ninguna barra ni punto por debajo de
//! la línea base. El techo por defecto es un número lindo (1/2/5 x 10^n) que cubre el mayor
//! valor, no el valor crudo.

use rune::{Align, El, LineCap, Shape, canvas, col, el, row, text};

use crate::{Kit, format::fmt_number_es};

/// Alto del gráfico por defecto, en puntos.
pub const CHART_HEIGHT: f32 = 160.0;

const TOP_PAD: f32 = 18.0;
const BOTTOM_PAD: f32 = 18.0;
const EDGE_PAD: f32 = 6.0;
const GUTTER: f32 = 34.0;
const H_LABEL_W: f32 = 52.0;
const TICKS: [f32; 5] = [0.0, 0.25, 0.5, 0.75, 1.0];
const MAX_LABELS: usize = 12;
const BAR_FILL: f32 = 0.72;
const LINE_W: f32 = 2.0;
const DOT_SIZE: f32 = 3.0;

/// La forma del gráfico.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChartKind {
    /// Barras verticales, una por punto, apoyadas en la línea base.
    Bars,
    /// Barras horizontales, una por punto, apoyadas en el eje izquierdo.
    BarsHorizontal,
    /// Una polilínea con un punto dibujado en cada valor.
    Line,
}

/// Una categoría y su valor. El valor se recorta a [0, max] al dibujarlo.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartPoint {
    pub label: String,
    pub value: f32,
}

impl ChartPoint {
    pub fn new(label: impl Into<String>, value: f32) -> Self {
        ChartPoint { label: label.into(), value }
    }
}

/// Un gráfico. Se construye con Chart::new, se ajusta con los métodos builder y se monta
/// con Chart::build.
pub struct Chart {
    kind: ChartKind,
    points: Vec<ChartPoint>,
    height: f32,
    show_grid: bool,
    show_axis: bool,
    show_values: bool,
    max: Option<f32>,
    format: fn(f32) -> String,
}

impl Chart {
    pub fn new(kind: ChartKind, points: &[ChartPoint]) -> Chart {
        Chart {
            kind,
            points: points.to_vec(),
            height: CHART_HEIGHT,
            show_grid: true,
            show_axis: true,
            show_values: true,
            max: None,
            format: fmt_default,
        }
    }

    /// Alto total del gráfico, en puntos. CHART_HEIGHT (160) por defecto.
    pub fn height(mut self, h: f32) -> Self {
        self.height = if h.is_finite() && h > 0.0 { h } else { CHART_HEIGHT };
        self
    }

    /// Dibuja las guías de la escala. Activado por defecto.
    pub fn show_grid(mut self, on: bool) -> Self {
        self.show_grid = on;
        self
    }

    /// Dibuja las etiquetas de los ejes. Activado por defecto.
    pub fn show_axis(mut self, on: bool) -> Self {
        self.show_axis = on;
        self
    }

    /// Dibuja el valor sobre cada barra o punto. Activado por defecto.
    pub fn show_values(mut self, on: bool) -> Self {
        self.show_values = on;
        self
    }

    /// Techo de la escala. Por defecto, nice_max del mayor valor. Un valor no finito o
    /// no positivo se ignora.
    pub fn max(mut self, v: f32) -> Self {
        self.max = if v.is_finite() && v > 0.0 { Some(v) } else { None };
        self
    }

    /// Cómo se escribe cada número. Por defecto, fmt_number_es sin decimales.
    pub fn format(mut self, f: fn(f32) -> String) -> Self {
        self.format = f;
        self
    }

    /// El techo de la escala, redondeado hacia arriba cuando no se fija uno.
    fn limit(&self) -> f32 {
        match self.max {
            Some(v) => v,
            None => {
                let raw = self.points.iter().map(|p| p.value).fold(0.0_f32, f32::max);
                nice_max(raw)
            }
        }
    }

    /// Insets del área de trazado: izquierdo, superior, derecho e inferior.
    fn pads(&self) -> [f32; 4] {
        let top = if self.show_values { TOP_PAD } else { EDGE_PAD };
        let bottom = if self.show_axis { BOTTOM_PAD } else { EDGE_PAD };
        let left = if self.show_axis {
            if self.kind == ChartKind::BarsHorizontal { H_LABEL_W } else { GUTTER }
        } else {
            EDGE_PAD
        };
        let right = if self.kind == ChartKind::BarsHorizontal && self.show_values { GUTTER } else { EDGE_PAD };
        [left, top, right, bottom]
    }

    /// Alto útil del área de trazado. Nunca baja de 1 pt.
    fn plot_height(&self) -> f32 {
        let [_, top, _, bottom] = self.pads();
        (self.height - top - bottom).max(1.0)
    }

    /// Área de trazado como [x, y, ancho, alto] para un elemento de width x height.
    fn plot_box(&self, width: f32, height: f32) -> [f32; 4] {
        let [left, top, right, bottom] = self.pads();
        [left, top, (width - left - right).max(0.0), (height - top - bottom).max(1.0)]
    }

    /// Valor recortado a la escala visible. NaN y negativos valen cero.
    fn scaled(&self, value: f32) -> f32 {
        let limit = self.limit();
        if !value.is_finite() || value <= 0.0 {
            0.0
        } else if value > limit {
            limit
        } else {
            value
        }
    }

    /// Geometría de las barras como [x, y, ancho, alto] en puntos del elemento.
    ///
    /// Un valor cero (o negativo, recortado a cero) no produce barra. El ancho de cada barra es
    /// el 72 % de su celda, con un mínimo de 1 pt, así que 100 puntos caben sin desbordar.
    /// En Line devuelve una lista vacía.
    pub fn bar_rects(&self, width: f32, height: f32) -> Vec<[f32; 4]> {
        if self.kind == ChartKind::Line || self.points.is_empty() {
            return Vec::new();
        }
        let [px, py, pw, ph] = self.plot_box(width, height);
        if pw <= 0.0 || ph <= 0.0 {
            return Vec::new();
        }
        let n = self.points.len() as f32;
        let slot = if self.kind == ChartKind::Bars { pw / n } else { ph / n };
        // Una barra nunca baja de 1 punto: con mas puntos que pixeles se superponen en una
        // banda continua en vez de desaparecer bajo el ancho minimo.
        let thick = if slot >= 1.0 { (slot * BAR_FILL).max(1.0).min(slot) } else { 1.0 };
        let gap = (slot - thick) * 0.5;
        let mut out = Vec::new();
        for (i, p) in self.points.iter().enumerate() {
            let v = self.scaled(p.value);
            if v <= 0.0 {
                continue;
            }
            let ratio = v / self.limit();
            if self.kind == ChartKind::Bars {
                let h = (ratio * ph).max(1.0).min(ph);
                out.push([px + i as f32 * slot + gap, py + ph - h, thick, h]);
            } else {
                let w = (ratio * pw).max(1.0).min(pw);
                out.push([px, py + i as f32 * slot + gap, w, thick]);
            }
        }
        out
    }

    /// Centro de cada punto de la línea como (x, y) en puntos del elemento.
    ///
    /// El primero y el último tocan los bordes izquierdo y derecho del área de trazado. Con un
    /// solo punto, este queda en el centro. Una serie creciente da y decreciente: el origen
    /// está arriba.
    pub fn line_points(&self, width: f32, height: f32) -> Vec<(f32, f32)> {
        if self.kind != ChartKind::Line || self.points.is_empty() {
            return Vec::new();
        }
        let [px, py, pw, ph] = self.plot_box(width, height);
        let n = self.points.len();
        let step = if n == 1 { 0.0 } else { 1.0 / (n - 1) as f32 };
        self.points
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let ratio = self.scaled(p.value) / self.limit();
                let x = if n == 1 { px + pw * 0.5 } else { px + i as f32 * step * pw };
                (x, py + ph * (1.0 - ratio))
            })
            .collect()
    }

    /// Monta el gráfico en un El de ancho flexible y alto Chart::height.
    pub fn build(self, k: &Kit) -> El {
        let c = &k.c;
        let accent = c.bg_accent;
        let n = self.points.len();
        let ph = self.plot_height();
        let [left, top, right, bottom] = self.pads();
        let pin_plot = |e: El| e.pin(Some(left), Some(top), Some(right), Some(bottom));
        let label_h = k.ty.small.line_height.max(8.0);
        let limit = self.limit();
        let step = label_step(n);

        let mut root = col()
            .key("chart")
            .role("img")
            .label(format!("{:?}, {n} puntos", self.kind))
            .w_full()
            .h(self.height);

        if self.show_grid {
            let mut grid = Shape::new();
            for f in TICKS {
                if self.kind == ChartKind::BarsHorizontal {
                    let x = 0.1 + 0.2 * f;
                    grid = grid.stroke_with(vec![[x, 0.0], [x, ph]], false, 1.0, LineCap::Butt, c.border_muted);
                } else {
                    let y = 0.5 + (ph - 1.0) * (1.0 - f);
                    grid = grid.stroke_with(vec![[0.0, y], [1.0, y]], false, 1.0, LineCap::Butt, c.border_muted);
                }
            }
            let grid = canvas(grid.view_box(1.0, ph)).key("chart-grid").a11y_hidden();
            root = root.child(pin_plot(grid));
        }

        match self.kind {
            ChartKind::Bars => {
                let mut marks = row()
                    .key("chart-marks")
                    .equal_columns(n.max(1))
                    .items_end();
                for (i, p) in self.points.iter().enumerate() {
                    let v = self.scaled(p.value);
                    let bar = if v > 0.0 {
                        let h = (v / limit * ph).max(1.0).min(ph);
                        el()
                            .key(format!("bar-{i}"))
                            .w_frac(BAR_FILL)
                            .h(h)
                            .corners([k.radius.sm, k.radius.sm, 0.0, 0.0])
                            .fill(accent)
                            .a11y_hidden()
                    } else {
                        el().key(format!("bar-{i}"))
                    };
                    marks = marks.child(bar);
                }
                root = root.child(pin_plot(marks));
            }
            ChartKind::BarsHorizontal => {
                let mut marks = col().key("chart-marks");
                for (i, p) in self.points.iter().enumerate() {
                    let v = self.scaled(p.value);
                    let bar = if v > 0.0 {
                        el()
                            .key(format!("bar-{i}"))
                            .w_frac(v / limit)
                            .h(1.0)
                            .corners([0.0, k.radius.sm, k.radius.sm, 0.0])
                            .fill(accent)
                            .a11y_hidden()
                    } else {
                        el().key(format!("bar-{i}"))
                    };
                    marks = marks.child(
                        row()
                            .key(format!("bar-row-{i}"))
                            .grow(1.0)
                            .center_y()
                            .child(bar.h(((ph / n.max(1) as f32) * BAR_FILL).max(1.0))),
                    );
                }
                root = root.child(pin_plot(marks));
            }
            ChartKind::Line => {
                let ratios: Vec<f32> = self
                    .points
                    .iter()
                    .map(|p| self.scaled(p.value) / limit)
                    .collect();
                let to_shape_y = |r: f32| 0.5 + (ph - 1.0) * (1.0 - r);
                let mut shape = Shape::new();
                if n >= 2 {
                    let pts: Vec<[f32; 2]> = ratios
                        .iter()
                        .enumerate()
                        .map(|(i, r)| [i as f32 / (n - 1) as f32, to_shape_y(*r)])
                        .collect();
                    shape = shape.stroke(pts, LINE_W, accent);
                }
                let line = canvas(shape.view_box(1.0, ph)).key("chart-marks").a11y_hidden();
                root = root.child(pin_plot(line));

                // Los puntos van en celdas entre marcas: así el borde de cada celda cae
                // exactamente en i/(n-1) del ancho, sin depender del ancho real del elemento.
                if n == 1 {
                    let dot = el()
                        .key("dot-0")
                        .size(DOT_SIZE, DOT_SIZE)
                        .radius(DOT_SIZE * 0.5)
                        .fill(accent)
                        .a11y_hidden();
                    let dots = row().key("chart-dots").equal_columns(1).child(row().center().child(dot));
                    root = root.child(pin_plot(dots));
                } else {
                    let mut cells: Vec<El> = (0..n - 1).map(|j| el().key(format!("dot-cell-{j}"))).collect();
                    for (i, r) in ratios.iter().enumerate() {
                        let y = to_shape_y(*r) - DOT_SIZE * 0.5;
                        let dot = el()
                            .key(format!("dot-{i}"))
                            .size(DOT_SIZE, DOT_SIZE)
                            .radius(DOT_SIZE * 0.5)
                            .fill(accent)
                            .a11y_hidden();
                        let index = i.saturating_sub(1);
                        let cell = std::mem::replace(&mut cells[index], el());
                        let dot = if i == 0 {
                            dot.absolute(-DOT_SIZE * 0.5, y)
                        } else {
                            dot.pin(None, Some(y), Some(-DOT_SIZE * 0.5), None)
                        };
                        cells[index] = cell.child(dot);
                    }
                    let mut dots = row().key("chart-dots").equal_columns(n - 1);
                    for cell in cells {
                        dots = dots.child(cell);
                    }
                    root = root.child(pin_plot(dots));
                }
            }
        }

        if self.show_values {
            if self.kind == ChartKind::BarsHorizontal {
                let mut values = col().key("chart-values").pin(None, Some(top), Some(2.0), Some(bottom));
                for (i, p) in self.points.iter().enumerate() {
                    let value = text((self.format)(self.scaled(p.value)))
                        .key(format!("value-{i}"))
                        .font(k.ty.small_medium)
                        .color(c.text_base)
                        .grow(1.0)
                        .center_y()
                        .truncate();
                    values = values.child(value);
                }
                root = root.child(values);
            } else {
                let mut values = row()
                    .key("chart-values")
                    .pin(Some(left), None, Some(right), Some(self.height - top))
                    .h(label_h)
                    .equal_columns(n.max(1));
                for (i, p) in self.points.iter().enumerate() {
                    let cell = if i % step == 0 || i + 1 == n {
                        text((self.format)(self.scaled(p.value)))
                            .font(k.ty.small_medium)
                            .color(c.text_base)
                            .align(Align::Center)
                            .truncate()
                    } else {
                        el()
                    };
                    values = values.child(cell.key(format!("value-{i}")));
                }
                root = root.child(values);
            }
        }

        if self.show_axis {
            let mut y_labels = el().key("chart-labels-y");
            if self.kind == ChartKind::BarsHorizontal {
                for (i, p) in self.points.iter().enumerate() {
                    let slot = ph / n.max(1) as f32;
                    let y = top + i as f32 * slot + (slot - label_h) * 0.5;
                    let label = text(p.label.clone())
                        .key(format!("ylabel-{i}"))
                        .font(k.ty.small)
                        .color(c.text_muted)
                        .align(Align::End)
                        .truncate();
                    y_labels = y_labels.child(label.absolute(0.0, y).w(H_LABEL_W - 6.0).h(label_h));
                }
            } else {
                for (i, f) in TICKS.iter().enumerate() {
                    let y = top + ph * (1.0 - f) - label_h * 0.5;
                    let label = text((self.format)(limit * f))
                        .key(format!("ylabel-{i}"))
                        .font(k.ty.small)
                        .color(c.text_muted)
                        .align(Align::End)
                        .truncate();
                    y_labels = y_labels.child(label.absolute(0.0, y).w(GUTTER - 6.0).h(label_h));
                }
            }
            root = root.child(y_labels);

            let mut x_labels = row()
                .key("chart-labels-x")
                .pin(Some(left), None, Some(right), Some(2.0))
                .h(label_h);
            if self.kind == ChartKind::BarsHorizontal {
                x_labels = x_labels.equal_columns(TICKS.len());
                for (i, f) in TICKS.iter().enumerate() {
                    x_labels = x_labels.child(
                        text((self.format)(limit * f))
                            .key(format!("xlabel-{i}"))
                            .font(k.ty.small)
                            .color(c.text_muted)
                            .align(Align::Center)
                            .truncate(),
                    );
                }
            } else {
                x_labels = x_labels.equal_columns(n.max(1));
                for (i, p) in self.points.iter().enumerate() {
                    let cell = if i % step == 0 || i + 1 == n {
                        text(p.label.clone())
                            .font(k.ty.small)
                            .color(c.text_muted)
                            .align(Align::Center)
                            .truncate()
                    } else {
                        el()
                    };
                    x_labels = x_labels.child(cell.key(format!("xlabel-{i}")));
                }
            }
            root = root.child(x_labels);
        }

        root
    }
}

/// Redondea v hacia arriba a 1, 2, 5 o 10 x 10^n. Cero y no finitos dan 1.
pub fn nice_max(v: f32) -> f32 {
    if !v.is_finite() || v <= 0.0 {
        return 1.0;
    }
    let exponent = v.log10().floor();
    let base = 10.0_f32.powf(exponent);
    if !base.is_finite() || base <= 0.0 {
        return v.max(1.0);
    }
    let mantissa = v / base;
    let step = if mantissa <= 1.0 {
        1.0
    } else if mantissa <= 2.0 {
        2.0
    } else if mantissa <= 5.0 {
        5.0
    } else {
        10.0
    };
    let result = step * base;
    if result.is_finite() { result } else { v }
}

/// Formato por defecto: miles con punto, sin decimales.
fn fmt_default(v: f32) -> String {
    if v.is_finite() {
        fmt_number_es(v.round() as i64)
    } else {
        "0".to_owned()
    }
}

/// Cada cuántas etiquetas se dibuja cuando hay más de doce puntos.
fn label_step(n: usize) -> usize {
    if n <= MAX_LABELS { 1 } else { n.div_ceil(MAX_LABELS) }
}

#[cfg(test)]
mod tests {
    use rune::{Cx, El, Env, Runtime, col};

    use super::*;

    const W: f32 = 600.0;
    const H: f32 = 160.0;

    fn points(values: &[f32]) -> Vec<ChartPoint> {
        values
            .iter()
            .enumerate()
            .map(|(i, v)| ChartPoint::new(format!("P{i}"), *v))
            .collect()
    }

    fn chart(kind: ChartKind, values: &[f32]) -> Chart {
        Chart::new(kind, &points(values))
    }

    #[test]
    fn four_equal_bars_have_the_same_height_and_do_not_overlap() {
        let c = chart(ChartKind::Bars, &[25.0, 25.0, 25.0, 25.0]).max(100.0);
        let rects = c.bar_rects(W, H);
        assert_eq!(rects.len(), 4);
        let full = H - TOP_PAD - BOTTOM_PAD;
        for r in &rects {
            assert!((r[3] - full / 4.0).abs() < 0.01, "altura {r:?}, esperado {}", full / 4.0);
        }
        for pair in rects.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            assert!(a[0] + a[2] <= b[0] + 0.001, "barras solapadas: {a:?} / {b:?}");
        }
        let top = chart(ChartKind::Bars, &[100.0]).bar_rects(W, H);
        assert!((top[0][3] - full).abs() < 0.01, "la barra máxima no llena el alto: {:?}", top[0]);
        assert!((top[0][1] - TOP_PAD).abs() < 0.01);
    }

    #[test]
    fn a_zero_value_draws_no_bar() {
        let c = chart(ChartKind::Bars, &[10.0, 0.0, -4.0, 5.0]);
        let rects = c.bar_rects(W, H);
        assert_eq!(rects.len(), 2, "solo dos barras positivas: {rects:?}");
    }

    #[test]
    fn a_hundred_points_stay_inside_the_width() {
        let values: Vec<f32> = (0..100).map(|i| (i % 17) as f32 + 1.0).collect();
        let c = chart(ChartKind::Bars, &values);
        let rects = c.bar_rects(W, H);
        assert_eq!(rects.len(), 100);
        for r in &rects {
            assert!(r[2] >= 1.0, "barra más fina que 1 pt: {r:?}");
            assert!(r[0] >= GUTTER - 0.01 && r[0] + r[2] <= W - EDGE_PAD + 0.01, "barra fuera: {r:?}");
        }
    }

    #[test]
    fn horizontal_bars_grow_from_the_axis_without_overlapping() {
        let c = chart(ChartKind::BarsHorizontal, &[10.0, 20.0, 0.0, 40.0]);
        let rects = c.bar_rects(W, H);
        assert_eq!(rects.len(), 3);
        for r in &rects {
            assert!((r[0] - H_LABEL_W).abs() < 0.01);
            assert!(r[2] > 0.0 && r[2] <= W - H_LABEL_W - GUTTER + 0.01);
        }
        for pair in rects.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            assert!(a[1] + a[3] <= b[1] + 0.001, "filas solapadas: {a:?} / {b:?}");
        }
    }

    #[test]
    fn line_points_touch_both_ends_and_fall_as_values_rise() {
        let c = chart(ChartKind::Line, &[1.0, 2.0, 3.0, 4.0]).max(4.0);
        let pts = c.line_points(W, H);
        assert_eq!(pts.len(), 4);
        let usable_w = W - GUTTER - EDGE_PAD;
        assert!((pts[0].0 - GUTTER).abs() < 0.01, "el primero no toca el borde: {:?}", pts[0]);
        assert!((pts[3].0 - (GUTTER + usable_w)).abs() < 0.01, "el último no toca el borde: {:?}", pts[3]);
        for pair in pts.windows(2) {
            assert!(pair[0].1 > pair[1].1, "la serie creciente no baja en y: {pair:?}");
        }
        assert!((pts[3].1 - TOP_PAD).abs() < 0.01, "el mayor no llega arriba: {:?}", pts[3]);
    }

    #[test]
    fn a_pretty_max_rounds_up_to_one_two_or_five() {
        for (raw, expected) in [(7.0, 10.0), (12.0, 20.0), (45.0, 50.0), (0.0, 1.0), (-3.0, 1.0), (100.0, 100.0)] {
            assert_eq!(nice_max(raw), expected, "nice_max({raw})");
        }
    }

    #[derive(Clone, Copy)]
    struct ViewState {
        kind: ChartKind,
        dark: bool,
        custom: bool,
    }

    fn view(s: &ViewState, _: &mut Cx<ViewState>) -> El {
        let k = if s.dark { Kit::modern(true) } else { Kit::modern(false) };
        let values = [12.0, 24.0, 18.0, 30.0];
        let mut c = Chart::new(s.kind, &points(&values));
        if s.custom {
            c = c.format(|v| format!("{} u", v as i64));
        }
        col().items_start().child(c.build(&k))
    }

    fn render(kind: ChartKind, dark: bool, custom: bool) -> Vec<rune::ElementInfo> {
        let env = Env { system_dark: dark, scale: 1.0 };
        let mut rt = Runtime::new(ViewState { kind, dark, custom }, view, (W, H), env);
        rt.frame(0.0);
        rt.elements()
    }

    fn at<'a>(els: &'a [rune::ElementInfo], key: &str) -> &'a rune::ElementInfo {
        els.iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("sin el elemento {key}"))
    }

    fn child_count(els: &[rune::ElementInfo], parent: &str) -> usize {
        let index = els
            .iter()
            .position(|e| e.key.as_deref() == Some(parent))
            .unwrap_or_else(|| panic!("sin el elemento {parent}"));
        els.iter().filter(|e| e.parent == Some(index)).count()
    }

    #[test]
    fn bars_line_and_horizontal_mount_with_the_expected_children() {
        for dark in [false, true] {
            for kind in [ChartKind::Bars, ChartKind::Line, ChartKind::BarsHorizontal] {
                let els = render(kind, dark, false);
                let root = at(&els, "chart");
                assert_eq!(root.role, "img");
                assert!(root.label.as_deref().is_some_and(|l| l.contains("4 puntos")));
                assert_eq!(root.rect[2], W);
                assert_eq!(root.rect[3], H);
                let expected = if kind == ChartKind::Line { 6 } else { 5 };
                assert_eq!(child_count(&els, "chart"), expected, "{kind:?} dark={dark}");
                for i in 0..4 {
                    if kind != ChartKind::Line {
                        let _ = at(&els, &format!("bar-{i}"));
                    }
                    let _ = at(&els, &format!("value-{i}"));
                    if kind == ChartKind::BarsHorizontal || i < 5 {
                        let _ = at(&els, &format!("ylabel-{i}"));
                    }
                    let _ = at(&els, &format!("xlabel-{i}"));
                }
                if kind == ChartKind::Line {
                    for i in 0..4 {
                        assert_eq!(at(&els, &format!("dot-{i}")).fill, Kit::modern(dark).c.bg_accent);
                    }
                } else {
                    assert_eq!(at(&els, "bar-0").fill, Kit::modern(dark).c.bg_accent);
                }
            }
        }
    }

    #[test]
    fn custom_format_reaches_the_value_labels() {
        for kind in [ChartKind::Bars, ChartKind::Line, ChartKind::BarsHorizontal] {
            let els = render(kind, false, true);
            assert_eq!(at(&els, "value-0").text.as_deref(), Some("12 u"), "{kind:?}");
        }
    }

    fn many_view(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::modern(false);
        let values: Vec<f32> = (0..24).map(|i| i as f32 + 1.0).collect();
        col().items_start().child(Chart::new(ChartKind::Bars, &points(&values)).build(&k))
    }

    #[test]
    fn more_than_twelve_points_skip_some_axis_labels() {
        let mut rt = Runtime::new((), many_view, (W, H), Env { system_dark: false, scale: 1.0 });
        rt.frame(0.0);
        let els = rt.elements();
        let labels: Vec<&rune::ElementInfo> = els
            .iter()
            .filter(|e| e.key.as_deref().is_some_and(|key| key.starts_with("xlabel-")))
            .filter(|e| e.text.is_some())
            .collect();
        assert!(labels.len() < 24, "se dibujaron las 24 etiquetas: {}", labels.len());
    }
}
