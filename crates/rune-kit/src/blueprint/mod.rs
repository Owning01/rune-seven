//! App declarativa: el motor que dibuja lo que [`spec`] declara.
//!
//! ```ignore
//! fn main() {
//!     rune_kit::handle_relaunch();
//!     rune_kit::blueprint::run(app::app());
//! }
//! ```
//!
//! Con eso la app tiene barra lateral, tabla con busqueda y orden, alta/edicion/baja con
//! validacion, persistencia en `%APPDATA%`, indicadores, ajustes, licencia y actualizacion.
//! Lo que no cubra una pantalla declarada se escribe con [`Screen::custom`].

mod actions;
#[cfg(test)]
mod tests;
mod dashboard;
mod list;
mod settings;
pub mod spec;

use std::sync::OnceLock;

use rune::{App, AppSpec, Cx, El, KeyEvent, TextEdit, Tx, WindowOptions, col, row, text};

use crate::{
    Autoupdate, Kit, Sidebar, SidebarHeader, SidebarRow, SortDir, StatusBar, Store, TableState,
    UpdateStage, UpdateState, WindowTitlebar, root,
};

pub use spec::*;

/// El blueprint del proceso. Un proceso corre una app: es lo que permite que `init` y `view`
/// sean `fn` como pide el motor.
static CURRENT: OnceLock<&'static Blueprint> = OnceLock::new();

/// Monta y corre la app. No vuelve hasta que la ventana se cierra.
pub fn run(blueprint: Blueprint) {
    if CURRENT.get().is_some() {
        panic!("blueprint::run se llama una sola vez por proceso");
    }
    let problems = blueprint.check();
    let leaked: &'static Blueprint = Box::leak(Box::new(blueprint));
    // Si ya hay un blueprint, `set` devuelve Err y se descarta: el primero manda.
    if CURRENT.set(leaked).is_err() {
        eprintln!("blueprint: ya hay una app montada en este proceso; se ignora este run");
        return;
    }

    if !problems.is_empty() {
        eprintln!("blueprint: la declaración tiene {} problema(s):", problems.len());
        for problem in &problems {
            eprintln!("  - {problem}");
        }
    }
    let spec = AppSpec { on_key: Some(on_key), poll: Some(poll), ..AppSpec::new(leaked.title, leaked.size, init, view) };
    let mut spec = spec;
    spec.min_size = Some(leaked.min_size);
    App::new(spec)
        .window_options(WindowOptions { borderless: true, ..Default::default() })
        .run();
}

fn init() -> AppState {
    let blueprint = match CURRENT.get() {
        Some(blueprint) => *blueprint,
        None => panic!("init sin blueprint: llamá a blueprint::run"),
    };
    AppState::new(blueprint)
}

pub fn view(state: &AppState, _cx: &mut Cx<AppState>) -> El {
    state.render()
}

fn on_key(state: &mut AppState, event: &KeyEvent, tx: &mut Tx) -> bool {
    actions::on_key(state, event, tx)
}

fn poll(state: &mut AppState, _dt: f64, _tx: &mut Tx) -> bool {
    state.advance_update()
}

/// Lo que la app guarda de una tabla: las filas, la busqueda y el orden.
pub struct EntityData {
    /// Una fila por registro, alineada a los campos de la entidad.
    pub rows: Vec<Vec<String>>,
    /// Indices de `rows` que pasan la busqueda, en el orden actual.
    pub visible: Vec<usize>,
    pub search: TextEdit,
    /// Columna y direccion del orden actual.
    pub sort: Option<(usize, SortDir)>,
    /// Pagina visible, desde cero.
    pub page: usize,
    /// Indice en `rows` de la fila elegida.
    pub selected: Option<usize>,
}

impl EntityData {
    fn new() -> EntityData {
        EntityData { rows: Vec::new(), visible: Vec::new(), search: TextEdit::default(), sort: None, page: 0, selected: None }
    }
}

/// El formulario de alta o edicion, abierto encima de la tabla.
pub struct FormState {
    pub entity: usize,
    /// None: alta. Some: la fila que se edita.
    pub row: Option<usize>,
    /// Un valor por campo, tal como se edito (sin normalizar).
    pub cells: Vec<String>,
    pub errors: Vec<Option<String>>,
    /// El campo cuya lista de opciones esta abierta. El kit pinta el desplegable, pero quien
    /// recuerda si esta abierto es la app: sin esto la lista no se abre nunca.
    pub open_select: Option<usize>,
}

