//! CRUD de una pantalla de gestion: filtro, tabla, formulario y CSV en una especificacion.
//!
//! La app guarda un CrudState y una CrudSpec. La vista decide que hacer con los eventos:
//! los cambios internos (alta, edicion, borrado, filtro, orden) ya se aplican al estado;
//! on solo avisa a la app, y es donde se conectan Exportar e Importar.
//!
//! Con la app entera en CrudState:
//!
//!     Crud::new(&s, &SPEC).on(handle).build(&k)

use std::rc::Rc;

use rune::{Cursor, El, TextEdit, Tx, col, row, text};

use crate::{
    Button, Checkbox, Dialog, EmptyState, Field, FieldValidator, Kit, Select, SortDir, TextInput, root,
};

// lib.rs no reexporta este tipo todavia; lo hacemos disponible desde crud.
pub use crate::table::TableViewState;

/// Tipo de control y de validacion de un campo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldKind {
    Text,
    Number,
    Money,
    Date,
    Bool,
    Choice(Vec<String>),
}

/// Un campo del formulario y de la tabla, en el orden de las celdas.
#[derive(Clone, Debug)]
pub struct CrudField {
    pub key: &'static str,
    pub label: &'static str,
    pub kind: FieldKind,
    pub required: bool,
    pub width: f32,
    pub hint: Option<String>,
}

/// Que gestiona la pantalla: titulo, singular, campos, buscador y tamano de pagina.
#[derive(Clone, Debug)]
pub struct CrudSpec {
    pub title: &'static str,
    pub singular: &'static str,
    pub fields: Vec<CrudField>,
    /// Buscador visible (true por defecto).
    pub search: bool,
    /// Filas como maximo en pantalla; 0 muestra todas (50 por defecto).
    pub page_size: usize,
}

/// Una fila: una cadena por campo, en el mismo orden que spec.fields.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CrudRow {
    pub cells: Vec<String>,
}

/// Estado de la pantalla: filas, seleccion, formulario, errores y vista de tabla.
pub struct CrudState {
    pub rows: Vec<CrudRow>,
    /// Indice de la fila seleccionada.
    pub selected: Option<usize>,
    /// None: cerrado. Some(usize::MAX): alta. Otro indice: edicion.
    pub editing: Option<usize>,
    /// Valores del formulario en texto, un elemento por campo.
    pub draft: Vec<String>,
    /// Mensaje de validacion por campo, un elemento por campo.
    pub errors: Vec<Option<String>>,
    pub view: TableViewState,
    /// Texto del buscador.
    pub search: TextEdit,
    /// Editores de texto de los campos; el motor escribe aqui.
    pub edits: Vec<TextEdit>,
    /// Selector abierto, si el formulario tiene un campo Choice.
    pub open_choice: Option<usize>,
}

impl Default for CrudState {
    fn default() -> Self {
        Self::new()
    }
}

