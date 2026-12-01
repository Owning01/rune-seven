//! Preset 'crm': gestion de clientes y embudo de ventas para una pyme.
//!
//! Una sola pantalla de 1024x768 que sigue siendo legible en 800x600: KPIs del embudo,
//! busqueda con filtro por etapa, tabla ordenable de contactos y un panel de detalle con
//! campos editables, etapa y notas con fecha.
//!
//! - Arriba: WindowTitlebar con el toggle de tema, tres StatCard (contactos, pipeline
//!   abierto y ganado) y la barra de herramientas con la busqueda, el alta y el filtro.
//! - Centro: Table de contactos (etapa como Badge) ordenable por nombre y por monto.
//! - Derecha: detalle del contacto seleccionado con Select de etapa, lista de notas y un
//!   campo que guarda con Enter.
//! - Abajo: StatusBar con el filtro activo, el total filtrado y el ultimo aviso.
//!
//! Teclado: Ctrl+F enfoca la busqueda, las flechas mueven la fila, Enter abre el detalle,
//! Esc cierra el detalle o limpia la busqueda, Ctrl+N crea un contacto y Ctrl+D cambia el
//! tema.
//!
//! Persistencia: %APPDATA%\CRM Pyme\datos.cfg en lineas propias separadas por U+0001,
//! escritura atomica (.tmp + rename) y arranque con datos de ejemplo si el archivo no
//! parsea. Sin crates nuevas ni unwrap() en el codigo de la app.

use std::borrow::Cow;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rune::{
    Align, App, AppSpec, Cx, El, Key, KeyEvent, PerfProfile, ScrollSpec, TextEdit, Tx,
    WindowOptions, col, el, row, text,
};
use rune_kit::{
    Badge, BadgeTone, Button, ButtonVariant, Cell, ControlSize, Kit, SegmentedControl, Select,
    StatCard, StatusBar, Table, TableColumn, TableState, TextInput, Win7Accent, WindowTitlebar,
    fmt_currency, root,
};

/// Tamano de la ventana. El layout se prueba tambien a 800x600.
const WINDOW: (f32, f32) = (1024.0, 768.0);
/// Ancho del panel de detalle: deja la tabla legible a 800 de ancho.
const DETAIL_WIDTH: f32 = 310.0;

/// Acento del kit: cobalt, emerald, amber, crimson, slate, violet o teal.
/// Cambiar el valor cambia el acento de toda la app.
const ACCENT: Win7Accent = Win7Accent::Cobalt;

/// Carpeta y archivo de datos dentro de %APPDATA%.
const APP_NAME: &str = "CRM Pyme";
const DATA_FILE: &str = "datos.cfg";

/// Primera linea del archivo. Cualquier otra cosa se considera un archivo corrupto.
const FORMAT_HEADER: &str = "crm 1";
/// Separador de campos: U+0001 no aparece en nombres, telefonos, emails ni notas.
const SEP: char = '\u{1}';

// ---------------------------------------------------------------------------
// Modelo
// ---------------------------------------------------------------------------

/// Etapa del embudo. El orden es el del flujo comercial.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Stage {
    #[default]
    Nuevo,
    Contactado,
    Propuesta,
    Ganado,
    Perdido,
}

const STAGE_LABELS: [&str; 5] = ["Nuevo", "Contactado", "Propuesta", "Ganado", "Perdido"];

impl Stage {
    const ALL: [Stage; 5] = [
        Stage::Nuevo,
        Stage::Contactado,
        Stage::Propuesta,
        Stage::Ganado,
        Stage::Perdido,
    ];

    fn label(self) -> &'static str {
        STAGE_LABELS[self.index()]
    }

    fn parse(value: &str) -> Option<Stage> {
        Stage::ALL.iter().copied().find(|stage| stage.label().eq_ignore_ascii_case(value))
    }

    /// Indice dentro de ALL (0..4).
    fn index(self) -> usize {
        match self {
            Stage::Nuevo => 0,
            Stage::Contactado => 1,
            Stage::Propuesta => 2,
            Stage::Ganado => 3,
            Stage::Perdido => 4,
        }
    }

    /// Color del Badge en la tabla.
    fn tone(self) -> BadgeTone {
        match self {
            Stage::Nuevo => BadgeTone::Neutral,
            Stage::Contactado => BadgeTone::Accent,
            Stage::Propuesta => BadgeTone::Warning,
            Stage::Ganado => BadgeTone::Success,
            Stage::Perdido => BadgeTone::Danger,
        }
    }

    /// Nuevo + Contactado + Propuesta forman el pipeline abierto.
    fn is_open(self) -> bool {
        matches!(self, Stage::Nuevo | Stage::Contactado | Stage::Propuesta)
    }
}

/// Una nota de actividad, con fecha AAAA-MM-DD.
#[derive(Clone)]
struct Note {
    date: String,
    text: String,
}

/// Un contacto del CRM con sus notas en orden cronologico.
#[derive(Clone)]
struct Contact {
    id: u32,
    name: String,
    company: String,
    phone: String,
    email: String,
    stage: Stage,
    amount: u32,
    notes: Vec<Note>,
}

impl Contact {
    fn new(
        id: u32,
        name: &str,
        company: &str,
        phone: &str,
        email: &str,
        stage: Stage,
        amount: u32,
        notes: &[(&str, &str)],
    ) -> Contact {
        Contact {
            id,
            name: name.to_owned(),
            company: company.to_owned(),
            phone: phone.to_owned(),
            email: email.to_owned(),
            stage,
            amount,
            notes: notes
                .iter()
                .map(|(date, text)| Note { date: (*date).to_owned(), text: (*text).to_owned() })
                .collect(),
        }
    }

    fn display_name(&self) -> &str {
        if self.name.trim().is_empty() { "Sin nombre" } else { self.name.as_str() }
    }

    fn last_note(&self) -> Option<&Note> {
        self.notes.last()
    }
}

