//! Licencias para apps: el archivo que se entrega al cliente, el estado al arrancar y el aviso
//! que la ventana muestra.
//!
//! [LicenseFile] guarda el payload firmado y la firma, en el mismo formato que emite
//! scripts/make-license.ps1: cuatro lineas (usuario, maquina, vencimiento, edicion), una linea
//! "---" y la firma HMAC-SHA256 en hexadecimal. [status] lee el archivo de "%APPDATA%\<app>"
//! con un reloj inyectado, y [LicenseNotice] dibuja el resultado: una tarjeta o una barra de
//! una linea, con el boton "Renovar" o "Activar" conectado a la app.
//!
//! Para una app nueva: guardar el archivo con [LicenseFile::save], arrancar con
//! [status] y montar el aviso cuando [LicenseStatus::allows_app] sea false.

use std::fs;
use std::path::{Path, PathBuf};

use rune::{Color, El, col, el, icon, row, text};

use crate::{Kit, License, StateColors, machine_id, verify};

/// El archivo dentro de "%APPDATA%\<app>".
const FILE_NAME: &str = "licencia.txt";
/// La linea que separa el payload firmado de la firma.
const SEPARATOR: &str = "---";
/// A partir de estos dias el aviso pide renovar.
const SOON_DAYS: i64 = 15;
const DAY: i64 = 86_400;

/// Una licencia y su firma, tal como viajan en el archivo del cliente.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LicenseFile {
    pub license: License,
    pub signature: String,
}

impl LicenseFile {
    /// El texto que se guarda y se le entrega al cliente: payload, "---" y firma.
    pub fn to_text(&self) -> String {
        format!("{}\n{}\n{}", self.license.payload(), SEPARATOR, self.signature)
    }

    /// Lee el texto del archivo. Tolera CRLF y espacios sobrantes en cada linea; devuelve
    /// None si falta el separador, la firma o alguna de las cuatro lineas del payload.
    pub fn from_text(text: &str) -> Option<LicenseFile> {
        // Un BOM al principio (Bloc de notas guarda UTF-8 con BOM) se comia el nombre del
        // usuario y la firma dejaba de coincidir.
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        let mut payload: Vec<&str> = Vec::new();
        let mut signature: Option<&str> = None;
        let mut in_payload = true;
        for line in normalized.split('\n') {
            let line = line.trim();
            if in_payload {
                if line == SEPARATOR {
                    in_payload = false;
                } else if !line.is_empty() {
                    // Una linea en blanco antes del separador no es parte del payload.
                    payload.push(line);
                }
            } else if signature.is_none() && !line.is_empty() {
                signature = Some(line);
            }
        }
        if payload.len() < 4 {
            return None;
        }
        let license = License {
            user: payload[0].to_owned(),
            machine: payload[1].to_owned(),
            expires: payload[2].parse().ok()?,
            edition: payload[3].to_owned(),
        };
        // La firma es hexadecimal: el caso no cambia el valor. Un archivo pasado por un
        // editor que sube a mayusculas no tiene que quedar invalido.
        let signature = signature?.to_ascii_lowercase();
        Some(LicenseFile { license, signature })
    }

    /// "%APPDATA%\<app>\licencia.txt", o None si no hay APPDATA o el nombre de la app queda
    /// vacio. El nombre se reduce a una carpeta segura, como hace AppStorage.
    pub fn path(app: &str) -> Option<PathBuf> {
        let base = std::env::var_os("APPDATA").map(PathBuf::from).filter(|path| !path.as_os_str().is_empty())?;
        Some(base.join(folder_name(app)?).join(FILE_NAME))
    }

    /// Carga la licencia de la app. Un archivo ausente o ilegible es None.
    pub fn load(app: &str) -> Option<LicenseFile> {
        let text = fs::read_to_string(Self::path(app)?).ok()?;
        Self::from_text(&text)
    }

    /// Escribe la licencia en "%APPDATA%\<app>\licencia.txt", creando la carpeta si falta.
    pub fn save(&self, app: &str) -> Result<(), String> {
        let path = Self::path(app).ok_or_else(|| "No hay carpeta APPDATA para guardar la licencia.".to_owned())?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|error| format!("No se pudo crear {}: {error}", dir.display()))?;
        }
        fs::write(&path, self.to_text()).map_err(|error| format!("No se pudo escribir {}: {error}", path.display()))
    }
}

