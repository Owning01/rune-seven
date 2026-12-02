//! Lo que la app hace fuera de una pantalla: atajos, exportar y guardar.
//!
//! Exportar escribe un CSV con punto y coma y BOM, que Excel abre con los acentos intactos.
//! Importar lee el mismo formato desde la carpeta de documentos, para no depender de un
//! dialogo del sistema.

use std::path::PathBuf;

use rune::{Key, KeyEvent, Tx};

use super::{AppState, Entity, FieldType, Tone};

/// Ctrl+N alta, Ctrl+S guardar, Ctrl+E exportar, Ctrl+I importar, Esc cerrar.
pub fn on_key(state: &mut AppState, event: &KeyEvent, _tx: &mut Tx) -> bool {
    match event.key {
        Key::Escape => {
            // Esc cierra primero la lista abierta: el formulario es un paso mas atras.
            if let Some(form) = state.form.as_mut()
                && form.open_select.take().is_some()
            {
                return true;
            }
            if state.form.is_some() {
                state.cancel_form();
                return true;
            }
            if state.delete_target.is_some() {
                state.delete_target = None;
                return true;
            }
            false
        }
        Key::Function(5) => {
            save_current(state);
            true
        }
        Key::Command('n') => {
            if let Some(entity) = state.current_entity() {
                state.start_new(entity);
                return true;
            }
            false
        }
        Key::Command('s') => {
            save_current(state);
            true
        }
        Key::Command('e') => {
            if let Some(entity) = state.current_entity() {
                state.export(entity);
                return true;
            }
            false
        }
        Key::Command('i') => {
            if let Some(entity) = state.current_entity() {
                state.import(entity);
                return true;
            }
            false
        }
        _ => false,
    }
}

fn save_current(state: &mut AppState) {
    let Some(entity) = state.current_entity() else {
        return;
    };
    state.persist(entity);
    state.notice = "Datos guardados.".to_owned();
}

/// La carpeta donde se dejan las exportaciones: Documentos, con el nombre de la app.
pub fn export_dir(app: &str) -> PathBuf {
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    home.join("Documents").join(safe_name(app)).join("exportados")
}

fn safe_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' { c } else { '-' })
        .collect();
    let clean = clean.trim().to_owned();
    if clean.is_empty() { "app".to_owned() } else { clean }
}

impl AppState {
    /// Escribe todas las filas de una entidad en `Documentos\<app>\exportados`.
    pub fn export(&mut self, entity: usize) {
        let Some(spec) = self.blueprint.entities.get(entity) else {
            return;
        };
        let dir = export_dir(self.blueprint.store_key());
        if let Err(error) = std::fs::create_dir_all(&dir) {
            self.banner = Some((Tone::Danger, format!("no se pudo crear {}: {error}", dir.display())));
            return;
        }
        let path = dir.join(format!("{}-{}.csv", spec.key, crate::Date::today().iso()));
        let grid = self.csv_grid(entity);
        let body = crate::encode(&grid, ';').replace("\r\n", "\n").replace('\n', "\r\n");
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(body.as_bytes());
        match std::fs::write(&path, bytes) {
            Ok(()) => {
                self.notice = format!("Exportadas {} filas a {}", grid.len().saturating_sub(1), path.display());
            }
            Err(error) => {
                self.banner = Some((Tone::Danger, format!("no se pudo escribir {}: {error}", path.display())));
            }
        }
    }