/// Datos de ejemplo: ocho contactos repartidos por las cinco etapas, con notas.
fn sample_contacts() -> Vec<Contact> {
    vec![
        Contact::new(
            1,
            "Ana Pérez",
            "Andes Logística",
            "+54 11 5555-0101",
            "ana.perez@andeslog.com.ar",
            Stage::Propuesta,
            12_500,
            &[
                ("2026-11-18", "Envió el requerimiento de flota"),
                ("2026-11-24", "Propuesta enviada; espera aprobación"),
            ],
        ),
        Contact::new(
            2,
            "Bruno Gómez",
            "Estudio Norte",
            "+54 11 5555-0102",
            "bruno@estudionorte.com.ar",
            Stage::Nuevo,
            4_200,
            &[("2026-11-27", "Llamada inicial de presentación")],
        ),
        Contact::new(
            3,
            "Carla Ibáñez",
            "Panadería La Espiga",
            "+54 11 5555-0103",
            "carla@laespiga.com.ar",
            Stage::Contactado,
            2_800,
            &[("2026-11-22", "Visita al local; pide muestras")],
        ),
        Contact::new(
            4,
            "Diego Sosa",
            "Metalúrgica Sosa",
            "+54 11 5555-0104",
            "diego@metalurgicasosa.com.ar",
            Stage::Ganado,
            18_000,
            &[("2026-10-30", "Contrato firmado"), ("2026-11-12", "Primer pago acreditado")],
        ),
        Contact::new(
            5,
            "Elena Ríos",
            "Clínica San Lucas",
            "+54 11 5555-0105",
            "elena.rios@sanlucas.com.ar",
            Stage::Perdido,
            9_600,
            &[("2026-11-05", "Eligió otro proveedor por precio")],
        ),
        Contact::new(
            6,
            "Facundo Vidal",
            "Vidal e Hijos",
            "+54 11 5555-0106",
            "fvidal@vidalehijos.com.ar",
            Stage::Contactado,
            7_300,
            &[("2026-11-26", "Demo agendada para el lunes")],
        ),
        Contact::new(
            7,
            "Gabriela Núñez",
            "Cooperativa Sur",
            "+54 11 5555-0107",
            "gabriela@coopsur.coop",
            Stage::Propuesta,
            15_400,
            &[("2026-11-20", "Revisión de precios con el consejo")],
        ),
        Contact::new(
            8,
            "Hugo Ferreyra",
            "Taller Ferreyra",
            "+54 11 5555-0108",
            "hugo@tallerferreyra.com.ar",
            Stage::Nuevo,
            3_100,
            &[],
        ),
    ]
}

// ---------------------------------------------------------------------------
// Estado
// ---------------------------------------------------------------------------

struct State {
    dark: bool,
    /// Busqueda libre por nombre, empresa o email.
    query: TextEdit,
    /// Borrador de nota; Enter la guarda.
    note_draft: TextEdit,
    /// Buffers del panel de detalle, sincronizados al cambiar de contacto.
    edit_name: TextEdit,
    edit_company: TextEdit,
    edit_phone: TextEdit,
    edit_email: TextEdit,
    edit_amount: TextEdit,
    /// None: todas las etapas.
    stage_filter: Option<Stage>,
    /// El listbox de etapa del detalle esta abierto.
    stage_open: bool,
    contacts: Vec<Contact>,
    /// Indices de contacts que pasan busqueda + filtro, en el orden de la tabla.
    visible: Vec<usize>,
    table: TableState,
    selected: Option<u32>,
    /// Contacto cuyos campos ya estan en los buffers del detalle.
    synced: Option<u32>,
    detail_open: bool,
    next_id: u32,
    /// Sube con cada cambio que la vista o el filtro deben volver a leer.
    revision: u64,
    last_revision: u64,
    last_query: String,
    last_stage: Option<Stage>,
    /// Hay cambios sin escribir en disco.
    dirty: bool,
    save_error: Option<String>,
    notice: String,
    data_path: PathBuf,
}

impl Default for State {
    fn default() -> Self {
        State::load(default_data_path())
    }
}

impl State {
    /// Estado con los datos de ejemplo y un archivo de datos propio (tests y arranque limpio).
    fn sample(data_path: PathBuf) -> State {
        let contacts = sample_contacts();
        let next_id = contacts.iter().map(|c| c.id).max().unwrap_or(0).saturating_add(1);
        let mut state = State {
            dark: false,
            query: TextEdit::new(""),
            note_draft: TextEdit::new(""),
            edit_name: TextEdit::new(""),
            edit_company: TextEdit::new(""),
            edit_phone: TextEdit::new(""),
            edit_email: TextEdit::new(""),
            edit_amount: TextEdit::new(""),
            stage_filter: None,
            stage_open: false,
            contacts,
            visible: Vec::new(),
            table: TableState::new().key("contacts"),
            selected: None,
            synced: None,
            detail_open: true,
            next_id,
            revision: 0,
            last_revision: 0,
            last_query: String::new(),
            last_stage: None,
            dirty: false,
            save_error: None,
            notice: "Datos de ejemplo".to_owned(),
            data_path,
        };
        state.refresh();
        state.selected = state.contacts.first().map(|contact| contact.id);
        state.detail_open = state.selected.is_some();
        state.sync_detail();
        state
    }

    /// Carga el archivo. Si no existe, arranca con los ejemplos. Si no parsea, aparta el
    /// archivo a datos.cfg.corrupto, arranca con los ejemplos y lo avisa.
    fn load(data_path: PathBuf) -> State {
        let mut state = State::sample(data_path.clone());
        match read_db(&data_path) {
            Loaded::Missing => {
                state.notice = "Datos de ejemplo · se guardan al editar".to_owned();
            }
            Loaded::Corrupt => {
                quarantine(&data_path);
                state.notice = "Archivo corrupto: se cargaron los datos de ejemplo".to_owned();
            }
            Loaded::Ok(contacts) => {
                state.next_id = contacts.iter().map(|c| c.id).max().unwrap_or(0).saturating_add(1);
                state.contacts = contacts;
                state.revision = state.revision.wrapping_add(1);
                state.synced = None;
                state.selected = None;
                state.refresh();
                state.selected = state.contacts.first().map(|contact| contact.id);
                state.detail_open = state.selected.is_some();
                state.sync_detail();
                state.notice = if state.contacts.is_empty() {
                    "Sin contactos · Ctrl+N crea el primero".to_owned()
                } else {
                    format!("{} contactos cargados", state.contacts.len())
                };
            }
        }
        state
    }

    /// Recalcula la lista visible: busqueda sin acentos, filtro de etapa y orden de la tabla.
    fn refresh(&mut self) {
        let query = normalize(&self.query.text);
        let filter = self.stage_filter;
        let order = self.table.sort().map(|(column, direction)| (column.to_owned(), direction));

        self.visible.clear();
        for (index, contact) in self.contacts.iter().enumerate() {
            if let Some(stage) = filter
                && contact.stage != stage
            {
                continue;
            }
            if !query.is_empty() {
                let haystack = format!(
                    "{} {} {}",
                    normalize(&contact.name),
                    normalize(&contact.company),
                    normalize(&contact.email)
                );
                if !haystack.contains(&query) {
                    continue;
                }
            }
            self.visible.push(index);
        }

        if let Some((column, direction)) = order {
            let contacts = &self.contacts;
            self.visible.sort_by(|&left, &right| {
                let (a, b) = match (contacts.get(left), contacts.get(right)) {
                    (Some(a), Some(b)) => (a, b),
                    _ => return std::cmp::Ordering::Equal,
                };
                let ordering = match column.as_str() {
                    "amount" => a.amount.cmp(&b.amount),
                    _ => normalize(&a.name).cmp(&normalize(&b.name)),
                };
                direction.apply(ordering).then_with(|| a.id.cmp(&b.id))
            });
        }

        self.last_query.clone_from(&self.query.text);
        self.last_stage = filter;
        self.last_revision = self.revision;
    }

