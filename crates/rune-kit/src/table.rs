//! Table: a virtualised data table over rows the app keeps, with a sticky header, sortable and
//! resizable columns, row selection and keyboard navigation.
//!
//! The app owns the rows and their order; [`TableState`] in its state keeps what the table adds
//! (the sort shown in the header, columns the user resized, the selection and the keyboard
//! cursor). Only the rows on screen are built ([`El::virtual_rows`]), so 100,000 rows cost what
//! the visible thirty do. A header click sets the sort and calls [`Table::on_sort`], where the
//! app reorders its rows. Dragging a header's right edge resizes its column within its
//! [`min`](TableColumn::min) and [`max`](TableColumn::max); a double click on the edge puts it
//! back. [`Table::striped`] bands every other row, [`Table::compact`] tightens the metrics for a
//! dense table, and [`Table::empty_message`] fills the pane while there are no rows. The rows
//! in view are the only ones built, so a commit costs what the screen shows. The table is one focus stop: Up and Down move the selection, Left and Right move
//! the focused cell across the cursor's row, Home and End and Page Up and Page Down jump to the
//! row ends, Return opens, and with [`TableState::multi_select`] Shift extends, Cmd-click toggles
//! and Cmd-A selects every row. The focused cell draws the keyboard ring inside its own edge;
//! with no cursor yet the table rings itself.
//!
//! ```ignore
//! struct App { files: Vec<File>, table: TableState }
//! Table::new(|s: &App| &s.table, |s: &mut App| &mut s.table, |s: &App| s.files.len(), |s: &App, i| s.files[i].id.as_str().into())
//!     .column(TableColumn::new("name", "Name").flex(2.0).min(160.0).sortable())
//!     .column(TableColumn::new("size", "Size").width(90.0).align(Align::End).sortable())
//!     .cell(|s: &App, i, col| match col {
//!         "name" => Cell::text(&s.files[i].name),
//!         _ => Cell::text(format_size(s.files[i].size)).mono(),
//!     })
//!     .on_sort(|s: &mut App, col, dir| s.sort_files(col, dir))
//!     .build(s, &kit)
//! ```

use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use rune::{
    Align, Color, Cursor, Drag, El, GrowthSpec, Key, KeyEvent, Phase, ScrollSpec, TextStyle, Tx, col, el, icon, row,
    text,
};

use crate::{Kit, press_over};

/// Which way a column sorts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SortDir {
    Ascending,
    Descending,
}

impl SortDir {
    /// Alias corto de [`SortDir::Ascending`], para `TableViewState`.
    #[allow(non_upper_case_globals)]
    pub const Asc: SortDir = SortDir::Ascending;
    /// Alias corto de [`SortDir::Descending`], para `TableViewState`.
    #[allow(non_upper_case_globals)]
    pub const Desc: SortDir = SortDir::Descending;

