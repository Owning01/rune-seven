//! Autoactualizacion sin dependencias HTTP: manifiesto, comparacion de versiones, descarga
//! por urlmon, aviso en pantalla y disparo de scripts/update.ps1.
//!
//! El flujo es:
//!
//! 1. manifest_url_for() arma la URL del manifiesto de la app.
//! 2. check() descarga y parsea el manifiesto; devuelve Some solo si hay version nueva.
//! 3. La app dibuja UpdateNotice con el estado que tiene.
//! 4. apply() verifica el hash del zip y lanza el script que reemplaza los archivos.
//!
//! El script hace el trabajo sucio (verificar de nuevo, extraer, renombrar y restaurar). Este
//! modulo no toca la instalacion: si el script falla, devuelve UpdateError::Script.

use std::cmp::Ordering;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;
use std::time::Duration;

use rune::{El, el, row, text};

use crate::{Acts, Button, ControlSize, Kit, truncate_ellipsis};

/// El tope de una descarga: 64 MB.
const MAX_BYTES: u64 = 64 * 1024 * 1024;

/// Lo que se espera por una descarga antes de darla por perdida. URLDownloadToFileW no
/// acepta un timeout propio: un servidor que acepta la conexion y calla colgaria la app.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(30);

/// Lo que se espera a que el script de reemplazo termine cuando la llamada es bloqueante.
const SCRIPT_TIMEOUT: Duration = Duration::from_secs(180);

/// Lo que publica el servidor de actualizaciones en version.txt.
///
/// El texto es una linea por clave. Las lineas vacias y las que empiezan con # se ignoran.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UpdateManifest {
    /// La version publicada, por ejemplo "1.4.2".
    pub version: String,
    /// La URL del zip (o una ruta local, para pruebas y actualizaciones sin red).
    pub url: String,
    /// El SHA-256 del zip: 64 caracteres hexadecimales.
    pub sha256: String,
    /// Una linea de novedades; vacia si no hay nada que contar.
    pub notes: String,
    /// Una actualizacion obligatoria no ofrece "Despues".
    pub mandatory: bool,
}

/// Por que no se pudo comprobar o aplicar una actualizacion.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum UpdateError {
    /// La red fallo o la URL no es http/https.
    Network(String),
    /// El manifiesto no tiene la forma esperada.
    BadManifest(String),
    /// El zip descargado no tiene el SHA-256 que anuncia el manifiesto.
    BadHash { expected: String, got: String },
    /// Un archivo, un directorio o un proceso no se pudo abrir.
    Io(String),
    /// update.ps1 salio con un codigo distinto de cero.
    Script(String),
}

impl fmt::Display for UpdateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UpdateError::Network(detail) => write!(f, "red: {detail}"),
            UpdateError::BadManifest(detail) => write!(f, "manifiesto inválido: {detail}"),
            UpdateError::BadHash { expected, got } => {
                write!(f, "hash no coincide: esperado {expected}, obtenido {got}")
            }
            UpdateError::Io(detail) => write!(f, "io: {detail}"),
            UpdateError::Script(detail) => write!(f, "update.ps1: {detail}"),
        }
    }
}

impl std::error::Error for UpdateError {}

/// Lo que la ventana muestra del proceso de actualizacion.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum UpdateState {
    /// No se comprobo nada todavia: no se dibuja aviso.
    #[default]
    Idle,
    /// Hay una comprobacion en curso.
    Checking,
    /// Hay una version nueva lista para instalar.
    Available(UpdateManifest),
    /// El script esta reemplazando los archivos.
    Installing,
    /// La ultima comprobacion o instalacion fallo.
    Failed(String),
}

/// Lee un manifiesto clave=valor.
pub fn parse_manifest(text: &str) -> Result<UpdateManifest, UpdateError> {
    let mut version = None;
    let mut url = None;
    let mut sha256 = None;
    let mut notes = String::new();
    let mut mandatory = false;

    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        // Una linea con contenido y sin = es un manifiesto roto: ignorarla en silencio
        // deja al usuario con un "falta version" que no dice donde esta el problema.
        let Some((key, value)) = line.split_once('=') else {
            return Err(UpdateError::BadManifest(format!("línea sin signo igual: {line}")));
        };
        let key = key.trim().to_ascii_lowercase();
        let value = value.trim();
        match key.as_str() {
            "version" => version = Some(value.to_owned()),
            "url" => url = Some(value.to_owned()),
            "sha256" => sha256 = Some(value.to_ascii_lowercase()),
            "notes" => notes = value.to_owned(),
            "mandatory" => {
                mandatory = matches!(value.to_ascii_lowercase().as_str(), "true" | "1" | "yes" | "si");
            }
            _ => {}
        }
    }

    let version =
        version.filter(|v| !v.is_empty()).ok_or_else(|| UpdateError::BadManifest("falta versión".to_owned()))?;
    let url = url.filter(|v| !v.is_empty()).ok_or_else(|| UpdateError::BadManifest("falta url".to_owned()))?;
    let sha256 = sha256.filter(|v| !v.is_empty()).ok_or_else(|| UpdateError::BadManifest("falta sha256".to_owned()))?;
    if sha256.len() != 64 || !sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(UpdateError::BadManifest(format!(
            "sha256 inválido: se esperaban 64 caracteres hexadecimales, hay {}",
            sha256.len()
        )));
    }

    Ok(UpdateManifest { version, url, sha256, notes, mandatory })
}

