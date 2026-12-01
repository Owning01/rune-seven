//! Autoactualizacion sin dependencias HTTP: manifiesto, comparacion de versiones, descarga
//! por urlmon, aviso en pantalla e instalacion.
//!
//! Hay dos caminos, y el manifiesto elige con `kind=exe` (o una URL terminada en `.exe`):
//!
//! - **exe**: un solo archivo, sin zip y sin PowerShell. Se descarga a `<app>\<exe>.new`,
//!   se verifica y se instala con dos renombres. Windows deja renombrar un exe en ejecucion,
//!   asi que la app se reemplaza a si misma en milisegundos.
//! - **zip**: el paquete entero con `scripts/update.ps1`, que espera a que la app muera,
//!   extrae, reemplaza y relanza.
//!
//! Para que la actualizacion sea inmediata, el flujo corto es [Autoupdate]: consulta,
//! descarga y verifica en un hilo aparte mientras la app anda. Cuando el usuario toca
//! "Instalar", el paquete ya esta en disco y solo quedan los renombres.
//!
//! El flujo manual es:
//!
//! 1. [manifest_url_for] arma la URL del manifiesto de la app.
//! 2. [check_for_update] descarga y parsea el manifiesto; devuelve Some solo si hay version nueva.
//! 3. La app dibuja [UpdateNotice] con el estado que tiene, o usa [Autoupdate] para todo.
//! 4. [apply] o [apply_and_exit] instalan y relanzan.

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
/// Cómo viaja la versión nueva.
///
/// `Exe` es el camino rápido: un solo archivo, sin zip ni PowerShell, y el reemplazo son
/// dos renombres (milisegundos). `Zip` sigue existiendo para paquetes con DLLs, datos o
/// varios archivos, y lo instala `scripts/update.ps1`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PackageKind {
    /// El paquete es el exe de la app.
    Exe,
    /// El paquete es un zip con la app entera.
    Zip,
}

