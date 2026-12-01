//! Preset inventory: stock de un depósito con KPIs, filtros y reposición.
//!
//! Tabla de siete columnas (código, producto, categoría, stock, mínimo,
//! costo unitario y valor), búsqueda por texto, filtro "solo bajo mínimo" y
//! acción "Reponer" al doble del mínimo. Los importes se guardan en centavos
//! (i64) y se formatean con separador de miles argentino. Sin unwrap.
use std::borrow::Cow;
use rune::{
    Align, App, AppSpec, Cx, El, PerfProfile, TextEdit, Tx, WindowOptions, col, row, text,
};
use rune_kit::{
    Button, ButtonVariant, Cell, ControlSize, Kit, StatCard, StatusBar, Table, TableColumn,
    TableState, TableStyle, TextInput, TextScale, Win7Accent, WindowTitlebar, fmt_number_es,
};
/// Tamaño de la ventana. El layout también se comprueba a 800x600.
const WINDOW: (f32, f32) = (1000.0, 700.0);
/// Acento del kit: new-win7-app.ps1 -Accent reescribe esta línea.
const ACCENT: Win7Accent = Win7Accent::Cobalt;
struct Producto {
    codigo: &'static str,
    nombre: &'static str,
    categoria: &'static str,
    stock: u32,
    minimo: u32,
    /// Centavos. Ningún importe se calcula con coma flotante.
    costo: i64,
}
impl Producto {
    fn valor(&self) -> i64 {
        i64::from(self.stock) * self.costo
    }
    fn bajo_minimo(&self) -> bool {
        self.stock < self.minimo
    }
}
struct State {
    dark: bool,
    query: TextEdit,
    solo_bajo: bool,
    seleccion: usize,
    tabla: TableState,
    items: Vec<Producto>,
    aviso: String,
}
impl Default for State {
    fn default() -> Self {
        Self {
            dark: false,
            query: TextEdit::default(),
            solo_bajo: false,
            seleccion: 2,
            tabla: TableState::new().key("stock-table"),
            items: vec![
                Producto { codigo: "FER-001", nombre: "Martillo de acero 16 oz", categoria: "Herramientas", stock: 42, minimo: 12, costo: 185000 },
                Producto { codigo: "FER-002", nombre: "Destornillador Phillips Nº 2", categoria: "Herramientas", stock: 8, minimo: 15, costo: 69000 },
                Producto { codigo: "FER-003", nombre: "Cinta de enmascarar 48 mm", categoria: "Consumibles", stock: 64, minimo: 20, costo: 42000 },
                Producto { codigo: "FER-004", nombre: "Taladro percutor 650 W", categoria: "Herramientas", stock: 6, minimo: 8, costo: 2490000 },
                Producto { codigo: "FER-005", nombre: "Tornillo M6 x 30 (caja 100)", categoria: "Ferretería", stock: 18, minimo: 25, costo: 124000 },
                Producto { codigo: "FER-006", nombre: "Guantes de nitrilo talla M", categoria: "Seguridad", stock: 115, minimo: 30, costo: 28000 },
                Producto { codigo: "FER-007", nombre: "Pintura látex blanca 4 L", categoria: "Pinturas", stock: 11, minimo: 10, costo: 875000 },
                Producto { codigo: "FER-008", nombre: "Nivel de burbuja 60 cm", categoria: "Herramientas", stock: 14, minimo: 6, costo: 318000 },
                Producto { codigo: "FER-009", nombre: "Sellador silicona neutra", categoria: "Consumibles", stock: 4, minimo: 12, costo: 109000 },
                Producto { codigo: "FER-010", nombre: "Escuadra de aluminio 30 cm", categoria: "Herramientas", stock: 27, minimo: 9, costo: 245000 },
            ],
            aviso: "Depósito central - turno mañana".to_owned(),
        }
    }
}
impl State {
    /// Escribe todo el stock a un CSV con BOM en Documentos, para que Excel abra los
    /// acentos. Los importes van con la coma decimal argentina que ya usa la app.
    fn exportar_csv(&mut self) {
        let mut rows = vec![vec![
            "Código".to_owned(),
            "Producto".to_owned(),
            "Categoría".to_owned(),
            "Stock".to_owned(),
            "Mínimo".to_owned(),
            "Costo unit.".to_owned(),
            "Valor".to_owned(),
        ]];
        for p in &self.items {
            rows.push(vec![
                p.codigo.to_owned(),
                p.nombre.to_owned(),
                p.categoria.to_owned(),
                p.stock.to_string(),
                p.minimo.to_string(),
                rune_kit::to_money(p.costo),
                rune_kit::to_money(p.valor()),
            ]);
        }
        let home = std::env::var("USERPROFILE").unwrap_or_default();
        let dir = if home.is_empty() { String::from(".") } else { format!("{home}\\Documents") };
        let path = format!("{dir}\\stock-deposito.csv");
        self.aviso = match std::fs::write(&path, rune_kit::encode_with_bom(&rows)) {
            Ok(()) => format!("Exportado a {path}"),
            Err(e) => format!("No se pudo exportar: {e}"),
        };
    }