/// La URL del manifiesto de una app: base/app/version.txt.
pub fn manifest_url_for(base: &str, app: &str) -> String {
    let base = base.trim().trim_end_matches('/');
    let app = app.trim().trim_matches('/');
    if app.is_empty() { format!("{base}/version.txt") } else { format!("{base}/{app}/version.txt") }
}

/// Compara dos versiones por sus componentes numericos, sin mirar el sufijo tras -.
///
/// "1.10.0" es mayor que "1.9.3", "1.2" es igual a "1.2.0" y una version con sufijo
/// ("1.2.3-beta") es menor que la misma version sin sufijo.
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    let (a_core, a_pre) = split_version(a);
    let (b_core, b_pre) = split_version(b);
    let a_parts: Vec<&str> = a_core.split('.').collect();
    let b_parts: Vec<&str> = b_core.split('.').collect();
    let len = a_parts.len().max(b_parts.len());
    for i in 0..len {
        let left = a_parts.get(i).map_or(0, |part| component(part));
        let right = b_parts.get(i).map_or(0, |part| component(part));
        match left.cmp(&right) {
            Ordering::Equal => {}
            order => return order,
        }
    }
    match (a_pre, b_pre) {
        (Some(left), Some(right)) => compare_pre(left, right),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

/// Compara el sufijo de prelanzamiento por segmentos separados por punto: el numero se
/// compara como numero ("rc10" es mayor que "rc9") y el texto como texto.
fn compare_pre(a: &str, b: &str) -> Ordering {
    let left: Vec<&str> = a.split('.').collect();
    let right: Vec<&str> = b.split('.').collect();
    for i in 0..left.len().max(right.len()) {
        let x = left.get(i).copied().unwrap_or("");
        let y = right.get(i).copied().unwrap_or("");
        let order = match (x.parse::<u64>(), y.parse::<u64>()) {
            (Ok(x), Ok(y)) => x.cmp(&y),
            _ => compare_alnum(x, y),
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    Ordering::Equal
}

/// Compara dos sufijos caracter por caracter. Cuando los dos lados estan en un tramo de
/// digitos, compara el numero completo: "rc10" es mayor que "rc9", cosa que el orden de
/// texto invierte.
fn compare_alnum(a: &str, b: &str) -> Ordering {
    let mut left = a.chars().peekable();
    let mut right = b.chars().peekable();
    loop {
        match (left.peek().copied(), right.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let mut xs = String::new();
                while let Some(c) = left.peek().copied() {
                    if !c.is_ascii_digit() {
                        break;
                    }
                    xs.push(c);
                    left.next();
                }
                let mut ys = String::new();
                while let Some(c) = right.peek().copied() {
                    if !c.is_ascii_digit() {
                        break;
                    }
                    ys.push(c);
                    right.next();
                }
                let order = match (xs.parse::<u64>(), ys.parse::<u64>()) {
                    (Ok(x), Ok(y)) => x.cmp(&y),
                    _ => xs.cmp(&ys),
                };
                if order != Ordering::Equal {
                    return order;
                }
            }
            (Some(x), Some(y)) => {
                if x != y {
                    return x.cmp(&y);
                }
                left.next();
                right.next();
            }
        }
    }
}

/// Si candidate es una version posterior a current.
pub fn is_newer(current: &str, candidate: &str) -> bool {
    compare_versions(current, candidate) == Ordering::Less
}

/// Corta la version en su parte numerica y el sufijo de prelanzamiento.
fn split_version(version: &str) -> (&str, Option<&str>) {
    let version = version.trim();
    let version = match version.strip_prefix('v').or_else(|| version.strip_prefix('V')) {
        Some(rest) if rest.starts_with(|c: char| c.is_ascii_digit()) => rest,
        _ => version,
    };
    match version.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (version, None),
    }
}

/// Un componente numerico. Lo que no es numero vale cero: una version basura no hace panico.
fn component(part: &str) -> u64 {
    part.parse::<u64>().unwrap_or_default()
}

/// Descarga url en memoria. Solo acepta http:// y https://, con un tope de 64 MB.
pub fn fetch(url: &str) -> Result<Vec<u8>, UpdateError> {
    let url = url.trim();
    if !is_http(url) {
        return Err(UpdateError::Network(format!("esquema no permitido: solo http o https ({url})")));
    }
    download_with_timeout(url, DOWNLOAD_TIMEOUT)
}

/// Corre la descarga en un hilo y abandona a los DOWNLOAD_TIMEOUT si no responde.
///
/// El hilo no se puede matar; si el servidor deja la conexion abierta sin datos, queda
/// vivo hasta que el sistema cierre el socket. Lo que se corta es la espera de la app,
/// que es lo que el usuario ve como "no responde".
fn download_with_timeout(url: &str, timeout: Duration) -> Result<Vec<u8>, UpdateError> {
    let (tx, rx) = mpsc::channel();
    let target = url.to_owned();
    std::thread::spawn(move || {
        drop(tx.send(download(&target)));
    });
    match rx.recv_timeout(timeout) {
        Ok(result) => result,
        Err(_) => Err(UpdateError::Network(format!(
            "la descarga no respondió en {} segundos",
            timeout.as_secs()
        ))),
    }
}

/// Si url empieza con un esquema http o https, sin distinguir mayusculas.
fn is_http(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

#[cfg(windows)]
#[link(name = "urlmon")]
unsafe extern "system" {
    fn URLDownloadToFileW(
        caller: *mut core::ffi::c_void,
        url: *const u16,
        file_name: *const u16,
        reserved: u32,
        callback: *mut core::ffi::c_void,
    ) -> i32;
}

#[cfg(windows)]
fn download(url: &str) -> Result<Vec<u8>, UpdateError> {
    use std::os::windows::ffi::OsStrExt;
    let path = temp_path("rune-update-download", "zip");
    let url_wide: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
    let file_wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    // SAFETY: las dos cadenas terminan en cero y viven hasta que vuelve la llamada; urlmon
    // escribe el archivo en la ruta indicada y no retiene los punteros.
    let result = unsafe {
        URLDownloadToFileW(std::ptr::null_mut(), url_wide.as_ptr(), file_wide.as_ptr(), 0, std::ptr::null_mut())
    };
    if result < 0 {
        drop(std::fs::remove_file(&path));
        return Err(UpdateError::Network(format!("URLDownloadToFileW fallo con 0x{:08X}", result as u32)));
    }
    let size = std::fs::metadata(&path).map_err(|e| {
        drop(std::fs::remove_file(&path));
        UpdateError::Io(format!("no se pudo leer {}: {e}", path.display()))
    })?;
    if size.len() > MAX_BYTES {
        drop(std::fs::remove_file(&path));
        return Err(UpdateError::Network(format!("la descarga supera el tope de 64 MB ({} bytes)", size.len())));
    }
    let bytes = std::fs::read(&path).map_err(|e| UpdateError::Io(format!("no se pudo leer {}: {e}", path.display())));
    drop(std::fs::remove_file(&path));
    bytes
}

#[cfg(not(windows))]
fn download(_url: &str) -> Result<Vec<u8>, UpdateError> {
    Err(UpdateError::Network("solo Windows".to_owned()))
}

/// Comprueba si hay una version nueva. Devuelve None si la publicada es la misma o vieja.
pub fn check_for_update(current: &str, manifest_url: &str) -> Result<Option<UpdateManifest>, UpdateError> {
    let bytes = fetch(manifest_url)?;
    let text =
        String::from_utf8(bytes).map_err(|_| UpdateError::BadManifest("el manifiesto no es UTF-8".to_owned()))?;
    let manifest = parse_manifest(&text)?;
    Ok(is_newer(current, &manifest.version).then_some(manifest))
}

/// Verifica el zip, lo guarda en %TEMP% y lanza scripts/update.ps1.
///
/// url puede ser http/https o una ruta local (una actualizacion copiada a mano). Si el hash
/// no coincide, devuelve UpdateError::BadHash antes de escribir el zip o ejecutar el script:
/// la instalacion queda intacta.
pub fn apply(manifest: &UpdateManifest, app_dir: &Path, exe: &str, restart: bool) -> Result<(), UpdateError> {
    prepare(manifest, app_dir, exe, restart, None)
}

/// Igual que apply, pero el script espera a que ESTE proceso termine antes de reemplazar
/// el exe y relanzarlo. Devuelve en cuanto el script arranca.
///
/// Es la forma correcta de actualizar desde la propia app: Windows no deja reemplazar un
/// exe en ejecucion, y lanzar el nuevo sin cerrar el viejo deja dos copias abiertas. La
/// app tiene que cerrarse despues de recibir Ok; si no, el script espera y avisa.
pub fn apply_and_exit(
    manifest: &UpdateManifest,
    app_dir: &Path,
    exe: &str,
    restart: bool,
) -> Result<(), UpdateError> {
    prepare(manifest, app_dir, exe, restart, Some(std::process::id()))
}

/// Descarga, verifica el hash y lanza el script. Con wait_pid el script espera a ese
/// proceso y la llamada no espera al script.
fn prepare(
    manifest: &UpdateManifest,
    app_dir: &Path,
    exe: &str,
    restart: bool,
    wait_pid: Option<u32>,
) -> Result<(), UpdateError> {
    let source = manifest.url.trim();
    let bytes = if is_http(source) {
        fetch(source)?
    } else {
        std::fs::read(Path::new(source)).map_err(|e| UpdateError::Io(format!("no se pudo leer {source}: {e}")))?
    };
    if bytes.len() as u64 > MAX_BYTES {
        return Err(UpdateError::Network(format!("el zip supera el tope de 64 MB ({} bytes)", bytes.len())));
    }
    let expected = manifest.sha256.trim().to_ascii_lowercase();
    let got = crate::sha256_hex(&bytes);
    if got != expected {
        return Err(UpdateError::BadHash { expected, got });
    }

    let zip = temp_path("rune-update-apply", "zip");
    std::fs::write(&zip, &bytes).map_err(|e| UpdateError::Io(format!("no se pudo escribir {}: {e}", zip.display())))?;
    let script = match locate_script(app_dir) {
        Ok(script) => script,
        Err(error) => {
            drop(std::fs::remove_file(&zip));
            return Err(error);
        }
    };

    let mut command = Command::new("powershell");
    command
        .arg("-NoProfile")
        .arg("-ExecutionPolicy")
        .arg("Bypass")
        .arg("-File")
        .arg(&script)
        .arg("-Url")
        .arg(&zip)
        .arg("-Sha256")
        .arg(&expected)
        .arg("-AppDir")
        .arg(app_dir)
        .arg("-Exe")
        .arg(exe);
    if restart {
        command.arg("-Restart");
    }
    if let Some(pid) = wait_pid {
        command.arg("-WaitPid").arg(pid.to_string());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: la app es grafica y el script no necesita una consola visible.
        command.creation_flags(0x0800_0000);
    }

    if wait_pid.is_some() {
        // Desprendido: el script espera a que este proceso muera. Esperarlo seria un
        // abrazo mortal, porque el proceso no muere hasta que apply_and_exit retorna.
        return match command.spawn() {
            Ok(_) => Ok(()),
            Err(error) => {
                drop(std::fs::remove_file(&zip));
                Err(UpdateError::Io(format!("no se pudo ejecutar powershell: {error}")))
            }
        };
    }

    // Bloqueante con tope: si el script se cuelga, la app no queda esperando para siempre.
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        drop(tx.send(command.output()));
    });
    let output = match rx.recv_timeout(SCRIPT_TIMEOUT) {
        Ok(Ok(output)) => output,
        Ok(Err(error)) => {
            drop(std::fs::remove_file(&zip));
            return Err(UpdateError::Io(format!("no se pudo ejecutar powershell: {error}")));
        }
        Err(_) => {
            drop(std::fs::remove_file(&zip));
            return Err(UpdateError::Network(format!(
                "el script de actualización no terminó en {} segundos",
                SCRIPT_TIMEOUT.as_secs()
            )));
        }
    };
    drop(std::fs::remove_file(&zip));

    if output.status.success() {
        return Ok(());
    }
    let mut detail = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stderr = stderr.trim();
    if !stderr.is_empty() {
        if !detail.is_empty() {
            detail.push('\n');
        }
        detail.push_str(stderr);
    }
    if detail.is_empty() {
        detail = format!("el script salio con {}", output.status);
    }
    Err(UpdateError::Script(detail))
}

