//! Instalar encima de una app que se esta ejecutando es el supuesto central de la
//! autoactualizacion sin PowerShell. Estos tests lo prueban contra un proceso de verdad.
//!
//! Windows abre la imagen del exe con `FILE_SHARE_DELETE`: deja renombrarla y deja crear otro
//! archivo con el mismo nombre, pero no deja borrar el viejo hasta que el proceso muere. Si
//! eso cambiara, `install_exe` tendria que volver al camino del script.

#![cfg(windows)]
// Prueba de integracion: un panic con el error es el reporte correcto.
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

use rune_kit::{cleanup_stale_exe, install_exe};

fn temp_dir(tag: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("rune-live-{tag}-{}-{n}", std::process::id()));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Un `cmd.exe` copiado vive unos segundos, para tener un exe abierto de verdad.
fn running_exe(dir: &Path) -> (PathBuf, std::process::Child) {
    let windir = std::env::var_os("WINDIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:\\Windows"));
    let source = windir.join("System32").join("cmd.exe");
    let exe = dir.join("mi-app.exe");
    std::fs::copy(&source, &exe).unwrap_or_else(|error| panic!("no se pudo copiar {}: {error}", source.display()));
    let child = Command::new(&exe)
        .args(["/c", "ping -n 3 127.0.0.1 >nul"])
        .spawn()
        .unwrap_or_else(|error| panic!("no se pudo lanzar el exe: {error}"));
    // Que llegue a estar cargado y con la imagen abierta.
    std::thread::sleep(std::time::Duration::from_millis(400));
    (exe, child)
}

#[test]
fn install_exe_reemplaza_un_exe_en_ejecucion() {
    let dir = temp_dir("live");
    let (exe, mut child) = running_exe(&dir);

    let staged = dir.join("mi-app.exe.new");
    std::fs::write(&staged, b"binario nuevo").unwrap();

    install_exe(&staged, &dir, "mi-app.exe", false)
        .unwrap_or_else(|error| panic!("con el exe abierto tiene que poder: {error}"));

    assert_eq!(std::fs::read(&exe).unwrap(), b"binario nuevo", "el exe nuevo queda en su lugar");
    assert!(!staged.exists(), "el temporal se movio");
    let backup = dir.join(format!("mi-app.exe.old-{}", std::process::id()));
    assert!(backup.exists(), "el viejo queda como respaldo");

    // El respaldo esta abierto por el proceso: borrarlo ahora fallaria.
    assert_eq!(cleanup_stale_exe(&dir), 0, "un exe en ejecucion no se deja borrar");

    drop(child.wait());
    assert_eq!(cleanup_stale_exe(&dir), 1, "al morir el proceso, el respaldo se borra");
    assert!(!backup.exists());
    drop(std::fs::remove_dir_all(&dir));
}

#[test]
fn cleanup_stale_exe_borra_new_y_old_de_una_tanda_anterior() {
    let dir = temp_dir("stale");
    for name in ["mi-app.exe.new", "mi-app.exe.old-123", "mi-app.exe.old-456", "otra-cosa.txt"] {
        std::fs::write(dir.join(name), b"x").unwrap();
    }
    assert_eq!(cleanup_stale_exe(&dir), 3, "los .new y los .old, nada mas");
    assert!(dir.join("otra-cosa.txt").exists(), "no toca archivos ajenos");
    assert!(!dir.join("mi-app.exe.new").exists());
    drop(std::fs::remove_dir_all(&dir));
}