    /// Copia el contacto seleccionado a los buffers del detalle cuando cambia la seleccion.
    fn sync_detail(&mut self) {
        if self.synced == self.selected {
            return;
        }
        let snapshot = self
            .selected
            .and_then(|id| self.contacts.iter().find(|contact| contact.id == id))
            .map(|contact| {
                (
                    contact.name.clone(),
                    contact.company.clone(),
                    contact.phone.clone(),
                    contact.email.clone(),
                    contact.amount.to_string(),
                )
            });
        match snapshot {
            Some((name, company, phone, email, amount)) => {
                self.edit_name.replace_text(name);
                self.edit_company.replace_text(company);
                self.edit_phone.replace_text(phone);
                self.edit_email.replace_text(email);
                self.edit_amount.replace_text(amount);
            }
            None => {
                self.edit_name.clear();
                self.edit_company.clear();
                self.edit_phone.clear();
                self.edit_email.clear();
                self.edit_amount.clear();
            }
        }
        self.note_draft.clear();
        self.synced = self.selected;
    }

    /// Selecciona un contacto y mueve el cursor de la tabla.
    fn select(&mut self, id: u32) {
        if self.selected != Some(id) {
            self.selected = Some(id);
            self.synced = None;
            self.sync_detail();
        }
        self.table.select(row_key(id));
    }

    /// Selecciona desde el id de una fila de la tabla (c7).
    fn select_by_row(&mut self, row: &str) {
        if let Some(id) = row.strip_prefix('c').and_then(|digits| digits.parse::<u32>().ok()) {
            self.select(id);
        }
    }

    /// Mueve la fila seleccionada. Devuelve false solo si no hay filas.
    fn move_selection(&mut self, delta: i32, tx: &mut Tx) -> bool {
        let len = self.visible.len();
        if len == 0 {
            return false;
        }
        let current = self.selected.and_then(|id| {
            self.visible
                .iter()
                .position(|&index| self.contacts.get(index).is_some_and(|c| c.id == id))
        });
        let target = match current {
            Some(position) => (position as i32 + delta).clamp(0, len as i32 - 1) as usize,
            None => {
                if delta >= 0 {
                    0
                } else {
                    len - 1
                }
            }
        };
        let Some(&index) = self.visible.get(target) else { return false };
        let Some(contact) = self.contacts.get(index) else { return false };
        let id = contact.id;
        self.select(id);
        tx.scroll_into_view_in("contacts", row_key(id));
        true
    }

    /// Ctrl+N: contacto vacio, con el detalle abierto y el nombre enfocado.
    fn new_contact(&mut self) {
        let id = self.next_id.max(1);
        self.next_id = id.saturating_add(1);
        self.contacts.push(Contact {
            id,
            name: String::new(),
            company: String::new(),
            phone: String::new(),
            email: String::new(),
            stage: Stage::Nuevo,
            amount: 0,
            notes: Vec::new(),
        });
        self.query.replace_text("");
        self.stage_filter = None;
        self.stage_open = false;
        self.revision = self.revision.wrapping_add(1);
        self.dirty = true;
        self.refresh();
        self.select(id);
        self.detail_open = true;
        self.edit_name.focused = true;
        self.notice = "Contacto nuevo · escribí el nombre".to_owned();
    }

    /// Abre el detalle; si no habia seleccion, elige la primera fila visible.
    fn open_detail(&mut self) {
        if self.selected.is_none() {
            if let Some(&index) = self.visible.first() {
                if let Some(contact) = self.contacts.get(index) {
                    let id = contact.id;
                    self.select(id);
                }
            }
        }
        if self.selected.is_some() {
            self.detail_open = true;
        }
    }

    fn close_detail(&mut self) {
        if self.detail_open {
            self.detail_open = false;
            self.stage_open = false;
            self.synced = None;
            self.notice = "Detalle cerrado".to_owned();
        }
    }

    /// Agrega una nota al contacto seleccionado con la fecha de hoy.
    fn add_note(&mut self, text: &str) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        let Some(id) = self.selected else {
            self.notice = "Elegí un contacto antes de anotar".to_owned();
            return;
        };
        let Some(contact) = self.contacts.iter_mut().find(|contact| contact.id == id) else {
            return;
        };
        contact.notes.push(Note { date: today_iso(), text: text.to_owned() });
        let label = contact.display_name().to_owned();
        self.revision = self.revision.wrapping_add(1);
        self.dirty = true;
        self.notice = format!("Nota guardada en {label}");
    }

    /// Vuelca los buffers del detalle al contacto seleccionado.
    fn commit_detail(&mut self) {
        let Some(id) = self.selected else { return };
        let name = self.edit_name.text.trim().to_owned();
        let company = self.edit_company.text.trim().to_owned();
        let phone = self.edit_phone.text.trim().to_owned();
        let email = self.edit_email.text.trim().to_owned();
        let amount = parse_amount(&self.edit_amount.text);
        let Some(contact) = self.contacts.iter_mut().find(|contact| contact.id == id) else {
            return;
        };
        if contact.name == name
            && contact.company == company
            && contact.phone == phone
            && contact.email == email
            && contact.amount == amount
        {
            return;
        }
        contact.name = name;
        contact.company = company;
        contact.phone = phone;
        contact.email = email;
        contact.amount = amount;
        self.revision = self.revision.wrapping_add(1);
        self.dirty = true;
    }

    fn set_stage(&mut self, stage: Stage) {
        let Some(id) = self.selected else { return };
        let Some(contact) = self.contacts.iter_mut().find(|contact| contact.id == id) else {
            return;
        };
        if contact.stage == stage {
            return;
        }
        contact.stage = stage;
        self.revision = self.revision.wrapping_add(1);
        self.dirty = true;
        self.refresh();
        self.notice = format!("Etapa: {}", stage.label());
    }

    fn set_filter(&mut self, filter: Option<Stage>) {
        self.stage_filter = filter;
        self.refresh();
        self.notice = match filter {
            Some(stage) => format!("Filtro: {}", stage.label()),
            None => "Filtro: todas las etapas".to_owned(),
        };
    }

    fn clear_search(&mut self) -> bool {
        if self.query.text.is_empty() {
            return false;
        }
        self.query.replace_text("");
        self.refresh();
        self.notice = "Búsqueda limpia".to_owned();
        true
    }

    fn toggle_theme(&mut self) {
        self.dark = !self.dark;
        self.notice = if self.dark { "Tema oscuro".to_owned() } else { "Tema claro".to_owned() };
    }

    /// (monto, cantidad) del pipeline abierto.
    fn open_pipeline(&self) -> (u32, usize) {
        self.contacts
            .iter()
            .filter(|contact| contact.stage.is_open())
            .fold((0, 0), |(sum, count), contact| (sum + contact.amount, count + 1))
    }

    /// (monto, cantidad) de los contactos ganados.
    fn won(&self) -> (u32, usize) {
        self.contacts
            .iter()
            .filter(|contact| contact.stage == Stage::Ganado)
            .fold((0, 0), |(sum, count), contact| (sum + contact.amount, count + 1))
    }

    /// Escribe el archivo de forma atomica: .tmp, sync_all y rename encima del anterior.
    fn save(&self) -> std::io::Result<()> {
        if let Some(dir) = self.data_path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
            fs::create_dir_all(dir)?;
        }
        let mut tmp = self.data_path.as_os_str().to_owned();
        tmp.push(".tmp");
        let tmp = PathBuf::from(tmp);
        {
            let mut file = fs::File::create(&tmp)?;
            file.write_all(encode(&self.contacts).as_bytes())?;
            file.sync_all()?;
        }
        if let Err(error) = fs::rename(&tmp, &self.data_path) {
            let _ = fs::remove_file(&tmp);
            return Err(error);
        }
        Ok(())
    }
}