/// Lo que la app tiene que mostrar y decidir al arrancar.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LicenseStatus {
    Valid { edition: String, days_left: i64 },
    /// Vence dentro de 15 dias o menos, hoy incluido.
    ExpiringSoon { edition: String, days_left: i64 },
    /// Vencio: days_ago son los dias completos desde el vencimiento, 1 el primer dia.
    Expired { days_ago: i64 },
    WrongMachine,
    BadSignature,
    Missing,
}

impl LicenseStatus {
    /// El tono con el que se dibuja el aviso.
    pub fn tone(&self) -> LicenseTone {
        match self {
            LicenseStatus::Valid { .. } => LicenseTone::Ok,
            LicenseStatus::ExpiringSoon { .. } => LicenseTone::Warn,
            LicenseStatus::Expired { .. }
            | LicenseStatus::WrongMachine
            | LicenseStatus::BadSignature
            | LicenseStatus::Missing => LicenseTone::Bad,
        }
    }

    /// El texto que ve el usuario, en espanol y con el numero concreto.
    pub fn message_es(&self) -> String {
        match self {
            LicenseStatus::Valid { edition, days_left } => {
                format!("Licencia de {} activa: {}", edition_label(edition), expires_in(*days_left))
            }
            LicenseStatus::ExpiringSoon { edition, days_left } => {
                format!("Licencia de {} {}", edition_label(edition), expires_in(*days_left))
            }
            LicenseStatus::Expired { days_ago } => {
                format!("La licencia de este equipo venció hace {}", days_ago_text(*days_ago))
            }
            LicenseStatus::WrongMachine => "Esta licencia es de otro equipo".to_owned(),
            LicenseStatus::BadSignature => "La licencia no es válida: la firma no coincide".to_owned(),
            LicenseStatus::Missing => "Falta activar la licencia".to_owned(),
        }
    }

    /// Solo una licencia vigente, o una por vencer, deja usar la app.
    pub fn allows_app(&self) -> bool {
        matches!(self, LicenseStatus::Valid { .. } | LicenseStatus::ExpiringSoon { .. })
    }
}

/// El color del aviso: verde para la licencia vigente, ambar para la que vence y rojo para el
/// resto.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LicenseTone {
    Ok,
    Warn,
    Bad,
}

/// Dias enteros que le quedan a la licencia; negativo si ya vencio.
pub fn days_left(license: &License, now: i64) -> i64 {
    license.expires.saturating_sub(now).div_euclid(DAY)
}

/// El estado de la licencia que la app guarda en "%APPDATA%\<app>".
pub fn status(app: &str, secret: &str, now: i64) -> LicenseStatus {
    match LicenseFile::path(app) {
        Some(path) => status_at(path, secret, now),
        None => LicenseStatus::Missing,
    }
}

/// El estado de una licencia guardada en path. Sirve para una copia portable o para tests.
pub fn status_at(path: impl AsRef<Path>, secret: &str, now: i64) -> LicenseStatus {
    let Ok(text) = fs::read_to_string(path.as_ref()) else {
        return LicenseStatus::Missing;
    };
    let Some(file) = LicenseFile::from_text(&text) else {
        // Hay archivo, pero no tiene el formato de una licencia.
        return LicenseStatus::BadSignature;
    };
    if !verify(&file.license.payload(), &file.signature, secret) {
        return LicenseStatus::BadSignature;
    }
    if file.license.machine != machine_id() {
        return LicenseStatus::WrongMachine;
    }
    let days = days_left(&file.license, now);
    let edition = edition_label(&file.license.edition).to_owned();
    if days < 0 {
        // Los dias completos desde el vencimiento, con el mismo contrato que check: una
        // licencia vencida hace una hora ya cuenta como un dia.
        let days_ago = now.saturating_sub(file.license.expires).div_euclid(DAY).max(1);
        LicenseStatus::Expired { days_ago }
    } else if days <= SOON_DAYS {
        LicenseStatus::ExpiringSoon { edition, days_left: days }
    } else {
        LicenseStatus::Valid { edition, days_left: days }
    }
}