    /// Lee `<entidad>-para-importar.csv` de la misma carpeta y agrega las filas validas.
    pub fn import(&mut self, entity: usize) {
        if self.read_only {
            self.banner = Some((
                Tone::Danger,
                "La app está en solo lectura: otra ventana tiene los datos.".to_owned(),
            ));
            return;
        }
        let Some(spec) = self.blueprint.entities.get(entity) else {
            return;
        };
        let dir = export_dir(self.blueprint.store_key());
        let path = dir.join(format!("{}-para-importar.csv", spec.key));
        let Ok(bytes) = std::fs::read(&path) else {
            self.banner = Some((
                Tone::Info,
                format!("Para importar, guardá el archivo como {}", path.display()),
            ));
            return;
        };
        let text = String::from_utf8_lossy(bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes))
            .replace("\r\n", "\n");
        let rows = crate::decode(&text, crate::guess_sep(&text));
        let (accepted, rejected) = import_rows(spec, &self.tables[entity].rows, &rows);
        let added = accepted.len();
        if added > 0 {
            self.tables[entity].rows.extend(accepted);
            self.persist(entity);
            self.refresh(entity);
        }
        let message = if added == 0 && rejected == 0 {
            "El archivo no tenía filas.".to_owned()
        } else if rejected == 0 {
            format!("{added} fila(s) importadas.")
        } else {
            format!("{added} fila(s) importadas y {rejected} rechazadas por datos incompletos o repetidos.")
        };
        self.notice = message.clone();
        self.banner = Some((Tone::Info, message));
    }

    /// Las filas como grilla de texto, con la etiqueta de cada campo en la cabecera.
    fn csv_grid(&self, entity: usize) -> Vec<Vec<String>> {
        let Some(spec) = self.blueprint.entities.get(entity) else {
            return Vec::new();
        };
        let mut grid = vec![spec.fields.iter().map(|f| f.label.to_owned()).collect()];
        for row in &self.tables[entity].rows {
            grid.push(
                spec.fields
                    .iter()
                    .enumerate()
                    .map(|(index, field)| field.display(row.get(index).map(String::as_str).unwrap_or("")))
                    .collect(),
            );
        }
        grid
    }
}

/// Convierte las filas de un CSV en filas validas de la entidad.
///
/// Con cabecera, cada campo busca su columna por etiqueta o clave: el archivo puede venir en otro
/// orden, como lo exporte otra app. Sin cabecera se respeta el orden declarado. Los calculados
/// salen de la cuenta y no del archivo. Devuelve las filas aceptadas y cuantas se rechazaron.
pub fn import_rows(
    spec: &Entity,
    existing: &[Vec<String>],
    rows: &[Vec<String>],
) -> (Vec<Vec<String>>, usize) {
    let header = rows.first().is_some_and(|first| {
        first
            .iter()
            .any(|cell| spec.fields.iter().any(|f| cell == f.key || cell == f.label))
    });
    let columns: Vec<Option<usize>> = match rows.first() {
        Some(first) if header => spec
            .fields
            .iter()
            .map(|field| {
                first
                    .iter()
                    .position(|cell| cell.trim() == field.key || cell.trim() == field.label)
            })
            .collect(),
        _ => (0..spec.fields.len()).map(Some).collect(),
    };
    let mut accepted = Vec::new();
    let mut rejected = 0usize;
    let mut fresh: Vec<(usize, String)> = Vec::new();
    for source in rows.iter().skip(usize::from(header)) {
        if source.iter().all(|cell| cell.trim().is_empty()) {
            continue;
        }
        let mut cells = Vec::with_capacity(spec.fields.len());
        let mut ok = true;
        for (index, field) in spec.fields.iter().enumerate() {
            let raw = columns
                .get(index)
                .copied()
                .flatten()
                .and_then(|column| source.get(column))
                .map(String::as_str)
                .unwrap_or("");
            let value = field.normalize(raw);
            if field.required
                && !matches!(field.kind, FieldType::Computed(_))
                && value.as_deref().unwrap_or("").trim().is_empty()
            {
                ok = false;
                break;
            }
            cells.push(value.unwrap_or_default());
        }
        // El calculado sale de la cuenta cuando el archivo trae los operandos. Si solo trae el
        // total, se respeta lo que vino: recalcularlo daria 0,00 y borraria el dato.
        spec.refresh_computed(&mut cells);
        if ok {
            for (index, field) in spec.fields.iter().enumerate() {
                if !field.unique {
                    continue;
                }
                let Some(value) = cells.get(index).filter(|v| !v.trim().is_empty()) else {
                    continue;
                };
                let repeated = existing.iter().any(|row| row.get(index) == Some(value))
                    || fresh.iter().any(|(i, v)| *i == index && v == value);
                if repeated {
                    ok = false;
                    break;
                }
            }
        }
        if ok {
            for (index, field) in spec.fields.iter().enumerate() {
                if field.unique
                    && let Some(value) = cells.get(index).filter(|v| !v.trim().is_empty())
                {
                    fresh.push((index, value.clone()));
                }
            }
            accepted.push(cells);
        } else {
            rejected += 1;
        }
    }
    (accepted, rejected)
}