fn row_key(id: u32) -> String {
    format!("c{id}")
}

// ---------------------------------------------------------------------------
// Persistencia: formato de lineas propio
// ---------------------------------------------------------------------------

enum Loaded {
    Missing,
    Corrupt,
    Ok(Vec<Contact>),
}

fn default_data_path() -> PathBuf {
    match std::env::var_os("APPDATA") {
        Some(base) if !base.is_empty() => PathBuf::from(base).join(APP_NAME).join(DATA_FILE),
        _ => PathBuf::from(DATA_FILE),
    }
}

fn read_db(path: &Path) -> Loaded {
    match fs::read_to_string(path) {
        Ok(text) => match decode(&text) {
            Some(contacts) => Loaded::Ok(contacts),
            None => Loaded::Corrupt,
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Loaded::Missing,
        Err(_) => Loaded::Corrupt,
    }
}

/// Un campo nunca puede romper el formato: se limpian el separador y los saltos de linea.
fn sanitize(value: &str) -> String {
    value
        .chars()
        .map(|ch| if ch == SEP || ch == '\n' || ch == '\r' { ' ' } else { ch })
        .collect()
}

fn encode(contacts: &[Contact]) -> String {
    let mut out = String::from(FORMAT_HEADER);
    out.push('\n');
    for contact in contacts {
        out.push('C');
        for field in [
            contact.id.to_string(),
            sanitize(&contact.name),
            sanitize(&contact.company),
            sanitize(&contact.phone),
            sanitize(&contact.email),
            contact.stage.label().to_owned(),
            contact.amount.to_string(),
        ] {
            out.push(SEP);
            out.push_str(&field);
        }
        out.push('\n');
        for note in &contact.notes {
            out.push('N');
            for field in [contact.id.to_string(), sanitize(&note.date), sanitize(&note.text)] {
                out.push(SEP);
                out.push_str(&field);
            }
            out.push('\n');
        }
    }
    out
}

fn decode(text: &str) -> Option<Vec<Contact>> {
    let mut lines = text.lines();
    if lines.next()?.trim() != FORMAT_HEADER {
        return None;
    }
    let mut contacts: Vec<Contact> = Vec::new();
    for line in lines {
        if line.trim().is_empty() {
            continue;
        }
        let mut fields = line.split(SEP);
        match fields.next()? {
            "C" => {
                let id: u32 = fields.next()?.parse().ok()?;
                let name = fields.next()?.to_owned();
                let company = fields.next()?.to_owned();
                let phone = fields.next()?.to_owned();
                let email = fields.next()?.to_owned();
                let stage = Stage::parse(fields.next()?)?;
                let amount: u32 = fields.next()?.parse().ok()?;
                if fields.next().is_some() || id == 0 {
                    return None;
                }
                if contacts.iter().any(|contact| contact.id == id) {
                    return None;
                }
                contacts.push(Contact {
                    id,
                    name,
                    company,
                    phone,
                    email,
                    stage,
                    amount,
                    notes: Vec::new(),
                });
            }
            "N" => {
                let id: u32 = fields.next()?.parse().ok()?;
                let date = fields.next()?.to_owned();
                let body = fields.next()?.to_owned();
                if fields.next().is_some() || !valid_date(&date) {
                    return None;
                }
                let contact = contacts.iter_mut().find(|contact| contact.id == id)?;
                contact.notes.push(Note { date, text: body });
            }
            _ => return None,
        }
    }
    Some(contacts)
}

/// Fecha AAAA-MM-DD: 10 caracteres y digitos donde corresponde.
fn valid_date(date: &str) -> bool {
    let bytes = date.as_bytes();
    bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit())
}

/// Aparta el archivo ilegible para no perderlo si el usuario lo quiere recuperar.
fn quarantine(path: &Path) {
    let mut backup = path.as_os_str().to_owned();
    backup.push(".corrupto");
    let _ = fs::rename(path, PathBuf::from(backup));
}

// ---------------------------------------------------------------------------
// Texto, importes y fechas
// ---------------------------------------------------------------------------

/// Minusculas y sin acentos: la busqueda ignora tildes y mayusculas.
fn normalize(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        let folded = match ch {
            'Á' | 'á' | 'À' | 'à' | 'Ä' | 'ä' | 'Â' | 'â' | 'Ã' | 'ã' => 'a',
            'É' | 'é' | 'È' | 'è' | 'Ë' | 'ë' | 'Ê' | 'ê' => 'e',
            'Í' | 'í' | 'Ì' | 'ì' | 'Ï' | 'ï' | 'Î' | 'î' => 'i',
            'Ó' | 'ó' | 'Ò' | 'ò' | 'Ö' | 'ö' | 'Ô' | 'ô' | 'Õ' | 'õ' => 'o',
            'Ú' | 'ú' | 'Ù' | 'ù' | 'Ü' | 'ü' | 'Û' | 'û' => 'u',
            'Ñ' | 'ñ' => 'n',
            'Ç' | 'ç' => 'c',
            other => other,
        };
        for lower in folded.to_lowercase() {
            out.push(lower);
        }
    }
    out
}

/// "1 cliente" / "3 clientes" sin repetir la logica en cada subtitulo.
fn plural(count: usize, one: &str, many: &str) -> String {
    if count == 1 { format!("{count} {one}") } else { format!("{count} {many}") }
}

/// Importe sin centavos con el formateador del kit: 12500 -> "$ 12.500".
fn money(value: u32) -> String {
    fmt_currency(f64::from(value), "$", 0)
}

/// Toma los digitos de lo escrito ($12.500 -> 12500) y corta en 9 para no desbordar.
fn parse_amount(text: &str) -> u32 {
    let digits: String = text.chars().filter(|ch| ch.is_ascii_digit()).take(9).collect();
    digits.parse().unwrap_or(0)
}

/// Fecha de hoy en UTC, AAAA-MM-DD.
fn today_iso() -> String {
    let seconds = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let (year, month, day) = civil_from_days((seconds / 86_400) as i64);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Dias desde 1970-01-01 a fecha civil (algoritmo de Howard Hinnant).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let shifted = days + 719_468;
    let era = if shifted >= 0 { shifted } else { shifted - 146_096 } / 146_097;
    let day_of_era = (shifted - era * 146_097) as u64;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era as i64 + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_pivot = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_pivot + 2) / 5 + 1) as u32;
    let month = if month_pivot < 10 { month_pivot + 3 } else { month_pivot - 9 } as u32;
    (year + if month <= 2 { 1 } else { 0 }, month, day)
}