/// El tono de un aviso.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Tone {
    Info,
    Danger,
}

/// El estado completo de la app declarativa.
pub struct AppState {
    pub blueprint: &'static Blueprint,
    pub page: usize,
    pub dark: bool,
    /// La paleta que tiñe el kit, ya resuelta. `--palette` la cambia al arrancar.
    pub palette: Option<&'static crate::palettes::GradientPalette>,
    pub notice: String,
    /// Aviso fijo arriba: datos recuperados, error de guardado, blueprint invalido.
    pub banner: Option<(Tone, String)>,
    /// Lo que [`Blueprint::check`] encontro. Con algo aca la app arranca igual, avisando.
    pub problems: Vec<String>,
    pub tables: Vec<EntityData>,
    /// La tabla que se esta mostrando: seleccion, orden y anchos. Hay una sola a la vista.
    pub table: TableState,
    /// Un campo de texto por columna del formulario abierto; el indice es el campo.
    pub edits: Vec<TextEdit>,
    pub form: Option<FormState>,
    /// Fila que espera confirmacion de borrado.
    pub delete_target: Option<usize>,
    /// Otra instancia tiene el directorio de datos: se puede mirar, no editar.
    pub read_only: bool,
    pub update_stage: Option<UpdateState>,
    pub(crate) store: Option<Store>,
    pub(crate) update: Option<Autoupdate>,
}

impl AppState {
    /// Abre los datos y arma la primera pantalla. Un directorio tomado por otra instancia no
    /// impide ver la app: se avisa y se trabaja sin guardar.
    pub fn new(blueprint: &'static Blueprint) -> AppState {
        AppState::open(blueprint, None)
    }

    /// Igual que [`AppState::new`], pero con una carpeta de datos explicita. Lo usan los tests
    /// y una app portable que guarda al lado del exe.
    pub fn open(blueprint: &'static Blueprint, dir: Option<std::path::PathBuf>) -> AppState {
        let mut state = AppState {
            blueprint,
            page: 0,
            dark: blueprint.dark,
            palette: blueprint.palette.and_then(crate::palettes::by_key),
            notice: String::new(),
            banner: None,
            problems: blueprint.check(),
            tables: blueprint.entities.iter().map(|_| EntityData::new()).collect(),
            table: TableState::new().key("bp-table"),
            edits: Vec::new(),
            form: None,
            delete_target: None,
            read_only: false,
            update_stage: None,
            store: None,
            update: None,
        };
        let path = dir.unwrap_or_else(|| Store::user_dir(blueprint.store_key()));
        match Store::open_at(&path) {
            Ok(store) => {
                state.store = Some(store);
                state.load_all();
            }
            Err(error) => {
                // Otra ventana tiene el directorio: se abre igual, en solo lectura, para que el
                // usuario vea sus datos en vez de una app vacía.
                state.table = TableState::new().key("bp-table");
                state.store = Some(Store::open_read_only_at(&path));
                state.read_only = true;
                state.load_all();
                state.banner = Some((Tone::Danger, format!("{error}. Esta ventana es de solo lectura; los cambios no se guardan.")));
            }
        }
        state.refresh_all();
        state.apply_args();
        state
    }

    /// Argumentos que sirven para revisar la app sin tocar codigo. `--page <clave|n>` abre una
    /// pantalla, `--new` abre el formulario de alta de la primera tabla y `--dark` arranca en
    /// oscuro. Con `--snap salida.png` el agente captura ese estado sin abrir ventana.
    fn apply_args(&mut self) {
        let args: Vec<String> = std::env::args().collect();
        let mut index = 0;
        while index < args.len() {
            match args[index].as_str() {
                "--dark" => self.dark = true,
                "--palette" => {
                    if let Some(value) = args.get(index + 1) {
                        index += 1;
                        self.palette = crate::palettes::by_key(value);
                    }
                }
                "--new" => {
                    if let Some(entity) = self.first_list_entity() {
                        if let Some(page) =
                            self.blueprint.screens.iter().position(|s| s.key() == self.blueprint.entities[entity].key)
                        {
                            self.go_to(page);
                        }
                        self.start_new(entity);
                    }
                }
                "--page" => {
                    if let Some(value) = args.get(index + 1) {
                        index += 1;
                        if let Some(page) = self.page_from(value) {
                            self.go_to(page);
                        }
                    }
                }
                other => {
                    if let Some(value) = other.strip_prefix("--page=")
                        && let Some(page) = self.page_from(value)
                    {
                        self.go_to(page);
                    }
                    if let Some(value) = other.strip_prefix("--palette=") {
                        self.palette = crate::palettes::by_key(value);
                    }
                }
            }
            index += 1;
        }
    }