    pub fn flip(self) -> SortDir {
        match self {
            SortDir::Ascending => SortDir::Descending,
            SortDir::Descending => SortDir::Ascending,
        }
    }
    /// Applies the direction to an ascending comparison.
    pub fn apply(self, o: std::cmp::Ordering) -> std::cmp::Ordering {
        match self {
            SortDir::Ascending => o,
            SortDir::Descending => o.reverse(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Width {
    Fixed(f32),
    Flex(f32),
}

/// Filtro y orden de una vista sobre filas que la app guarda como vectores de texto.
/// No posee las filas: visible devuelve los indices que hay que mostrar, en el orden elegido.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TableViewState {
    /// Columna y sentido del orden; None deja el orden original.
    pub sort: Option<(usize, SortDir)>,
    /// Texto a buscar, sin acentos y sin distincion de mayusculas.
    pub query: String,
}

impl TableViewState {
    pub fn new() -> Self {
        Self::default()
    }

    /// La misma columna invierte el sentido; otra columna empieza ascendente.
    pub fn toggle_sort(&mut self, column: usize) {
        self.sort = Some(match self.sort {
            Some((c, d)) if c == column => (column, d.flip()),
            _ => (column, SortDir::Ascending),
        });
    }

    /// Los indices visibles: primero los que contienen query en cualquier celda, despues
    /// ordenados por la columna elegida. El desempate es el indice original, asi que el orden
    /// es estable y un cambio de sentido no reordena los valores repetidos.
    pub fn visible(&self, rows: &[Vec<String>]) -> Vec<usize> {
        let borrowed: Vec<&[String]> = rows.iter().map(Vec::as_slice).collect();
        self.visible_refs(&borrowed)
    }

    /// Igual que visible, sobre filas ya prestadas: una app que guarda sus filas en una
    /// struct propia no tiene que clonar cada celda en cada cuadro.
    pub fn visible_refs(&self, rows: &[&[String]]) -> Vec<usize> {
        let needle = fold(&self.query);
        let mut buffer = String::new();
        let mut indices: Vec<usize> = if needle.is_empty() {
            (0..rows.len()).collect()
        } else {
            let mut keep = Vec::new();
            for (i, row) in rows.iter().enumerate() {
                let mut hit = false;
                for value in row.iter() {
                    fold_into(&mut buffer, value);
                    if buffer.contains(&needle) {
                        hit = true;
                        break;
                    }
                }
                if hit {
                    keep.push(i);
                }
            }
            keep
        };
        if let Some((column, dir)) = self.sort {
            // Una clave por fila, no una por comparacion: 5 000 filas pasan de decenas de
            // miles de normalizaciones a 5 000.
            let mut keyed: Vec<(SortKey, usize)> =
                indices.into_iter().map(|i| (SortKey::for_cell(cell(rows[i], column)), i)).collect();
            keyed.sort_by(|(a, ai), (b, bi)| dir.apply(a.order(b)).then_with(|| ai.cmp(bi)));
            indices = keyed.into_iter().map(|(_, i)| i).collect();
        }
        indices
    }

    /// El marcador del encabezado: triangulo arriba o abajo.
    pub fn sort_marker(&self, column: usize) -> Option<&'static str> {
        self.sort.and_then(|(c, d)| (c == column).then_some(match d {
            SortDir::Ascending => "▲",
            SortDir::Descending => "▼",
        }))
    }
}

/// La celda column, o una cadena vacia si la fila es mas corta.
fn cell(row: &[String], column: usize) -> &str {
    row.get(column).map_or("", String::as_str)
}

/// Quita los acentos latinos mas habituales y baja a minusculas. Sin dependencias nuevas:
/// cubre el espanol y las vocales acentuadas del Latin-1.
/// La clave de orden de una celda: numero cuando se puede, texto plegado si no.
///
/// Un importe con formato ("$ 10.000,00") tiene que ordenar por su valor: comparado como
/// texto, "10.000" cae antes que "9.000" y la tabla miente.
enum SortKey {
    Number(f64),
    Text(String),
}

impl SortKey {
    fn for_cell(value: &str) -> SortKey {
        let trimmed = value.trim();
        match trimmed.parse::<f64>() {
            Ok(number) if number.is_finite() => return SortKey::Number(number),
            _ => {}
        }
        if let Some(cents) = crate::parse_money(trimmed) {
            return SortKey::Number(cents as f64);
        }
        SortKey::Text(fold(trimmed))
    }

    fn order(&self, other: &SortKey) -> Ordering {
        match (self, other) {
            (SortKey::Number(a), SortKey::Number(b)) => a.partial_cmp(b).unwrap_or(Ordering::Equal),
            (SortKey::Text(a), SortKey::Text(b)) => a.cmp(b),
            (SortKey::Number(_), SortKey::Text(_)) => Ordering::Less,
            (SortKey::Text(_), SortKey::Number(_)) => Ordering::Greater,
        }
    }
}

fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    fold_into(&mut out, s);
    out
}

/// Igual que fold pero reusa el buffer: filtrar 5 000 filas no debe crear 35 000 cadenas
/// por cuadro.
fn fold_into(out: &mut String, s: &str) {
    out.clear();
    out.extend(s.chars().map(|c| match c {
            'á' | 'à' | 'ä' | 'â' | 'ã' | 'å' | 'Á' | 'À' | 'Ä' | 'Â' | 'Ã' | 'Å' => 'a',
            'ç' | 'Ç' => 'c',
            'é' | 'è' | 'ë' | 'ê' | 'É' | 'È' | 'Ë' | 'Ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' | 'Í' | 'Ì' | 'Ï' | 'Î' => 'i',
            'ñ' | 'Ñ' => 'n',
            'ó' | 'ò' | 'ö' | 'ô' | 'õ' | 'Ó' | 'Ò' | 'Ö' | 'Ô' | 'Õ' => 'o',
            'ú' | 'ù' | 'ü' | 'û' | 'Ú' | 'Ù' | 'Ü' | 'Û' => 'u',
            'ý' | 'ÿ' | 'Ý' => 'y',
        c if c.is_ascii_uppercase() => c.to_ascii_lowercase(),
        c => c,
    }));
}

/// A compact table's row height ([Table::compact]).
const COMPACT_ROW: f32 = 22.0;
/// A compact table's header height.
const COMPACT_HEADER: f32 = 26.0;
/// Points either side of a compact table's cells.
const COMPACT_PAD: f32 = 8.0;

/// A column: its id (what [`Table::cell`] and [`Table::on_sort`] receive), header title, width,
/// alignment and whether it sorts and resizes.
#[derive(Clone, Debug)]
pub struct TableColumn {
    id: String,
    title: String,
    width: Width,
    min: f32,
    max: f32,
    align: Align,
    sortable: bool,
    resizable: bool,
}

impl TableColumn {
    /// A column sharing the free width with the other flex columns (weight 1), at least 48
    /// points wide, resizable and not sortable.
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> TableColumn {
        TableColumn {
            id: id.into(),
            title: title.into(),
            width: Width::Flex(1.0),
            min: 48.0,
            max: f32::INFINITY,
            align: Align::Start,
            sortable: false,
            resizable: true,
        }
    }
    /// A fixed width in points.
    pub fn width(mut self, w: f32) -> Self {
        self.width = Width::Fixed(w.max(0.0));
        self
    }
    /// A share of the width the fixed columns leave, by weight (1 by default).
    pub fn flex(mut self, weight: f32) -> Self {
        self.width = Width::Flex(weight.max(0.0));
        self
    }
    /// The narrowest the column gets, by layout or by dragging.
    pub fn min(mut self, w: f32) -> Self {
        self.min = w.max(0.0);
        self
    }
    /// The widest the column gets.
    pub fn max(mut self, w: f32) -> Self {
        self.max = w.max(0.0);
        self
    }
    /// Where cells and the title sit: numbers read best at the end.
    pub fn align(mut self, a: Align) -> Self {
        self.align = a;
        self
    }
    /// A header click sorts by this column.
    pub fn sortable(mut self) -> Self {
        self.sortable = true;
        self
    }
    /// Whether dragging the header's edge resizes the column (on by default).
    pub fn resizable(mut self, on: bool) -> Self {
        self.resizable = on;
        self
    }
    pub fn id(&self) -> &str {
        &self.id
    }
    /// `w` within the column's min and max.
    pub fn clamp(&self, w: f32) -> f32 {
        w.max(self.min).min(self.max.max(self.min))
    }
}

/// A cell's content: text that truncates (its whole text shows as a tooltip when cut short), or
/// any element.
pub struct Cell {
    content: CellContent,
    color: Option<Color>,
    mono: bool,
    muted: bool,
}

/// A cell's content. The element is boxed: an `El` is some 680 bytes, and every text cell
/// (the common case, one per row and column) would pay for them inline otherwise.
enum CellContent {
    Text(String),
    El(Box<El>),
}

impl Cell {
    pub fn text(t: impl Into<String>) -> Cell {
        Cell { content: CellContent::Text(t.into()), color: None, mono: false, muted: false }
    }
    pub fn el(e: El) -> Cell {
        Cell { content: CellContent::El(Box::new(e)), color: None, mono: false, muted: false }
    }
    /// The monospaced face with tabular digits, for ids, hashes and sizes.
    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }
    /// The theme's secondary text colour.
    pub fn muted(mut self) -> Self {
        self.muted = true;
        self
    }
    pub fn color(mut self, c: Color) -> Self {
        self.color = Some(c);
        self
    }
}

impl From<String> for Cell {
    fn from(t: String) -> Cell {
        Cell::text(t)
    }
}
impl From<&str> for Cell {
    fn from(t: &str) -> Cell {
        Cell::text(t)
    }
}

/// What the table adds to the app's rows, kept in the app's state: the sort, resized columns,
/// the selection and the keyboard cursor. Rows are named by the ids [`Table::new`]'s `row_id`
/// gives, so the selection follows a row through a re-sort.
pub struct TableState {
    key: String,
    multi: bool,
    sort: Option<(String, SortDir)>,
    widths: HashMap<String, f32>,
    /// Each column's laid-out width, for starting a drag.
    laid_out: HashMap<String, f32>,
    resize_start: Option<Option<f32>>,
    selected: HashSet<String>,
    cursor: Option<String>,
    /// The focused cell's column, by id. `None`: the first column.
    column: Option<String>,
    /// Where the cursor's row was last seen, to find it again without a scan.
    cursor_hint: std::cell::Cell<usize>,
    anchor: Option<String>,
    /// Where the anchor's row was last seen, to extend selections without a scan.
    anchor_hint: std::cell::Cell<usize>,
    viewport: f32,
    row_height: f32,
}

impl Default for TableState {
    fn default() -> Self {
        Self::new()
    }
}