impl PackageKind {
    /// La extensión de la URL decide, salvo que el manifiesto diga `kind=`.
    /// Una URL sin extensión se trata como zip: es lo que publicaban los manifiestos viejos.
    pub fn from_url(url: &str) -> PackageKind {
        let path = url.split(['?', '#']).next().unwrap_or(url).trim_end();
        if path.to_ascii_lowercase().ends_with(".exe") {
            PackageKind::Exe
        } else {
            PackageKind::Zip
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UpdateManifest {
    /// La version publicada, por ejemplo "1.4.2".
    pub version: String,
    /// La URL del paquete (o una ruta local, para pruebas y actualizaciones sin red).
    pub url: String,
    /// El SHA-256 del paquete: 64 caracteres hexadecimales.
    pub sha256: String,
    /// Una linea de novedades; vacia si no hay nada que contar.
    pub notes: String,
    /// Una actualizacion obligatoria no ofrece "Despues".
    pub mandatory: bool,
    /// Tamaño del paquete en bytes, si el servidor lo publica. 0 = no se comprueba.
    pub size: u64,
    /// Si el paquete es el exe solo o un zip.
    pub kind: PackageKind,
}

/// Por que no se pudo comprobar o aplicar una actualizacion.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum UpdateError {
    /// La red fallo o la URL no es http/https.
    Network(String),
    /// El manifiesto no tiene la forma esperada.
    BadManifest(String),
    /// El paquete descargado no tiene el SHA-256 que anuncia el manifiesto.
    BadHash { expected: String, got: String },
    /// El paquete descargado no tiene el tamaño que anuncia el manifiesto.
    BadSize { expected: u64, got: u64 },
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
            UpdateError::BadSize { expected, got } => {
                write!(f, "tamaño no coincide: esperado {expected} bytes, hay {got}")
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
    /// La version publicada es la misma o vieja: no hay nada que ofrecer.
    UpToDate,
    /// Hay una version nueva y el paquete todavia no esta en disco (un zip, que baja
    /// `update.ps1` al instalar).
    Available(UpdateManifest),
    /// El paquete se esta bajando a la carpeta de la app. `percent` es None si el manifiesto
    /// no publica `size`.
    Downloading { version: String, percent: Option<u8>, mandatory: bool },
    /// El paquete ya esta verificado en disco: instalar son dos renombres.
    Ready { version: String, mandatory: bool },
    /// El script esta reemplazando los archivos.
    Installing,
    /// La ultima comprobacion o instalacion fallo.
    Failed(String),
}

/// Etapa de [Autoupdate]. Es `Copy` para consultarla cada cuadro sin reservar memoria.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UpdateStage {
    /// Todavía se consulta el manifiesto.
    Checking,
    /// La versión publicada es la misma o más vieja.
    UpToDate,
    /// Hay versión nueva y el paquete se está bajando.
    Downloading,
    /// El paquete está verificado en disco: instalar son dos renombres.
    Ready,
    /// Falló la consulta o la descarga.
    Failed,
}

/// Lee un manifiesto clave=valor.
pub fn parse_manifest(text: &str) -> Result<UpdateManifest, UpdateError> {
    let mut version = None;
    let mut url = None;
    let mut sha256 = None;
    let mut notes = String::new();
    let mut mandatory = false;
    let mut size = 0u64;
    let mut kind = None;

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
            "size" => {
                size = value
                    .parse::<u64>()
                    .map_err(|_| UpdateError::BadManifest(format!("size no es un número: {value}")))?;
            }
            "kind" => {
                kind = Some(match value.to_ascii_lowercase().as_str() {
                    "exe" => PackageKind::Exe,
                    "zip" => PackageKind::Zip,
                    other => {
                        return Err(UpdateError::BadManifest(format!("kind desconocido: {other}")));
                    }
                });
            }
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

    let kind = kind.unwrap_or_else(|| PackageKind::from_url(&url));
    Ok(UpdateManifest { version, url, sha256, notes, mandatory, size, kind })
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

/// Descarga una URL a un archivo (o copia una ruta local) sin pasar por memoria.
///
/// Devuelve los bytes escritos. Escribir directo en la carpeta de la app deja el paquete en
/// el mismo volumen, asi el reemplazo final es un `rename` instantaneo y no una copia.
///
/// La descarga corre en un hilo con un tope de espera: urlmon no acepta timeout propio y un
/// servidor que acepta la conexion y calla colgaria la app.
pub fn fetch_to_file(url: &str, dest: impl AsRef<Path>) -> Result<u64, UpdateError> {
    let url = url.trim();
    let dest = dest.as_ref();
    if !is_http(url) {
        return std::fs::copy(url, dest)
            .map_err(|error| UpdateError::Io(format!("no se pudo copiar {url}: {error}")));
    }
    let (tx, rx) = mpsc::channel();
    let target = url.to_owned();
    let path = dest.to_path_buf();
    std::thread::spawn(move || {
        drop(tx.send(urlmon_to_file(&target, &path)));
    });
    match rx.recv_timeout(DOWNLOAD_TIMEOUT) {
        Ok(result) => result,
        Err(_) => Err(UpdateError::Network(format!(
            "la descarga no respondió en {} segundos",
            DOWNLOAD_TIMEOUT.as_secs()
        ))),
    }
}

/// Comprueba tamaño y SHA-256 de un archivo ya descargado contra el manifiesto.
///
/// Tambien borra el archivo cuando no coincide: un `.new` a medio bajar en la carpeta de la
/// app confundiria a la proxima actualizacion.
pub fn verify_file(manifest: &UpdateManifest, path: impl AsRef<Path>) -> Result<u64, UpdateError> {
    let path = path.as_ref();
    let size = std::fs::metadata(path)
        .map_err(|error| UpdateError::Io(format!("no se pudo leer {}: {error}", path.display())))?
        .len();
    if size > MAX_BYTES {
        drop(std::fs::remove_file(path));
        return Err(UpdateError::Network(format!("el paquete supera el tope de 64 MB ({size} bytes)")));
    }
    if manifest.size != 0 && manifest.size != size {
        drop(std::fs::remove_file(path));
        return Err(UpdateError::BadSize { expected: manifest.size, got: size });
    }
    let got = crate::sha256_file(path)
        .map_err(|error| UpdateError::Io(format!("no se pudo leer {}: {error}", path.display())))?;
    if got != manifest.sha256 {
        drop(std::fs::remove_file(path));
        return Err(UpdateError::BadHash { expected: manifest.sha256.clone(), got });
    }
    Ok(size)
}

/// Reemplaza el exe de la app por otro ya verificado y, si se pide, relanza.
///
/// Son dos renombres y un `spawn`: milisegundos, sin PowerShell, sin zip y sin copiar el
/// archivo si esta en el mismo volumen. Windows deja renombrar un exe en ejecucion (lo que
/// no deja es borrarlo), asi que la app puede actualizarse a si misma sin un proceso aparte.
///
/// El exe viejo queda como `<exe>.old-<pid>`; lo borra [cleanup_stale_exe] en el proximo
/// arranque. Si el segundo renombre falla, el primero se deshace y la instalacion queda como
/// estaba.
pub fn install_exe(
    new_exe: impl AsRef<Path>,
    app_dir: impl AsRef<Path>,
    exe: &str,
    relaunch: bool,
) -> Result<(), UpdateError> {
    let new_exe = new_exe.as_ref();
    let app_dir = app_dir.as_ref();
    let target = app_dir.join(exe);
    if !new_exe.is_file() {
        return Err(UpdateError::Io(format!("no existe el paquete {}", new_exe.display())));
    }
    if !target.is_file() {
        return Err(UpdateError::Io(format!("no existe el exe a reemplazar: {}", target.display())));
    }
    let backup = app_dir.join(format!("{exe}.old-{}", std::process::id()));
    std::fs::rename(&target, &backup).map_err(|error| {
        UpdateError::Io(format!(
            "no se pudo apartar {}: {error}. Si la app esta en Program Files, necesita permisos de administrador",
            target.display()
        ))
    })?;
    if let Err(error) = move_file(new_exe, &target) {
        drop(std::fs::rename(&backup, &target));
        return Err(error);
    }
    if relaunch {
        relaunch_after_exit(&target)?;
    }
    Ok(())
}

/// El argumento que marca un proceso relanzador. No se documenta al usuario: lo pone
/// [install_exe] y lo consume [handle_relaunch].
pub const RELAUNCH_FLAG: &str = "--rune-relaunch-after-update";

/// Relanza la app cuando el proceso viejo termina, sin PowerShell ni esperas a ciegas.
///
/// La ventana nueva tiene que esperar a que la vieja suelte el mutex de instancia única: si
/// arranca antes, se cierra sola y la app parece no volver nunca. El relanzador es la misma
/// app arrancada con [RELAUNCH_FLAG], el PID del padre y su ruta: espera con
/// `WaitForSingleObject` (sin consumir CPU) y recién entonces abre la app de verdad.
fn relaunch_after_exit(target: &Path) -> Result<(), UpdateError> {
    let flag = RELAUNCH_FLAG.to_string();
    let target_arg = target.display().to_string();
    Command::new(target)
        .arg(flag)
        .arg(std::process::id().to_string())
        .arg(target_arg)
        .spawn()
        .map_err(|error| UpdateError::Io(format!("no se pudo relanzar {}: {error}", target.display())))?;
    Ok(())
}

/// Si este proceso es el relanzador de una actualización, espera al padre y abre la app.
///
/// Llamar como primera línea de `main`, antes de crear la ventana:
///
/// ```ignore
/// fn main() {
///     rune_kit::update::handle_relaunch();
///     // ... la app de siempre
/// }
/// ```
///
/// Devuelve `false` en un arranque normal. Si es un relanzamiento, no vuelve: abre la app y
/// termina este proceso.
pub fn handle_relaunch() -> bool {
    let args: Vec<String> = std::env::args().collect();
    let Some(index) = args.iter().position(|arg| arg == RELAUNCH_FLAG) else {
        return false;
    };
    let Some(pid) = args.get(index + 1).and_then(|pid| pid.trim().parse::<u32>().ok()) else {
        return false;
    };
    let exe = args.get(index + 2).cloned().unwrap_or_else(|| args[0].clone());
    // 120 s: lo que tarda una app en soltar el mutex al cerrarse. Si el padre se colgó, no
    // se espera para siempre: se abre igual y el mutex decide.
    wait_for_exit(pid, std::time::Duration::from_secs(120));
    if let Ok(path) = std::fs::canonicalize(&exe) {
        drop(Command::new(path).spawn());
    }
    std::process::exit(0);
}

/// Espera a que el proceso `pid` termine. Devuelve true si terminó antes del tope.
#[cfg(windows)]
fn wait_for_exit(pid: u32, timeout: std::time::Duration) -> bool {
    const SYNCHRONIZE: u32 = 0x0010_0000;
    const WAIT_OBJECT_0: u32 = 0;
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut core::ffi::c_void;
        fn WaitForSingleObject(handle: *mut core::ffi::c_void, millis: u32) -> u32;
        fn CloseHandle(handle: *mut core::ffi::c_void) -> i32;
    }
    // SAFETY: el handle se cierra apenas se usa; `WaitForSingleObject` sobre un handle
    // invalido devuelve un codigo distinto de cero y no toca memoria. `OpenProcess` con un
    // PID inexistente devuelve null, que se comprueba antes de usar el handle.
    unsafe {
        let handle = OpenProcess(SYNCHRONIZE, 0, pid);
        if handle.is_null() {
            return true; // ya no existe
        }
        let millis = timeout.as_millis().min(u32::MAX as u128) as u32;
        let code = WaitForSingleObject(handle, millis);
        CloseHandle(handle);
        code == WAIT_OBJECT_0
    }
}

#[cfg(not(windows))]
fn wait_for_exit(_pid: u32, _timeout: std::time::Duration) -> bool {
    true
}

/// Mueve un archivo; si el destino esta en otro volumen, copia y borra el origen.
fn move_file(from: &Path, to: &Path) -> Result<(), UpdateError> {
    match std::fs::rename(from, to) {
        Ok(()) => Ok(()),
        Err(_) => {
            std::fs::copy(from, to)
                .map_err(|error| UpdateError::Io(format!("no se pudo copiar a {}: {error}", to.display())))?;
            drop(std::fs::remove_file(from));
            Ok(())
        }
    }
}

/// Borra los `<exe>.old-*` y los `<exe>.new` que dejaron actualizaciones anteriores.
///
/// Llamar al arrancar, antes de comprobar si hay una version nueva. Devuelve cuantos archivos
/// borro (los que todavia estan abiertos por otro proceso quedan para la proxima).
pub fn cleanup_stale_exe(app_dir: impl AsRef<Path>) -> usize {
    let Ok(entries) = std::fs::read_dir(app_dir) else {
        return 0;
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        let stale = name.contains(".exe.old") || name.ends_with(".exe.new");
        if stale && std::fs::remove_file(entry.path()).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// Traduce los HRESULT de urlmon/WinINet que aparecen en la practica.
///
/// El hex se sigue mostrando al final: sirve para buscar el caso raro, pero el texto es lo
/// que el usuario entiende.
fn explain_hresult(code: i32) -> &'static str {
    match code as u32 {
        0x8007_0005 => "no hay permiso para escribir en la carpeta de la app (¿está en Program Files?)",
        0x8007_0003 => "no se encontró la carpeta donde bajar el paquete",
        0x8007_0070 => "no hay espacio en disco para el paquete",
        0x800C_0002 => "la URL del manifiesto no es válida",
        0x800C_0004 | 0x800C_0005 => "no se pudo conectar con el servidor",
        0x800C_0006 => "el servidor respondió que el archivo no existe",
        0x800C_0008 => "la descarga se cortó",
        0x800C_0009 => "el servidor pide usuario y contraseña",
        0x800C_000B => "el servidor no respondió a tiempo",
        0x800C_000D => "el servidor no habla un protocolo conocido",
        0x800C_000E => "la conexión no es segura (TLS) o el certificado no es válido",
        0x800C_0014 => "el servidor redirigió a una dirección que no se pudo seguir",
        12002 => "el servidor no respondió a tiempo",
        12006 => "el servidor cortó la conexión",
        12007 => "no se pudo resolver el nombre del servidor (DNS)",
        12029 => "no se pudo conectar con el servidor",
        12030 => "la conexión se interrumpió",
        12031 => "la conexión se cerró sin respuesta",
        _ => "la descarga falló",
    }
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
fn urlmon_to_file(url: &str, path: &Path) -> Result<u64, UpdateError> {
    use std::os::windows::ffi::OsStrExt;
    let url_wide: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
    let file_wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    // SAFETY: las dos cadenas terminan en cero y viven hasta que vuelve la llamada; urlmon
    // escribe el archivo en la ruta indicada y no retiene los punteros.
    let result = unsafe {
        URLDownloadToFileW(std::ptr::null_mut(), url_wide.as_ptr(), file_wide.as_ptr(), 0, std::ptr::null_mut())
    };
    if result < 0 {
        drop(std::fs::remove_file(path));
        // urlmon devuelve un HRESULT: el hex solo no le dice nada al usuario final.
        return Err(UpdateError::Network(format!("{} (0x{:08X})", explain_hresult(result), result as u32)));
    }
    // urlmon puede devolver exito y no dejar archivo cuando la carpeta no se puede escribir
    // (por ejemplo, una app en Program Files sin elevacion): se dice eso en vez del error
    // crudo del sistema.
    let size = std::fs::metadata(path)
        .map_err(|error| {
            drop(std::fs::remove_file(path));
            UpdateError::Io(format!(
                "no se pudo escribir el paquete en {}: urlmon no creó el archivo ({error}). Si la app está en Program Files, necesita permisos de administrador",
                path.display()
            ))
        })?
        .len();
    if size > MAX_BYTES {
        drop(std::fs::remove_file(path));
        return Err(UpdateError::Network(format!("la descarga supera el tope de 64 MB ({size} bytes)")));
    }
    Ok(size)
}

#[cfg(not(windows))]
fn urlmon_to_file(_url: &str, _path: &Path) -> Result<u64, UpdateError> {
    Err(UpdateError::Network("solo Windows".to_owned()))
}

#[cfg(windows)]
fn download(url: &str) -> Result<Vec<u8>, UpdateError> {
    let path = temp_path("rune-update-download", "zip");
    let bytes = urlmon_to_file(url, &path)
        .and_then(|_| std::fs::read(&path).map_err(|error| UpdateError::Io(format!("no se pudo leer {}: {error}", path.display()))));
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
///
/// Con un manifiesto `kind=exe` (o una URL terminada en `.exe`) no usa el script: descarga a
/// `<app>\<exe>.new`, verifica y hace dos renombres. Ver [install_exe].
pub fn apply(manifest: &UpdateManifest, app_dir: &Path, exe: &str, restart: bool) -> Result<(), UpdateError> {
    prepare(manifest, app_dir, exe, restart, None)
}

/// Actualiza desde la propia app y deja todo listo para cerrarse.
///
/// Con `kind=exe` es instantáneo: descarga a la carpeta de la app, verifica, renombra el exe
/// en ejecución y relanza. Windows deja renombrar un exe abierto, así que no hace falta
/// esperar a morir ni lanzar PowerShell. La app tiene que hacer `std::process::exit(0)` en la
/// línea siguiente: si sigue viva, quedan dos instancias por unos milisegundos.
///
/// Con un zip sigue lanzando `scripts/update.ps1` con el PID: el script espera a que la app
/// muera, extrae, reemplaza y relanza.
pub fn apply_and_exit(
    manifest: &UpdateManifest,
    app_dir: &Path,
    exe: &str,
    restart: bool,
) -> Result<(), UpdateError> {
    prepare(manifest, app_dir, exe, restart, Some(std::process::id()))
}

/// Descarga, verifica el hash e instala. Con `kind=exe` el reemplazo es en el acto; con un
/// zip lanza el script (y con wait_pid el script espera a ese proceso).
fn prepare(
    manifest: &UpdateManifest,
    app_dir: &Path,
    exe: &str,
    restart: bool,
    wait_pid: Option<u32>,
) -> Result<(), UpdateError> {
    // Camino rápido: un solo exe. Sin zip, sin PowerShell y sin copia entre volúmenes:
    // descargar dentro de la carpeta de la app deja el reemplazo en dos renombres.
    if manifest.kind == PackageKind::Exe {
        return install_downloaded(manifest, app_dir, exe, restart);
    }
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

/// Descarga el exe a `<app>\<exe>.new`, lo verifica y lo pone en su lugar.
///
/// No usa PowerShell. El archivo temporal vive en la carpeta de la app para que el rename
/// final no cruce volúmenes. Si algo falla, el `.new` se borra y la instalación queda como
/// estaba.
fn install_downloaded(
    manifest: &UpdateManifest,
    app_dir: &Path,
    exe: &str,
    restart: bool,
) -> Result<(), UpdateError> {
    let staged = app_dir.join(format!("{exe}.new"));
    // Si el `.new` ya esta en disco y coincide, se usa: una sesion anterior lo bajo y no
    // llego a instalarlo. Verificar cuesta decenas de ms; bajar, lo que tarde la red.
    let prepared = match verify_file(manifest, &staged) {
        Ok(_) => Ok(0),
        Err(_) => fetch_to_file(&manifest.url, &staged).and_then(|_| verify_file(manifest, &staged)),
    };
    if let Err(error) = prepared {
        drop(std::fs::remove_file(&staged));
        return Err(error);
    }
    install_exe(&staged, app_dir, exe, restart)
}

/// Descarga del exe en segundo plano, para que instalar no espere a la red.
///
/// Se arranca cuando aparece la version nueva y se consulta en cada cuadro con
/// [is_ready](UpdateDownload::is_ready). Cuando esta listo, `install` son dos renombres: la
/// app cambia de version en milisegundos, con la descarga ya hecha.
///
/// No se puede construir a mano: [start](UpdateDownload::start) devuelve `None` para un zip,
/// porque ese flujo depende de `scripts/update.ps1`.
pub struct UpdateDownload {
    manifest: UpdateManifest,
    staged: PathBuf,
    rx: mpsc::Receiver<Result<(), UpdateError>>,
    outcome: Option<Result<(), UpdateError>>,
}

impl UpdateDownload {
    /// Arranca la descarga y la verificación en un hilo. `None` si el paquete es un zip.
    pub fn start(
        manifest: &UpdateManifest,
        app_dir: impl AsRef<Path>,
        exe: &str,
    ) -> Option<UpdateDownload> {
        if manifest.kind != PackageKind::Exe {
            return None;
        }
        let staged = app_dir.as_ref().join(format!("{exe}.new"));
        let (tx, rx) = mpsc::channel();
        let inside = manifest.clone();
        let owned = manifest.clone();
        let path = staged.clone();
        std::thread::spawn(move || {
            // Un `.new` que ya coincide no se vuelve a bajar: la descarga de la sesion
            // anterior se aprovecha.
            let result = match verify_file(&inside, &path) {
                Ok(_) => Ok(()),
                Err(_) => fetch_to_file(&inside.url, &path)
                    .and_then(|_| verify_file(&inside, &path))
                    .map(|_| ()),
            };
            drop(tx.send(result));
        });
        Some(UpdateDownload { manifest: owned, staged, rx, outcome: None })
    }

    /// El manifiesto que se está preparando.
    pub fn manifest(&self) -> &UpdateManifest {
        &self.manifest
    }

    /// True cuando el hilo terminó, bien o mal. No bloquea.
    pub fn is_ready(&mut self) -> bool {
        if self.outcome.is_none()
            && let Ok(result) = self.rx.try_recv()
        {
            self.outcome = Some(result);
        }
        self.outcome.is_some()
    }

    /// El error de la descarga, si falló.
    pub fn error(&mut self) -> Option<&UpdateError> {
        let _ = self.is_ready();
        match self.outcome.as_ref() {
            Some(Err(error)) => Some(error),
            _ => None,
        }
    }

    /// Avance de la descarga entre 0 y 1, leído del tamaño del archivo en disco.
    ///
    /// No hay callbacks en urlmon sin COM: mirar el `.new` cuesta un `metadata` por cuadro y
    /// funciona con cualquier servidor. `None` si el manifiesto no publica `size`.
    pub fn progress(&self) -> Option<f32> {
        if self.manifest.size == 0 {
            return None;
        }
        if self.outcome.is_some() {
            return Some(1.0);
        }
        let done = std::fs::metadata(&self.staged).map(|meta| meta.len()).unwrap_or(0);
        let ratio = done as f64 / self.manifest.size as f64;
        Some(ratio.clamp(0.0, 1.0) as f32)
    }

    /// Reemplaza el exe y relanza. El archivo ya está descargado y verificado: son dos
    /// renombres. La app tiene que cerrarse apenas vuelve esta función.
    pub fn install(
        mut self,
        app_dir: impl AsRef<Path>,
        exe: &str,
        relaunch: bool,
    ) -> Result<(), UpdateError> {
        if self.outcome.is_none() {
            self.outcome = self.rx.try_recv().ok();
        }
        let outcome = self
            .outcome
            .take()
            .ok_or_else(|| UpdateError::Network("la descarga todavía no terminó".to_owned()))?;
        outcome?;
        install_exe(&self.staged, app_dir, exe, relaunch)
    }
}


/// Comprueba, descarga y deja lista una actualización en un solo hilo.
///
/// Es el flujo corto de [check_for_update] más [UpdateDownload]: el hilo consulta el
/// manifiesto y, si hay versión nueva, baja y verifica el paquete sin tocar la interfaz. Al
/// terminar, `install` son dos renombres y un `spawn`: la app cambia de versión en
/// milisegundos, sin importar cuánto pese el exe ni cuánto tarde la red.
///
/// Se consulta con [poll](Autoupdate::poll) una vez por cuadro; no bloquea y no abre hilos
/// nuevos por llamada.
///
/// ```ignore
/// let mut flow = Autoupdate::start("1.4.1", "https://ejemplo.com/version.txt", app_dir, "mi-app.exe");
/// // una vez por cuadro:
/// if flow.poll() == UpdateStage::Ready {
///     flow.install(true)?;
///     std::process::exit(0);
/// }
/// ```
pub struct Autoupdate {
    app_dir: PathBuf,
    exe: String,
    stage: UpdateStage,
    manifest: Option<UpdateManifest>,
    download: Option<UpdateDownload>,
    error: Option<UpdateError>,
    rx: mpsc::Receiver<Result<Option<UpdateManifest>, UpdateError>>,
}

impl Autoupdate {
    /// Arranca la consulta y vuelve enseguida. El hilo muere solo cuando contesta.
    pub fn start(current: &str, manifest_url: &str, app_dir: impl AsRef<Path>, exe: &str) -> Autoupdate {
        let (tx, rx) = mpsc::channel();
        let current = current.to_owned();
        let url = manifest_url.to_owned();
        std::thread::spawn(move || {
            drop(tx.send(check_for_update(&current, &url)));
        });
        Autoupdate {
            app_dir: app_dir.as_ref().to_path_buf(),
            exe: exe.to_owned(),
            stage: UpdateStage::Checking,
            manifest: None,
            download: None,
            error: None,
            rx,
        }
    }

    /// Avanza la máquina de estados y devuelve la etapa actual. Nunca bloquea.
    pub fn poll(&mut self) -> UpdateStage {
        match self.stage {
            UpdateStage::Checking => match self.rx.try_recv() {
                Ok(Ok(Some(manifest))) => {
                    // Un exe se prefetchea: cuando el usuario toque "Instalar" ya está en
                    // disco. Un zip lo baja `update.ps1`, así que queda Available.
                    self.download = UpdateDownload::start(&manifest, &self.app_dir, &self.exe);
                    self.stage = if self.download.is_some() {
                        UpdateStage::Downloading
                    } else {
                        UpdateStage::Ready
                    };
                    self.manifest = Some(manifest);
                }
                Ok(Ok(None)) => self.stage = UpdateStage::UpToDate,
                Ok(Err(error)) => {
                    self.error = Some(error);
                    self.stage = UpdateStage::Failed;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.error = Some(UpdateError::Network("la consulta se cortó".to_owned()));
                    self.stage = UpdateStage::Failed;
                }
            },
            UpdateStage::Downloading => {
                if let Some(download) = self.download.as_mut()
                    && download.is_ready()
                {
                    let (next, error) = match download.error() {
                        Some(error) => (UpdateStage::Failed, Some(error.clone())),
                        None => (UpdateStage::Ready, None),
                    };
                    self.stage = next;
                    self.error = error;
                }
            }
            _ => {}
        }
        self.stage
    }

    /// La etapa actual, sin avanzar.
    pub fn stage(&self) -> UpdateStage {
        self.stage
    }

    /// El manifiesto encontrado, si hay versión nueva.
    pub fn manifest(&self) -> Option<&UpdateManifest> {
        self.manifest.as_ref()
    }

    /// El error de la consulta o de la descarga.
    pub fn error(&self) -> Option<&UpdateError> {
        self.error.as_ref()
    }

    /// Avance de la descarga entre 0 y 1. `None` mientras se consulta o sin `size` en el
    /// manifiesto.
    pub fn progress(&self) -> Option<f32> {
        self.download.as_ref().and_then(UpdateDownload::progress)
    }

    /// Traduce la etapa a lo que dibuja [UpdateNotice]. Reserva memoria: llamar solo al
    /// repintar el aviso.
    pub fn notice_state(&self) -> UpdateState {
        let version = || self.manifest.as_ref().map(|m| m.version.clone()).unwrap_or_default();
        let mandatory = || self.manifest.as_ref().is_some_and(|m| m.mandatory);
        match self.stage {
            UpdateStage::Checking => UpdateState::Checking,
            UpdateStage::UpToDate => UpdateState::UpToDate,
            UpdateStage::Downloading => UpdateState::Downloading {
                version: version(),
                percent: self.progress().map(|p| (p * 100.0).round().clamp(0.0, 100.0) as u8),
                mandatory: mandatory(),
            },
            UpdateStage::Ready => match (&self.manifest, self.download.is_some()) {
                (Some(manifest), false) => UpdateState::Available(manifest.clone()),
                _ => UpdateState::Ready { version: version(), mandatory: mandatory() },
            },
            UpdateStage::Failed => UpdateState::Failed(
                self.error.as_ref().map(|e| e.to_string()).unwrap_or_else(|| "error desconocido".to_owned()),
            ),
        }
    }

    /// Instala lo descargado y, si se pide, relanza. Con `kind=exe` son dos renombres y un
    /// `spawn`: la llamada vuelve en milisegundos.
    ///
    /// La app tiene que llamar `std::process::exit(0)` apenas recibe `Ok`: el exe nuevo ya
    /// está en su lugar y este proceso todavía tiene abierto el anterior.
    pub fn install(self, relaunch: bool) -> Result<(), UpdateError> {
        let Some(manifest) = self.manifest else {
            return Err(UpdateError::Network("no hay actualización pendiente".to_owned()));
        };
        if let Some(download) = self.download {
            return download.install(&self.app_dir, &self.exe, relaunch);
        }
        apply_and_exit(&manifest, &self.app_dir, &self.exe, relaunch)
    }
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
            UpdateState::Downloading { version, percent, mandatory } => (
                format!("Descargando la versión {version}…"),
                match percent {
                    Some(p) => format!("{p} %"),
                    None => String::new(),
                },
                c.info,
                false,
                // Instalar mientras baja no hace nada: el aviso lo muestra apagado en vez de
                // dejar que el clic devuelva un error.
                Actions::Pending { later: !*mandatory },
            ),
            UpdateState::Ready { version, mandatory } => (
                format!("Versión {version} lista"),
                "Se instala en un segundo.".to_owned(),
                c.info,
                false,
                Actions::Available { later: !*mandatory },
            ),
            UpdateState::UpToDate => {
                ("Ya tenés la última versión".to_owned(), String::new(), c.info, false, Actions::None)
            }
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
            Actions::Pending { later } => {
                // El paquete todavia se esta bajando: el boton existe pero no hace nada.
                let install = Button::primary("Instalar").control_size(ControlSize::Small).disabled(true).build(k);
                buttons = buttons.child(install.key("update-install"));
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
    /// El paquete se esta bajando: Instalar se dibuja pero no se puede tocar.
    Pending { later: bool },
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
            size: 0,
            kind: PackageKind::Zip,
        }
    }

    /// Un directorio propio por test, sin relojes: pid + contador.
    fn temp_dir(tag: &str) -> PathBuf {
        use std::sync::atomic::{AtomicU64, Ordering as Atomic};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Atomic::Relaxed);
        let dir = std::env::temp_dir().join(format!("rune-update-{tag}-{}-{n}", std::process::id()));
        drop(fs::remove_dir_all(&dir));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn los_errores_de_descarga_se_explican_en_castellano() {
        assert!(explain_hresult(0x8007_0005u32 as i32).contains("Program Files"));
        assert!(explain_hresult(0x800C_0006u32 as i32).contains("no existe"));
        assert!(!explain_hresult(0x800C_9999u32 as i32).contains("0x"));
    }

    #[test]
    fn el_relanzador_espera_a_que_el_padre_muera() {
        // Un hijo que termina enseguida: la espera tiene que volver true, no colgarse.
        let mut child = if cfg!(windows) {
            Command::new("cmd").args(["/c", "exit 0"]).spawn().unwrap()
        } else {
            Command::new("true").spawn().unwrap()
        };
        let started = std::time::Instant::now();
        assert!(wait_for_exit(child.id(), std::time::Duration::from_secs(30)));
        let took = started.elapsed();
        assert!(took < std::time::Duration::from_secs(30), "tardó {took:?}");
        drop(child.wait());
        // Un PID que ya no existe también termina la espera.
        assert!(wait_for_exit(u32::MAX - 1, std::time::Duration::from_millis(50)));
    }

    #[test]
    fn un_arranque_normal_no_es_un_relanzamiento() {
        assert!(!handle_relaunch(), "sin el flag, la app sigue su curso");
    }

    #[test]
    fn el_manifiesto_elige_exe_por_extension_o_por_kind() {
        let base = "version=1.0.0\nsha256=".to_owned() + &"a".repeat(64);
        let exe = parse_manifest(&format!("{base}\nurl=https://e/app-1.0.0.exe\n")).unwrap();
        assert_eq!(exe.kind, PackageKind::Exe);
        let zip = parse_manifest(&format!("{base}\nurl=https://e/app.zip\n")).unwrap();
        assert_eq!(zip.kind, PackageKind::Zip, "un zip sigue siendo zip");
        let sin_extension = parse_manifest(&format!("{base}\nurl=https://e/descargar\n")).unwrap();
        assert_eq!(sin_extension.kind, PackageKind::Zip, "sin extensión, el camino seguro");
        let forzado = parse_manifest(&format!("{base}\nurl=https://e/descargar\nkind=exe\nsize=1234\n")).unwrap();
        assert_eq!(forzado.kind, PackageKind::Exe);
        assert_eq!(forzado.size, 1234);
        let malo = parse_manifest(&format!("{base}\nurl=https://e/app.zip\nkind=msi\n"));
        assert!(matches!(malo, Err(UpdateError::BadManifest(_))));
    }

    #[test]
    fn install_exe_es_un_rename_y_deja_respaldo() {
        let dir = temp_dir("install");
        let app = dir.join("mi-app.exe");
        let staged = dir.join("mi-app.exe.new");
        fs::write(&app, b"viejo").unwrap();
        fs::write(&staged, b"nuevo").unwrap();
        let started = std::time::Instant::now();
        install_exe(&staged, &dir, "mi-app.exe", false).unwrap();
        let took = started.elapsed();
        assert_eq!(fs::read(&app).unwrap(), b"nuevo", "el exe nuevo queda en su lugar");
        assert!(!staged.exists(), "el .new se movió");
        let backup = dir.join(format!("mi-app.exe.old-{}", std::process::id()));
        assert_eq!(fs::read(&backup).unwrap(), b"viejo", "el viejo queda como .old");
        // Un rename no crece con el tamaño del archivo: con 4 KB tiene que ser instantáneo.
        assert!(took.as_millis() < 250, "tardó {took:?}");

        assert_eq!(cleanup_stale_exe(&dir), 1, "el arranque borra el respaldo");
        assert!(!backup.exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn install_exe_restaura_si_no_puede_mover_el_nuevo() {
        let dir = temp_dir("restore");
        let app = dir.join("mi-app.exe");
        fs::write(&app, b"viejo").unwrap();
        let missing = dir.join("no-existe.exe.new");
        let error = install_exe(&missing, &dir, "mi-app.exe", false);
        assert!(matches!(error, Err(UpdateError::Io(_))), "{error:?}");
        assert_eq!(fs::read(&app).unwrap(), b"viejo", "la instalación queda intacta");
        assert!(!dir.join(format!("mi-app.exe.old-{}", std::process::id())).exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn verify_file_borra_lo_que_no_coincide() {
        let dir = temp_dir("verify");
        let file = dir.join("paquete.exe");
        fs::write(&file, b"contenido").unwrap();
        let mut manifest = sample();
        manifest.sha256 = crate::sha256_hex(b"contenido");
        manifest.kind = PackageKind::Exe;
        manifest.size = 9;
        assert_eq!(verify_file(&manifest, &file).unwrap(), 9);

        fs::write(&file, b"otra cosa!").unwrap();
        let error = verify_file(&manifest, &file);
        assert!(matches!(error, Err(UpdateError::BadSize { .. })), "el tamaño primero: {error:?}");
        assert!(!file.exists(), "un paquete que no coincide no se queda en la carpeta");

        fs::write(&file, b"contenido").unwrap();
        manifest.size = 0;
        manifest.sha256 = "b".repeat(64);
        assert!(matches!(verify_file(&manifest, &file), Err(UpdateError::BadHash { .. })));
        assert!(!file.exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn el_prefetch_descarga_local_y_lo_instala_sin_red() {
        let source = temp_dir("source");
        let app_dir = temp_dir("prefetch");
        let payload = b"binario nuevo".repeat(1000);
        let package = source.join("mi-app-1.1.0.exe");
        fs::write(&package, &payload).unwrap();
        fs::write(app_dir.join("mi-app.exe"), b"viejo").unwrap();

        let mut manifest = sample();
        manifest.url = package.to_string_lossy().into_owned();
        manifest.sha256 = crate::sha256_hex(&payload);
        manifest.kind = PackageKind::Exe;
        manifest.size = payload.len() as u64;

        let mut download = UpdateDownload::start(&manifest, &app_dir, "mi-app.exe").expect("modo exe");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !download.is_ready() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(download.is_ready(), "la descarga no terminó");
        assert!(download.error().is_none(), "{:?}", download.error());
        download.install(&app_dir, "mi-app.exe", false).unwrap();
        assert_eq!(fs::read(app_dir.join("mi-app.exe")).unwrap(), payload);
        drop(fs::remove_dir_all(&source));
        drop(fs::remove_dir_all(&app_dir));
    }

    #[test]
    fn un_paquete_ya_bajado_no_se_vuelve_a_bajar() {
        let app_dir = temp_dir("reuse");
        let payload = b"exe ya descargado".repeat(300);
        fs::write(app_dir.join("mi-app.exe"), b"viejo").unwrap();
        // La URL no existe: si el codigo intentara bajar, fallaria.
        let mut manifest = sample();
        manifest.url = "https://127.0.0.1:9/no-existe.exe".to_owned();
        manifest.sha256 = crate::sha256_hex(&payload);
        manifest.size = payload.len() as u64;
        manifest.kind = PackageKind::Exe;
        fs::write(app_dir.join("mi-app.exe.new"), &payload).unwrap();

        let started = std::time::Instant::now();
        let mut download = UpdateDownload::start(&manifest, &app_dir, "mi-app.exe").expect("modo exe");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !download.is_ready() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let took = started.elapsed();
        assert!(download.error().is_none(), "{:?}", download.error());
        assert!(took < std::time::Duration::from_secs(5), "no espero a la red: {took:?}");
        download.install(&app_dir, "mi-app.exe", false).unwrap();
        assert_eq!(fs::read(app_dir.join("mi-app.exe")).unwrap(), payload);
        drop(fs::remove_dir_all(&app_dir));
    }

    #[test]
    fn un_new_de_otra_version_se_descarta_y_se_baja_de_nuevo() {
        let app_dir = temp_dir("reuse-bad");
        let payload = b"version nueva".repeat(100);
        let package = app_dir.join("paquete.exe");
        fs::write(&package, &payload).unwrap();
        fs::write(app_dir.join("mi-app.exe"), b"viejo").unwrap();
        // Resto de una version anterior: mismo nombre, otro contenido.
        fs::write(app_dir.join("mi-app.exe.new"), b"version vieja").unwrap();

        let mut manifest = sample();
        manifest.url = package.display().to_string();
        manifest.sha256 = crate::sha256_hex(&payload);
        manifest.size = payload.len() as u64;
        manifest.kind = PackageKind::Exe;

        apply(&manifest, &app_dir, "mi-app.exe", false).unwrap();
        assert_eq!(fs::read(app_dir.join("mi-app.exe")).unwrap(), payload, "gana el paquete del manifiesto");
        drop(fs::remove_dir_all(&app_dir));
    }

    #[test]
    fn apply_instala_un_exe_local_sin_script() {
        let source = temp_dir("apply-src");
        let app_dir = temp_dir("apply-app");
        let payload = b"exe nuevo".repeat(2000);
        let package = source.join("mi-app-1.5.0.exe");
        fs::write(&package, &payload).unwrap();
        fs::write(app_dir.join("mi-app.exe"), b"viejo").unwrap();

        let mut manifest = sample();
        manifest.version = "1.5.0".to_owned();
        manifest.url = package.to_string_lossy().into_owned();
        manifest.sha256 = crate::sha256_hex(&payload);
        manifest.kind = PackageKind::Exe;
        manifest.size = payload.len() as u64;

        apply(&manifest, &app_dir, "mi-app.exe", false).unwrap();
        assert_eq!(fs::read(app_dir.join("mi-app.exe")).unwrap(), payload);
        assert!(!app_dir.join("mi-app.exe.new").exists(), "no queda el temporal");
        assert!(app_dir.join(format!("mi-app.exe.old-{}", std::process::id())).exists());
        assert_eq!(cleanup_stale_exe(&app_dir), 1);
        drop(fs::remove_dir_all(&source));
        drop(fs::remove_dir_all(&app_dir));
    }

    #[test]
    fn apply_con_hash_malo_deja_la_instalacion_como_estaba() {
        let source = temp_dir("apply-bad-src");
        let app_dir = temp_dir("apply-bad-app");
        let package = source.join("mi-app-1.5.0.exe");
        fs::write(&package, b"paquete").unwrap();
        fs::write(app_dir.join("mi-app.exe"), b"viejo").unwrap();

        let mut manifest = sample();
        manifest.url = package.to_string_lossy().into_owned();
        manifest.sha256 = "c".repeat(64);
        manifest.kind = PackageKind::Exe;

        assert!(matches!(apply(&manifest, &app_dir, "mi-app.exe", false), Err(UpdateError::BadHash { .. })));
        assert_eq!(fs::read(app_dir.join("mi-app.exe")).unwrap(), b"viejo");
        assert!(!app_dir.join("mi-app.exe.new").exists(), "el paquete malo no queda");
        drop(fs::remove_dir_all(&source));
        drop(fs::remove_dir_all(&app_dir));
    }

    #[test]
    fn el_prefetch_no_se_ofrece_para_un_zip() {
        let manifest = sample();
        assert!(UpdateDownload::start(&manifest, std::env::temp_dir(), "mi-app.exe").is_none());
    }

    /// Un servidor HTTP de una sola respuesta, en un puerto libre del loopback.
    fn serve_once(body: String) -> Option<u16> {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").ok()?;
        let port = listener.local_addr().ok()?.port();
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buffer = [0u8; 2048];
                drop(stream.read(&mut buffer));
                let response =
                    format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                drop(stream.write_all(response.as_bytes()));
            }
        });
        Some(port)
    }

    #[test]
    fn el_flujo_completo_consulta_baja_y_deja_listo_sin_powershell() {
        let app_dir = temp_dir("flow");
        let payload = b"binario de la version nueva".repeat(500);
        let package = app_dir.join("paquete-2.0.0.exe");
        fs::write(&package, &payload).unwrap();
        fs::write(app_dir.join("mi-app.exe"), b"viejo").unwrap();

        let manifest = format!(
            "version=2.0.0\nurl={}\nsize={}\nkind=exe\nsha256={}\nnotes=Prueba\n",
            package.display(),
            payload.len(),
            crate::sha256_hex(&payload)
        );
        let Some(port) = serve_once(manifest) else {
            return; // sin loopback no se puede probar; el resto del modulo no depende de esto
        };

        let url = format!("http://127.0.0.1:{port}/version.txt");
        let mut flow = Autoupdate::start("1.0.0", &url, &app_dir, "mi-app.exe");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while flow.poll() == UpdateStage::Checking && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(flow.stage(), UpdateStage::Downloading, "{:?}", flow.error());
        assert_eq!(flow.manifest().map(|m| m.version.as_str()), Some("2.0.0"));
        while flow.stage() == UpdateStage::Downloading && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(5));
            let _ = flow.poll();
        }
        assert_eq!(flow.stage(), UpdateStage::Ready, "{:?}", flow.error());
        assert_eq!(
            flow.notice_state(),
            UpdateState::Ready { version: "2.0.0".to_owned(), mandatory: false },
            "el aviso dice que ya está listo"
        );

        let started = std::time::Instant::now();
        flow.install(false).unwrap();
        let took = started.elapsed();
        assert_eq!(fs::read(app_dir.join("mi-app.exe")).unwrap(), payload, "el exe quedó reemplazado");
        // Los renombres no dependen del tamaño: 12 KB tienen que ser menos de 250 ms.
        assert!(took.as_millis() < 250, "instalar tardó {took:?}");
        assert_eq!(cleanup_stale_exe(&app_dir), 1);
        drop(fs::remove_file(&package));
        drop(fs::remove_dir_all(&app_dir));
    }

    #[test]
    fn el_flujo_sin_version_nueva_queda_al_dia() {
        let manifest = "version=1.0.0\nurl=https://e/app-1.0.0.exe\nsha256=".to_owned() + &"a".repeat(64);
        let Some(port) = serve_once(manifest) else {
            return;
        };
        let url = format!("http://127.0.0.1:{port}/version.txt");
        let mut flow = Autoupdate::start("1.0.0", &url, std::env::temp_dir(), "mi-app.exe");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while flow.poll() == UpdateStage::Checking && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(flow.stage(), UpdateStage::UpToDate, "{:?}", flow.error());
        assert_eq!(flow.notice_state(), UpdateState::UpToDate);
        assert!(matches!(flow.install(false), Err(UpdateError::Network(_))), "sin paquete no se instala");
    }

    #[test]
    fn una_falla_de_red_termina_en_failed_con_el_motivo() {
        // Puerto cerrado: urlmon falla y el aviso tiene que decir por qué.
        let mut flow = Autoupdate::start("1.0.0", "http://127.0.0.1:9/version.txt", std::env::temp_dir(), "mi-app.exe");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(40);
        while flow.poll() == UpdateStage::Checking && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(flow.stage(), UpdateStage::Failed);
        assert!(flow.error().is_some());
        assert!(matches!(flow.notice_state(), UpdateState::Failed(_)));
    }

    #[test]
    fn el_aviso_muestra_el_porcentaje_de_la_descarga() {
        let app_dir = temp_dir("notice-progress");
        let mut manifest = sample();
        manifest.kind = PackageKind::Exe;
        manifest.size = 1000;
        // El `.new` a medio bajar es lo que mira `progress`: un metadata por cuadro, sin COM.
        let staged = app_dir.join("mi-app.exe.new");
        fs::write(&staged, vec![0u8; 250]).unwrap();
        let (_tx, rx) = mpsc::channel();
        let download =
            UpdateDownload { manifest: manifest.clone(), staged: staged.clone(), rx, outcome: None };
        assert_eq!(download.progress(), Some(0.25), "250 de 1000 bytes");

        let flow = Autoupdate {
            app_dir: app_dir.clone(),
            exe: "mi-app.exe".to_owned(),
            stage: UpdateStage::Downloading,
            manifest: Some(manifest.clone()),
            download: Some(download),
            error: None,
            rx: mpsc::channel().1,
        };
        assert_eq!(
            flow.notice_state(),
            UpdateState::Downloading { version: "1.4.2".to_owned(), percent: Some(25), mandatory: false }
        );

        // Sin `size` en el manifiesto el aviso no inventa un porcentaje.
        let mut sin_size = manifest;
        sin_size.size = 0;
        let (_tx, rx) = mpsc::channel();
        let download = UpdateDownload { manifest: sin_size.clone(), staged: staged.clone(), rx, outcome: None };
        assert_eq!(download.progress(), None);
        assert!(matches!(
            Autoupdate {
                app_dir: app_dir.clone(),
                exe: "mi-app.exe".to_owned(),
                stage: UpdateStage::Downloading,
                manifest: Some(sin_size),
                download: Some(download),
                error: None,
                rx: mpsc::channel().1,
            }
            .notice_state(),
            UpdateState::Downloading { percent: None, .. }
        ));
        drop(fs::remove_dir_all(&app_dir));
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