/// Busca scripts/update.ps1 en la app o en el layout del repo (app_dir\..\..\scripts).
fn locate_script(app_dir: &Path) -> Result<PathBuf, UpdateError> {
    let direct = app_dir.join("scripts").join("update.ps1");
    if direct.is_file() {
        return Ok(direct);
    }
    let in_repo = app_dir.join("..").join("..").join("scripts").join("update.ps1");
    if in_repo.is_file() {
        return Ok(in_repo);
    }
    Err(UpdateError::Io(format!("no se encontro scripts\\update.ps1 en {}", app_dir.display())))
}

/// Una ruta unica en %TEMP%; no usa relojes ni numeros aleatorios.
fn temp_path(prefix: &str, extension: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir();
    loop {
        let n = NEXT.fetch_add(1, AtomicOrdering::Relaxed);
        let path = dir.join(format!("{prefix}-{}-{n}.{extension}", std::process::id()));
        if !path.exists() {
            return path;
        }
    }
}

/// Un aviso de una linea sobre la actualizacion.
///
/// Ejemplo de uso:
///
/// ```ignore
/// let notice = UpdateState::Available(manifest);
/// UpdateNotice::new(&notice)
///     .on_install(|app: &mut App| app.install())
///     .on_check(|app: &mut App| app.recheck())
///     .on_later(|app: &mut App| app.update = UpdateState::Idle)
///     .build(&kit);
/// ```
pub struct UpdateNotice {
    state: UpdateState,
    acts_check: Acts,
    acts_install: Acts,
    acts_later: Acts,
}