// ---------------------------------------------------------------------------
// Vista
// ---------------------------------------------------------------------------

/// Kit::modern con el acento de ACCENT: hue y chroma del esquema, luminosidad OKLCH
/// calibrada a WCAG AA por modo.
fn kit(dark: bool) -> Kit {
    Kit::modern_with_accent(dark, ACCENT)
}

fn table_state(state: &State) -> &TableState {
    &state.table
}

fn table_state_mut(state: &mut State) -> &mut TableState {
    &mut state.table
}

fn row_count(state: &State) -> usize {
    state.visible.len()
}

fn row_id(state: &State, index: usize) -> Cow<'_, str> {
    match state.visible.get(index).and_then(|&i| state.contacts.get(i)) {
        Some(contact) => Cow::Owned(row_key(contact.id)),
        None => Cow::Borrowed("c0"),
    }
}

/// Etiqueta visible encima de un campo del detalle.
fn labeled(label: &str, input: El, k: &Kit) -> El {
    col()
        .gap(2.0)
        .w_full()
        .min_w(0.0)
        .child(text(label.to_owned()).font(k.ty.scale().caption).color(k.c.text_muted))
        .child(input)
}

/// Panel derecho: campos editables, etapa y notas del contacto seleccionado.
fn detail_panel(state: &State, k: &Kit, layers: &mut Vec<El>) -> El {
    let c = &k.c;
    let mut panel = col()
        .key("detail")
        .w(DETAIL_WIDTH)
        .h_full()
        .padding(12.0)
        .gap(8.0)
        .fill(c.bg_base)
        .border(1.0, c.border_base)
        .radius(k.radius.md);

    let close = Button::new("Cerrar")
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Mini)
        .on_press(|state: &mut State| state.close_detail())
        .build(k)
        .key("detail-close");
    panel = panel.child(
        row()
            .key("detail-head")
            .w_full()
            .center_y()
            .gap(6.0)
            .child(text("Detalle").font(k.ty.scale().label_strong).color(c.text_base).grow(1.0))
            .child(close),
    );

    let Some(contact) = state.selected.and_then(|id| state.contacts.iter().find(|c| c.id == id))
    else {
        return panel.child(
            col()
                .key("detail-empty")
                .grow(1.0)
                .center()
                .gap(4.0)
                .child(
                    text("Sin contacto seleccionado")
                        .font(k.ty.scale().body_strong)
                        .color(c.text_muted)
                        .align(Align::Center),
                )
                .child(
                    text("Elegí una fila o presioná Enter")
                        .font(k.ty.scale().caption)
                        .color(c.text_faint)
                        .align(Align::Center),
                ),
        );
    };

    let name = TextInput::new(&state.edit_name)
        .placeholder("Nombre y apellido")
        .label("Nombre")
        .width(None)
        .height(24.0)
        .on_edit(|state: &mut State| &mut state.edit_name)
        .on_change(|state: &mut State, _: &mut Tx| state.commit_detail())
        .build(k)
        .key("field-name");
    let company = TextInput::new(&state.edit_company)
        .placeholder("Empresa")
        .label("Empresa")
        .width(None)
        .height(24.0)
        .on_edit(|state: &mut State| &mut state.edit_company)
        .on_change(|state: &mut State, _: &mut Tx| state.commit_detail())
        .build(k)
        .key("field-company");
    let phone = TextInput::new(&state.edit_phone)
        .placeholder("+54 11 5555-0000")
        .label("Teléfono")
        .width(None)
        .height(24.0)
        .on_edit(|state: &mut State| &mut state.edit_phone)
        .on_change(|state: &mut State, _: &mut Tx| state.commit_detail())
        .build(k)
        .key("field-phone");
    let email = TextInput::new(&state.edit_email)
        .placeholder("nombre@empresa.com")
        .label("Email")
        .width(None)
        .height(24.0)
        .on_edit(|state: &mut State| &mut state.edit_email)
        .on_change(|state: &mut State, _: &mut Tx| state.commit_detail())
        .build(k)
        .key("field-email");
    let amount = TextInput::new(&state.edit_amount)
        .placeholder("0")
        .label("Monto estimado")
        .width(None)
        .height(24.0)
        .on_edit(|state: &mut State| &mut state.edit_amount)
        .on_change(|state: &mut State, _: &mut Tx| state.commit_detail())
        .build(k)
        .key("field-amount");

    let stage = Select::new("stage", &STAGE_LABELS)
        .label("Etapa")
        .current(Some(contact.stage.label()))
        .open(state.stage_open)
        .on_toggle(|state: &mut State| state.stage_open = !state.stage_open)
        .on_close(|state: &mut State| state.stage_open = false)
        .on_choose(|state: &mut State, value: &str, _: &mut Tx| {
            if let Some(stage) = Stage::parse(value) {
                state.set_stage(stage);
            }
            state.stage_open = false;
        })
        .build(k, layers);

    let mut notes = col().key("notes").w_full().gap(4.0);
    for (index, note) in contact.notes.iter().enumerate().rev() {
        notes = notes.child(
            row()
                .key(format!("note-{index}"))
                .w_full()
                .gap(6.0)
                .center_y()
                .child(text(note.date.clone()).font(k.ty.scale().mono_small).color(c.text_faint))
                .child(
                    text(note.text.clone())
                        .font(k.ty.scale().caption)
                        .color(c.text_base)
                        .grow(1.0)
                        .truncate(),
                ),
        );
    }
    if contact.notes.is_empty() {
        notes = notes.child(
            text("Sin notas todavía")
                .font(k.ty.scale().caption)
                .color(c.text_faint),
        );
    }
    let notes_scroll = col()
        .key("notes-scroll")
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(notes);

    let draft = TextInput::new(&state.note_draft)
        .placeholder("Nueva nota · Enter para guardar")
        .label("Nueva nota")
        .width(None)
        .height(26.0)
        .on_edit(|state: &mut State| &mut state.note_draft)
        .on_submit(|state: &mut State, _: &mut Tx| {
            let text = state.note_draft.text.clone();
            state.note_draft.clear();
            state.add_note(&text);
        })
        .build(k)
        .key("note-draft");

    panel
        .child(labeled("Nombre", name, k))
        .child(labeled("Empresa", company, k))
        .child(
            row()
                .key("detail-row-contact")
                .w_full()
                .gap(6.0)
                .child(labeled("Teléfono", phone, k).grow(1.0))
                .child(labeled("Email", email, k).grow(1.0)),
        )
        .child(
            row()
                .key("detail-row-deal")
                .w_full()
                .gap(6.0)
                .child(labeled("Monto estimado", amount, k).grow(1.0))
                .child(labeled("Etapa", stage, k).grow(1.0)),
        )
        .child(
            row()
                .key("notes-head")
                .w_full()
                .center_y()
                .child(
                    text(format!("Notas · {}", contact.notes.len()))
                        .font(k.ty.scale().label_strong)
                        .color(c.text_base)
                        .grow(1.0),
                ),
        )
        .child(notes_scroll)
        .child(draft)
}

