//! Minidumps locales para diagnosticar cierres inesperados en máquinas de clientes.
//!
//! [`install`] prepara un directorio y engancha el filtro de excepciones no controladas
//! de Windows. Si la app se cierra de golpe, el filtro escribe
//! `<dir>\<app>-<pid>-<fecha>.dmp` con `MiniDumpWriteDump` y deja que Windows siga
//! con su manejo normal (`EXCEPTION_CONTINUE_SEARCH`).
//!
//! También instala un hook de pánico. El hook no escribe un dump: deja
//! `<app>-<pid>-<fecha>.panic.txt` con el mensaje y la ubicación, porque un pánico no
//! siempre llega al filtro de excepciones y el texto sobrevive a `panic = "abort"`.
//!
//! La crate no tiene dependencias: el FFI va directo contra `kernel32` y carga
//! `%SystemRoot%\System32\dbghelp.dll` con `LoadLibraryW`, así que no hace falta
//! enlazar `dbghelp.lib` ni distribuir la DLL.
//!
//! En sistemas que no son Windows [`install`] no hace nada y devuelve `Ok(())`.
//!
//! ```no_run
//! # fn main() -> Result<(), rune_crash::Error> {
//! rune_crash::install_with(std::env::temp_dir().join("mi-app-crashes"), "mi-app")?;
//! # Ok(())
//! # }
//! ```

use std::fmt;
use std::path::PathBuf;

#[cfg(any(windows, test))]
mod naming;
#[cfg(windows)]
mod win;

/// Por qué no se pudo instalar el capturador.
#[derive(Debug)]
pub enum Error {
    /// No se pudo crear el directorio donde van los dumps.
    Directory {
        /// El directorio pedido.
        path: PathBuf,
        /// El error del sistema de archivos.
        source: std::io::Error,
    },
    /// No se pudo cargar `dbghelp.dll` desde System32.
    DbgHelp(std::io::Error),
    /// `dbghelp.dll` cargó pero no exporta `MiniDumpWriteDump`.
    DumpFunction(std::io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Directory { path, source } => {
                write!(
                    f,
                    "no se pudo crear el directorio de dumps {}: {source}",
                    path.display()
                )
            }
            Error::DbgHelp(source) => write!(f, "no se pudo cargar dbghelp.dll: {source}"),
            Error::DumpFunction(source) => {
                write!(f, "dbghelp.dll no exporta MiniDumpWriteDump: {source}")
            }
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Directory { source, .. }
            | Error::DbgHelp(source)
            | Error::DumpFunction(source) => Some(source),
        }
    }
}

/// Instala el capturador en `dir` y usa el nombre del ejecutable actual como app.
///
/// Crea el directorio si falta. La primera llamada gana: las siguientes devuelven
/// `Ok(())` sin cambiar el directorio ni el nombre.
///
/// En Windows carga `%SystemRoot%\System32\dbghelp.dll`; en otros sistemas no hace nada.
///
/// # Errors
///
/// Devuelve [`Error::Directory`] si no puede crear el directorio, y
/// [`Error::DbgHelp`] o [`Error::DumpFunction`] si `dbghelp.dll` no sirve.
pub fn install(dir: impl Into<PathBuf>) -> Result<(), Error> {
    install_with(dir, &default_app())
}

/// Igual que [`install`], con un nombre fijo para los archivos.
///
/// El nombre se sanea: cualquier carácter que Windows no acepte en un archivo
/// (por ejemplo `/`, `\`, `:` o `*`) se reemplaza por `_`. Un nombre vacío usa `app`.
///
/// # Errors
///
/// Las mismas condiciones que [`install`].
pub fn install_with(dir: impl Into<PathBuf>, app: &str) -> Result<(), Error> {
    install_platform(dir.into(), app)
}

#[cfg(windows)]
fn install_platform(dir: PathBuf, app: &str) -> Result<(), Error> {
    win::install(absolute_dir(dir), naming::sanitize_app(app))
}

/// Guarda la ruta absoluta: el filtro corre con el directorio de trabajo que tenga la app
/// en ese momento, y un `dir` relativo terminaría apuntando a otro lado.
#[cfg(windows)]
fn absolute_dir(dir: PathBuf) -> PathBuf {
    if dir.is_absolute() {
        return dir;
    }
    match std::env::current_dir() {
        Ok(cwd) => cwd.join(dir),
        Err(_) => dir,
    }
}

#[cfg(not(windows))]
fn install_platform(_dir: PathBuf, _app: &str) -> Result<(), Error> {
    Ok(())
}

fn default_app() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|path| {
            path.file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
        })
        .filter(|stem| !stem.is_empty())
        .unwrap_or_else(|| "app".to_owned())
}
