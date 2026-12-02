//! Pantalla de tabla: busqueda, orden, paginacion, alta, edicion y baja.
//!
//! La tabla la dibuja [`crate::Table`], que virtualiza: mil filas cuestan lo mismo que diez.
//! Todo lo que cambia vive en [`crate::AppState`]; aca solo se lee y se arma el `El`.

use std::borrow::Cow;
use std::rc::Rc;

use rune::{Align, El, ScrollSpec, Tx, col, row, text};

use crate::{Button, Cell, Checkbox, Dialog, Entity, FieldType, Kit, Placement, Select, SortDir, Table, TableColumn, TableState, TextInput};

use super::{AppState, FormState};

/// Un identificador de fila: su posicion entre las visibles, para que el orden no la mueva.
fn row_id(s: &AppState, i: usize) -> Cow<'_, str> {
    Cow::Owned(format!("r{}", s.page_start() + i))
}

/// Posicion de una fila desde su identificador.
fn row_position(id: &str) -> Option<usize> {
    id.strip_prefix('r').and_then(|n| n.parse().ok())
}

fn table_ref(s: &AppState) -> &TableState {
    &s.table
}

fn table_mut(s: &mut AppState) -> &mut TableState {
    &mut s.table
}

fn page_len(s: &AppState) -> usize {
    s.visible_page_len()
}

/// La pantalla de una entidad.
pub fn view(state: &AppState, entity: usize, k: &Kit, layers: &mut Vec<El>) -> El {
    let spec = &state.blueprint.entities[entity];
    let data = &state.tables[entity];

    let mut bar = row().key("bp-bar").w_full().gap(8.0).px(14.0).py(10.0).center_y();
    bar = bar.child(
        text(state.count_label(entity))
            .key("bp-count")
            .font(k.ty.caption())
            .color(k.c.text_faint)
            .grow(1.0)
            .truncate(),
    );

    let search = TextInput::new(&data.search)
        .width(Some(240.0))
        .placeholder("Buscar en todas las columnas")
        .label("Buscar")
        .search_icon(k)
        .on_edit(move |s: &mut AppState| &mut s.tables[entity].search)
        .on_change(move |s: &mut AppState, _: &mut Tx| {
            s.tables[entity].page = 0;
            s.refresh(entity);
        })
        .build(k)
        .key("bp-search");
    bar = bar.child(search);

    bar = bar.child(
        Button::primary(spec.new_label())
            .disabled(state.read_only)
            .on_press(move |s: &mut AppState| s.start_new(entity))
            .build(k)
            .key("bp-new"),
    );
    bar = bar.child(
        Button::new("Editar")
            .disabled(state.read_only || data.selected.is_none())
            .on_press(move |s: &mut AppState| {
                if let Some(row) = s.tables[entity].selected {
                    s.start_edit(entity, row);
                }
            })
            .build(k)
            .key("bp-edit"),
    );
    bar = bar.child(
        Button::new("Eliminar")
            .disabled(state.read_only || data.selected.is_none())
            .on_press(move |s: &mut AppState| {
                s.delete_target = s.tables[entity].selected;
            })
            .build(k)
            .key("bp-delete"),
    );
    bar = bar.child(
        // Exportar no toca los datos de la app: se puede sacar una copia tambien en solo lectura.
        Button::ghost("Exportar")
            .on_press(move |s: &mut AppState| s.export(entity))
            .build(k)
            .key("bp-export"),
    );
    bar = bar.child(
        // El archivo se busca en la carpeta de documentos de la app: sin selector de archivos, el
        // mismo lugar donde Exportar deja el suyo. Ctrl+I hace lo mismo.
        Button::ghost("Importar")
            .disabled(state.read_only)
            .on_press(move |s: &mut AppState| s.import(entity))
            .build(k)
            .key("bp-import"),
    );

    let table = build_table(state, entity, k);

    // El pie solo aparece cuando hay paginas que recorrer: con una sola, el conteo de la barra
    // ya dice cuantas filas hay y las flechas no llevarian a ningun lado. En su lugar queda una
    // franja vacia que separa la tabla del borde.
    let footer = if state.page_count(entity) > 1 {
        row()
            .key("bp-footer")
            .w_full()
            .gap(8.0)
            .px(14.0)
            .py(8.0)
            .center_y()
            .child(
                text(state.page_summary(entity))
                    .key("bp-page")
                    .font(k.ty.caption())
                    .color(k.c.text_faint)
                    .grow(1.0),
            )
            .child(
                Button::ghost("‹")
                    .disabled(data.page == 0)
                    .on_press(move |s: &mut AppState| {
                        s.tables[entity].page = s.tables[entity].page.saturating_sub(1);
                        s.reset_selection();
                    })
                    .build(k)
                    .key("bp-prev"),
            )
            .child(
                Button::ghost("›")
                    .disabled(!state.has_next_page(entity))
                    .on_press(move |s: &mut AppState| {
                        s.tables[entity].page += 1;
                        s.reset_selection();
                    })
                    .build(k)
                    .key("bp-next"),
            )
    } else {
        row().key("bp-footer").w_full().h(16.0)
    };

    if let Some(row) = state.delete_target {
        confirm_delete(state, entity, row, k, layers);
    }

    col()
        .key("bp-list")
        .w_full()
        .h_full()
        .min_h(0.0)
        .fill(k.c.page)
        .child(bar)
        .child(
            col()
                .key("bp-table-surface")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .px(14.0)
                .child(table.w_full().grow(1.0).min_h(0.0).clip_soft(0.0)),
        )
        .child(footer)
}