fn view(state: &State, _cx: &mut Cx<State>) -> El {
    let k = kit(state.dark);
    let c = &k.c;
    let mut layers: Vec<El> = Vec::new();

    let theme_label = if state.dark { "Claro" } else { "Oscuro" };
    let theme = Button::new(theme_label)
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .shortcut("Ctrl+D")
        .on_press(|state: &mut State| state.toggle_theme())
        .build(&k)
        .key("theme");
    // El titulo reescribe la clave de su hijo directo ("win-trailing"), asi que el boton
    // viaja dentro de un contenedor y conserva la clave "theme".
    let bar = WindowTitlebar::new(APP_NAME)
        .subtitle("Clientes · embudo")
        .badge("v1.0")
        .trailing(row().key("theme-wrap").center_y().child(theme))
        .build_for::<State>(&k);

    let (open_amount, open_count) = state.open_pipeline();
    let (won_amount, won_count) = state.won();
    let kpis = row()
        .key("kpis")
        .w_full()
        .gap(10.0)
        .child(
            StatCard::new("Contactos", state.contacts.len().to_string())
                .subtitle(format!("{open_count} abiertos"))
                .build(&k)
                .key("stat-0")
                .grow(1.0),
        )
        .child(
            StatCard::new("Pipeline abierto", money(open_amount))
                .subtitle(plural(open_count, "oportunidad", "oportunidades"))
                .build(&k)
                .key("stat-1")
                .grow(1.0),
        )
        .child(
            StatCard::new("Ganado", money(won_amount))
                .subtitle(plural(won_count, "cliente", "clientes"))
                .accent(c.success.icon)
                .build(&k)
                .key("stat-2")
                .grow(1.0),
        );

    let search = TextInput::new(&state.query)
        .placeholder("Buscar…")
        .label("Buscar contactos")
        .search_icon(&k)
        .clear_button()
        .width(None)
        .on_edit(|state: &mut State| &mut state.query)
        .on_change(|state: &mut State, _: &mut Tx| state.refresh())
        .on_action(|state: &mut State, _: &mut Tx| {
            state.clear_search();
        })
        .on_submit(|state: &mut State, _: &mut Tx| state.open_detail())
        .build(&k)
        .key("search");
    let search_wrap =
        el().key("search-wrap").grow(1.0).shrink().min_w(90.0).child(search.w_full());

    let new_contact = Button::primary("Nuevo contacto")
        .control_size(ControlSize::Small)
        .shortcut("Ctrl+N")
        .on_press(|state: &mut State| state.new_contact())
        .build(&k)
        .key("new-contact");

    // Cinco segmentos, sin "Todas": el control entra a 800 de ancho y la busqueda conserva
    // espacio. Sin filtro no hay segmento marcado; volver a tocar el activo lo quita.
    let segments = ["Nuevo", "Contactado", "Propuesta", "Ganado", "Perdido"];
    let stage_filter = SegmentedControl::new(&segments, state.stage_filter.map(Stage::index))
        .fit()
        .label("Filtrar por etapa")
        .on_pick(|state: &mut State, index: usize, _: &mut Tx| {
            let stage = Stage::ALL.get(index).copied();
            let filter = if state.stage_filter == stage { None } else { stage };
            state.set_filter(filter);
        })
        .build(&k)
        .key("stage-filter");

    let toolbar = row()
        .key("toolbar")
        .w_full()
        .gap(8.0)
        .center_y()
        .child(search_wrap)
        .child(new_contact)
        .child(stage_filter);

    let cell_kit = k.clone();
    let table = Table::new(table_state, table_state_mut, row_count, row_id)
        .name("Contactos")
        .column(TableColumn::new("name", "Nombre").flex(1.5).min(92.0).sortable())
        .column(TableColumn::new("company", "Empresa").flex(1.0).min(64.0))
        .column(TableColumn::new("stage", "Etapa").width(90.0))
        .column(TableColumn::new("amount", "Monto").width(78.0).align(Align::End).sortable())
        .column(TableColumn::new("activity", "Actividad").flex(1.0).min(96.0))
        .striped(true)
        .empty_message("Sin contactos con este filtro")
        .cell(move |state: &State, index: usize, column: &str| {
            let Some(contact) = state.visible.get(index).and_then(|&i| state.contacts.get(i)) else {
                return Cell::text("");
            };
            match column {
                "name" => {
                    if contact.name.trim().is_empty() {
                        Cell::text("Sin nombre").muted()
                    } else {
                        Cell::text(contact.name.clone())
                    }
                }
                "company" => {
                    if contact.company.trim().is_empty() {
                        Cell::text("—").muted()
                    } else {
                        Cell::text(contact.company.clone()).muted()
                    }
                }
                "stage" => Cell::el(
                    Badge::new(contact.stage.label())
                        .tone(contact.stage.tone())
                        .build(&cell_kit)
                        .key(format!("stage-badge-{}", contact.id)),
                ),
                "amount" => Cell::text(money(contact.amount)).mono(),
                // La fecha va primero: al truncar a 800 la parte que se pierde es el texto.
                _ => match contact.last_note() {
                    Some(note) => Cell::text(format!("{} · {}", note.date, note.text)).muted(),
                    None => Cell::text("—").muted(),
                },
            }
        })
        .on_select(|state: &mut State, row: &str, _: &mut Tx| state.select_by_row(row))
        .on_open(|state: &mut State, row: &str, _: &mut Tx| {
            state.select_by_row(row);
            state.open_detail();
        })
        .on_sort(|state: &mut State, _: &str, _: rune_kit::SortDir, _: &mut Tx| state.refresh())
        .build(state, &k)
        .grow(1.0);

    let list_panel = col()
        .key("list-panel")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .clip_soft(0.0)
        .fill(c.bg_base)
        .border(1.0, c.border_base)
        .radius(k.radius.md)
        .child(
            row()
                .key("list-head")
                .w_full()
                .h(24.0)
                .px(10.0)
                .center_y()
                .gap(8.0)
                .child(text("Contactos").font(k.ty.scale().label_strong).color(c.text_base))
                .child(
                    text(format!("{} de {}", state.visible.len(), state.contacts.len()))
                        .font(k.ty.scale().caption)
                        .color(c.text_muted),
                ),
        )
        .child(table);

    let mut body = row()
        .key("body")
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .gap(10.0)
        .child(list_panel);
    if state.detail_open {
        body = body.child(detail_panel(state, &k, &mut layers));
    }

    let filter_label = state.stage_filter.map(|stage| stage.label()).unwrap_or("Todas");
    let status = StatusBar::new()
        .left(format!(
            "Filtro: {filter_label} · {} de {} contactos",
            state.visible.len(),
            state.contacts.len()
        ))
        .badge(
            if state.save_error.is_some() { "Sin guardar" } else { "Local" },
            if state.save_error.is_some() { c.danger } else { c.success },
        )
        .right(state.notice.clone())
        .build(&k)
        .key("status-bar");

    let base = col()
        .key("root")
        .w_full()
        .h_full()
        .padding(16.0)
        .gap(12.0)
        .fill(c.page)
        .child(bar)
        .child(kpis)
        .child(toolbar)
        .child(body)
        .child(status);
    root(base, layers)
}