    fn page_from(&self, value: &str) -> Option<usize> {
        if let Ok(index) = value.parse::<usize>()
            && index < self.blueprint.screens.len()
        {
            return Some(index);
        }
        self.blueprint.screens.iter().enumerate().position(|(i, screen)| screen.key() == value || self.blueprint.screen_title(i) == value)
    }

    fn first_list_entity(&self) -> Option<usize> {
        self.blueprint.screens.iter().find_map(|screen| match screen {
            Screen::List(list) => self.blueprint.entity_index(list.entity),
            _ => None,
        })
    }

    fn load_all(&mut self) {
        let Some(store) = self.store.take() else {
            return;
        };
        let mut recovered = None;
        let mut seeded = Vec::new();
        for (index, entity) in self.blueprint.entities.iter().enumerate() {
            let keys = self.blueprint.keys_of(index);
            match store.load(entity.key) {
                Ok(table) => {
                    if let Some(detail) = table.recovered.clone() {
                        recovered = Some(detail);
                    }
                    let mut rows = table.align(&keys);
                    if rows.is_empty() && self.blueprint.seed && !entity.sample.is_empty() {
                        rows = entity.sample.iter().map(|row| row.iter().map(|c| (*c).to_owned()).collect()).collect();
                        // Los ejemplos no escriben los calculados: salen de la cuenta, igual que al
                        // guardar. Asi el ejemplo se ve consistente desde el primer arranque.
                        for row in rows.iter_mut() {
                            // Si una cuenta no cierra, el ejemplo deja el campo vacio: no impide
                            // abrir la app.
                            drop(entity.resolve_computed(row));
                        }
                        seeded.push(index);
                    } else {
                        // Una fila de antes de declarar el calculado, o escrita a mano, llega con
                        // la columna vacia: se resuelve al cargar para no dejar huecos en la tabla.
                        let filled: usize = rows.iter_mut().map(|row| entity.refresh_computed(row)).sum();
                        if filled > 0 {
                            seeded.push(index);
                        }
                    }
                    self.tables[index].rows = rows;
                }
                Err(error) => self.banner = Some((Tone::Danger, format!("{error}"))),
            }
        }
        self.store = Some(store);
        // En solo lectura no se guarda: lo resuelto vale para esta ventana y el archivo no se toca.
        if !self.read_only {
            for index in seeded {
                self.persist(index);
            }
        }
        if let Some(detail) = recovered {
            self.banner = Some((Tone::Info, detail));
        }
    }

    fn refresh_all(&mut self) {
        for index in 0..self.tables.len() {
            self.refresh(index);
        }
    }

    /// La entidad de la pantalla visible, si es una tabla.
    pub fn current_entity(&self) -> Option<usize> {
        match self.blueprint.screens.get(self.page) {
            Some(Screen::List(list)) => self.blueprint.entity_index(list.entity),
            _ => None,
        }
    }

    /// Recalcula la vista de una tabla: busqueda, orden y pagina.
    pub fn refresh(&mut self, entity: usize) {
        let Some(spec) = self.blueprint.entities.get(entity) else {
            return;
        };
        let query = fold(&self.tables[entity].search.text);
        let rows = &self.tables[entity].rows;
        let mut visible: Vec<usize> = (0..rows.len())
            .filter(|i| query.is_empty() || rows[*i].iter().any(|cell| fold(cell).contains(&query)))
            .collect();

        if let Some((column, dir)) = self.tables[entity].sort
            && let Some(field) = spec.fields.get(column)
        {
            visible.sort_by(|a, b| {
                let left = rows[*a].get(column).map(String::as_str).unwrap_or("");
                let right = rows[*b].get(column).map(String::as_str).unwrap_or("");
                dir.apply(compare(field.kind, left, right))
            });
        } else if let Some(key) = spec.order_by
            && let Some(column) = spec.index_of(key)
        {
            visible.sort_by(|a, b| {
                let left = rows[*a].get(column).map(String::as_str).unwrap_or("");
                let right = rows[*b].get(column).map(String::as_str).unwrap_or("");
                compare(spec.fields[column].kind, left, right)
            });
        }

        let size = spec.page_size;
        let pages = if size == 0 { 1 } else { visible.len().div_ceil(size).max(1) };
        if self.tables[entity].page >= pages {
            self.tables[entity].page = pages - 1;
        }
        self.tables[entity].visible = visible;
        if let Some(selected) = self.tables[entity].selected
            && selected >= self.tables[entity].rows.len()
        {
            self.tables[entity].selected = None;
        }
    }