/// El aviso de licencia: una tarjeta con icono, mensaje y boton, o una barra de una linea.
///
/// En Ok compacto no dibuja nada. En Warn el boton dice "Renovar"; en Bad, "Activar".
/// Los dos llaman a lo que se registre con [LicenseNotice::on_activate].
pub struct LicenseNotice {
    status: LicenseStatus,
    compact: bool,
    actions: Vec<Box<dyn Fn(El) -> El>>,
}

impl LicenseNotice {
    pub fn new(status: &LicenseStatus) -> LicenseNotice {
        LicenseNotice { status: status.clone(), compact: false, actions: Vec::new() }
    }

    /// Una barra de una linea en vez de la tarjeta.
    pub fn compact(mut self, on: bool) -> LicenseNotice {
        self.compact = on;
        self
    }

    /// Lo que hace el boton del aviso: renovar (Warn) o activar (Bad).
    pub fn on_activate<S: 'static>(mut self, f: impl Fn(&mut S) + Clone + 'static) -> LicenseNotice {
        self.actions.push(Box::new(move |e: El| {
            let f = f.clone();
            e.on_press(move |s: &mut S| f(s))
        }));
        self
    }

    pub fn build(&self, k: &Kit) -> El {
        let tone = self.status.tone();
        if self.compact && tone == LicenseTone::Ok {
            return el();
        }
        let state = tone_colors(tone, k);
        // Windows 7 pinta el aviso de peligro con rojo lleno e ink claro; el resto de los kits
        // deja el texto sobre la pagina. Es la misma regla que sigue Banner.
        let inverted = state.bg.luminance() < 0.3;
        let ink = state.fg;
        let border = if inverted { k.light_on(0.45, state.bg) } else { state.border };
        let message = self.status.message_es();
        let (glyph, action) = match tone {
            LicenseTone::Ok => (k.glyph.check, None),
            LicenseTone::Warn => (k.glyph.lock, Some("Renovar")),
            LicenseTone::Bad => (k.glyph.circle_x, Some("Activar")),
        };
        let role = if tone == LicenseTone::Bad { "alert" } else { "status" };

        let badge_size = if self.compact { 18.0 } else { 26.0 };
        let badge = el()
            .key("license-icon")
            .size(badge_size, badge_size)
            .center()
            .radius(if self.compact { k.radius.xs } else { k.radius.sm })
            .fill(if inverted { k.light_on(0.18, state.bg) } else { k.on(Color::BLACK.alpha(0.08), state.bg) })
            .child(icon(glyph, if self.compact { 13.0 } else { 16.0 }).color(ink))
            .a11y_hidden();

        let line = text(message.clone())
            .key("license-text")
            .font(if self.compact { k.ty.small_medium } else { k.ty.ui_medium })
            .color(ink)
            .a11y_hidden();
        let line = if self.compact { line.truncate() } else { line.wrap() };
        let copy = col().key("license-copy").grow(1.0).shrink().min_w(0.0).child(line);

        let mut root = row()
            .key("license-notice")
            .role(role)
            .label(message)
            .w_full()
            .gap(if self.compact { 8.0 } else { 12.0 })
            .items_center()
            .radius(if self.compact { k.radius.xs } else { k.radius.sm })
            .fill(state.bg)
            .clip_soft(0.0)
            .child(badge)
            .child(copy);
        if self.compact {
            root = root.h(30.0).px(10.0);
        } else {
            root = root.padding(12.0);
        }
        if k.sheen {
            root = root.border(1.0, border);
        }
        if let Some(action) = action {
            root = root.child(self.button(action, k, state, inverted));
        }
        root
    }

    fn button(&self, label: &str, k: &Kit, state: StateColors, inverted: bool) -> El {
        let c = &k.c;
        let fill = if inverted { k.light_on(0.18, state.bg) } else { c.bg_button_neutral };
        let edge = if inverted { k.light_on(0.5, state.bg) } else { c.border_base };
        let ink = if inverted { c.white } else { c.text_base };
        let hover = if inverted { k.light_on(0.3, state.bg) } else { c.hover };
        let height = if self.compact { 20.0 } else { 24.0 };
        let mut button = row()
            .key("license-action")
            .role("button")
            .label(label)
            .focusable(true)
            .focus_ring(2.0, 1.0, c.border_focus)
            .h(height)
            .px(if self.compact { 8.0 } else { 10.0 })
            .center_y()
            .radius(k.radius.xs)
            .fill(fill)
            .border(1.0, edge)
            .hover(hover)
            .child(
                text(label)
                    .font(if self.compact { k.ty.small_medium } else { k.ty.ui_medium })
                    .color(ink)
                    .a11y_hidden(),
            );
        for apply in &self.actions {
            button = apply(button);
        }
        button
    }
}