impl TableState {
    pub fn new() -> TableState {
        TableState {
            key: "table".into(),
            multi: false,
            sort: None,
            widths: HashMap::new(),
            laid_out: HashMap::new(),
            resize_start: None,
            selected: HashSet::new(),
            cursor: None,
            column: None,
            cursor_hint: std::cell::Cell::new(0),
            anchor: None,
            anchor_hint: std::cell::Cell::new(0),
            viewport: 0.0,
            row_height: 28.0,
        }
    }
    /// The table's element key (`"table"` by default). Its rows are keyed by id inside it, and
    /// [`Self::reveal`] looks for the row there, so give each table on screen its own.
    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = key.into();
        self
    }
    /// Several rows can be selected (Shift, Cmd-click, Cmd-A).
    pub fn multi_select(mut self, on: bool) -> Self {
        self.multi = on;
        self
    }

    /// The sort the header shows: a column id and direction.
    pub fn sort(&self) -> Option<(&str, SortDir)> {
        self.sort.as_ref().map(|(c, d)| (c.as_str(), *d))
    }
    pub fn set_sort(&mut self, column: impl Into<String>, dir: SortDir) {
        self.sort = Some((column.into(), dir));
    }
    pub fn clear_sort(&mut self) {
        self.sort = None;
    }
    /// What a click on `column`'s header sorts by: the other way if it's the sort column,
    /// otherwise ascending.
    pub fn next_sort(&self, column: &str) -> SortDir {
        match &self.sort {
            Some((c, d)) if c == column => d.flip(),
            _ => SortDir::Ascending,
        }
    }

    /// The width the user gave `column` by dragging, if any.
    pub fn column_width(&self, column: &str) -> Option<f32> {
        self.widths.get(column).copied()
    }
    /// Sets `column`'s width as a drag does (the table clamps it to the column's bounds).
    pub fn set_column_width(&mut self, column: impl Into<String>, w: f32) {
        self.widths.insert(column.into(), w);
    }
    /// Puts `column` back to its declared width.
    pub fn reset_column_width(&mut self, column: &str) {
        self.widths.remove(column);
    }

    pub fn selected(&self) -> impl Iterator<Item = &str> {
        self.selected.iter().map(String::as_str)
    }
    pub fn selected_len(&self) -> usize {
        self.selected.len()
    }
    pub fn is_selected(&self, id: &str) -> bool {
        self.selected.contains(id)
    }
    /// The keyboard cursor's row.
    pub fn cursor(&self) -> Option<&str> {
        self.cursor.as_deref()
    }
    /// The focused cell's column, by id: `None` until the keyboard moves off the first column.
    pub fn focused_column(&self) -> Option<&str> {
        self.column.as_deref()
    }
    /// Puts the cursor on `row` and the focused cell on `column` (Left and Right then start
    /// from there). Scroll `row` into view with `tx.scroll_into_view_in` first if it may be out.
    pub fn focus_cell(&mut self, row: impl Into<String>, column: impl Into<String>) {
        self.select(row);
        self.column = Some(column.into());
    }
    /// The focused column's index among `columns`: 0 when it names none of them.
    fn column_index(&self, columns: &[TableColumn]) -> usize {
        self.column.as_deref().and_then(|c| columns.iter().position(|col| col.id == c)).unwrap_or(0)
    }
    /// Selects `id` alone and puts the cursor on it.
    pub fn select(&mut self, id: impl Into<String>) {
        let id = id.into();
        self.selected.clear();
        self.selected.insert(id.clone());
        self.cursor = Some(id.clone());
        self.anchor = Some(id);
    }
    pub fn clear_selection(&mut self) {
        self.selected.clear();
    }
    /// Selects `id` and scrolls its row into view.
    pub fn reveal(&mut self, id: impl Into<String>, tx: &mut Tx) {
        let id = id.into();
        tx.scroll_into_view_in(self.key.clone(), id.clone());
        self.select(id);
    }

    fn find_at(id: &str, hint: &std::cell::Cell<usize>, len: usize, id_at: &IdAt<'_>) -> Option<usize> {
        let h = hint.get();
        if h < len && id_at(h) == id {
            return Some(h);
        }
        let i = (0..len).find(|&i| id_at(i) == id)?;
        hint.set(i);
        Some(i)
    }

    /// The cursor's row index among `len` rows.
    fn cursor_row(&self, len: usize, id_at: &IdAt<'_>) -> Option<usize> {
        Self::find_at(self.cursor.as_deref()?, &self.cursor_hint, len, id_at)
    }

    fn anchor_row(&self, len: usize, id_at: &IdAt<'_>) -> Option<usize> {
        Self::find_at(self.anchor.as_deref()?, &self.anchor_hint, len, id_at)
    }

    /// A click on row `i` with `mods`, as [`Table`] handles it.
    fn click(&mut self, i: usize, len: usize, mods: rune::Mods, id_at: &IdAt<'_>) {
        let id = id_at(i).into_owned();
        if self.multi && mods.shift {
            return self.extend(i, len, id_at);
        }
        self.cursor_hint.set(i);
        self.anchor_hint.set(i);
        if self.multi && mods.cmd {
            if !self.selected.remove(&id) {
                self.selected.insert(id.clone());
            }
            self.cursor = Some(id.clone());
            self.anchor = Some(id);
            return;
        }
        self.select(id);
    }

    /// Selects from the anchor to row `i`.
    fn extend(&mut self, i: usize, len: usize, id_at: &IdAt<'_>) {
        let anchor = self.anchor_row(len, id_at).unwrap_or_else(|| {
            self.anchor = Some(id_at(i).into_owned());
            self.anchor_hint.set(i);
            i
        });
        let (a, b) = (anchor.min(i), anchor.max(i));
        self.selected = (a..=b).map(|j| id_at(j).into_owned()).collect();
        self.cursor = Some(id_at(i).into_owned());
        self.cursor_hint.set(i);
    }

    /// Applies a key to `len` rows named by `id_at`, over `columns` left to right. Returns
    /// `Open(row)` for Return on a row.
    fn handle_key(&mut self, ev: &KeyEvent, len: usize, columns: &[TableColumn], id_at: &IdAt<'_>, tx: &mut Tx) -> KeyOutcome {
        let m = ev.mods;
        if len == 0 || m.alt || m.ctrl && !m.cmd || m.logo && !m.cmd {
            return KeyOutcome::Ignored;
        }
        if ev.is_command('a') && self.multi {
            self.selected = (0..len).map(|i| id_at(i).into_owned()).collect();
            return KeyOutcome::Handled;
        }
        if m.cmd {
            return KeyOutcome::Ignored;
        }
        // Left and Right move the focused cell across the cursor's row, as a grid does. The row
        // does not change, so no selection callback runs; the cursor stays where it was.
        if let Key::Left | Key::Right = ev.key {
            if columns.len() <= 1 {
                return KeyOutcome::Ignored;
            }
            let at = self.column_index(columns);
            let next = if ev.key == Key::Left { at.saturating_sub(1) } else { (at + 1).min(columns.len() - 1) };
            if next != at {
                self.column = Some(columns[next].id.clone());
            }
            return KeyOutcome::Handled;
        }
        let at = self.cursor_row(len, id_at);
        let page = ((self.viewport / self.row_height.max(1.0)).floor() as usize).saturating_sub(1).max(1);
        let target = match ev.key {
            Key::Up => at.map_or(len - 1, |r| r.saturating_sub(1)),
            Key::Down => at.map_or(0, |r| (r + 1).min(len - 1)),
            Key::Home => 0,
            Key::End => len - 1,
            Key::PageUp => at.map_or(0, |r| r.saturating_sub(page)),
            Key::PageDown => at.map_or(0, |r| (r + page).min(len - 1)),
            Key::Enter => {
                return match at {
                    Some(_) if tx.key_repeat() => KeyOutcome::Handled,
                    Some(r) => KeyOutcome::Open(r),
                    None => KeyOutcome::Ignored,
                };
            }
            Key::Escape if self.multi && self.selected.len() > 1 => {
                if let Some(r) = at {
                    self.cursor_hint.set(r);
                    self.anchor_hint.set(r);
                    self.select(id_at(r).into_owned());
                } else {
                    self.clear_selection();
                }
                return KeyOutcome::Handled;
            }
            _ => return KeyOutcome::Ignored,
        };
        let before = self.cursor.clone();
        if m.shift && self.multi {
            self.extend(target, len, id_at);
        } else {
            self.cursor_hint.set(target);
            self.anchor_hint.set(target);
            self.select(id_at(target).into_owned());
        }
        tx.scroll_into_view_in(self.key.clone(), id_at(target).into_owned());
        if self.cursor != before { KeyOutcome::Moved } else { KeyOutcome::Handled }
    }
}