impl UpdateNotice {
    pub fn new(state: &UpdateState) -> UpdateNotice {
        UpdateNotice {
            state: state.clone(),
            acts_check: Acts::default(),
            acts_install: Acts::default(),
            acts_later: Acts::default(),
        }
    }
    /// Comprobar de nuevo (o reintentar despues de un error).
    pub fn on_check<S: 'static>(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.acts_check.press(f);
        self
    }
    /// Descargar y ejecutar el zip de la version disponible.
    pub fn on_install<S: 'static>(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.acts_install.press(f);
        self
    }
    /// Cerrar el aviso sin instalar.
    pub fn on_later<S: 'static>(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.acts_later.press(f);
        self
    }

    pub fn build(self, k: &Kit) -> El {
        let UpdateNotice { state, acts_check, acts_install, acts_later } = self;
        let c = &k.c;
        let (title, detail, role_colors, failed, actions) = match &state {
            UpdateState::Idle => return el().key("update-idle").w_full().h(0.0),
            UpdateState::Checking => {
                ("Buscando actualizaciones...".to_owned(), String::new(), c.info, false, Actions::None)
            }
            UpdateState::Available(manifest) => (
                format!("Versión {} disponible", manifest.version),
                manifest.notes.clone(),
                c.info,
                false,
                Actions::Available { later: !manifest.mandatory },
            ),
            UpdateState::Installing => {
                ("Instalando actualización…".to_owned(), String::new(), c.info, false, Actions::None)
            }
            UpdateState::Failed(error) => {
                ("No se pudo actualizar".to_owned(), error.clone(), c.danger, true, Actions::Retry)
            }
        };

        // El tema moderno es plano (su documentacion apaga sheen); el de Win7 conserva el
        // bisel y, con el, el borde de 1 punto.
        let border = k.sheen.then_some((1.0, if failed { role_colors.border } else { c.border_base }));
        let inverted = role_colors.bg.luminance() < 0.3;
        let title_ink = if failed { role_colors.fg } else { c.text_base };
        let detail_ink = if failed { if inverted { role_colors.fg } else { c.text_base } } else { c.text_muted };

        let mut band = row()
            .key("update-notice")
            .role(if failed { "alert" } else { "status" })
            .label(title.clone())
            .w_full()
            .items_stretch()
            .radius(k.radius.sm)
            .fill(if failed { role_colors.bg } else { c.layer_02 })
            .clip_soft(0.0)
            .child(
                el().key("update-accent")
                    .w(3.0)
                    .corners([k.radius.sm, 0.0, 0.0, k.radius.sm])
                    .fill(role_colors.icon)
                    .a11y_hidden(),
            );
        if let Some((width, color)) = border {
            band = band.border(width, color);
        }

        let mut content = row()
            .key("update-content")
            .grow(1.0)
            .min_w(0.0)
            .gap(10.0)
            .center_y()
            .px(10.0)
            .py(7.0)
            .child(text(title).key("update-title").font(k.ty.ui_medium).color(title_ink).a11y_hidden());
        if !detail.is_empty() {
            let key = if failed { "update-error" } else { "update-notes" };
            content = content.child(
                text(truncate_ellipsis(&detail, 96))
                    .key(key)
                    .font(k.ty.ui_compact)
                    .color(detail_ink)
                    .truncate()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .a11y_hidden(),
            );
        } else {
            content = content.child(el().grow(1.0));
        }

        let mut buttons = row().key("update-actions").gap(6.0).center_y().shrink();
        match actions {
            Actions::Available { later } => {
                let install = Button::primary("Instalar").control_size(ControlSize::Small).build(k);
                buttons = buttons.child(acts_install.apply(install, true).key("update-install"));
                if later {
                    let dismiss = Button::ghost("Después").control_size(ControlSize::Small).build(k);
                    buttons = buttons.child(acts_later.apply(dismiss, true).key("update-later"));
                }
            }
            Actions::Retry => {
                // Sobre el rojo del rol danger, el acento del kit no se lee: el boton toma la
                // superficie de contraste (negro en claro, blanco en oscuro).
                let retry = Button::contrast("Reintentar").control_size(ControlSize::Small).build(k);
                buttons = buttons.child(acts_check.apply(retry, true).key("update-install"));
                let dismiss = Button::ghost("Después").control_size(ControlSize::Small).build(k);
                buttons = buttons.child(acts_later.apply(dismiss, true).key("update-later"));
            }
            Actions::None => {}
        }
        band.child(content.child(buttons))
    }
}