    /// Guarda una tabla. Un fallo queda en el aviso y no pierde el archivo anterior.
    pub fn persist(&mut self, entity: usize) {
        let Some(store) = self.store.as_ref() else {
            return;
        };
        let Some(spec) = self.blueprint.entities.get(entity) else {
            return;
        };
        let keys = self.blueprint.keys_of(entity);
        if let Err(error) = store.save(spec.key, &keys, &self.tables[entity].rows) {
            self.banner = Some((Tone::Danger, format!("{error}")));
        }
    }

    /// Primera fila visible de la pagina actual. Con `page_size` 0, todas las filas son la pagina.
    pub fn page_start(&self) -> usize {
        match self.current_entity() {
            Some(entity) => self.tables[entity].page * self.blueprint.entities[entity].page_size,
            None => 0,
        }
    }

    /// Cuantas filas tiene la pagina actual.
    pub fn visible_page_len(&self) -> usize {
        let Some(entity) = self.current_entity() else {
            return 0;
        };
        let size = self.blueprint.entities[entity].page_size;
        let data = &self.tables[entity];
        if size == 0 {
            data.visible.len()
        } else {
            data.visible.len().saturating_sub(data.page * size).min(size)
        }
    }

    /// Cuantas paginas tiene la entidad con el filtro actual. `page_size` 0 es una sola.
    pub fn page_count(&self, entity: usize) -> usize {
        let size = self.blueprint.entities[entity].page_size;
        if size == 0 {
            1
        } else {
            self.tables[entity].visible.len().div_ceil(size).max(1)
        }
    }

    /// "1–100 de 234 · página 1 de 3". Con una sola pagina no se nombra la pagina.
    pub fn page_summary(&self, entity: usize) -> String {
        let data = &self.tables[entity];
        let total = data.visible.len();
        if total == 0 {
            return "Sin filas".to_owned();
        }
        let pages = self.page_count(entity);
        let size = self.blueprint.entities[entity].page_size;
        if pages == 1 {
            return format!("{total} filas");
        }
        let start = data.page * size + 1;
        let end = (data.page * size + size).min(total);
        format!("{start}–{end} de {total} · página {} de {pages}", data.page + 1)
    }

    /// "3 facturas" sin filtro, "2 de 3" cuando la busqueda deja menos.
    pub fn count_label(&self, entity: usize) -> String {
        let data = &self.tables[entity];
        let spec = &self.blueprint.entities[entity];
        let title = spec.title.to_lowercase();
        if data.search.text.trim().is_empty() {
            let noun = if data.rows.len() == 1 { spec.singular.to_lowercase() } else { title };
            format!("{} {noun}", data.rows.len())
        } else {
            format!("{} de {} · {title}", data.visible.len(), data.rows.len())
        }
    }

    pub fn has_next_page(&self, entity: usize) -> bool {
        let data = &self.tables[entity];
        let size = self.blueprint.entities[entity].page_size;
        size > 0 && (data.page + 1) * size < data.visible.len()
    }

    pub fn reset_selection(&mut self) {
        self.table.clear_selection();
        if let Some(entity) = self.current_entity() {
            self.tables[entity].selected = None;
        }
    }

    /// Cambia de pantalla y deja limpio el estado de la anterior: sin formulario abierto, sin
    /// confirmacion pendiente y con la tabla nueva. La seleccion no viaja entre pantallas.
    pub fn go_to(&mut self, page: usize) {
        if page == self.page || page >= self.blueprint.screens.len() {
            return;
        }
        self.page = page;
        self.notice.clear();
        self.form = None;
        self.delete_target = None;
        self.table = TableState::new().key("bp-table");
        for data in &mut self.tables {
            data.selected = None;
        }
    }