enum KeyOutcome {
    Ignored,
    Handled,
    Moved,
    Open(usize),
}

/// A table's metrics and colours. [`TableStyle::from_kit`] takes them from the theme;
/// `MarkdownStyle::table_like` draws Markdown tables with the same font, padding and rules.
#[derive(Clone, Copy, Debug)]
pub struct TableStyle {
    pub row_height: f32,
    pub header_height: f32,
    /// Space either side of a cell's content.
    pub cell_pad: f32,
    pub font: TextStyle,
    pub mono: TextStyle,
    pub header_font: TextStyle,
    pub text: Color,
    pub muted: Color,
    pub header_text: Color,
    /// The rule under the header and between header cells.
    pub rule: Color,
    pub selected: Color,
    /// Every other row's fill, when striped ([`Table::striped`]). It has to read as a band at
    /// 96 DPI, where less than a 5% wash of the text colour rounds to the same eight bits as the
    /// row beside it on a light theme.
    pub stripe: Color,
}

impl TableStyle {
    pub fn from_kit(k: &Kit) -> TableStyle {
        let c = &k.c;
        // A flat kit breathes: taller rows, a little more cell padding and the body face
        // instead of the small one. The lifted kit keeps the dense 96 DPI grid it was
        // calibrated for.
        let dense = k.sheen;
        TableStyle {
            row_height: if dense { 28.0 } else { 34.0 },
            header_height: if dense { 30.0 } else { 34.0 },
            cell_pad: if dense { 10.0 } else { 12.0 },
            font: if dense { k.ty.text_small } else { k.ty.ui },
            mono: k.ty.mono.features("'tnum' 1"),
            header_font: if dense { k.ty.text_small_medium } else { k.ty.ui_medium },
            text: c.text_base,
            muted: c.text_muted,
            header_text: c.text_muted,
            // A rule between columns is decoration, not a control outline: it takes the quiet
            // separator token, so a kit whose `border_weak` clears 3:1 for checkboxes does not
            // paint a spreadsheet grid with it.
            rule: c.border_muted,
            selected: k.alpha(c.text_accent, if k.dark { 0.24 } else { 0.2 }),
            stripe: k.alpha(c.text_base, if k.dark { 0.055 } else { 0.04 }),
        }
    }
}

/// Names row `i`.
type IdAt<'a> = dyn Fn(usize) -> Cow<'a, str> + 'a;
type CellFn<S> = Rc<dyn Fn(&S, usize, &str) -> Cell>;
type RowIdFn<S> = for<'a> fn(&'a S, usize) -> Cow<'a, str>;
/// A sortable header's click: the column and the direction it now sorts by.
type SortFn<S> = Rc<dyn Fn(&mut S, &str, SortDir, &mut Tx)>;
/// What a row's click, double click or Return does with its id.
type RowFn<S> = Rc<dyn Fn(&mut S, &str, &mut Tx)>;

/// A virtualised table over the app's rows in its state `S`.
pub struct Table<S> {
    get: fn(&S) -> &TableState,
    get_mut: fn(&mut S) -> &mut TableState,
    len: fn(&S) -> usize,
    row_id: RowIdFn<S>,
    columns: Vec<TableColumn>,
    cell: Option<CellFn<S>>,
    on_sort: Option<SortFn<S>>,
    on_select: Option<RowFn<S>>,
    on_open: Option<RowFn<S>>,
    zebra: bool,
    compact: bool,
    empty: Option<String>,
    style: Option<TableStyle>,
    name: Option<String>,
    disabled: bool,
    /// Aditivo: cuando se pide, todas las columnas pasan a ordenarse (o ninguna).
    sort_all: Option<bool>,
    /// Marcador del encabezado, copiado de la vista que lo pide.
    indicator: Option<(usize, SortDir)>,
}