/// Los botones que dibuja cada estado.
enum Actions {
    None,
    Available { later: bool },
    Retry,
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use rune::{Cx, Env, Runtime, col};

    use super::*;

    fn sample() -> UpdateManifest {
        UpdateManifest {
            version: "1.4.2".to_owned(),
            url: "https://ejemplo.com/app/1.4.2.zip".to_owned(),
            sha256: "0".repeat(64),
            notes: "Corrige el cierre al imprimir tickets largos.".to_owned(),
            mandatory: false,
        }
    }

    #[test]
    fn una_linea_sin_igual_es_un_manifiesto_roto() {
        let texto = "version=1.0.0\nurl=https://e/a.zip\nsha256=1111111111111111111111111111111111111111111111111111111111111111\nbasura\n";
        assert!(matches!(parse_manifest(texto), Err(UpdateError::BadManifest(_))));
    }

    #[test]
    fn el_sufijo_de_prelanzamiento_compara_por_numero() {
        assert!(is_newer("1.0.0-rc9", "1.0.0-rc10"));
        assert!(is_newer("1.0.0-beta.2", "1.0.0-beta.10"));
        // Una version con sufijo es menor que la misma sin sufijo.
        assert!(is_newer("1.0.0-beta", "1.0.0"));
        assert!(!is_newer("1.0.0", "1.0.0-beta"));
    }