fn tone_colors(tone: LicenseTone, k: &Kit) -> StateColors {
    match tone {
        LicenseTone::Ok => k.c.success,
        LicenseTone::Warn => k.c.warning,
        LicenseTone::Bad => k.c.danger,
    }
}

fn folder_name(app: &str) -> Option<String> {
    let name: String = app
        .trim()
        .chars()
        .map(|c| if c.is_control() || "\\/:*?\"<>|".contains(c) { '_' } else { c })
        .collect();
    (!name.is_empty() && name != "." && name != "..").then_some(name)
}

fn edition_label(edition: &str) -> &str {
    let edition = edition.trim();
    if edition.is_empty() { "Rune" } else { edition }
}

fn expires_in(days: i64) -> String {
    match days {
        0 => "vence hoy".to_owned(),
        1 => "vence en 1 día".to_owned(),
        n => format!("vence en {n} días"),
    }
}

fn days_ago_text(days: i64) -> String {
    if days == 1 { "1 día".to_owned() } else { format!("{days} días") }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use rune::{Cx, El, Env, Runtime, col};

    use super::*;
    use crate::sign;

    const SECRET: &str = "demo-secret";

    fn license(machine: &str, expires: i64, edition: &str) -> License {
        License { user: "Ana Pérez".to_owned(), machine: machine.to_owned(), expires, edition: edition.to_owned() }
    }

    fn signed(license: License) -> LicenseFile {
        LicenseFile { signature: sign(&license.payload(), SECRET), license }
    }

    fn scratch(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rune-license-{}-{label}", std::process::id()));
        fs::create_dir_all(&dir).ok();
        dir
    }

    fn write(dir: &Path, name: &str, file: &LicenseFile) -> PathBuf {
        let path = dir.join(name);
        assert!(fs::write(&path, file.to_text()).is_ok(), "escribir {name}");
        path
    }

    #[test]
    fn el_texto_va_y_vuelve_y_tolera_crlf() {
        let file = signed(license("0a1b2c3d4e5f", 2_000_000_000, "Estudio Rune"));
        let text = file.to_text();
        assert_eq!(text.split('\n').count(), 6, "cuatro lineas, separador y firma");
        assert_eq!(LicenseFile::from_text(&text), Some(file.clone()));

        let crlf = text.replace('\n', "\r\n");
        assert_eq!(LicenseFile::from_text(&crlf), Some(file.clone()));

        let padded: String = text.split('\n').map(|line| format!("  {line}  \r\n")).collect();
        assert_eq!(LicenseFile::from_text(&padded), Some(file));
    }

    #[test]
    fn el_texto_incompleto_no_se_lee() {
        let file = signed(license("maquina", 2_000_000_000, "Pro"));
        assert!(LicenseFile::from_text("").is_none(), "vacio");
        assert!(LicenseFile::from_text("Ana\nmaquina\n2000000000\nPro").is_none(), "sin separador");
        assert!(LicenseFile::from_text("Ana\nmaquina\n2000000000\n---\n00").is_none(), "tres lineas");
        assert!(LicenseFile::from_text("Ana\nmaquina\nno-es-numero\nPro\n---\n00").is_none(), "sin fecha");
        assert!(LicenseFile::from_text("Ana\nmaquina\n2000000000\nPro\n---\n  \n").is_none(), "firma vacia");
        assert!(LicenseFile::from_text(&file.to_text()).is_some(), "el completo si");
    }

    #[test]
    fn days_left_cuenta_dias_enteros_a_los_dos_lados_de_cero() {
        let license = license("maquina", 30 * DAY, "Pro");
        assert_eq!(days_left(&license, 0), 30);
        assert_eq!(days_left(&license, DAY), 29);
        assert_eq!(days_left(&license, 30 * DAY), 0);
        assert_eq!(days_left(&license, 30 * DAY + 1), -1, "un segundo tarde ya es el dia siguiente");
        assert_eq!(days_left(&license, 31 * DAY), -1);
        assert_eq!(days_left(&license, 33 * DAY), -3);
    }

    #[test]
    fn el_estado_cubre_las_seis_ramas() {
        let dir = scratch("estado");
        let now = 1_800_000_000;
        let machine = machine_id();
        let valid = write(&dir, "valid.txt", &signed(license(&machine, now + 40 * DAY, "Estudio Rune")));
        let soon = write(&dir, "soon.txt", &signed(license(&machine, now + 10 * DAY, "Pro")));
        let expired = write(&dir, "expired.txt", &signed(license(&machine, now - 3 * DAY, "Pro")));
        let other = write(&dir, "other.txt", &signed(license("otro-equipo", now + 40 * DAY, "Pro")));
        let mut bad = signed(license(&machine, now + 40 * DAY, "Pro"));
        bad.signature = "00".repeat(32);
        let bad = write(&dir, "bad.txt", &bad);

        assert_eq!(
            status_at(&valid, SECRET, now),
            LicenseStatus::Valid { edition: "Estudio Rune".to_owned(), days_left: 40 }
        );
        assert_eq!(
            status_at(&soon, SECRET, now),
            LicenseStatus::ExpiringSoon { edition: "Pro".to_owned(), days_left: 10 }
        );
        assert_eq!(status_at(&expired, SECRET, now), LicenseStatus::Expired { days_ago: 3 });
        assert_eq!(status_at(&other, SECRET, now), LicenseStatus::WrongMachine);
        assert_eq!(status_at(&bad, SECRET, now), LicenseStatus::BadSignature);
        assert_eq!(status_at(dir.join("no-existe.txt"), SECRET, now), LicenseStatus::Missing);
        assert_eq!(status_at(&valid, "otro-secreto", now), LicenseStatus::BadSignature, "el secreto importa");
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn el_primer_dia_vencido_cuenta_como_uno_aunque_sobren_horas() {
        let dir = scratch("parcial");
        let now = 1_800_000_000;
        let machine = machine_id();
        let just = write(&dir, "just.txt", &signed(license(&machine, now - 1_000, "Pro")));
        let over = write(&dir, "over.txt", &signed(license(&machine, now - DAY - 1_000, "Pro")));
        let two = write(&dir, "two.txt", &signed(license(&machine, now - 2 * DAY, "Pro")));
        assert_eq!(status_at(&just, SECRET, now), LicenseStatus::Expired { days_ago: 1 });
        assert_eq!(
            status_at(&over, SECRET, now),
            LicenseStatus::Expired { days_ago: 1 },
            "un dia y veinte minutos es un dia, no dos"
        );
        assert_eq!(status_at(&two, SECRET, now), LicenseStatus::Expired { days_ago: 2 });
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn quince_dias_avisa_y_dieciseis_no() {
        let dir = scratch("borde");
        let now = 1_800_000_000;
        let machine = machine_id();
        let fifteen = write(&dir, "15.txt", &signed(license(&machine, now + 15 * DAY, "Pro")));
        let sixteen = write(&dir, "16.txt", &signed(license(&machine, now + 16 * DAY, "Pro")));
        assert!(matches!(status_at(&fifteen, SECRET, now), LicenseStatus::ExpiringSoon { days_left: 15, .. }));
        assert!(matches!(status_at(&sixteen, SECRET, now), LicenseStatus::Valid { days_left: 16, .. }));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn solo_valid_y_expiring_soon_dejan_usar_la_app() {
        let statuses = [
            LicenseStatus::Valid { edition: "Pro".to_owned(), days_left: 40 },
            LicenseStatus::ExpiringSoon { edition: "Pro".to_owned(), days_left: 12 },
            LicenseStatus::Expired { days_ago: 3 },
            LicenseStatus::WrongMachine,
            LicenseStatus::BadSignature,
            LicenseStatus::Missing,
        ];
        let allowed: Vec<bool> = statuses.iter().map(LicenseStatus::allows_app).collect();
        assert_eq!(allowed, [true, true, false, false, false, false]);
        assert_eq!(statuses[0].tone(), LicenseTone::Ok);
        assert_eq!(statuses[1].tone(), LicenseTone::Warn);
        for status in &statuses[2..] {
            assert_eq!(status.tone(), LicenseTone::Bad, "{status:?}");
        }
    }

    #[test]
    fn los_mensajes_son_concretos() {
        let soon = |days| LicenseStatus::ExpiringSoon { edition: "Estudio Rune".to_owned(), days_left: days };
        assert_eq!(soon(12).message_es(), "Licencia de Estudio Rune vence en 12 días");
        assert_eq!(soon(1).message_es(), "Licencia de Estudio Rune vence en 1 día");
        assert_eq!(soon(0).message_es(), "Licencia de Estudio Rune vence hoy");
        assert_eq!(
            LicenseStatus::Expired { days_ago: 3 }.message_es(),
            "La licencia de este equipo venció hace 3 días"
        );
        assert_eq!(LicenseStatus::Expired { days_ago: 1 }.message_es(), "La licencia de este equipo venció hace 1 día");
        assert_eq!(LicenseStatus::WrongMachine.message_es(), "Esta licencia es de otro equipo");
        assert_eq!(LicenseStatus::Missing.message_es(), "Falta activar la licencia");
        assert!(!LicenseStatus::BadSignature.message_es().is_empty());
        assert_eq!(
            LicenseStatus::Valid { edition: String::new(), days_left: 40 }.message_es(),
            "Licencia de Rune activa: vence en 40 días",
            "una edicion vacia no deja dos espacios"
        );
    }

    fn view(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::win7(false);
        let soon = LicenseStatus::ExpiringSoon { edition: "Estudio Rune".to_owned(), days_left: 12 };
        let expired = LicenseStatus::Expired { days_ago: 3 };
        let active = LicenseStatus::Valid { edition: "Estudio Rune".to_owned(), days_left: 40 };
        col()
            .key("page")
            .w_full()
            .padding(16.0)
            .gap(12.0)
            .child(col().key("warn-box").child(LicenseNotice::new(&soon).on_activate(|_: &mut ()| {}).build(&k)))
            .child(col().key("danger-box").child(LicenseNotice::new(&expired).on_activate(|_: &mut ()| {}).build(&k)))
            .child(col().key("ok-box").child(LicenseNotice::new(&active).compact(true).build(&k)))
    }

    #[test]
    fn el_aviso_dibuja_warn_y_bad_y_nada_en_ok_compacto() {
        let mut rt = Runtime::new((), view, (560.0, 240.0), Env::new(false, 1.0));
        rt.frame(0.0);
        let els = rt.elements();
        let at_key = |key: &str| els.iter().filter(|e| e.key.as_deref() == Some(key)).cloned().collect::<Vec<_>>();
        let notices = at_key("license-notice");
        let text_els = at_key("license-text");
        let action_els = at_key("license-action");
        assert_eq!(notices.len(), 2, "el Ok compacto no dibuja nada");
        let k = Kit::win7(false);
        assert_eq!(notices[0].fill, k.c.warning.bg, "Warn usa el ambar del kit");
        assert_eq!(notices[0].role, "status");
        assert_eq!(notices[1].fill, k.c.danger.bg, "Bad usa el rojo del kit");
        assert_eq!(notices[1].role, "alert");
        assert!(notices[1].rect[3] >= 44.0, "la tarjeta tiene alto de tarjeta");

        let texts: Vec<&str> = text_els.iter().filter_map(|e| e.text.as_deref()).collect();
        assert_eq!(
            texts,
            ["Licencia de Estudio Rune vence en 12 días", "La licencia de este equipo venció hace 3 días"]
        );
        let actions: Vec<&str> = action_els.iter().filter_map(|e| e.label.as_deref()).collect();
        assert_eq!(actions, ["Renovar", "Activar"]);
        for action in &action_els {
            assert_eq!(action.role, "button");
        }
        assert!(els.iter().all(|e| e.key.as_deref() != Some("license-text") || e.text.as_deref() != Some("Licencia de Estudio Rune activa: vence en 40 días")));
    }
}