/// Lo que la app puede escuchar. Los cambios de estado ya estan hechos cuando llega el evento.
#[derive(Clone, Debug)]
pub enum CrudEvent<'a> {
    New,
    Edit(usize),
    Delete,
    Save,
    Cancel,
    Search(&'a str),
    Field(usize, &'a str),
    Sort(usize, SortDir),
    Select(usize),
    Export,
    Import,
}

impl CrudState {
    pub fn new() -> Self {
        Self {
            rows: Vec::new(),
            selected: None,
            editing: None,
            draft: Vec::new(),
            errors: Vec::new(),
            view: TableViewState::new(),
            search: TextEdit::new(""),
            edits: Vec::new(),
            open_choice: None,
        }
    }

    pub fn form_open(&self) -> bool {
        self.editing.is_some()
    }

    /// Asegura que draft, errors y edits tengan un hueco por campo.
    fn sync(&mut self, spec: &CrudSpec) {
        while self.draft.len() < spec.fields.len() {
            self.draft.push(String::new());
        }
        while self.errors.len() < spec.fields.len() {
            self.errors.push(None);
        }
        while self.edits.len() < spec.fields.len() {
            self.edits.push(TextEdit::new(""));
        }
        self.draft.truncate(spec.fields.len());
        self.errors.truncate(spec.fields.len());
        self.edits.truncate(spec.fields.len());
    }

    /// Valor inicial de un campo nuevo.
    fn default_cell(field: &CrudField) -> String {
        match &field.kind {
            FieldKind::Bool => "false".into(),
            FieldKind::Choice(options) => options.first().cloned().unwrap_or_default(),
            _ => String::new(),
        }
    }

    pub fn begin_new(&mut self, spec: &CrudSpec) {
        self.sync(spec);
        self.draft = spec.fields.iter().map(Self::default_cell).collect();
        self.errors = vec![None; spec.fields.len()];
        self.edits = self.draft.iter().map(|v| TextEdit::new(v.clone())).collect();
        self.open_choice = None;
        self.editing = Some(usize::MAX);
    }

    pub fn begin_edit(&mut self, spec: &CrudSpec, index: usize) {
        let Some(cells) = self.rows.get(index).map(|r| r.cells.clone()) else { return };
        self.sync(spec);
        self.draft = cells;
        self.draft.truncate(spec.fields.len());
        while self.draft.len() < spec.fields.len() {
            self.draft.push(String::new());
        }
        self.errors = vec![None; spec.fields.len()];
        self.edits = self.draft.iter().map(|v| TextEdit::new(v.clone())).collect();
        self.open_choice = None;
        self.selected = Some(index);
        self.editing = Some(index);
    }

    /// Escribe un campo del formulario y su editor de texto.
    pub fn set_field(&mut self, index: usize, value: String) {
        if let Some(slot) = self.draft.get_mut(index) {
            *slot = value;
            if let Some(edit) = self.edits.get_mut(index) {
                edit.text = self.draft[index].clone();
            }
            if let Some(error) = self.errors.get_mut(index) {
                *error = None;
            }
        }
    }

    /// Un mensaje de error, o None. Los campos opcionales vacíos pasan.
    fn error_for(field: &CrudField, value: &str) -> Option<String> {
        if field.required && value.trim().is_empty() {
            return Some("Este campo es obligatorio".into());
        }
        if value.trim().is_empty() {
            return None;
        }
        match &field.kind {
            FieldKind::Number => FieldValidator::new().numeric("Debe ser un número").check(value),
            FieldKind::Money => crate::parse_money(value).is_none().then(|| "Debe ser una cantidad".into()),
            FieldKind::Date => (!valid_date(value)).then(|| "Use AAAA-MM-DD".into()),
            FieldKind::Choice(options) => {
                (!options.iter().any(|o| o == value)).then(|| "Elija una opción".into())
            }
            FieldKind::Text | FieldKind::Bool => None,
        }
    }

    /// Marca el error de cada campo. Devuelve false si alguno falla, sin cerrar el form.
    pub fn validate(&mut self, spec: &CrudSpec) -> bool {
        self.sync(spec);
        let mut ok = true;
        for (i, field) in spec.fields.iter().enumerate() {
            let value = self.draft.get(i).cloned().unwrap_or_default();
            self.errors[i] = Self::error_for(field, &value);
            if self.errors[i].is_some() {
                ok = false;
            }
        }
        ok
    }

    /// Valida, inserta o reemplaza la fila, y cierra el formulario.
    pub fn commit(&mut self, spec: &CrudSpec) -> bool {
        if !self.validate(spec) {
            return false;
        }
        let cells = self.draft[..spec.fields.len()].to_vec();
        match self.editing {
            Some(usize::MAX) => {
                self.rows.push(CrudRow { cells });
                self.selected = Some(self.rows.len() - 1);
            }
            Some(i) if i < self.rows.len() => self.rows[i] = CrudRow { cells },
            _ => {}
        }
        self.cancel();
        true
    }

    pub fn cancel(&mut self) {
        self.editing = None;
        self.open_choice = None;
        self.errors.clear();
        self.draft.clear();
        self.edits.clear();
    }

    /// Borra la fila seleccionada. Devuelve false si no habia una seleccion valida.
    pub fn delete_selected(&mut self) -> bool {
        let Some(i) = self.selected else { return false };
        if i >= self.rows.len() {
            self.selected = None;
            return false;
        }
        self.rows.remove(i);
        if self.editing.is_some_and(|e| e == i) {
            self.cancel();
        }
        self.selected = None;
        true
    }

    /// Indices visibles despues de filtrar, ordenar y aplicar page_size.
    pub fn visible_rows(&self, spec: &CrudSpec) -> Vec<usize> {
        let cells: Vec<Vec<String>> = self.rows.iter().map(|r| r.cells.clone()).collect();
        let mut visible = self.view.visible(&cells);
        if spec.page_size > 0 {
            visible.truncate(spec.page_size);
        }
        visible
    }

    /// Exporta todas las filas, con las claves de los campos como cabecera.
    pub fn to_csv(&self, spec: &CrudSpec) -> String {
        let mut rows: Vec<Vec<String>> = vec![spec.fields.iter().map(|f| f.key.to_owned()).collect()];
        rows.extend(self.rows.iter().map(|r| {
            spec.fields
                .iter()
                .enumerate()
                .map(|(i, f)| r.cells.get(i).cloned().unwrap_or_else(|| Self::default_cell(f)))
                .collect()
        }));
        crate::encode(&rows, ',')
    }

    /// Importa filas de CSV (con o sin cabecera). Devuelve cuantas entraron.
    pub fn import_csv(&mut self, spec: &CrudSpec, text: &str) -> usize {
        let sep = crate::guess_sep(text);
        let decoded = crate::decode(text, sep);
        let header = decoded.first().is_some_and(|first| {
            first.iter().any(|cell| spec.fields.iter().any(|f| cell == f.key || cell == f.label))
        });
        let mut added = 0;
        for source in decoded.into_iter().skip(usize::from(header)) {
            if source.iter().all(|c| c.trim().is_empty()) {
                continue;
            }
            let cells = spec
                .fields
                .iter()
                .enumerate()
                .map(|(i, f)| source.get(i).cloned().unwrap_or_else(|| Self::default_cell(f)))
                .collect();
            self.rows.push(CrudRow { cells });
            added += 1;
        }
        added
    }
}

/// Comprueba AAAA-MM-DD sin dependencias de fecha.
fn valid_date(s: &str) -> bool {
    let parts: Vec<&str> = s.trim().split('-').collect();
    if parts.len() != 3 {
        return false;
    }
    let (Some(year), Some(month), Some(day)) = (parts.first(), parts.get(1), parts.get(2)) else { return false };
    if year.len() != 4 || month.len() != 2 || day.len() != 2 {
        return false;
    }
    let (Ok(_y), Ok(m), Ok(d)) = (year.parse::<u32>(), month.parse::<u32>(), day.parse::<u32>()) else {
        return false;
    };
    (1..=12).contains(&m) && (1..=31).contains(&d)
}

type Notify<S> = Rc<dyn for<'b> Fn(&mut S, CrudEvent<'b>, &mut Tx)>;