    #[test]
    fn parse_manifest_completo() {
        let text = "version=1.4.2\nurl=https://ejemplo.com/app.zip\nsha256=ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789\nnotes=Arregla la impresion\nmandatory=true\n";
        let manifest = parse_manifest(text).expect("manifiesto valido");
        assert_eq!(manifest.version, "1.4.2");
        assert_eq!(manifest.url, "https://ejemplo.com/app.zip");
        assert_eq!(manifest.sha256, "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789");
        assert_eq!(manifest.notes, "Arregla la impresion");
        assert!(manifest.mandatory);
    }

    #[test]
    fn parse_manifest_ignora_comentarios_y_lineas_vacias() {
        let text = "# publicado por el servidor\n\n  version = 2.0.1  \n\n# el zip\nurl=https://ejemplo.com/2.0.1.zip\nsha256=1111111111111111111111111111111111111111111111111111111111111111\n\n";
        let manifest = parse_manifest(text).expect("manifiesto con comentarios");
        assert_eq!(manifest.version, "2.0.1");
        assert_eq!(manifest.notes, "");
        assert!(!manifest.mandatory);
    }

    #[test]
    fn parse_manifest_sin_version_es_bad_manifest() {
        let text = "url=https://ejemplo.com/app.zip\nsha256=1111111111111111111111111111111111111111111111111111111111111111\n";
        assert!(matches!(parse_manifest(text), Err(UpdateError::BadManifest(_))));
    }

    #[test]
    fn parse_manifest_con_sha_de_63_caracteres_es_bad_manifest() {
        let text = "version=1.0.0\nurl=https://ejemplo.com/app.zip\nsha256=111111111111111111111111111111111111111111111111111111111111111\n";
        assert!(matches!(parse_manifest(text), Err(UpdateError::BadManifest(_))));
    }

    #[test]
    fn parse_manifest_normaliza_el_sha_a_minusculas() {
        let text = "version=1.0.0\nurl=https://ejemplo.com/app.zip\nsha256=AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA\n";
        let manifest = parse_manifest(text).expect("sha en mayusculas");
        assert_eq!(manifest.sha256, "a".repeat(64));
    }