fn build_table(state: &AppState, entity: usize, k: &Kit) -> El {
    let spec = Rc::new(state.blueprint.entities[entity].clone());
    let mut table = Table::new(table_ref, table_mut, page_len, row_id)
        .name(spec.title)
        .striped(true)
        .empty_message(if state.tables[entity].search.text.trim().is_empty() {
            format!("Todavía no hay {}.", spec.title.to_lowercase())
        } else {
            "Ninguna fila coincide con la búsqueda.".to_owned()
        })
        .indicators(&crate::TableViewState { sort: state.tables[entity].sort, query: String::new() });

    for field in &spec.fields {
        let mut column = TableColumn::new(field.key, field.label).sortable();
        column = match field.kind {
            FieldType::Money => column.width(120.0).align(Align::End),
            FieldType::Number => column.width(96.0).align(Align::End),
            FieldType::Date => column.width(104.0),
            FieldType::Bool => column.width(84.0),
            FieldType::Choice(_) => column.width(if field.width > 0.0 { field.width * 260.0 } else { 140.0 }),
            FieldType::Computed(_) => column.width(120.0).align(Align::End),
            // Un link se lee como texto: el ancho se reparte como el de un campo de texto.
            FieldType::Link { .. } | FieldType::Text => {
                if field.width > 0.0 {
                    column.flex(field.width * 10.0)
                } else {
                    column.flex(2.0).min(120.0)
                }
            }
        };
        table = table.column(column);
    }

    let cell_spec = Rc::clone(&spec);
    table = table.cell(move |s: &AppState, i: usize, column: &str| cell_for(s, entity, &cell_spec, i, column));

    let sort_spec = Rc::clone(&spec);
    table = table.on_sort(move |s: &mut AppState, column: &str, dir: SortDir, _: &mut Tx| {
        if let Some(index) = sort_spec.index_of(column) {
            s.tables[entity].sort = Some((index, dir));
        }
        s.refresh(entity);
    });

    table = table.on_select(move |s: &mut AppState, id: &str, _: &mut Tx| {
        s.tables[entity].selected = row_position(id).and_then(|p| s.tables[entity].visible.get(p).copied());
    });

    table
        .on_open(move |s: &mut AppState, id: &str, _: &mut Tx| {
            if let Some(row) = row_position(id).and_then(|p| s.tables[entity].visible.get(p).copied()) {
                s.start_edit(entity, row);
            }
        })
        .build(state, k)
        .key("bp-table")
}