    pub fn start_new(&mut self, entity: usize) {
        if self.read_only {
            return;
        }
        let Some(spec) = self.blueprint.entities.get(entity) else {
            return;
        };
        let cells: Vec<String> = spec.fields.iter().map(|f| f.start()).collect();
        self.edits = cells.iter().map(TextEdit::new).collect();
        self.form = Some(FormState { entity, row: None, cells, errors: vec![None; spec.fields.len()], open_select: None });
    }

    pub fn start_edit(&mut self, entity: usize, row: usize) {
        if self.read_only {
            return;
        }
        let Some(spec) = self.blueprint.entities.get(entity) else {
            return;
        };
        let Some(values) = self.tables[entity].rows.get(row).cloned() else {
            return;
        };
        let cells: Vec<String> = spec
            .fields
            .iter()
            .enumerate()
            .map(|(i, field)| {
                let raw = values.get(i).cloned().unwrap_or_default();
                if field.kind == FieldType::Money {
                    crate::parse_money(&raw).map(crate::to_money).unwrap_or(raw)
                } else {
                    raw
                }
            })
            .collect();
        self.edits = cells.iter().map(TextEdit::new).collect();
        self.form = Some(FormState { entity, row: Some(row), cells, errors: vec![None; spec.fields.len()], open_select: None });
    }

    pub fn cancel_form(&mut self) {
        self.form = None;
    }