    /// Índices visibles, en el orden original del depósito.
    fn visibles(&self) -> Vec<usize> {
        let q = self.query.text.to_lowercase();
        self.items
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                (!self.solo_bajo || p.bajo_minimo())
                    && (q.is_empty() || p.nombre.to_lowercase().contains(&q)
                        || p.codigo.to_lowercase().contains(&q) || p.categoria.to_lowercase().contains(&q))
            })
            .map(|(i, _)| i)
            .collect()
    }
    /// (cuenta de ítems, valor del inventario, ítems bajo mínimo).
    fn kpis(&self) -> (usize, i64, usize) {
        let valor = self.items.iter().map(Producto::valor).sum();
        let bajos = self.items.iter().filter(|p| p.bajo_minimo()).count();
        (self.items.len(), valor, bajos)
    }
    fn reponer(&mut self) {
        if let Some(p) = self.items.get_mut(self.seleccion) {
            let destino = p.minimo.saturating_mul(2);
            if p.stock >= destino {
                self.aviso = format!("{} ya está repuesto", p.codigo);
                return;
            }
            p.stock = destino;
            self.aviso = format!("{} repuesto a {} unidades", p.codigo, destino);
        }
    }
    fn seleccionar(&mut self, fila: &str) {
        if let Some(i) = self.items.iter().position(|p| p.codigo == fila) {
            self.seleccion = i;
        }
    }
}
/// Importe en centavos a texto es-AR. La división es entera: no hay f32 ni f64 aquí.
fn money(cents: i64) -> String {
    let n = cents.unsigned_abs();
    let signo = if cents < 0 { "-" } else { "" };
    format!("{signo}$ {},{:02}", fmt_number_es((n / 100) as i64), n % 100)
}
fn kit(dark: bool) -> Kit { Kit::modern_with_accent(dark, ACCENT) }
/// Escala de 13 pt: el título de sección va en peso 600.
fn type13() -> TextScale { TextScale::new(13.0, 1.2) }
fn table_style(k: &Kit) -> TableStyle {
    let t = type13();
    let mut s = TableStyle::from_kit(k);
    s.font = t.body; s.mono = t.mono; s.header_font = t.body_strong;
    s
}
fn tabla_state(s: &State) -> &TableState { &s.tabla }
fn tabla_state_mut(s: &mut State) -> &mut TableState { &mut s.tabla }
fn num_filas(s: &State) -> usize { s.visibles().len() }
fn id_fila(s: &State, i: usize) -> Cow<'_, str> {
    s.visibles().get(i).and_then(|&idx| s.items.get(idx)).map_or(Cow::Borrowed(""), |p| Cow::Borrowed(p.codigo))
}
fn view(s: &State, _cx: &mut Cx<State>) -> El {
    let k = kit(s.dark);
    let c = &k.c;
    let tema = Button::new(if s.dark { "Claro" } else { "Oscuro" })
        .control_size(ControlSize::Mini)
        .variant(ButtonVariant::Ghost)
        .on_press(|st: &mut State| st.dark = !st.dark)
        .build(&k)
        .key("theme");
    let barra = WindowTitlebar::new("Depósito Rune")
        .subtitle("Stock y reposición")
        .badge("v1.0")
        .trailing(row().key("theme-wrap").center_y().child(tema))
        .build_for::<State>(&k);
    let (total, valor, bajos) = s.kpis();
    let kpis = row().key("kpis").w_full().gap(10.0)
        .child(StatCard::new("Total de ítems", total.to_string()).subtitle("referencias activas").build(&k).key("stat-0").grow(1.0))
        .child(StatCard::new("Valor del inventario", money(valor)).subtitle("al costo unitario").build(&k).key("stat-1").grow(1.0))
        .child(StatCard::new("Bajo mínimo", bajos.to_string()).subtitle("reponer primero").accent(c.warning.icon).build(&k).key("stat-2").grow(1.0));
    let buscar = TextInput::new(&s.query)
        .placeholder("Buscar producto, código o categoría")
        .label("Buscar en el depósito")
        .clear_button()
        .width(None)
        .on_edit(|st: &mut State| &mut st.query)
        .on_change(|_: &mut State, _: &mut Tx| {})
        .build(&k)
        .key("search");
    let bajo = Button::new("Solo bajo mínimo")
        .control_size(ControlSize::Small)
        .variant(if s.solo_bajo { ButtonVariant::Accent } else { ButtonVariant::Neutral })
        .on_press(|st: &mut State| st.solo_bajo = !st.solo_bajo)
        .build(&k)
        .key("only-low");
    let reponer = Button::new("Reponer")
        .control_size(ControlSize::Small)
        .variant(ButtonVariant::Accent)
        .on_press(|st: &mut State| st.reponer())
        .build(&k)
        .key("replenish");
    let exportar = Button::new("Exportar CSV")
        .control_size(ControlSize::Small)
        .variant(ButtonVariant::Neutral)
        .on_press(|st: &mut State| st.exportar_csv())
        .build(&k)
        .key("export");
    let color_bajo = c.warning.icon;
    let tabla = Table::new(tabla_state, tabla_state_mut, num_filas, id_fila)
        .name("Stock del depósito")
        .column(TableColumn::new("codigo", "Código").width(88.0).sortable())
        .column(TableColumn::new("nombre", "Producto").flex(2.0).min(130.0).sortable())
        .column(TableColumn::new("categoria", "Categoría").flex(1.0).min(92.0))
        .column(TableColumn::new("stock", "Stock").width(64.0).align(Align::End))
        .column(TableColumn::new("minimo", "Mínimo").width(70.0).align(Align::End))
        .column(TableColumn::new("costo", "Costo unit.").width(102.0).align(Align::End))
        .column(TableColumn::new("valor", "Valor").width(108.0).align(Align::End))
        .striped(true)
        .empty_message("Sin productos con este filtro")
        .style(table_style(&k))
        .cell(move |st: &State, i: usize, col: &str| {
            let Some(p) = st.visibles().get(i).and_then(|&idx| st.items.get(idx)) else {
                return Cell::text("");
            };
            match col {
                "codigo" => Cell::text(p.codigo).mono(),
                "nombre" => Cell::text(p.nombre),
                "categoria" => Cell::text(p.categoria).muted(),
                "stock" if p.bajo_minimo() => Cell::text(p.stock.to_string()).color(color_bajo).mono(),
                "stock" => Cell::text(p.stock.to_string()).mono(),
                "minimo" => Cell::text(p.minimo.to_string()).muted().mono(),
                "costo" => Cell::text(money(p.costo)).mono(),
                _ => Cell::text(money(p.valor())).mono(),
            }
        })
        .on_select(|st: &mut State, fila: &str, _: &mut Tx| st.seleccionar(fila))
        .on_sort(|st: &mut State, col: &str, dir: rune_kit::SortDir, _: &mut Tx| {
            st.items.sort_by(|a, b| {
                let ord = match col {
                    "codigo" => a.codigo.cmp(b.codigo),
                    "nombre" => a.nombre.cmp(b.nombre),
                    _ => a.valor().cmp(&b.valor()),
                };
                dir.apply(ord)
            });
        })
        .build(s, &k)
        .grow(1.0);
    let status = StatusBar::new().left(s.aviso.clone())
        .badge(if s.dark { "Oscuro" } else { "Claro" }, c.success)
        .right(format!("{} de {} productos", s.visibles().len(), s.items.len()))
        .build(&k).key("status-bar");
    col().key("root").w_full().h_full().padding(12.0).gap(8.0).fill(c.page)
        .child(barra)
        .child(text("Stock del depósito").key("section-title").font(type13().body_strong).color(c.text_base))
        .child(kpis)
        .child(row().key("toolbar").w_full().gap(8.0).center_y()
            .child(search_wrap(buscar)).child(bajo).child(reponer).child(exportar))
        .child(tabla)
        .child(status)
}
/// Un envoltorio que deja al buscador tomar el ancho que sobra.
fn search_wrap(search: El) -> El { row().key("search-wrap").grow(1.0).shrink().min_w(120.0).child(search.w_full()) }
/// Entrada de la app. El scaffold reescribe el título de main con -Name.
pub fn app(title: &'static str) {
    let spec = AppSpec::new(title, WINDOW, State::default, view);
    App::new(spec).window_options(WindowOptions { borderless: true, ..Default::default() })
        .perf_profile(PerfProfile::Balanced).run();
}
fn main() {
    // Si este proceso es el relanzador de una actualizacion, espera al proceso viejo y
    // abre la app nueva. Devuelve enseguida en un arranque normal.
    rune_kit::handle_relaunch();
    app("Mi App Win7");
}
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
    fn el_deposito_muestra_kpis_tabla_y_controles() {
        let rt = runtime(WINDOW);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key));
        for key in ["root", "win-titlebar", "theme", "section-title", "kpis", "stat-0", "stat-1", "stat-2", "search", "only-low", "replenish", "export", "stock-table", "status-bar"] {
            assert!(at(key).is_some(), "falta {key}");
        }
        assert_eq!(at("stock-table").map(|e| e.role), Some("grid"));
        assert_eq!(at("status-bar").map(|e| e.role), Some("status"));
        assert_eq!((type13().body_strong.size, type13().body_strong.weight), (13.0, 600.0));
        assert_eq!(rt.state.kpis(), (10, 52530000, 4));
    }
    #[test]
    fn la_busqueda_y_el_filtro_de_minimo_reducen_las_filas() {
        let mut rt = runtime(WINDOW);
        assert_eq!(num_filas(&rt.state), 10);
        rt.state.query.text = "martillo".to_owned();
        rt.frame(0.0);
        assert_eq!(num_filas(&rt.state), 1);
        tap(&mut rt, "only-low");
        assert!(rt.state.solo_bajo);
        assert_eq!(num_filas(&rt.state), 0, "el martillo no está bajo mínimo");
        rt.state.query.text.clear();
        rt.frame(0.0);
        assert_eq!(num_filas(&rt.state), 4);
    }
    #[test]
    fn reponer_duplica_el_minimo_y_sube_el_valor() {
        let mut rt = runtime(WINDOW);
        let antes = rt.state.kpis();
        rt.state.seleccionar("FER-009");
        tap(&mut rt, "replenish");
        let p = &rt.state.items[8];
        assert_eq!(p.stock, 24, "el doble del mínimo 12");
        assert_eq!(rt.state.aviso, "FER-009 repuesto a 24 unidades");
        let despues = rt.state.kpis();
        assert_eq!(despues.2, antes.2 - 1);
        assert_eq!(despues.1, antes.1 + 20 * p.costo);
        assert_eq!(money(p.valor()), "$ 26.160,00");
    }
    #[test]
    fn el_layout_entra_en_800x600() {
        let mut rt = runtime((800.0, 600.0));
        tap(&mut rt, "theme");
        assert!(rt.state.dark);
        let els = rt.elements();
        for key in ["root", "win-titlebar", "section-title", "kpis", "stat-0", "stat-1", "stat-2", "toolbar", "search", "only-low", "replenish", "export", "stock-table", "status-bar"] {
            let e = els.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("sin {key}"));
            let [x, y, w, h] = e.rect;
            assert!(x >= -0.5 && y >= -0.5 && x + w <= 800.5 && y + h <= 600.5, "{key} se sale: {:?}", e.rect);
            let [vx, vy, vw, vh] = e.visible;
            assert!((vx - x).abs() <= 0.5 && (vy - y).abs() <= 0.5 && (vw - w).abs() <= 0.5 && (vh - h).abs() <= 0.5, "{key} recortado");
        }
    }
}