impl<S: 'static> Table<S> {
    /// `get` and `get_mut` find the [`TableState`]; `len` counts the rows and `row_id` names
    /// row `i` (in the app's current order) with an id unique among them.
    pub fn new(
        get: fn(&S) -> &TableState,
        get_mut: fn(&mut S) -> &mut TableState,
        len: fn(&S) -> usize,
        row_id: RowIdFn<S>,
    ) -> Self {
        Table {
            get,
            get_mut,
            len,
            row_id,
            columns: Vec::new(),
            cell: None,
            on_sort: None,
            on_select: None,
            on_open: None,
            zebra: false,
            compact: false,
            empty: None,
            style: None,
            name: None,
            disabled: false,
            sort_all: None,
            indicator: None,
        }
    }
    pub fn column(mut self, c: TableColumn) -> Self {
        self.columns.push(c);
        self
    }
    /// What row `i` shows in column `col` (the column's id).
    pub fn cell(mut self, f: impl Fn(&S, usize, &str) -> Cell + 'static) -> Self {
        self.cell = Some(Rc::new(f));
        self
    }
    /// A sortable column's header was clicked: the table already shows the new sort; reorder
    /// the rows to match.
    pub fn on_sort(mut self, f: impl Fn(&mut S, &str, SortDir, &mut Tx) + 'static) -> Self {
        self.on_sort = Some(Rc::new(f));
        self
    }
    /// The cursor moved to row `id`, by click or key.
    pub fn on_select(mut self, f: impl Fn(&mut S, &str, &mut Tx) + 'static) -> Self {
        self.on_select = Some(Rc::new(f));
        self
    }
    /// A row was double-clicked, or Return pressed on it.
    pub fn on_open(mut self, f: impl Fn(&mut S, &str, &mut Tx) + 'static) -> Self {
        self.on_open = Some(Rc::new(f));
        self
    }
    /// Fill every other row ([`Self::striped`], under its older name).
    pub fn zebra(mut self, on: bool) -> Self {
        self.zebra = on;
        self
    }
    /// Fill every other row: the band that keeps the eye on its row across a wide table.
    pub fn striped(mut self, on: bool) -> Self {
        self.zebra = on;
        self
    }
    /// Tighter rows, for a dense table: [`COMPACT_ROW`] point rows, a [`COMPACT_HEADER`] point
    /// header and [`COMPACT_PAD`] points either side of a cell, on the rest of the style.
    pub fn compact(mut self, on: bool) -> Self {
        self.compact = on;
        self
    }
    /// What the table shows while it has no rows, centred where they would be ("No files yet").
    /// A table without one shows its header over an empty pane.
    pub fn empty_message(mut self, message: impl Into<String>) -> Self {
        self.empty = Some(message.into());
        self
    }
    pub fn style(mut self, s: TableStyle) -> Self {
        self.style = Some(s);
        self
    }
    /// The table's accessibility label.
    pub fn name(mut self, n: impl Into<String>) -> Self {
        self.name = Some(n.into());
        self
    }
    /// A table that reports something the user cannot change: it leaves the tab order, takes
    /// no keys, no presses, no sorting and no column resizing, reports itself disabled, and
    /// dims to the kit's disabled weight. The rows still read.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    /// Hace que todas las columnas respondan al clic en el encabezado. Con false las deja
    /// fijas. Sin llamar este metodo, cada columna conserva su propia opcion sortable.
    pub fn sortable(mut self, on: bool) -> Self {
        self.sort_all = Some(on);
        self
    }
    /// Pinta el marcador de orden de `view` en el encabezado de su columna. Solo anade un
    /// elemento cuando hay orden; sin esta llamada el encabezado se dibuja como siempre.
    pub fn indicators(mut self, view: &TableViewState) -> Self {
        self.indicator = view.sort;
        self
    }

    /// The table, filling the height its parent gives it.
    pub fn build(self, s: &S, k: &Kit) -> El {
        let Table {
            get,
            get_mut,
            len,
            row_id,
            columns,
            cell,
            on_sort,
            on_select,
            on_open,
            zebra,
            compact,
            empty,
            style,
            name,
            disabled,
            sort_all,
            indicator,
        } = self;
        let interactive = !disabled;
        let mut style = style.unwrap_or_else(|| TableStyle::from_kit(k));
        if compact {
            style.row_height = COMPACT_ROW;
            style.header_height = COMPACT_HEADER;
            style.cell_pad = COMPACT_PAD;
        }
        let state = get(s);
        let count = len(s);
        let columns: Vec<TableColumn> = match sort_all {
            Some(on) => columns.into_iter().map(|mut c| { c.sortable = on; c }).collect(),
            None => columns,
        };
        let columns = Rc::new(columns);
        let sizes: Rc<Vec<Width>> = Rc::new(
            columns.iter().map(|c| state.column_width(&c.id).map_or(c.width, |w| Width::Fixed(c.clamp(w)))).collect(),
        );

        let header =
            header_row(k, state, &columns, &sizes, &style, on_sort.clone(), get, get_mut, interactive, indicator);

        let cols = columns.clone();
        let sz = sizes.clone();
        let sel = on_select.clone();
        let open = on_open.clone();
        let focus = k.c.border_focus;
        // Mixed once per build rather than once per visible row on every commit.
        let hover_row = style.stripe.mix(style.selected, 0.5);
        let press_row = press_over(hover_row, k.c.pressed);
        let build_row = move |s: &S, i: usize| -> El {
            let st = get(s);
            let id = row_id(s, i);
            let selected = st.is_selected(&id);
            let cursor_row = st.cursor.as_deref() == Some(id.as_ref());
            let focused_cell = st.column_index(&cols);
            let mut r =
                row().key(id.to_string()).role("row").focus_selected(selected).w_full().h(style.row_height).center_y();
            r = if selected {
                r.fill(style.selected)
            } else if zebra && i % 2 == 1 {
                if interactive {
                    r.fill(style.stripe).hover(hover_row).press(press_row)
                } else {
                    r.fill(style.stripe)
                }
            } else if interactive {
                r.hover(hover_row).press(press_row)
            } else {
                r
            };
            // Zipped rather than indexed: no bounds check per cell on a long row.
            for (j, (c, w)) in cols.iter().zip(sz.iter()).enumerate() {
                let content = cell.as_ref().map_or_else(|| Cell::text(""), |f| f(s, i, &c.id));
                let mut cell = cell_el(c, *w, content, &style).key(c.id.clone());
                // The focused cell of the cursor's row draws the keyboard ring inside its own
                // edge (two points in, under the cell's 8 to 10 points of padding), and only
                // while the table itself holds the keyboard: no ring covers a value.
                if cursor_row && j == focused_cell && interactive {
                    cell = cell.focus_ring(2.0, -2.0, focus);
                }
                r = r.child(cell);
            }
            if !interactive {
                return r;
            }
            let sel = sel.clone();
            r = r.on_press_tx(move |s: &mut S, tx: &mut Tx| {
                let n = len(s);
                if i >= n {
                    return;
                }
                let mods = tx.mods();
                // Row ids borrow `s`; work on a copy of the state's selection, then store it.
                let mut st = std::mem::take(get_mut(s));
                st.click(i, n, mods, &|j| row_id(s, j));
                *get_mut(s) = st;
                if let Some(f) = &sel {
                    let id = row_id(s, i).into_owned();
                    f(s, &id, tx);
                }
            });
            if let Some(f) = open.clone() {
                r = r.on_double_press_tx(move |s: &mut S, tx: &mut Tx| {
                    if i < len(s) {
                        let id = row_id(s, i).into_owned();
                        f(s, &id, tx);
                    }
                });
            }
            r
        };
        let rows = col().key("rows").w_full().growth(GrowthSpec::default()).virtual_rows(
            count,
            style.row_height,
            move |s: &S, i| row_id(s, i),
            build_row,
        );
        let viewport = col()
            .key("viewport")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec { stick_bottom: false })
            // Inside a scrolling page this reports every frame of the scroll; only a new height
            // changes what the view reads.
            .on_layout_tx(move |s: &mut S, r: [f32; 4], tx: &mut Tx| {
                let st = get_mut(s);
                if st.viewport == r[3] && st.row_height == style.row_height {
                    tx.live_only();
                }
                st.viewport = r[3];
                st.row_height = style.row_height;
            })
            .child(rows);
        let mut root = col().key(state.key.clone()).role("grid").focusable(interactive).w_full().clip_soft(0.0);
        if let Some(n) = name {
            root = root.label(n);
        }
        // Focus stays on the table; the row under the cursor is what a screen reader follows.
        if let Some(id) = &state.cursor {
            root = root.active_descendant(id.clone());
        }
        if !interactive {
            // The flat well a disabled field takes, so the state is in the fill at 96 DPI and
            // not only in a whole-tree fade.
            root = root.disabled(true).fill(k.c.surface_disabled).border(1.0, k.c.border_disabled);
        } else if state.cursor.is_none() {
            // With no cursor yet there is no focused cell to ring, so the table rings itself.
            root = root.focus_ring(2.0, 1.0, focus);
        }
        if interactive {
            let key_columns = columns.clone();
            root = root.on_key(move |s: &mut S, ev: &KeyEvent, tx: &mut Tx| {
                let n = len(s);
                let mut st = std::mem::take(get_mut(s));
                let out = st.handle_key(ev, n, &key_columns, &|j| row_id(s, j), tx);
                let cursor = st.cursor.clone();
                *get_mut(s) = st;
                match out {
                    KeyOutcome::Ignored => false,
                    KeyOutcome::Handled => true,
                    KeyOutcome::Moved => {
                        if let (Some(f), Some(id)) = (&on_select, cursor) {
                            f(s, &id, tx);
                        }
                        true
                    }
                    KeyOutcome::Open(r) => {
                        if let Some(f) = &on_open {
                            let id = row_id(s, r).into_owned();
                            f(s, &id, tx);
                        }
                        true
                    }
                }
            });
        }
        root = root.child(header);
        // No rows: the message takes the height they would have, instead of a scroll view with
        // nothing to scroll.
        root = match empty.filter(|_| count == 0) {
            Some(message) => root.child(
                col().key("empty").w_full().grow(1.0).min_h(0.0).center().child(
                    text(message)
                        .key("empty-message")
                        .w_full()
                        .font(style.font)
                        .color(style.muted)
                        .align(Align::Center)
                        .truncate(),
                ),
            ),
            None => root.child(viewport),
        };
        root
    }
}