// ---------------------------------------------------------------------------
// Teclado y poll
// ---------------------------------------------------------------------------

fn on_key(state: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    match &event.key {
        Key::Command('f') => {
            state.query.focused = true;
            tx.select_all_text("search");
            true
        }
        Key::Command('n') => {
            state.new_contact();
            true
        }
        Key::Command('d') => {
            state.toggle_theme();
            true
        }
        Key::Up => state.move_selection(-1, tx),
        Key::Down => state.move_selection(1, tx),
        Key::Enter => {
            state.open_detail();
            true
        }
        Key::Escape => {
            if state.detail_open {
                state.close_detail();
                true
            } else if !state.query.text.is_empty() {
                state.clear_search();
                tx.blur();
                true
            } else {
                false
            }
        }
        _ => false,
    }
}

/// Aplica busquedas y filtros pedidos desde fuera de la vista y escribe los cambios.
fn poll(state: &mut State, _time: f64, _tx: &mut Tx) -> bool {
    let mut changed = false;
    if state.query.text != state.last_query
        || state.stage_filter != state.last_stage
        || state.revision != state.last_revision
    {
        state.refresh();
        changed = true;
    }
    if state.dirty {
        state.dirty = false;
        match state.save() {
            Ok(()) => state.save_error = None,
            Err(error) => {
                state.save_error = Some(error.to_string());
                state.notice = format!("No se pudo guardar: {error}");
                changed = true;
            }
        }
    }
    changed
}

/// Escena para `--snap --scene oscuro`: el kit de noche.
fn scene_dark(state: &mut State) {
    state.dark = true;
}

static SCENES: &[(&str, fn(&mut State))] = &[("oscuro", scene_dark)];