    #[test]
    fn compare_versions_es_numerica_por_componente() {
        assert_eq!(compare_versions("1.10.0", "1.9.3"), Ordering::Greater);
        assert_eq!(compare_versions("1.9.3", "1.10.0"), Ordering::Less);
        assert_eq!(compare_versions("2.0.0", "1.99.99"), Ordering::Greater);
        assert_eq!(compare_versions("1.2", "1.2.0"), Ordering::Equal);
        assert_eq!(compare_versions("1.2.3-beta", "1.2.3"), Ordering::Less);
        assert_eq!(compare_versions("1.2.3", "1.2.3-beta"), Ordering::Greater);
        assert_eq!(compare_versions("banana", "0.0.0"), Ordering::Equal);
        assert_eq!(compare_versions("", ""), Ordering::Equal);
    }

    #[test]
    fn is_newer_en_los_dos_sentidos() {
        assert!(is_newer("1.4.1", "1.4.2"));
        assert!(!is_newer("1.4.2", "1.4.1"));
        assert!(!is_newer("1.4.2", "1.4.2"));
        assert!(!is_newer("1.10.0", "1.9.3"));
        assert!(is_newer("1.9.3", "1.10.0"));
    }

    #[test]
    fn manifest_url_for_arma_la_ruta_de_la_app() {
        assert_eq!(
            manifest_url_for("https://ejemplo.com/apps", "facturas"),
            "https://ejemplo.com/apps/facturas/version.txt"
        );
        assert_eq!(
            manifest_url_for("https://ejemplo.com/apps/", "facturas"),
            "https://ejemplo.com/apps/facturas/version.txt"
        );
    }

    #[test]
    fn fetch_rechaza_esquemas_que_no_son_http() {
        assert!(matches!(fetch("file:///C:/Windows/win.ini"), Err(UpdateError::Network(_))));
        assert!(matches!(fetch("ftp://ejemplo.com/app.zip"), Err(UpdateError::Network(_))));
        assert!(matches!(fetch("FILE:///C:/Windows/win.ini"), Err(UpdateError::Network(_))));
    }

    #[cfg(windows)]
    #[test]
    fn apply_con_hash_malo_no_ejecuta_el_script() {
        let root = test_dir("bad-hash");
        let app = root.join("app");
        fs::create_dir_all(app.join("scripts")).expect("crear app/scripts");
        let zip = root.join("update.zip");
        let payload = b"esto no es un zip";
        fs::write(&zip, payload).expect("escribir zip local");
        let witness = root.join("witness.txt");
        let script = format!(
            "param([string]$Url,[string]$Sha256,[string]$AppDir,[string]$Exe,[switch]$Restart)\nSet-Content -LiteralPath '{}' -Value 'ran'\n",
            witness.display().to_string().replace('\'', "''")
        );
        fs::write(app.join("scripts").join("update.ps1"), script).expect("escribir script");

        let actual = crate::sha256_hex(payload);
        let mut manifest = sample();
        manifest.url = zip.display().to_string();
        manifest.sha256 =
            if actual.starts_with('0') { format!("1{}", &actual[1..]) } else { format!("0{}", &actual[1..]) };

        let error = apply(&manifest, &app, "app.exe", false).expect_err("el hash malo debe fallar");
        assert!(matches!(error, UpdateError::BadHash { .. }), "fue {error:?}");
        assert!(!witness.exists(), "el script no debe haberse ejecutado");
        drop(fs::remove_dir_all(&root));
    }

    #[cfg(windows)]
    #[test]
    fn apply_con_hash_bueno_pasa_los_argumentos_al_script() {
        let root = test_dir("good-hash");
        let app = root.join("app");
        fs::create_dir_all(app.join("scripts")).expect("crear app/scripts");
        let zip = root.join("update.zip");
        let payload = b"zip de prueba";
        fs::write(&zip, payload).expect("escribir zip local");
        let witness = root.join("witness.txt");
        let script = format!(
            "param([string]$Url,[string]$Sha256,[string]$AppDir,[string]$Exe,[switch]$Restart)\nSet-Content -LiteralPath '{}' -Encoding ASCII -Value ($Url + '|' + $Sha256 + '|' + $AppDir + '|' + $Exe + '|' + $Restart)\n",
            witness.display().to_string().replace('\'', "''")
        );
        fs::write(app.join("scripts").join("update.ps1"), script).expect("escribir script");

        let mut manifest = sample();
        manifest.url = zip.display().to_string();
        manifest.sha256 = crate::sha256_hex(payload);

        apply(&manifest, &app, "facturas.exe", true).expect("apply con hash bueno");
        let text = fs::read_to_string(&witness).expect("leer testigo");
        let parts: Vec<&str> = text.trim().split('|').collect();
        assert_eq!(parts.len(), 5, "argumentos: {text}");
        assert!(parts[0].ends_with(".zip"), "el zip temporal: {}", parts[0]);
        assert_eq!(parts[1], manifest.sha256);
        assert_eq!(parts[2], app.display().to_string());
        assert_eq!(parts[3], "facturas.exe");
        assert_eq!(parts[4], "True");
        assert!(!Path::new(parts[0]).exists(), "apply borra su copia temporal");
        drop(fs::remove_dir_all(&root));
    }