/// Sizes a header or body cell to its column.
fn sized(e: El, c: &TableColumn, w: Width) -> El {
    let e = match w {
        Width::Fixed(w) => e.w(w),
        Width::Flex(g) => e.w(0.0).grow(g).shrink(),
    };
    let e = e.min_w(c.min);
    if c.max.is_finite() { e.max_w(c.max) } else { e }
}

fn justify(e: El, a: Align) -> El {
    match a {
        Align::Start => e,
        Align::Center => e.justify_center(),
        Align::End => e.justify_end(),
    }
}

fn cell_el(c: &TableColumn, w: Width, cell: Cell, style: &TableStyle) -> El {
    let inner = match cell.content {
        CellContent::Text(t) => {
            let color = cell.color.unwrap_or(if cell.muted { style.muted } else { style.text });
            text(t.clone())
                .font(if cell.mono { style.mono } else { style.font })
                .color(color)
                .align(c.align)
                .truncate()
                .shrink()
                .min_w(0.0)
                .help_when_truncated(t)
        }
        CellContent::El(e) => *e,
    };
    justify(sized(row().role("gridcell").h_full().px(style.cell_pad).center_y().clip_soft(0.0), c, w), c.align)
        .child(inner)
}

#[allow(clippy::too_many_arguments)]
fn header_row<S: 'static>(
    k: &Kit,
    state: &TableState,
    columns: &Rc<Vec<TableColumn>>,
    sizes: &Rc<Vec<Width>>,
    style: &TableStyle,
    on_sort: Option<SortFn<S>>,
    get: fn(&S) -> &TableState,
    get_mut: fn(&mut S) -> &mut TableState,
    interactive: bool,
    indicator: Option<(usize, SortDir)>,
) -> El {
    let _ = get;
    let mut h = row()
        .key("header")
        .role("row")
        .w_full()
        .h(style.header_height)
        .child(el().key("rule").pin(Some(0.0), None, Some(0.0), Some(0.0)).h(1.0).fill(style.rule).a11y_hidden());
    let last = columns.len().saturating_sub(1);
    for (j, c) in columns.iter().enumerate() {
        let sorted = state.sort().filter(|(id, _)| *id == c.id).map(|(_, d)| d);
        let title = text(c.title.clone())
            .key("title")
            .font(style.header_font)
            .color(if sorted.is_some() { style.text } else { style.header_text })
            .truncate()
            .shrink()
            .min_w(0.0)
            .help_when_truncated(c.title.clone());
        let mut inner = row().key("inner").gap(2.0).center_y().min_w(0.0).shrink().child(title).a11y_hidden();
        if let Some(d) = sorted {
            let glyph = if d == SortDir::Ascending { k.glyph.chevron_up } else { k.glyph.chevron_down };
            inner = inner.child(icon(glyph, 14.0).key("sort").color(style.text));
        }
        // Solo con indicators: el marcador de la vista va tras el titulo, sin tocar el arbol
        // del encabezado de quien no pide este aditivo.
        if let Some((column, dir)) = indicator
            && column == j
        {
            let marker = if dir == SortDir::Ascending { "▲" } else { "▼" };
            inner = inner.child(text(marker).key("indicator").font(style.header_font).color(style.text));
        }
        let mut cell = justify(
            sized(
                row()
                    .role("columnheader")
                    .label(c.title.clone())
                    .sorted(sorted.map(|d| d == SortDir::Ascending))
                    .h_full()
                    .px(style.cell_pad)
                    .center_y(),
                c,
                sizes[j],
            ),
            c.align,
        )
        .key(c.id.clone())
        .child(inner);
        let id = c.id.clone();
        cell = cell.on_layout_tx(move |s: &mut S, r: [f32; 4], tx: &mut Tx| {
            if get_mut(s).laid_out.insert(id.clone(), r[2]) == Some(r[2]) {
                tx.live_only();
            }
        });
        if c.sortable && interactive {
            let id = c.id.clone();
            let on_sort = on_sort.clone();
            cell = cell.cursor(Cursor::Pointer).hover(k.c.hover).press(press_over(k.c.hover, k.c.pressed)).on_press_tx(
                move |s: &mut S, tx: &mut Tx| {
                    let st = get_mut(s);
                    let dir = st.next_sort(&id);
                    st.set_sort(id.clone(), dir);
                    if let Some(f) = &on_sort {
                        f(s, &id, dir, tx);
                    }
                },
            );
        }
        if c.resizable && interactive {
            cell = cell.child(resize_handle(c.clone(), get_mut, style.rule, j == last));
        } else if j != last {
            cell = cell.child(
                el().key("rule").pin(None, Some(8.0), Some(0.0), Some(8.0)).w(1.0).fill(style.rule).a11y_hidden(),
            );
        }
        h = h.child(cell);
    }
    h
}

/// The drag target on a header cell's right edge: a hairline that widens the column as it's
/// dragged, clamped to its bounds. A double click puts the column back.
fn resize_handle<S: 'static>(c: TableColumn, get_mut: fn(&mut S) -> &mut TableState, rule: Color, last: bool) -> El {
    let id = c.id.clone();
    let reset = c.id.clone();
    let line = el().key("line").w(1.0).h_full().fill(if last { Color::TRANSPARENT } else { rule }).a11y_hidden();
    row()
        .key("resize")
        .role("separator")
        .label(format!("Resize {}", c.title))
        .pin(None, Some(6.0), Some(-4.0), Some(6.0))
        .w(9.0)
        .justify_center()
        .cursor(Cursor::ResizeColumn)
        .on_drag(move |s: &mut S, d: &mut Drag, _tx: &mut Tx| {
            let st = get_mut(s);
            match d.phase {
                Phase::Down => {
                    st.resize_start = Some(st.column_width(&id));
                    d.data = st.column_width(&id).or_else(|| st.laid_out.get(&id).copied()).unwrap_or(c.min);
                }
                Phase::Move | Phase::Up => {
                    if d.cancelled() {
                        match st.resize_start.take().flatten() {
                            Some(w) => st.set_column_width(id.clone(), w),
                            None => st.reset_column_width(&id),
                        }
                    } else {
                        st.set_column_width(id.clone(), c.clamp(d.data + d.dx));
                        if d.phase == Phase::Up {
                            st.resize_start = None;
                        }
                    }
                }
            }
        })
        .on_double_press(move |s: &mut S| get_mut(s).reset_column_width(&reset))
        .child(line)
}

