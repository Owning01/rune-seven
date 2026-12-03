//! FFI mínimo contra kernel32 y dbghelp.dll.

use std::ffi::c_void;
use std::fs;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::panic::{self, PanicHookInfo};
use std::path::PathBuf;
use std::ptr;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::Error;
use crate::naming::{self, Stamp};

type Handle = *mut c_void;
type UnhandledExceptionFilter = unsafe extern "system" fn(*mut ExceptionPointers) -> i32;
type MiniDumpWriteDumpFn = unsafe extern "system" fn(
    process: Handle,
    process_id: u32,
    file: Handle,
    dump_type: u32,
    exception: *mut MiniDumpExceptionInformation,
    user_stream: *mut c_void,
    callback: *mut c_void,
) -> i32;

/// `MINIDUMP_EXCEPTION_INFORMATION` de minidumpapiset.h.
#[repr(C)]
struct MiniDumpExceptionInformation {
    thread_id: u32,
    exception_pointers: *mut ExceptionPointers,
    client_pointers: i32,
}

/// `EXCEPTION_POINTERS` de winnt.h. No leemos los campos: solo lo pasamos a dbghelp.
#[repr(C)]
struct ExceptionPointers {
    exception_record: *mut c_void,
    context_record: *mut c_void,
}

struct Config {
    dir: PathBuf,
    app: String,
    write_dump: MiniDumpWriteDumpFn,
}

static CONFIG: OnceLock<Config> = OnceLock::new();
static PANIC_HOOK: OnceLock<()> = OnceLock::new();

/// `EXCEPTION_CONTINUE_SEARCH`: Windows sigue con su manejo normal.
const EXCEPTION_CONTINUE_SEARCH: i32 = 0;
/// `MiniDumpWithIndirectlyReferencedMemory`: suma lo apuntado desde los stacks.
const MINIDUMP_WITH_INDIRECTLY_REFERENCED_MEMORY: u32 = 0x40;
const GENERIC_WRITE: u32 = 0x4000_0000;
const CREATE_ALWAYS: u32 = 2;
const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
const INVALID_HANDLE_VALUE: isize = -1;

// SAFETY: son las funciones de kernel32 con la firma documentada por Win32. Cada llamada
// va en un bloque `unsafe` con sus precondiciones: punteros válidos y vivos mientras dura.
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> Handle;
    fn GetCurrentProcessId() -> u32;
    fn GetCurrentThreadId() -> u32;
    fn GetSystemDirectoryW(buffer: *mut u16, size: u32) -> u32;
    fn LoadLibraryW(name: *const u16) -> Handle;
    fn GetProcAddress(module: Handle, name: *const u8) -> *mut c_void;
    fn SetUnhandledExceptionFilter(
        filter: Option<UnhandledExceptionFilter>,
    ) -> Option<UnhandledExceptionFilter>;
    fn CreateFileW(
        file_name: *const u16,
        desired_access: u32,
        share_mode: u32,
        security_attributes: *mut c_void,
        creation_disposition: u32,
        flags_and_attributes: u32,
        template_file: Handle,
    ) -> Handle;
    fn CloseHandle(handle: Handle) -> i32;
}

pub(crate) fn install(dir: PathBuf, app: String) -> Result<(), Error> {
    if CONFIG.get().is_some() {
        return Ok(());
    }
    fs::create_dir_all(&dir).map_err(|source| Error::Directory {
        path: dir.clone(),
        source,
    })?;
    let write_dump = load_dbghelp()?;
    if CONFIG
        .set(Config {
            dir,
            app,
            write_dump,
        })
        .is_err()
    {
        // Otra llamada ganó la carrera: manda la primera.
        return Ok(());
    }
    install_panic_hook();
    // SAFETY: el filtro tiene la firma que pide Windows, vive en `'static` y no captura
    // estado. Windows lo llama en el hilo que falló; devuelve EXCEPTION_CONTINUE_SEARCH.
    let _previous = unsafe { SetUnhandledExceptionFilter(Some(filter)) };
    Ok(())
}

/// Carga `%SystemRoot%\System32\dbghelp.dll` por ruta absoluta, sin buscar junto al exe.
fn load_dbghelp() -> Result<MiniDumpWriteDumpFn, Error> {
    let mut system_dir = [0u16; 260];
    // SAFETY: el buffer tiene 260 unidades y se pasa su capacidad real.
    let len = unsafe { GetSystemDirectoryW(system_dir.as_mut_ptr(), system_dir.len() as u32) };
    if len == 0 || len as usize >= system_dir.len() {
        return Err(Error::DbgHelp(io::Error::last_os_error()));
    }
    let mut path: Vec<u16> = system_dir[..len as usize].to_vec();
    path.extend("\\dbghelp.dll".encode_utf16());
    path.push(0);
    // SAFETY: `path` es UTF-16 terminado en NUL y vive hasta el final de la llamada.
    let module = unsafe { LoadLibraryW(path.as_ptr()) };
    if module.is_null() {
        return Err(Error::DbgHelp(io::Error::last_os_error()));
    }
    // SAFETY: el literal `c"..."` termina en NUL y `module` es una DLL cargada.
    let symbol = unsafe { GetProcAddress(module, c"MiniDumpWriteDump".as_ptr().cast()) };
    if symbol.is_null() {
        return Err(Error::DumpFunction(io::Error::last_os_error()));
    }
    // SAFETY: `MiniDumpWriteDump` tiene exactamente la firma de `MiniDumpWriteDumpFn`
    // (minidumpapiset.h). La DLL queda cargada hasta que termina el proceso.
    let write_dump: MiniDumpWriteDumpFn = unsafe { std::mem::transmute(symbol) };
    Ok(write_dump)
}