fn cell_for(state: &AppState, entity: usize, spec: &Entity, i: usize, column: &str) -> Cell {
    let Some(field) = spec.field_named(column) else {
        return Cell::text("");
    };
    let Some(index) = spec.index_of(column) else {
        return Cell::text("");
    };
    let Some(position) = state.tables[entity].visible.get(state.page_start() + i) else {
        return Cell::text("");
    };
    let raw = state.tables[entity]
        .rows
        .get(*position)
        .and_then(|r| r.get(index))
        .cloned()
        .unwrap_or_default();
    let shown = field.display(&raw);
    match field.kind {
        FieldType::Money | FieldType::Number => Cell::text(shown).mono(),
        FieldType::Bool | FieldType::Choice(_) | FieldType::Date => Cell::text(shown).muted(),
        FieldType::Computed(_) => Cell::text(shown).mono(),
        FieldType::Link { .. } => Cell::text(shown),
        FieldType::Text => Cell::text(shown),
    }
}

/// Pide confirmacion antes de borrar: un boton de mas es mas barato que una fila perdida.
fn confirm_delete(state: &AppState, entity: usize, index: usize, k: &Kit, layers: &mut Vec<El>) {
    let spec = &state.blueprint.entities[entity];
    let Some(values) = state.tables[entity].rows.get(index) else {
        return;
    };
    let name = spec
        .fields
        .iter()
        .enumerate()
        .find(|(_, f)| f.kind == FieldType::Text)
        .and_then(|(i, _)| values.get(i))
        .filter(|v| !v.trim().is_empty())
        .cloned()
        .unwrap_or_else(|| format!("la fila {}", index + 1));

    Dialog::new("bp-confirm", "Eliminar")
        .description(spec.singular)
        .open(true)
        .width(420.0)
        .fit()
        .on_close(|s: &mut AppState| s.delete_target = None)
        .child(
            col()
                .key("bp-confirm-body")
                .w_full()
                .gap(16.0)
                .px(16.0)
                .pb(12.0)
                .child(
                    text(format!("Se va a eliminar {name}. No se puede deshacer."))
                        .font(k.ty.ui)
                        .color(k.c.text_muted)
                        .wrap(),
                )
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .justify_end()
                        .child(
                            Button::new("Cancelar")
                                .on_press(|s: &mut AppState| s.delete_target = None)
                                .build(k)
                                .key("bp-confirm-cancel"),
                        )
                        .child(
                            Button::danger("Eliminar")
                                .on_press(move |s: &mut AppState| s.delete_row(entity, index))
                                .build(k)
                                .key("bp-confirm-ok"),
                        ),
                ),
        )
        .build(k, layers);
}

/// Abre o cierra la lista de un campo del formulario: solo una puede estar abierta.
fn toggle_select(index: usize) -> impl Fn(&mut AppState) + 'static {
    move |s: &mut AppState| {
        if let Some(form) = s.form.as_mut() {
            form.open_select = if form.open_select == Some(index) { None } else { Some(index) };
        }
    }
}

/// Cierra la lista abierta: un clic afuera o Escape.
fn close_select(s: &mut AppState) {
    if let Some(form) = s.form.as_mut() {
        form.open_select = None;
    }
}

/// Los valores distintos de `display` en `entity`: las opciones de un campo `Link`.
fn link_options(state: &AppState, entity: &str, display: &str) -> Vec<String> {
    let Some(target) = state.blueprint.entity_index(entity) else {
        return Vec::new();
    };
    let Some(column) = state.blueprint.entities[target].index_of(display) else {
        return Vec::new();
    };
    let mut values: Vec<String> = state.tables[target]
        .rows
        .iter()
        .filter_map(|row| row.get(column))
        .filter(|value| !value.trim().is_empty())
        .cloned()
        .collect();
    values.sort();
    values.dedup();
    values
}