#[cfg(test)]
mod tests {
    use super::*;


    #[test]
    fn table_view_filters_without_accents_and_sorts_text_and_numbers() {
        let rows: Vec<Vec<String>> = ["Álvarez", "Benítez", "Cruz", "Díaz", "Egea", "Franco", "Gómez", "Herrera", "Ibáñez", "Juárez"]
            .iter().enumerate().map(|(i, n)| vec![(*n).into(), (10 - i).to_string()]).collect();
        let mut view = TableViewState::new();
        view.query = "crúz".into();
        // La busqueda ignora acentos y mayusculas.
        assert_eq!(view.visible(&rows), vec![2]);
        view.query = "diaz".into();
        assert_eq!(view.visible(&rows), vec![3]);
        view.query.clear();
        view.toggle_sort(0);
        assert_eq!(view.sort_marker(0), Some("▲"));
        assert_eq!(view.visible(&rows).first().copied(), Some(0));
        view.toggle_sort(0);
        assert_eq!(view.sort_marker(0), Some("▼"));
        assert_eq!(view.visible(&rows).first().copied(), Some(9));
        view.toggle_sort(1);
        assert_eq!(view.sort_marker(1), Some("▲"));
        assert_eq!(view.sort_marker(0), None);
        // Numerico: 1 antes que 10, no alfabetico.
        assert_eq!(view.visible(&rows).first().copied(), Some(9));
        view.toggle_sort(1);
        assert_eq!(view.visible(&rows).first().copied(), Some(0));
    }

    #[test]
    fn un_importe_con_formato_ordena_por_valor() {
        let rows: Vec<Vec<String>> = vec![
            vec!["a".into(), "$ 10.000,00".into(), "1.234,56".into()],
            vec!["b".into(), "$ 9.000,00".into(), "234,56".into()],
            vec!["c".into(), "$ 1.000,00".into(), "-12,00".into()],
        ];
        let mut view = TableViewState::new();
        view.toggle_sort(1);
        // Comparado como texto, "10.000" cae antes que "9.000" y la tabla miente.
        assert_eq!(view.visible(&rows), vec![2, 1, 0]);
        view.toggle_sort(2);
        assert_eq!(view.visible(&rows), vec![2, 1, 0], "el signo tambien se ordena por valor");
    }

    #[test]
    fn sorting_is_stable_for_repeated_values() {
        let rows: Vec<Vec<String>> = vec![
            vec!["b".into(), "1".into()],
            vec!["a".into(), "1".into()],
            vec!["c".into(), "1".into()],
        ];
        let mut view = TableViewState::new();
        view.toggle_sort(1);
        assert_eq!(view.visible(&rows), vec![0, 1, 2], "el desempate conserva el orden original");
        view.toggle_sort(1);
        assert_eq!(view.visible(&rows), vec![0, 1, 2], "invertir no reordena los repetidos");
    }

    struct ViewRows {
        rows: Vec<Vec<String>>,
        table: TableState,
    }

    fn view_table(s: &ViewRows, _: &mut rune::Cx<ViewRows>) -> El {
        Table::new(
            |s: &ViewRows| &s.table,
            |s: &mut ViewRows| &mut s.table,
            |s: &ViewRows| s.rows.len(),
            |_: &ViewRows, i| Cow::Owned(i.to_string()),
        )
        .column(TableColumn::new("name", "Name"))
        .cell(|s: &ViewRows, i, _| Cell::text(s.rows[i][0].clone()))
        .build(s, &Kit::neutral(false))
        .size(300.0, 200.0)
    }

    fn view_with_empty_indicators(s: &ViewRows, _: &mut rune::Cx<ViewRows>) -> El {
        // El mismo arbol, con el aditivo pedido pero sin orden que pintar.
        let view = TableViewState::new();
        Table::new(
            |s: &ViewRows| &s.table,
            |s: &mut ViewRows| &mut s.table,
            |s: &ViewRows| s.rows.len(),
            |_: &ViewRows, i| Cow::Owned(i.to_string()),
        )
        .column(TableColumn::new("name", "Name"))
        .cell(|s: &ViewRows, i, _| Cell::text(s.rows[i][0].clone()))
        .indicators(&view)
        .build(s, &Kit::neutral(false))
        .size(300.0, 200.0)
    }

    fn header_snapshot(view: fn(&ViewRows, &mut rune::Cx<ViewRows>) -> El) -> String {
        let app = ViewRows { rows: vec![vec!["a".into()]], table: TableState::new() };
        let mut rt = rune::Runtime::new(app, view, (300.0, 200.0), rune::Env::new(false, 1.0));
        rt.frame(0.0);
        rt.frame(1.0 / 60.0);
        let header: Vec<_> = rt.elements().into_iter().filter(|e| e.path.starts_with("table/header")).collect();
        format!("{header:?}")
    }

    #[test]
    fn indicators_without_a_sort_leave_the_header_untouched() {
        assert_eq!(
            header_snapshot(view_table),
            header_snapshot(view_with_empty_indicators),
            "sin orden que mostrar, el encabezado es exactamente el de antes"
        );
    }
    #[test]
    fn a_column_clamps_to_its_bounds() {
        let c = TableColumn::new("a", "A").min(60.0).max(200.0);
        assert_eq!(c.clamp(10.0), 60.0);
        assert_eq!(c.clamp(120.0), 120.0);
        assert_eq!(c.clamp(900.0), 200.0);
        let odd = TableColumn::new("b", "B").min(80.0).max(40.0);
        assert_eq!(odd.clamp(10.0), 80.0, "a max under the min yields to the min");
    }

    struct Files {
        names: Vec<&'static str>,
        table: TableState,
    }

    fn files_view(s: &Files, _: &mut rune::Cx<Files>) -> El {
        Table::new(
            |s: &Files| &s.table,
            |s: &mut Files| &mut s.table,
            |s: &Files| s.names.len(),
            |s: &Files, i| Cow::Borrowed(s.names[i]),
        )
        .column(TableColumn::new("name", "Name"))
        .cell(|s: &Files, i, _| Cell::text(s.names[i]))
        .striped(true)
        .compact(true)
        .empty_message("No files yet")
        .build(s, &Kit::neutral(false))
        .size(300.0, 200.0)
    }