    #[cfg(windows)]
    fn test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rune-kit-update-test-{}-{name}", std::process::id()));
        drop(fs::remove_dir_all(&dir));
        fs::create_dir_all(&dir).expect("crear directorio de prueba");
        dir
    }

    fn available_view(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::modern(false);
        let state = UpdateState::Available(sample());
        col().w_full().padding(12.0).fill(k.c.page).child(
            UpdateNotice::new(&state)
                .on_check(|_: &mut ()| {})
                .on_install(|_: &mut ()| {})
                .on_later(|_: &mut ()| {})
                .build(&k),
        )
    }

    fn failed_view(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::modern(true);
        let state = UpdateState::Failed("No hay conexion con el servidor.".to_owned());
        col().w_full().padding(12.0).fill(k.c.page).child(
            UpdateNotice::new(&state)
                .on_check(|_: &mut ()| {})
                .on_install(|_: &mut ()| {})
                .on_later(|_: &mut ()| {})
                .build(&k),
        )
    }

    fn idle_view(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::modern(false);
        col().w_full().padding(12.0).fill(k.c.page).child(UpdateNotice::new(&UpdateState::Idle).build(&k))
    }

    fn render(view: fn(&(), &mut Cx<()>) -> El, size: (f32, f32), dark: bool) -> Vec<rune::ElementInfo> {
        let mut rt = Runtime::new((), view, size, Env::new(dark, 1.0));
        rt.frame(0.0);
        rt.elements()
    }

    fn has_key(elements: &[rune::ElementInfo], key: &str) -> bool {
        elements.iter().any(|e| e.key.as_deref() == Some(key))
    }

    #[test]
    fn aviso_available_es_una_banda_info_con_instalar_y_despues() {
        let elements = render(available_view, (640.0, 120.0), false);
        let k = Kit::modern(false);
        let notice = elements.iter().find(|e| e.key.as_deref() == Some("update-notice")).expect("falta el aviso");
        assert_eq!(notice.fill, k.c.layer_02, "el fondo es la capa del kit");
        assert_eq!(notice.role, "status");
        let title = elements.iter().find(|e| e.key.as_deref() == Some("update-title")).expect("falta el titulo");
        assert_eq!(title.text_color, Some(k.c.text_base));
        let accent =
            elements.iter().find(|e| e.key.as_deref() == Some("update-accent")).expect("falta la barra de acento");
        assert_eq!(accent.fill, k.c.info.icon);
        assert!(has_key(&elements, "update-install"), "falta Instalar");
        assert!(has_key(&elements, "update-later"), "falta Despues");
        assert!(has_key(&elements, "update-title"));
        assert!(has_key(&elements, "update-notes"));
    }

    #[test]
    fn aviso_failed_es_una_banda_danger_con_reintentar() {
        let elements = render(failed_view, (640.0, 120.0), true);
        let k = Kit::modern(true);
        let notice = elements.iter().find(|e| e.key.as_deref() == Some("update-notice")).expect("falta el aviso");
        assert_eq!(notice.fill, k.c.danger.bg, "el fondo es el rol danger");
        assert_eq!(notice.role, "alert");
        let title = elements.iter().find(|e| e.key.as_deref() == Some("update-title")).expect("falta el titulo");
        assert_eq!(title.text_color, Some(k.c.danger.fg));
        let accent =
            elements.iter().find(|e| e.key.as_deref() == Some("update-accent")).expect("falta la barra de acento");
        assert_eq!(accent.fill, k.c.danger.icon);
        assert!(has_key(&elements, "update-error"), "falta el mensaje de error");
        assert!(has_key(&elements, "update-install"), "falta Reintentar");
        let retry = elements.iter().find(|e| e.key.as_deref() == Some("update-install")).expect("falta Reintentar");
        assert_eq!(retry.label.as_deref(), Some("Reintentar"));
    }

    #[test]
    fn aviso_idle_no_dibuja_nada() {
        let elements = render(idle_view, (640.0, 120.0), false);
        assert!(!has_key(&elements, "update-notice"), "Idle no dibuja el aviso");
        assert!(!has_key(&elements, "update-install"));
        let idle =
            elements.iter().find(|e| e.key.as_deref() == Some("update-idle")).expect("falta el marcador de Idle");
        assert_eq!(idle.rect[3], 0.0, "Idle no ocupa alto");
    }
}