/// El formulario de alta o edicion, en un dialogo.
pub fn form_dialog(state: &AppState, form: &FormState, k: &Kit, layers: &mut Vec<El>) {
    // Las listas de los desplegables se montan despues del dialogo. Un overlay se ancla al
    // elemento que ya existe antes que el, y el formulario se monta al final.
    let mut menus: Vec<El> = Vec::new();
    let spec = &state.blueprint.entities[form.entity];
    let title = match form.row {
        Some(_) => format!("Editar {}", spec.singular.to_lowercase()),
        None => spec.new_label(),
    };

    let mut body = col().key("bp-form-body").w_full().gap(14.0);
    for (index, field) in spec.fields.iter().enumerate() {
        let error = form.errors.get(index).cloned().flatten();
        let mut item = col().key(format!("bp-field-{}", field.key)).w_full().gap(6.0);

        if field.kind != FieldType::Bool {
            let mut head = row().gap(6.0).center_y().child(
                text(field.label).font(k.ty.ui_medium).color(k.c.text_base),
            );
            if field.required {
                head = head.child(text("obligatorio").font(k.ty.small).color(k.c.text_faint));
            }
            item = item.child(head);
        }

        let control = match field.kind {
            FieldType::Bool => {
                let checked = form.cells.get(index).map(|c| c == "true").unwrap_or(false);
                Checkbox::new(checked)
                    .label(field.label)
                    .on_toggle(move |s: &mut AppState| {
                        if let Some(form) = s.form.as_mut()
                            && let Some(cell) = form.cells.get_mut(index)
                        {
                            *cell = if *cell == "true" { "false".to_owned() } else { "true".to_owned() };
                        }
                    })
                    .build(k)
            }
            FieldType::Choice(options) => {
                let current = form.cells.get(index).cloned().unwrap_or_default();
                let select = Select::new(format!("bp-choice-{}", field.key), options)
                    .width(9999.0)
                    .label(field.label)
                    .current(Some(current.as_str()).filter(|c| !c.is_empty()))
                    .invalid(error.is_some())
                    .open(form.open_select == Some(index))
                    .on_toggle(toggle_select(index))
                    .on_close(close_select)
                    .on_choose(move |s: &mut AppState, value: &str, _: &mut Tx| {
                        if let Some(form) = s.form.as_mut() {
                            form.open_select = None;
                            if let Some(cell) = form.cells.get_mut(index) {
                                *cell = value.to_owned();
                            }
                        }
                    })
                    .build(k, &mut menus);
                // El desplegable del kit es texto suelto; en un formulario se lee como un campo
                // más cuando lleva el mismo marco que los inputs.
                row()
                    .key(format!("bp-choice-box-{}", field.key))
                    .w_full()
                    .h(34.0)
                    .px(6.0)
                    .center_y()
                    .radius(k.radius.md)
                    .fill(k.c.bg_base)
                    .border(1.0, if error.is_some() { k.c.danger.border } else { k.c.border_base })
                    // Sin renombrar: el desplegable se ancla al elemento por su propia clave.
                    .child(select.grow(1.0))
            }
            FieldType::Link { entity, display } => {
                let current = form.cells.get(index).cloned().unwrap_or_default();
                let options = link_options(state, entity, display);
                if options.is_empty() {
                    // Sin filas del otro lado no hay nada que elegir: se dice que falta, en vez de
                    // abrir una lista vacia.
                    let target = state
                        .blueprint
                        .entity_named(entity)
                        .map(|e| e.title)
                        .unwrap_or(entity);
                    row()
                        .key(format!("bp-link-empty-{}", field.key))
                        .w_full()
                        .h(34.0)
                        .px(10.0)
                        .center_y()
                        .radius(k.radius.md)
                        .fill(k.c.layer_02)
                        .child(
                            text(format!("Todavía no hay {}", target.to_lowercase()))
                                .font(k.ty.ui_compact)
                                .color(k.c.text_faint),
                        )
                } else {
                    let select = Select::new(format!("bp-link-{}", field.key), &options)
                        .width(9999.0)
                        // La lista mide lo mismo que el campo y arranca en su borde izquierdo:
                        // los nombres largos se leen enteros.
                        .list_width(470.0)
                        .placement(Placement::BottomStart)
                        .label(field.label)
                        .placeholder(format!("Elegir {}", field.label.to_lowercase()))
                        .current(Some(current.as_str()).filter(|c| !c.is_empty()))
                        .invalid(error.is_some())
                        .open(form.open_select == Some(index))
                        .on_toggle(toggle_select(index))
                        .on_close(close_select)
                        .on_choose(move |s: &mut AppState, value: &str, _: &mut Tx| {
                            if let Some(form) = s.form.as_mut() {
                                form.open_select = None;
                                if let Some(cell) = form.cells.get_mut(index) {
                                    *cell = value.to_owned();
                                }
                            }
                        })
                        .build(k, &mut menus);
                    row()
                        .key(format!("bp-link-box-{}", field.key))
                        .w_full()
                        .h(34.0)
                        .px(6.0)
                        .center_y()
                        .radius(k.radius.md)
                        .fill(k.c.bg_base)
                        .border(1.0, if error.is_some() { k.c.danger.border } else { k.c.border_base })
                        .child(select.grow(1.0).w_full())
                }
            }
            FieldType::Computed(how) => {
                // No se escribe: se ve el resultado con las celdas de ahora.
                let value = how.value(spec, &form.cells).unwrap_or_else(|error| error);
                row()
                    .key(format!("bp-computed-{}", field.key))
                    .w_full()
                    .h(34.0)
                    .px(10.0)
                    .center_y()
                    .radius(k.radius.md)
                    .fill(k.c.layer_02)
                    .child(row().gap(8.0).center_y()
                        .child(text(value).font(k.ty.ui_medium).color(k.c.text_base))
                        .child(text("calculado").font(k.ty.small).color(k.c.text_faint)))
            }
            kind => {
                let placeholder = match (field.hint, kind) {
                    (Some(hint), _) => hint,
                    (None, FieldType::Money) => "12.500,50",
                    (None, FieldType::Date) => "AAAA-MM-DD",
                    (None, FieldType::Number) => "0",
                    _ => "",
                };
                let edit = state.edits.get(index).cloned().unwrap_or_default();
                TextInput::new(&edit)
                    .width(None)
                    .placeholder(placeholder)
                    .label(field.label)
                    .invalid(error.is_some())
                    .on_edit(move |s: &mut AppState| &mut s.edits[index])
                    .on_change(move |s: &mut AppState, _: &mut Tx| {
                        let value = s.edits.get(index).map(|e| e.text.clone()).unwrap_or_default();
                        if let Some(form) = s.form.as_mut()
                            && let Some(cell) = form.cells.get_mut(index)
                        {
                            *cell = value;
                        }
                    })
                    .on_submit(|s: &mut AppState, _: &mut Tx| {
                        s.commit_form();
                    })
                    .build(k)
                    .key(format!("bp-input-{}", field.key))
            }
        };
        item = item.child(control);
        if let Some(message) = error {
            let ink = if k.invalid_text { k.c.danger.fg } else { k.c.danger.border };
            item = item.child(text(message).font(k.ty.small).color(ink).wrap());
        } else if let Some(hint) = field.hint
            && !matches!(field.kind, FieldType::Bool)
        {
            item = item.child(text(hint).font(k.ty.small).color(k.c.text_faint).wrap());
        }
        body = body.child(item);
    }

    let actions = row()
        .key("bp-form-actions")
        .w_full()
        .gap(8.0)
        .justify_end()
        .pt(4.0)
        .child(
            Button::new("Cancelar")
                .on_press(|s: &mut AppState| s.cancel_form())
                .build(k)
                .key("bp-form-cancel"),
        )
        .child(
            Button::primary("Guardar")
                .on_press(|s: &mut AppState| {
                    s.commit_form();
                })
                .build(k)
                .key("bp-form-save"),
        );

    // El alto del cuerpo sale del alto declarado de la ventana: un formulario largo entra entero
    // en una ventana alta y scrollea en una chica, sin pasarse nunca del borde.
    let cap = (state.blueprint.size.1 - 150.0).clamp(220.0, 520.0);
    let scroll = col()
        .key("bp-form-scroll")
        .w_full()
        .gap(14.0)
        .max_h(cap)
        .scroll(ScrollSpec { stick_bottom: false })
        .scroll_edge_fade(14.0)
        .child(body);

    Dialog::new("bp-form", title)
        .open(true)
        .width(520.0)
        .fit()
        .on_close(|s: &mut AppState| s.cancel_form())
        .child(col().key("bp-form-inner").w_full().gap(18.0).px(16.0).pb(16.0).child(scroll).child(actions))
        .build(k, layers);
    layers.extend(menus);
}