/// Vista de una pantalla de gestion. Construye la barra, la tabla y el formulario en un El.
pub struct Crud<'a, S: 'static = CrudState> {
    state: &'a CrudState,
    spec: CrudSpec,
    get: fn(&mut S) -> &mut CrudState,
    notify: Option<Notify<S>>,
}

impl<'a> Crud<'a, CrudState> {
    /// state es lo que se dibuja; los manejadores escriben en el estado de la app, que por
    /// defecto es el propio CrudState.
    pub fn new(state: &'a CrudState, spec: &CrudSpec) -> Self {
        fn identity(s: &mut CrudState) -> &mut CrudState { s }
        Self { state, spec: spec.clone(), get: identity, notify: None }
    }

    /// Para una app con mas estado: Crud::new(&s.crud, &SPEC).state(|s| &mut s.crud).
    pub fn state<S: 'static>(self, get: fn(&mut S) -> &mut CrudState) -> Crud<'a, S> {
        Crud { state: self.state, spec: self.spec, get, notify: None }
    }
}

impl<'a, S: 'static> Crud<'a, S> {
    /// Evento opcional de la app. Exportar e Importar solo aparecen si se conecta esta funcion.
    pub fn on<F>(mut self, f: F) -> Self
    where
        F: for<'b> Fn(&mut S, CrudEvent<'b>, &mut Tx) + 'static,
    {
        self.notify = Some(Rc::new(f));
        self
    }

    /// Construye la pantalla. Los overlays del dialogo y de los select se montan aqui.
    pub fn build(self, k: &Kit) -> El {
        let Crud { state, spec, get, notify } = self;
        let spec = Rc::new(spec);
        let mut layer = Vec::new();

        let mut bar = row().key("crud-bar").w_full().gap(8.0).px(12.0).py(8.0).center_y().child(
            text(spec.title).key("crud-title").font(k.ty.ui_medium).color(k.c.text_base).grow(1.0).truncate(),
        );
        if spec.search {
            let notify_search = notify.clone();
            let search = TextInput::new(&state.search)
                .width(Some(220.0))
                .placeholder("Buscar")
                .label("Buscar")
                .search_icon(k)
                .on_edit(move |s: &mut S| &mut get(s).search)
                .on_change(move |s: &mut S, tx: &mut Tx| {
                    let value = get(s).search.text.clone();
                    get(s).view.query = value.clone();
                    if let Some(f) = &notify_search {
                        f(s, CrudEvent::Search(&value), tx);
                    }
                })
                .build(k);
            bar = bar.child(search.key("crud-search"));
        }
        let new_spec = Rc::clone(&spec);
        let notify_new = notify.clone();
        bar = bar.child(
            Button::primary("Nuevo")
                .on_press_tx(move |s: &mut S, tx: &mut Tx| {
                    get(s).begin_new(&new_spec);
                    if let Some(f) = &notify_new {
                        f(s, CrudEvent::New, tx);
                    }
                })
                .build(k)
                .key("crud-new"),
        );
        let notify_del = notify.clone();
        bar = bar.child(
            Button::new("Eliminar")
                .disabled(state.selected.is_none())
                .on_press_tx(move |s: &mut S, tx: &mut Tx| {
                    get(s).delete_selected();
                    if let Some(f) = &notify_del {
                        f(s, CrudEvent::Delete, tx);
                    }
                })
                .build(k)
                .key("crud-delete"),
        );
        if let Some(notify) = notify.clone() {
            let on_export = notify.clone();
            let on_import = notify;
            bar = bar.child(
                Button::new("Exportar")
                    .on_press_tx(move |s: &mut S, tx: &mut Tx| on_export(s, CrudEvent::Export, tx))
                    .build(k)
                    .key("crud-export"),
            );
            bar = bar.child(
                Button::new("Importar")
                    .on_press_tx(move |s: &mut S, tx: &mut Tx| on_import(s, CrudEvent::Import, tx))
                    .build(k)
                    .key("crud-import"),
            );
        }

        let mut table = col().key("crud-table").role("grid").w_full().grow(1.0).min_h(0.0).clip_soft(0.0);
        let mut header = row().key("header").role("row").w_full().h(30.0).fill(k.c.layer_02);
        for (i, field) in spec.fields.iter().enumerate() {
            let mark = state.view.sort_marker(i).unwrap_or("");
            let label = if mark.is_empty() { field.label.to_owned() } else { format!("{} {}", field.label, mark) };
            let notify_sort = notify.clone();
            let mut cell = row()
                .key(format!("crud-head-{}", field.key))
                .role("columnheader")
                .h(30.0)
                .px(8.0)
                .gap(4.0)
                .center_y()
                .cursor(Cursor::Pointer)
                .child(text(label).key("title").font(k.ty.small_medium).color(k.c.text_muted).truncate().shrink())
                .on_press_tx(move |s: &mut S, tx: &mut Tx| {
                    get(s).view.toggle_sort(i);
                    if let Some(f) = &notify_sort {
                        let dir = get(s).view.sort.map(|(_, d)| d).unwrap_or(SortDir::Ascending);
                        f(s, CrudEvent::Sort(i, dir), tx);
                    }
                });
            cell = if field.width > 0.0 { cell.w(field.width) } else { cell.grow(1.0).shrink() };
            header = header.child(cell);
        }
        table = table.child(header);
        let visible = state.visible_rows(&spec);
        if visible.is_empty() {
            table = table.child(
                EmptyState::new("Sin registros")
                    .description("Pulse Nuevo para añadir el primero.")
                    .build(k)
                    .key("crud-empty"),
            );
        } else {
            for row_index in visible {
                let cells = state.rows.get(row_index).map(|r| r.cells.clone()).unwrap_or_default();
                let selected = state.selected == Some(row_index);
                let notify_row = notify.clone();
                let notify_edit = notify.clone();
                let spec_row = Rc::clone(&spec);
                let mut r = row()
                    .key(format!("crud-row-{row_index}"))
                    .role("row")
                    .w_full()
                    .h(28.0)
                    .px(8.0)
                    .gap(6.0)
                    .center_y()
                    .cursor(Cursor::Pointer)
                    .fill(if selected { k.alpha(k.c.text_accent, 0.2) } else { k.c.layer_01 })
                    .on_press_tx(move |s: &mut S, tx: &mut Tx| {
                        get(s).selected = Some(row_index);
                        if let Some(f) = &notify_row {
                            f(s, CrudEvent::Select(row_index), tx);
                        }
                    });
                r = r.on_double_press_tx(move |s: &mut S, tx: &mut Tx| {
                    get(s).begin_edit(&spec_row, row_index);
                    if let Some(f) = &notify_edit {
                        f(s, CrudEvent::Edit(row_index), tx);
                    }
                });
                for (j, value) in cells.iter().enumerate() {
                    let field = spec.fields.get(j);
                    let width = field.map_or(0.0, |f| f.width);
                    let shown = match field.map(|f| &f.kind) {
                        Some(FieldKind::Bool) if value == "true" => "Sí",
                        Some(FieldKind::Bool) => "No",
                        _ => value.as_str(),
                    };
                    let mut c = text(shown)
                        .key(format!("cell-{j}"))
                        .font(k.ty.text_small)
                        .color(k.c.text_base)
                        .truncate()
                        .shrink()
                        .min_w(0.0);
                    c = if width > 0.0 { c.w(width) } else { c.grow(1.0) };
                    r = r.child(c);
                }
                table = table.child(r);
            }
        }

        if state.form_open() {
            let mut form = col().key("crud-form").w_full().gap(10.0).padding(16.0);
            for (i, field) in spec.fields.iter().enumerate() {
                let value = state.draft.get(i).cloned().unwrap_or_default();
                let hint = field.hint.clone().unwrap_or_else(|| match field.kind {
                    FieldKind::Number => "Un número".into(),
                    FieldKind::Money => "0,00".into(),
                    FieldKind::Date => "AAAA-MM-DD".into(),
                    _ => String::new(),
                });
                let control = match &field.kind {
                    FieldKind::Text | FieldKind::Number | FieldKind::Money | FieldKind::Date => {
                        let edit = state.edits.get(i).cloned().unwrap_or_else(|| TextEdit::new(value.clone()));
                        let notify_field = notify.clone();
                        TextInput::new(&edit)
                            .width(None)
                            .placeholder(hint.clone())
                            .invalid(state.errors.get(i).is_some_and(Option::is_some))
                            .on_edit(move |s: &mut S| &mut get(s).edits[i])
                            .on_change(move |s: &mut S, tx: &mut Tx| {
                                let text = get(s).edits[i].text.clone();
                                get(s).set_field(i, text.clone());
                                if let Some(f) = &notify_field {
                                    f(s, CrudEvent::Field(i, &text), tx);
                                }
                            })
                            .build(k)
                    }
                    FieldKind::Bool => {
                        let checked = value == "true";
                        let notify_field = notify.clone();
                        Checkbox::new(checked)
                            .label("Sí")
                            .on_toggle_tx(move |s: &mut S, tx: &mut Tx| {
                                let next = get(s).draft[i] != "true";
                                get(s).set_field(i, next.to_string());
                                if let Some(f) = &notify_field {
                                    let text = get(s).draft[i].clone();
                                    f(s, CrudEvent::Field(i, &text), tx);
                                }
                            })
                            .build(k)
                    }
                    FieldKind::Choice(options) => {
                        let options = options.clone();
                        let toggle = move |s: &mut S| {
                            let crud = get(s);
                            crud.open_choice = if crud.open_choice == Some(i) { None } else { Some(i) };
                        };
                        let close = move |s: &mut S| get(s).open_choice = None;
                        let notify_choose = notify.clone();
                        Select::new(format!("crud-field-{}", field.key), &options)
                            .width(320.0)
                            .current(Some(&value))
                            .open(state.open_choice == Some(i))
                            .on_toggle(toggle)
                            .on_close(close)
                            .on_choose(move |s: &mut S, chosen: &str, tx: &mut Tx| {
                                get(s).set_field(i, chosen.to_owned());
                                get(s).open_choice = None;
                                if let Some(f) = &notify_choose {
                                    f(s, CrudEvent::Field(i, chosen), tx);
                                }
                            })
                            .build(k, &mut layer)
                    }
                };
                form = form.child(
                    Field::new()
                        .label(field.label)
                        .control(control.key(format!("crud-field-{}", field.key)))
                        .build(k)
                        .key(format!("crud-field-wrap-{}", field.key)),
                );
                if let Some(error) = state.errors.get(i).and_then(|e| e.clone()) {
                    form = form.child(
                        text(error)
                            .key(format!("crud-error-{}", field.key))
                            .font(k.ty.small)
                            .color(k.c.danger.fg),
                    );
                }
            }
            let notify_save = notify.clone();
            let spec_save = Rc::clone(&spec);
            let save = Button::primary("Guardar")
                .on_press_tx(move |s: &mut S, tx: &mut Tx| {
                    get(s).commit(&spec_save);
                    if let Some(f) = &notify_save {
                        f(s, CrudEvent::Save, tx);
                    }
                })
                .build(k)
                .key("crud-save");
            let notify_cancel = notify.clone();
            let cancel = Button::new("Cancelar")
                .on_press_tx(move |s: &mut S, tx: &mut Tx| {
                    get(s).cancel();
                    if let Some(f) = &notify_cancel {
                        f(s, CrudEvent::Cancel, tx);
                    }
                })
                .build(k)
                .key("crud-cancel");
            form = form.child(row().w_full().gap(8.0).justify_end().child(cancel).child(save));
            let close_state = get;
            Dialog::new("crud-form", spec.singular)
                .description("Los campos marcados son obligatorios.")
                .open(true)
                .on_close(move |s: &mut S| close_state(s).cancel())
                .child(form)
                .fit()
                .width(460.0)
                .build(k, &mut layer);
        }

        let base = col().key("crud").w_full().h_full().fill(k.c.page).child(bar).child(table);
        root(base, layer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Cx, Env, Runtime};

    fn spec() -> CrudSpec {
        CrudSpec {
            title: "Contactos",
            singular: "Contacto",
            fields: vec![
                CrudField { key: "name", label: "Nombre", kind: FieldKind::Text, required: true, width: 160.0, hint: None },
                CrudField { key: "company", label: "Empresa", kind: FieldKind::Text, required: false, width: 160.0, hint: None },
                CrudField { key: "price", label: "Precio", kind: FieldKind::Money, required: false, width: 100.0, hint: None },
                CrudField { key: "when", label: "Alta", kind: FieldKind::Date, required: false, width: 100.0, hint: None },
                CrudField { key: "active", label: "Activo", kind: FieldKind::Bool, required: false, width: 60.0, hint: None },
                CrudField {
                    key: "status", label: "Estado", kind: FieldKind::Choice(vec!["Activo".into(), "Baja".into()]),
                    required: false, width: 100.0, hint: None,
                },
            ],
            search: true,
            page_size: 50,
        }
    }

    fn state() -> CrudState {
        let mut st = CrudState::new();
        for (i, name) in ["Ana", "Beto", "Carla"].iter().enumerate() {
            st.rows.push(CrudRow {
                cells: vec![(*name).into(), format!("Empresa {i}"), "1000".into(), "2026-01-01".into(), "true".into(), "Activo".into()],
            });
        }
        st
    }

    fn filled(state: &mut CrudState, spec: &CrudSpec, values: &[&str]) {
        state.begin_new(spec);
        for (i, value) in values.iter().enumerate() {
            state.set_field(i, (*value).into());
        }
    }

    #[test]
    fn a_valid_new_row_is_committed_and_the_form_closes() {
        let spec = spec();
        let mut st = CrudState::new();
        filled(&mut st, &spec, &["Nuevo", "ACME", "1.234,56", "2026-02-28", "true", "Activo"]);
        assert!(st.form_open());
        assert!(st.commit(&spec));
        assert!(!st.form_open());
        assert_eq!(st.rows.len(), 1);
        assert_eq!(st.rows[0].cells[0], "Nuevo");
        assert_eq!(st.selected, Some(0));
    }

    #[test]
    fn a_required_error_keeps_the_form_open() {
        let spec = spec();
        let mut st = CrudState::new();
        filled(&mut st, &spec, &["", "ACME", "mal", "2026-13-01", "true", "Activo"]);
        assert!(!st.commit(&spec));
        assert!(st.form_open(), "el form no cierra con errores");
        assert!(st.errors[0].is_some(), "nombre obligatorio");
        assert!(st.errors[2].is_some(), "la moneda es invalida");
        assert!(st.errors[3].is_some(), "el mes 13 no es una fecha");
        assert!(st.rows.is_empty());
    }

    #[test]
    fn editing_replaces_in_place_and_delete_removes_the_selection() {
        let spec = spec();
        let mut st = state();
        st.begin_edit(&spec, 1);
        st.set_field(0, "Beto Nuevo".into());
        assert!(st.commit(&spec));
        assert_eq!(st.rows[1].cells[0], "Beto Nuevo");
        assert_eq!(st.rows.len(), 3);
        st.selected = Some(1);
        assert!(st.delete_selected());
        assert_eq!(st.rows.len(), 2);
        assert_eq!(st.rows[1].cells[0], "Carla");
        assert!(!st.delete_selected());
    }

    #[test]
    fn filter_and_sort_apply_to_visible_rows() {
        let spec = spec();
        let mut st = state();
        st.view.query = "empresa 1".into();
        assert_eq!(st.visible_rows(&spec), vec![1]);
        st.view.query.clear();
        st.view.toggle_sort(0);
        assert_eq!(st.visible_rows(&spec), vec![0, 1, 2]);
        st.view.toggle_sort(0);
        assert_eq!(st.visible_rows(&spec), vec![2, 1, 0]);
        st.rows[0].cells[0] = "Ánalisis".into();
        st.view.query = "ána".into();
        assert_eq!(st.visible_rows(&spec), vec![0]);
    }

    #[test]
    fn csv_export_and_import_round_trip_with_accents_and_commas() {
        let spec = spec();
        let mut st = state();
        st.rows[0].cells[0] = "José, S.A.".into();
        let csv = st.to_csv(&spec);
        let mut other = CrudState::new();
        assert_eq!(other.import_csv(&spec, &csv), 3);
        assert_eq!(other.rows, st.rows);
        let semicolon = "name;company
Pepe;Ltda
";
        assert_eq!(other.import_csv(&spec, semicolon), 1);
        assert_eq!(other.rows.last().map(|r| r.cells[0].as_str()), Some("Pepe"));
    }

    fn view(st: &CrudState, _: &mut Cx<CrudState>) -> El {
        Crud::new(st, &spec()).build(&Kit::win7(false)).size(900.0, 600.0)
    }

    fn runtime(st: CrudState) -> Runtime<CrudState> {
        let mut rt = Runtime::new(st, view, (900.0, 600.0), Env::new(false, 1.0));
        rt.frame(0.0);
        rt.frame(1.0 / 60.0);
        rt
    }

    #[test]
    fn render_shows_the_table_and_the_new_button_and_the_empty_state() {
        let full = runtime(state());
        for key in ["crud", "crud-new", "crud-table", "crud-row-1", "crud-title"] {
            assert!(full.find(key).is_some(), "falta {key}");
        }
        let empty = runtime(CrudState::new());
        assert!(empty.find("crud-empty").is_some());
    }

    #[test]
    fn render_shows_the_form_with_every_field_and_its_error() {
        let spec = spec();
        let mut st = state();
        filled(&mut st, &spec, &["", "", "mal", "2026-01-01", "true", "Activo"]);
        st.validate(&spec);
        let rt = runtime(st);
        for key in ["crud-form", "crud-field-name", "crud-field-status", "crud-error-name", "crud-save", "crud-cancel"] {
            assert!(rt.find(key).is_some(), "falta {key}");
        }
    }
}