fn install_panic_hook() {
    if PANIC_HOOK.set(()).is_err() {
        return;
    }
    let previous = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        write_panic_note(info);
        previous(info);
    }));
}

/// Deja el pánico en texto. No escribe un dump: el hook no puede confiar en el proceso.
fn write_panic_note(info: &PanicHookInfo<'_>) {
    let Some(config) = CONFIG.get() else {
        return;
    };
    let payload = info.payload();
    let message = payload
        .downcast_ref::<&str>()
        .map(|text| (*text).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "<sin mensaje>".to_owned());
    let stamp = Stamp::from_unix(unix_secs());
    let name = naming::panic_name(&config.app, current_process_id(), stamp);
    let mut note = format!("pid: {}\npanic: {message}\n", current_process_id());
    if let Some(location) = info.location() {
        note.push_str(&format!(
            "en: {}:{}:{}\n",
            location.file(),
            location.line(),
            location.column()
        ));
    }
    let _written = fs::write(config.dir.join(name), note);
}

unsafe extern "system" fn filter(exception: *mut ExceptionPointers) -> i32 {
    if let Some(config) = CONFIG.get() {
        write_dump(config, exception);
    }
    EXCEPTION_CONTINUE_SEARCH
}

fn write_dump(config: &Config, exception: *mut ExceptionPointers) {
    let stamp = Stamp::from_unix(unix_secs());
    let name = naming::dump_name(&config.app, current_process_id(), stamp);
    let path = config.dir.join(name);
    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    wide.push(0);
    // SAFETY: `wide` es una ruta UTF-16 terminada en NUL que vive hasta el cierre. Los
    // atributos de seguridad y la plantilla van nulos, como permite CreateFileW.
    let file = unsafe {
        CreateFileW(
            wide.as_ptr(),
            GENERIC_WRITE,
            0,
            ptr::null_mut(),
            CREATE_ALWAYS,
            FILE_ATTRIBUTE_NORMAL,
            ptr::null_mut(),
        )
    };
    if file as isize == INVALID_HANDLE_VALUE {
        return;
    }
    let mut exception_info = MiniDumpExceptionInformation {
        thread_id: current_thread_id(),
        exception_pointers: exception,
        client_pointers: 0,
    };
    let exception_param = if exception.is_null() {
        ptr::null_mut()
    } else {
        &mut exception_info
    };
    let process_id = current_process_id();
    // SAFETY: GetCurrentProcess devuelve el pseudo-handle del proceso actual y no falla.
    let process = unsafe { GetCurrentProcess() };
    // SAFETY: el handle se abrió para escritura, la función salió de dbghelp.dll con la
    // firma documentada, y los parámetros opcionales son válidos o nulos.
    let _written = unsafe {
        (config.write_dump)(
            process,
            process_id,
            file,
            MINIDUMP_WITH_INDIRECTLY_REFERENCED_MEMORY,
            exception_param,
            ptr::null_mut(),
            ptr::null_mut(),
        )
    };
    // SAFETY: `file` es el handle abierto arriba y no se usa después.
    let _closed = unsafe { CloseHandle(file) };
}

/// La hora del dump. El contrato del filtro es leer el reloj del sistema: corre en el
/// hilo que acaba de fallar, antes de que exista cualquier reloj inyectado que consultar.
#[allow(clippy::disallowed_methods)]
fn unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

fn current_process_id() -> u32 {
    // SAFETY: GetCurrentProcessId no toma parámetros ni falla.
    unsafe { GetCurrentProcessId() }
}

fn current_thread_id() -> u32 {
    // SAFETY: GetCurrentThreadId no toma parámetros ni falla.
    unsafe { GetCurrentThreadId() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn temp_dir(tag: &str) -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!("rune-crash-{tag}-{}-{serial}", std::process::id()))
    }

    #[test]
    fn install_creates_the_directory_and_the_second_call_is_a_no_op() {
        let root = temp_dir("install");
        let dir = root.join("crashes");
        let other = temp_dir("second");
        assert!(install(dir.clone(), "app".to_owned()).is_ok());
        assert!(dir.is_dir());
        assert!(install(other.clone(), "otra".to_owned()).is_ok());
        assert!(!other.exists());
        let configured = CONFIG.get().map(|config| config.dir.as_path());
        assert_eq!(configured, Some(dir.as_path()));
        let _removed = fs::remove_dir_all(&root);
    }
}