    fn info<S>(rt: &rune::Runtime<S>, key: &str) -> Option<rune::ElementInfo> {
        rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key))
    }

    fn mounted(names: Vec<&'static str>) -> rune::Runtime<Files> {
        let app = Files { names, table: TableState::new() };
        let mut rt = rune::Runtime::new(app, files_view, (300.0, 200.0), rune::Env::new(false, 1.0));
        rt.frame(0.0);
        rt.frame(1.0 / 60.0);
        rt
    }

    #[test]
    fn a_compact_striped_table_bands_its_odd_rows() {
        let rt = mounted(vec!["a", "b", "c"]);
        let style = TableStyle::from_kit(&Kit::neutral(false));
        assert_eq!(info(&rt, "header").map(|e| e.rect[3]), Some(COMPACT_HEADER), "a tighter header");
        assert_eq!(info(&rt, "a").map(|e| e.rect[3]), Some(COMPACT_ROW), "and tighter rows");
        assert_eq!(info(&rt, "b").map(|e| e.fill), Some(style.stripe), "the odd row carries the band");
        assert_ne!(info(&rt, "a").map(|e| e.fill), Some(style.stripe), "the even one doesn't");
        let thin = Kit::neutral(false).alpha(Kit::neutral(false).c.text_base, 0.03);
        assert!(style.stripe.a > thin.a, "at 96 DPI a thinner wash rounds into the row beside it");
    }

    #[test]
    fn a_table_without_rows_shows_its_message_where_the_rows_would_be() {
        let empty = mounted(Vec::new());
        assert!(info(&empty, "empty-message").is_some(), "the message fills the pane");
        assert!(info(&empty, "viewport").is_none(), "with nothing to scroll");

        let filled = mounted(vec!["a"]);
        assert!(info(&filled, "empty-message").is_none(), "rows take their place");
        assert!(info(&filled, "a").is_some());
    }

    #[test]
    fn a_header_click_sorts_ascending_then_flips() {
        let mut st = TableState::new();
        assert_eq!(st.next_sort("size"), SortDir::Ascending);
        st.set_sort("size", SortDir::Ascending);
        assert_eq!(st.next_sort("size"), SortDir::Descending);
        assert_eq!(st.next_sort("name"), SortDir::Ascending, "another column starts ascending");
    }

    struct Ledger {
        rows: Vec<(&'static str, &'static str)>,
        table: TableState,
        selected: usize,
        off: bool,
    }

    fn ledger_view(s: &Ledger, _: &mut rune::Cx<Ledger>) -> El {
        Table::new(
            |s: &Ledger| &s.table,
            |s: &mut Ledger| &mut s.table,
            |s: &Ledger| s.rows.len(),
            |s: &Ledger, i| Cow::Borrowed(s.rows[i].0),
        )
        .column(TableColumn::new("name", "Name"))
        .column(TableColumn::new("size", "Size").width(80.0).sortable())
        .cell(|s: &Ledger, i, col| match col {
            "name" => Cell::text(s.rows[i].0),
            _ => Cell::text(s.rows[i].1).mono(),
        })
        .on_sort(|s: &mut Ledger, col, dir, _| s.table.set_sort(col.to_owned(), dir))
        .on_select(|s: &mut Ledger, _, _| s.selected += 1)
        .disabled(s.off)
        .build(s, &Kit::win7(false))
        .size(320.0, 200.0)
    }

    fn ledger() -> rune::Runtime<Ledger> {
        let app = Ledger {
            rows: vec![("readme", "1 KB"), ("build", "2 MB"), ("notes", "3 KB")],
            table: TableState::new(),
            selected: 0,
            off: false,
        };
        let mut rt = rune::Runtime::new(app, ledger_view, (320.0, 200.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        rt.frame(1.0 / 60.0);
        rt
    }

    fn click_row(rt: &mut rune::Runtime<Ledger>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no row {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        rt.frame(1.0 / 60.0);
    }

    fn press(rt: &mut rune::Runtime<Ledger>, key: Key) {
        rt.key(KeyEvent { key, mods: rune::Mods::default() });
        rt.frame(0.0);
        rt.frame(1.0 / 60.0);
    }

    #[test]
    fn left_and_right_move_the_focused_cell_across_the_row() {
        let mut rt = ledger();
        click_row(&mut rt, "build");
        assert_eq!(rt.state.table.cursor(), Some("build"), "the press put the cursor on the row");
        assert_eq!(rt.state.table.focused_column(), None, "the first column is the one it starts on");
        assert_eq!(rt.state.selected, 1);
        press(&mut rt, Key::Right);
        assert_eq!(rt.state.table.focused_column(), Some("size"), "Right steps to the next column");
        assert_eq!(rt.state.table.cursor(), Some("build"), "and keeps the row");
        assert_eq!(rt.state.selected, 1, "moving across a row runs no selection callback");
        press(&mut rt, Key::Right);
        assert_eq!(rt.state.table.focused_column(), Some("size"), "Right stops at the last column");
        press(&mut rt, Key::Left);
        assert_eq!(rt.state.table.focused_column(), Some("name"), "Left steps back");
        press(&mut rt, Key::Left);
        assert_eq!(rt.state.table.focused_column(), Some("name"), "Left stops at the first");
    }

    #[test]
    fn up_and_down_keep_the_focused_column_and_home_and_end_jump_the_rows() {
        let mut rt = ledger();
        click_row(&mut rt, "readme");
        press(&mut rt, Key::Right);
        press(&mut rt, Key::Down);
        assert_eq!(rt.state.table.cursor(), Some("build"), "Down moves one row down");
        assert_eq!(rt.state.table.focused_column(), Some("size"), "the focused cell comes along");
        press(&mut rt, Key::End);
        assert_eq!(rt.state.table.cursor(), Some("notes"), "End goes to the last row");
        assert_eq!(rt.state.table.focused_column(), Some("size"), "still on the same column");
        press(&mut rt, Key::Home);
        assert_eq!(rt.state.table.cursor(), Some("readme"), "Home goes to the first");
    }

    #[test]
    fn a_disabled_table_takes_no_keys_no_presses_and_no_focus() {
        let mut rt = ledger();
        rt.state.off = true;
        rt.invalidate();
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        let grid = info(&rt, "table").unwrap_or_else(|| panic!("no table"));
        assert!(!grid.focusable, "a disabled table leaves the tab order: {grid:?}");
        assert_eq!(grid.fill, Kit::win7(false).c.surface_disabled, "and takes the flat disabled well");
        click_row(&mut rt, "build");
        assert_eq!(rt.state.table.cursor(), None, "a press selects nothing");
        assert_eq!(rt.state.selected, 0, "and runs no handler");
        press(&mut rt, Key::Down);
        assert_eq!(rt.state.table.cursor(), None, "the keys reach nothing");
        let (x, y) = rt.find("size").unwrap_or_else(|| panic!("no header"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        assert_eq!(rt.state.table.sort(), None, "a header click sorts nothing");
    }

    #[test]
    fn the_focused_cell_has_padding_for_its_ring_beside_the_value() {
        let rt = ledger();
        let els = rt.elements();
        let cell = els
            .iter()
            .find(|e| e.role == "gridcell" && e.key.as_deref() == Some("size"))
            .unwrap_or_else(|| panic!("no size gridcell"));
        let value = els
            .iter()
            .find(|e| e.role == "text" && e.path.starts_with(&cell.path))
            .unwrap_or_else(|| panic!("no value in the size cell"));
        assert!(
            value.rect[0] >= cell.rect[0] + 2.0 && value.rect[0] + value.rect[2] <= cell.rect[0] + cell.rect[2] - 2.0,
            "the two point ring drawn inside the cell edge never reaches the value"
        );
        assert_eq!(cell.role, "gridcell");
    }
}