fn main() {
    // Si este proceso es el relanzador de una actualizacion, espera al proceso viejo y
    // abre la app nueva. Devuelve enseguida en un arranque normal.
    rune_kit::handle_relaunch();
    let spec = AppSpec {
        scenes: SCENES,
        min_size: Some((800.0, 600.0)),
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::new(APP_NAME, WINDOW, State::default, view)
    };
    App::new(spec)
        .window_options(WindowOptions { borderless: true, resizable: true, ..Default::default() })
        .perf_profile(PerfProfile::Balanced)
        .run();
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Mods, Runtime};

    fn temp_dir(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("runew7-crm-{test}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        dir
    }

    fn sample_state(test: &str) -> State {
        State::sample(temp_dir(test).join(DATA_FILE))
    }

    fn runtime_with(state: State, size: (f32, f32)) -> Runtime<State> {
        let mut rt = Runtime::new(state, view, size, Env::new(false, 1.0));
        rt.poll = Some(poll);
        rt.on_key = Some(on_key);
        rt.frame(0.0);
        rt
    }

    fn runtime() -> Runtime<State> {
        runtime_with(sample_state("app"), WINDOW)
    }

    fn tap(rt: &mut Runtime<State>, key: &str) {
        let rect = rt.presented(key).unwrap_or_else(|| panic!("sin elemento {key}")).0;
        let (x, y) = (rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
    }

    fn press(rt: &mut Runtime<State>, key: Key) {
        rt.key(KeyEvent { key, mods: Mods::default() });
        rt.frame(0.0);
    }

    fn ctrl(rt: &mut Runtime<State>, letter: char) {
        rt.key(KeyEvent { key: Key::Command(letter), mods: Mods { cmd: true, ..Default::default() } });
        rt.frame(0.0);
        rt.frame(0.0);
    }

    fn click_header(rt: &mut Runtime<State>, column: &str) {
        let cell = rt
            .elements()
            .into_iter()
            .find(|e| e.role == "columnheader" && e.key.as_deref() == Some(column))
            .unwrap_or_else(|| panic!("sin encabezado {column}"));
        let (x, y) = (cell.rect[0] + cell.rect[2] / 2.0, cell.rect[1] + cell.rect[3] / 2.0);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for _ in 0..3 {
            rt.frame(1.0 / 60.0);
        }
    }

    fn text_of(rt: &Runtime<State>, key: &str) -> String {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .and_then(|e| e.text)
            .unwrap_or_default()
    }

    #[test]
    fn monta_con_los_ejemplos_y_muestra_los_kpis() {
        let rt = runtime();
        let els = rt.elements();
        for key in [
            "win-titlebar", "theme", "kpis", "stat-0", "stat-1", "stat-2", "toolbar", "search",
            "new-contact", "stage-filter", "list-panel", "contacts", "detail", "status-bar", "root",
        ] {
            assert!(els.iter().any(|e| e.key.as_deref() == Some(key)), "falta {key}");
        }
        assert_eq!(rt.state.contacts.len(), 8);
        let value_in = |slot: &str| {
            let card = els
                .iter()
                .find(|e| e.key.as_deref() == Some(slot))
                .unwrap_or_else(|| panic!("sin tarjeta {slot}"));
            els.iter()
                .find(|e| {
                    e.key.as_deref() == Some("value")
                        && e.path.len() > card.path.len()
                        && e.path.starts_with(&card.path)
                })
                .and_then(|e| e.text.clone())
                .unwrap_or_else(|| panic!("sin valor en {slot}"))
        };
        assert_eq!(value_in("stat-0"), "8");
        assert_eq!(value_in("stat-1"), "$ 45.300");
        assert_eq!(value_in("stat-2"), "$ 18.000");
        assert_eq!(text_of(&rt, "left"), "Filtro: Todas · 8 de 8 contactos");
    }

    #[test]
    fn la_busqueda_filtra_por_nombre_empresa_y_email_sin_acentos() {
        let mut rt = runtime();

        rt.state.query.replace_text("perez");
        rt.frame(0.0);
        assert_eq!(rt.state.visible.len(), 1, "nombre sin tilde contra Pérez");
        let first = rt.state.visible[0];
        assert_eq!(rt.state.contacts[first].name, "Ana Pérez");

        rt.state.query.replace_text("LOGÍSTICA");
        rt.frame(0.0);
        assert_eq!(rt.state.visible.len(), 1, "empresa con tilde y mayúsculas");
        assert_eq!(rt.state.contacts[rt.state.visible[0]].company, "Andes Logística");

        rt.state.query.replace_text("vidalehijos");
        rt.frame(0.0);
        assert_eq!(rt.state.visible.len(), 1, "email");
        assert_eq!(rt.state.contacts[rt.state.visible[0]].email, "fvidal@vidalehijos.com.ar");

        rt.state.query.replace_text("nadie");
        rt.frame(0.0);
        assert!(rt.state.visible.is_empty());
    }

    #[test]
    fn el_filtro_de_etapa_filtra_y_la_barra_informa_el_total() {
        let mut rt = runtime();
        tap(&mut rt, "segment3");
        assert_eq!(rt.state.stage_filter, Some(Stage::Ganado));
        assert_eq!(rt.state.visible.len(), 1);
        assert!(rt.state.visible.iter().all(|&i| rt.state.contacts[i].stage == Stage::Ganado));
        assert_eq!(text_of(&rt, "left"), "Filtro: Ganado · 1 de 8 contactos");

        tap(&mut rt, "segment3");
        assert_eq!(rt.state.stage_filter, None, "tocar el segmento activo quita el filtro");
        assert_eq!(rt.state.visible.len(), 8);
        assert_eq!(text_of(&rt, "left"), "Filtro: Todas · 8 de 8 contactos");
    }

    #[test]
    fn ordenar_por_monto_reordena_las_filas() {
        let mut rt = runtime();
        let amounts = |rt: &Runtime<State>| -> Vec<u32> {
            rt.state.visible.iter().map(|&i| rt.state.contacts[i].amount).collect()
        };

        click_header(&mut rt, "amount");
        let ascending = amounts(&rt);
        let mut expected = ascending.clone();
        expected.sort();
        assert_eq!(ascending, expected, "el primer clic ordena de menor a mayor");

        click_header(&mut rt, "amount");
        let descending = amounts(&rt);
        let mut expected = descending.clone();
        expected.sort_by(|a, b| b.cmp(a));
        assert_eq!(descending, expected, "el segundo clic invierte el orden");

        click_header(&mut rt, "name");
        let names: Vec<String> =
            rt.state.visible.iter().map(|&i| normalize(&rt.state.contacts[i].name)).collect();
        let mut sorted = names.clone();
        sorted.sort();
        assert_eq!(names, sorted, "ordenar por nombre");
    }

    #[test]
    fn agregar_una_nota_la_deja_como_ultima_actividad() {
        let mut rt = runtime();
        rt.state.note_draft.focused = true;
        rt.frame(0.0);
        rt.state.note_draft.replace_text("Llamada de cierre");
        rt.frame(0.0);
        press(&mut rt, Key::Enter);

        let contact = &rt.state.contacts[0];
        let last = contact.notes.last().expect("la nota nueva");
        assert_eq!(last.text, "Llamada de cierre");
        assert!(valid_date(&last.date), "fecha AAAA-MM-DD: {}", last.date);
        assert!(rt.state.note_draft.text.is_empty(), "el borrador se limpia");
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.text.as_deref().is_some_and(|t| t.contains("Llamada de cierre"))),
            "la tabla muestra la última actividad"
        );
    }

    #[test]
    fn guarda_y_recupera_los_datos_y_un_archivo_corrupto_cae_al_ejemplo() {
        let dir = temp_dir("persist");
        let path = dir.join(DATA_FILE);
        let mut state = State::sample(path.clone());
        state.selected = Some(1);
        state.add_note("Cierre del trimestre");
        state.commit_detail();
        state.save().expect("guardar");
        assert!(!dir.join("datos.cfg.tmp").exists(), "no queda el temporal");

        let back = State::load(path.clone());
        assert_eq!(back.contacts.len(), state.contacts.len());
        assert_eq!(back.contacts[0].notes.last().map(|n| n.text.as_str()), Some("Cierre del trimestre"));
        assert_eq!(back.contacts[3].stage, Stage::Ganado);
        assert_eq!(back.contacts[6].amount, 15_400);

        fs::write(&path, "esto no es un crm\nbasura\u{1}1\n").expect("escribir basura");
        let broken = State::load(path.clone());
        assert_eq!(broken.contacts.len(), 8, "vuelve a los ejemplos");
        assert!(broken.notice.to_lowercase().contains("corrupto"), "{}", broken.notice);
        assert!(dir.join("datos.cfg.corrupto").exists(), "el archivo roto se conserva aparte");

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn el_teclado_mueve_abre_crea_y_cambia_el_tema() {
        let mut rt = runtime();
        assert!(rt.state.detail_open);
        assert_eq!(rt.state.selected, Some(1));

        press(&mut rt, Key::Escape);
        assert!(!rt.state.detail_open, "Esc cierra el detalle");

        press(&mut rt, Key::Down);
        assert_eq!(rt.state.selected, Some(2), "la flecha mueve la fila");
        press(&mut rt, Key::Up);
        assert_eq!(rt.state.selected, Some(1));

        press(&mut rt, Key::Enter);
        assert!(rt.state.detail_open, "Enter abre el detalle");

        ctrl(&mut rt, 'd');
        assert!(rt.state.dark);
        ctrl(&mut rt, 'd');
        assert!(!rt.state.dark);

        ctrl(&mut rt, 'f');
        assert!(rt.state.query.focused, "Ctrl+F enfoca la búsqueda");
        rt.key(KeyEvent { key: Key::Text("perez".into()), mods: Mods::default() });
        rt.frame(0.0);
        assert_eq!(rt.state.query.text, "perez", "lo escrito entra en la búsqueda");
        assert_eq!(rt.state.visible.len(), 1);

        ctrl(&mut rt, 'n');
        assert_eq!(rt.state.contacts.len(), 9);
        assert_eq!(rt.state.selected, Some(9));
        assert!(rt.state.detail_open);
    }

    #[test]
    fn escape_limpia_la_busqueda_cuando_el_detalle_esta_cerrado() {
        let mut rt = runtime();
        press(&mut rt, Key::Escape);
        rt.state.query.replace_text("perez");
        rt.frame(0.0);
        assert_eq!(rt.state.visible.len(), 1);
        press(&mut rt, Key::Escape);
        assert!(rt.state.query.text.is_empty());
        assert_eq!(rt.state.visible.len(), 8);
        assert_eq!(rt.state.notice, "Búsqueda limpia");
    }

    #[test]
    fn el_layout_entra_en_800x600() {
        let rt = runtime_with(sample_state("small"), (800.0, 600.0));
        let els = rt.elements();
        for key in [
            "root", "win-titlebar", "kpis", "stat-0", "stat-1", "stat-2", "toolbar", "search",
            "new-contact", "stage-filter", "list-panel", "contacts", "detail", "status-bar",
        ] {
            let e = els
                .iter()
                .find(|e| e.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("sin {key}"));
            let [x, y, w, h] = e.rect;
            assert!(
                x >= -0.5 && y >= -0.5 && x + w <= 800.5 && y + h <= 600.5,
                "{key} se sale: {:?}",
                e.rect
            );
            let [vx, vy, vw, vh] = e.visible;
            assert!(
                (vx - x).abs() <= 0.5
                    && (vy - y).abs() <= 0.5
                    && (vw - w).abs() <= 0.5
                    && (vh - h).abs() <= 0.5,
                "{key} recortado: {:?} vs {:?}",
                e.rect,
                e.visible
            );
        }
        assert!(els.iter().any(|e| e.key.as_deref() == Some("field-name")));
    }
}