    /// Valida el formulario abierto. Devuelve true si se puede guardar.
    pub fn validate_form(&mut self) -> bool {
        let Some(form) = self.form.as_ref() else {
            return false;
        };
        let Some(spec) = self.blueprint.entities.get(form.entity) else {
            return false;
        };
        let entity = form.entity;
        let editing = form.row;
        let mut errors: Vec<Option<String>> = Vec::with_capacity(spec.fields.len());
        for (index, field) in spec.fields.iter().enumerate() {
            // Un campo calculado no se escribe: lo resuelve commit_form con lo que haya en el resto
            // del formulario. Validarlo como texto siempre daria "obligatorio".
            if matches!(field.kind, FieldType::Computed(_)) {
                errors.push(None);
                continue;
            }
            let raw = form.cells.get(index).cloned().unwrap_or_default();
            let value = field.normalize(&raw);
            let mut error = None;
            if field.required && value.as_deref().unwrap_or("").trim().is_empty() {
                error = Some(format!("{} es obligatorio.", field.label));
            } else if !raw.trim().is_empty() && value.is_none() {
                error = Some(format!("{} no tiene un valor válido.", field.label));
            }
            if error.is_none() {
                let normalized = value.clone().unwrap_or_default();
                for rule in &field.rules {
                    if !normalized.is_empty() && !rule.allows(&normalized) {
                        error = Some(rule.message().to_owned());
                        break;
                    }
                }
            }
            if error.is_none() && field.unique && !raw.trim().is_empty() {
                let normalized = value.clone().unwrap_or_default();
                let repeated = self.tables[entity]
                    .rows
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| Some(*i) != editing)
                    .any(|(_, row)| row.get(index).map(|cell| cell.trim()) == Some(normalized.as_str()));
                if repeated {
                    error = Some(format!("{} ya existe en otra fila.", field.label));
                }
            }
            errors.push(error);
        }
        let ok = errors.iter().all(Option::is_none);
        if let Some(form) = self.form.as_mut() {
            form.errors = errors;
        }
        ok
    }

    /// Guarda el formulario abierto. Devuelve true si se guardo.
    pub fn commit_form(&mut self) -> bool {
        if self.read_only {
            self.cancel_form();
            return false;
        }
        if !self.validate_form() {
            return false;
        }
        let Some(form) = self.form.take() else {
            return false;
        };
        let Some(spec) = self.blueprint.entities.get(form.entity) else {
            return false;
        };
        let mut cells: Vec<String> = spec
            .fields
            .iter()
            .enumerate()
            .map(|(i, field)| field.normalize(form.cells.get(i).map(String::as_str).unwrap_or("")).unwrap_or_default())
            .collect();
        // Los calculados se resuelven aca, con las celdas ya normalizadas: lo que se guarda es el
        // resultado, no una formula que el usuario pueda romper.
        if let Err(error) = spec.resolve_computed(&mut cells) {
            // Lo escrito no se pierde: el diálogo sigue abierto con el error a la vista.
            self.form = Some(form);
            self.banner = Some((Tone::Danger, error));
            return false;
        }
        match form.row {
            Some(row) if row < self.tables[form.entity].rows.len() => {
                self.tables[form.entity].rows[row] = cells;
                self.tables[form.entity].selected = Some(row);
                self.notice = spec.done("actualizado");
            }
            _ => {
                let row = self.tables[form.entity].rows.len();
                self.tables[form.entity].rows.push(cells);
                self.tables[form.entity].selected = Some(row);
                self.notice = spec.done("agregado");
            }
        }
        self.persist(form.entity);
        self.refresh(form.entity);
        true
    }

    /// Borra la fila elegida.
    pub fn delete_row(&mut self, entity: usize, row: usize) {
        if self.read_only || row >= self.tables[entity].rows.len() {
            return;
        }
        self.tables[entity].rows.remove(row);
        self.tables[entity].selected = None;
        self.delete_target = None;
        self.reset_selection();
        self.notice = self.blueprint.entities[entity].done("eliminado");
        self.persist(entity);
        self.refresh(entity);
    }

    /// Avanza la actualizacion en curso. Devuelve true mientras necesita repintar.
    pub fn advance_update(&mut self) -> bool {
        let Some(update) = self.update.as_mut() else {
            return false;
        };
        let stage = update.poll();
        let state = update.notice_state();
        let changed = self.update_stage.as_ref() != Some(&state);
        let polling = matches!(stage, UpdateStage::Checking | UpdateStage::Downloading);
        self.update_stage = Some(state);
        changed || polling
    }

    /// Arranca la busqueda de actualizacion declarada en los ajustes.
    pub fn check_update(&mut self) {
        let Some(url) = self.blueprint.screens.iter().find_map(|screen| match screen {
            Screen::Settings(settings) => settings.update,
            _ => None,
        }) else {
            self.notice = "Esta app no publica actualizaciones.".to_owned();
            return;
        };
        let Ok(exe) = std::env::current_exe() else {
            self.notice = "No se pudo ubicar el ejecutable.".to_owned();
            return;
        };
        let Some(dir) = exe.parent() else {
            self.notice = "No se pudo ubicar la carpeta de la app.".to_owned();
            return;
        };
        let name = exe.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.update = Some(Autoupdate::start(env!("CARGO_PKG_VERSION"), url, dir, &name));
        self.update_stage = Some(UpdateState::Checking);
    }

    /// Instala lo ya descargado. Con `kind=exe` son dos renombres y el proceso termina.
    pub fn install_update(&mut self) {
        let Some(update) = self.update.take() else {
            return;
        };
        match update.install(true) {
            // El exe nuevo ya esta en su lugar: este proceso tiene abierto el anterior.
            Ok(()) => std::process::exit(0),
            Err(error) => {
                self.update_stage = Some(UpdateState::Failed(error.to_string()));
            }
        }
    }

    /// La licencia declarada deja usar la app.
    pub fn license_ok(&self, status: &crate::LicenseStatus) -> bool {
        let _ = self;
        matches!(status.tone(), crate::LicenseTone::Ok)
    }

    /// La carpeta de datos, para exportar.
    pub fn store_dir(&self) -> Option<std::path::PathBuf> {
        self.store.as_ref().map(|s| s.dir().to_path_buf())
    }

    fn render(&self) -> El {
        // Una paleta manda sobre el estilo y el acento: trae su fondo, su tinta y su acento, y su
        // propio modo claro u oscuro. Forzar --dark sobre una paleta clara daria texto claro
        // sobre fondo claro, asi que no se intenta.
        let k = match self.palette {
            Some(palette) => palette.kit(),
            None => match self.blueprint.style {
                BlueprintStyle::Vercel => Kit::vercel(self.dark),
                BlueprintStyle::Modern => Kit::modern_with_accent(self.dark, self.blueprint.accent),
                BlueprintStyle::Win7 => Kit::win7_with_accent(self.dark, self.blueprint.accent),
            },
        };
        let mut layers: Vec<El> = Vec::new();

        let content = match self.blueprint.screens.get(self.page) {
            Some(Screen::List(list)) => match self.blueprint.entity_index(list.entity) {
                Some(entity) => list::view(self, entity, &k, &mut layers),
                None => text("La pantalla apunta a una entidad que no existe.")
                    .font(k.ty.ui)
                    .color(k.c.danger.fg)
                    .wrap(),
            },
            Some(Screen::Dashboard(dash)) => dashboard::view(self, dash, &k),
            Some(Screen::Settings(settings)) => settings::view(self, settings, &k),
            Some(Screen::Custom(custom)) => (custom.view)(self),
            None => text("Esta app no tiene pantallas.").font(k.ty.ui).color(k.c.text_muted),
        };

        let mut body = col().key("bp-content").grow(1.0).min_w(0.0).min_h(0.0).w_full();
        if let Some((tone, message)) = &self.banner {
            let color = match tone {
                Tone::Info => k.c.info,
                Tone::Danger => k.c.danger,
            };
            // En un kit cuyo rojo de peligro no contrasta como texto, el aviso va en tinta base
            // sobre el fondo tintado: el color queda en el fondo y en el borde, no en las letras.
            let ink = if k.invalid_text { color.fg } else { k.c.text_base };
            body = body.child(
                row()
                    .key("bp-banner")
                    .w_full()
                    .px(14.0)
                    .py(7.0)
                    .gap(8.0)
                    .center_y()
                    .role("alert")
                    .label(message.clone())
                    .fill(k.alpha(color.bg, 0.14))
                    .child(text(message.clone()).font(k.ty.ui_compact).color(ink).grow(1.0).wrap()),
            );
        }
        body = body.child(content.w_full().grow(1.0).min_h(0.0));

        let titlebar = WindowTitlebar::new(self.blueprint.title)
            .subtitle(self.blueprint.screen_title(self.page))
            .badge(format!("v{}", env!("CARGO_PKG_VERSION")))
            .build_for::<AppState>(&k);

        let status = StatusBar::new()
            .left(self.notice.clone())
            .badge(if self.read_only { "Solo lectura" } else { "Local" }, if self.read_only { k.c.warning } else { k.c.success })
            .right(format!("{} pantallas", self.blueprint.screens.len()))
            .build(&k)
            .key("bp-status");

        let base = col()
            .key("bp-root")
            .w_full()
            .h_full()
            .fill(k.c.page)
            .child(titlebar)
            .child(row().key("bp-body").w_full().grow(1.0).min_h(0.0).child(col().key("bp-sidebar-wrap").w(216.0).shrink().h_full().child(self.sidebar(&k))).child(body))
            .child(status);

        if let Some(form) = self.form.as_ref() {
            list::form_dialog(self, form, &k, &mut layers);
        }
        root(base, layers)
    }

    fn sidebar(&self, k: &Kit) -> El {
        let mut bar = Sidebar::new()
            .label("Navegación")
            .header(SidebarHeader::new(self.blueprint.title).build(k));
        for (index, screen) in self.blueprint.screens.iter().enumerate() {
            let mut item = SidebarRow::new(self.blueprint.screen_title(index))
                .selected(index == self.page)
                .on_select(move |s: &mut AppState, _: &mut Tx| s.go_to(index));
            if let Some(icon) = screen.icon() {
                item = item.icon(icon);
            }
            bar = bar.child(item.build(k).key(format!("bp-nav-{}", screen.key())));
        }
        bar.build(k).fill(k.c.layer_01)
    }
}

/// Un texto comparable: minusculas y sin acentos, para buscar como una persona escribe.
pub fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        let lower = c.to_lowercase().next().unwrap_or(c);
        out.push(match lower {
            'á' | 'à' | 'ä' | 'â' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            other => other,
        });
    }
    out
}

/// Compara dos celdas segun el tipo del campo: los importes por valor, las fechas por dia.
fn compare(kind: FieldType, left: &str, right: &str) -> std::cmp::Ordering {
    match kind {
        FieldType::Money | FieldType::Computed(_) => {
            let a = crate::parse_money(left).unwrap_or(0);
            let b = crate::parse_money(right).unwrap_or(0);
            a.cmp(&b)
        }
        FieldType::Number => {
            let a = left.parse::<f64>().unwrap_or(0.0);
            let b = right.parse::<f64>().unwrap_or(0.0);
            a.partial_cmp(&b).unwrap_or(std::cmp::Ordering::Equal)
        }
        _ => fold(left).cmp(&fold(right)),
    }
}

