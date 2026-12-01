//! Mide y verifica el camino de una autoactualizacion, con numeros y no con adjetivos.
//!
//! ```text
//! cargo run --release -p rune-kit --example update_speed
//! cargo run --release -p rune-kit --example update_speed -- 20000000
//! cargo run --release -p rune-kit --example update_speed -- serve dist\mi-app-win7 8099
//! cargo run --release -p rune-kit --example update_speed -- check http://127.0.0.1:8099/version.txt dist\mi-app-win7 mi-app.exe
//! ```
//!
//! Sin argumentos mide, sobre un exe falso de 8 MB:
//!
//! 1. SHA-256 del paquete, que es lo unico que crece con el tamano.
//! 2. Descarga real por urlmon desde un servidor HTTP en el loopback.
//! 3. Verificacion (tamano + hash) del archivo descargado.
//! 4. Instalacion: los dos renombres.
//!
//! El total es lo que tarda la app en cambiar de version una vez que el usuario toca
//! "Instalar"; con [rune_kit::Autoupdate] los pasos 1 a 3 ya ocurrieron en segundo plano y
//! solo queda el 4.
//!
//! `serve` levanta un servidor estatico minimo y `check` recorre el flujo real contra una
//! carpeta publicada: sirve para saber si un release se puede instalar antes de subirlo.
//!
//! `relaunch <carpeta> <exe> <paquete> [ms]` reemplaza el exe y deja este proceso vivo `ms`
//! para comprobar que la app nueva no aparece antes de que muera el padre.

// Herramienta de diagnostico, no codigo de biblioteca: un panic con el error del sistema es
// la respuesta correcta para lo unico que hace, que es medir e imprimir.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::disallowed_methods)]

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rune_kit::{Autoupdate, PackageKind, UpdateManifest, UpdateStage, install_exe, sha256_file, verify_file};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("serve") => serve_dir(&args),
        Some("check") => check(&args),
        Some("relaunch") => relaunch(&args),
        _ => bench(&args),
    }
}

/// Reemplaza un exe y relanza la app con el helper, para probar el orden real.
///
/// Este proceso duerme `ms` (3000 por defecto) despues de instalar: la app nueva no tiene
/// que aparecer antes. Sirve para ver la carrera del mutex de instancia unica.
fn relaunch(args: &[String]) {
    let (Some(app_dir), Some(exe), Some(package)) = (args.get(1), args.get(2), args.get(3)) else {
        println!("uso: update_speed relaunch <carpeta-de-la-app> <exe> <paquete> [ms]");
        std::process::exit(2);
    };
    let stay: u64 = args.get(4).and_then(|v| v.parse().ok()).unwrap_or(3000);
    let started = Instant::now();
    match install_exe(Path::new(package), Path::new(app_dir), exe, true) {
        Ok(()) => println!("instalado y relanzado en {:.1} ms; sigo vivo {stay} ms", as_ms(started.elapsed())),
        Err(error) => {
            println!("FALLO: {error}");
            std::process::exit(1);
        }
    }
    std::thread::sleep(Duration::from_millis(stay));
    println!("el padre se va ahora");
}

fn as_ms(elapsed: Duration) -> f64 {
    elapsed.as_secs_f64() * 1000.0
}

/// Espera a que el flujo llegue a Ready o Failed.
fn wait_for_ready(flow: &mut Autoupdate, timeout: Duration) -> Duration {
    let started = Instant::now();
    while flow.stage() != UpdateStage::Ready && started.elapsed() < timeout {
        let _ = flow.poll();
        if flow.stage() == UpdateStage::Failed {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    started.elapsed()
}

// ---------------------------------------------------------------------------------------
// Modo bench
// ---------------------------------------------------------------------------------------

fn bench(args: &[String]) {
    let size: usize = args.first().and_then(|arg| arg.parse().ok()).unwrap_or(8 * 1024 * 1024);
    let dir = temp_dir("speed");
    // Contenido variado: un archivo de ceros se comprime solo y no prueba nada.
    let payload: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
    let published = dir.join("mi-app-9.9.9.exe");
    std::fs::write(&published, &payload).unwrap();
    let app_dir = dir.join("app");
    std::fs::create_dir_all(&app_dir).unwrap();
    std::fs::write(app_dir.join("mi-app.exe"), b"viejo").unwrap();

    println!("paquete: {} MB", size / (1024 * 1024));

    let started = Instant::now();
    let hash = sha256_file(&published).unwrap();
    let hash_ms = started.elapsed();

    let mut manifest = UpdateManifest {
        version: "9.9.9".to_owned(),
        url: published.display().to_string(),
        sha256: hash,
        notes: String::new(),
        mandatory: false,
        size: size as u64,
        kind: PackageKind::Exe,
    };

    let started = Instant::now();
    let _ = verify_file(&manifest, &published).unwrap();
    let verify_ms = started.elapsed();

    let staged = app_dir.join("mi-app.exe.new");
    std::fs::copy(&published, &staged).unwrap();
    let started = Instant::now();
    install_exe(&staged, &app_dir, "mi-app.exe", false).unwrap();
    let install_ms = started.elapsed();

    // Descarga real por urlmon desde el loopback, sin DNS ni TLS.
    let port = serve(&payload, None);
    manifest.url = format!("http://127.0.0.1:{port}/mi-app-9.9.9.exe");
    let mut flow = Autoupdate::start("9.9.8", &format!("http://127.0.0.1:{port}/version.txt"), &app_dir, "mi-app.exe");
    let flow_ms = wait_for_ready(&mut flow, Duration::from_secs(120));
    let ok = flow.stage() == UpdateStage::Ready;
    if !ok {
        println!("consulta + descarga + verificacion: FALLO ({:?})", flow.error());
    }

    let started = Instant::now();
    let installed = flow.install(false);
    let install_ready_ms = started.elapsed();

    println!("{:<34} {:>9.1} ms", "sha256 del paquete", as_ms(hash_ms));
    println!("{:<34} {:>9.1} ms", "verificar (tamano + hash)", as_ms(verify_ms));
    println!("{:<34} {:>9.1} ms", "consulta + descarga + verificar", as_ms(flow_ms));
    println!("{:<34} {:>9.1} ms", "instalar con el paquete listo", as_ms(install_ready_ms));
    println!("{:<34} {:>9.1} ms", "instalar sin red (referencia)", as_ms(install_ms));
    if let Err(error) = installed {
        println!("instalacion: FALLO ({error})");
    }
    println!();
    println!(
        "lo que ve el usuario al tocar Instalar: {:.1} ms mas el arranque del exe nuevo",
        as_ms(install_ready_ms)
    );

    drop(std::fs::remove_dir_all(&dir));
    if !ok {
        std::process::exit(1);
    }
}

// ---------------------------------------------------------------------------------------
// Modo check: el flujo real contra una carpeta publicada
// ---------------------------------------------------------------------------------------

fn check(args: &[String]) {
    let (Some(url), Some(app_dir), Some(exe)) = (args.get(1), args.get(2), args.get(3)) else {
        println!("uso: update_speed check <url-de-version.txt> <carpeta-de-la-app> <exe>");
        std::process::exit(2);
    };
    let app_dir = PathBuf::from(app_dir);
    let current = std::env::var("RUNE_CURRENT_VERSION").unwrap_or_else(|_| "0.0.0".to_owned());
    println!("consulta: {url}");
    println!("version instalada: {current}");

    let mut flow = Autoupdate::start(&current, url, &app_dir, exe);
    let took = wait_for_ready(&mut flow, Duration::from_secs(120));
    match flow.stage() {
        UpdateStage::UpToDate => {
            println!("al dia: no hay nada que instalar ({:.1} ms)", as_ms(took));
        }
        UpdateStage::Ready => {
            let version = flow.manifest().map(|m| m.version.clone()).unwrap_or_default();
            let size = flow.manifest().map(|m| m.size).unwrap_or(0);
            let kind = flow.manifest().map(|m| m.kind);
            println!("version lista: {version} ({size} bytes, {kind:?}) en {:.1} ms", as_ms(took));
            let started = Instant::now();
            match flow.install(false) {
                Ok(()) => println!("instalada en {:.1} ms", as_ms(started.elapsed())),
                Err(error) => {
                    println!("FALLO al instalar: {error}");
                    std::process::exit(1);
                }
            }
        }
        other => {
            println!("FALLO: {other:?} ({:?})", flow.error());
            std::process::exit(1);
        }
    }
}

// ---------------------------------------------------------------------------------------
// Modo serve: servidor estatico minimo, sin dependencias
// ---------------------------------------------------------------------------------------

fn serve_dir(args: &[String]) {
    let Some(dir) = args.get(1).map(PathBuf::from) else {
        println!("uso: update_speed serve <carpeta> [puerto]");
        std::process::exit(2);
    };
    let port: u16 = args.get(2).and_then(|p| p.parse().ok()).unwrap_or(0);
    let listener = TcpListener::bind(("127.0.0.1", port)).expect("puerto");
    let port = listener.local_addr().unwrap().port();
    println!("sirviendo {} en http://127.0.0.1:{port}/", dir.display());
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue };
        let mut request = [0u8; 2048];
        let read = stream.read(&mut request).unwrap_or(0);
        let head = String::from_utf8_lossy(&request[..read]).to_ascii_lowercase();
        let path = head.split_whitespace().nth(1).unwrap_or("/").trim_start_matches('/').to_owned();
        let file = dir.join(if path.is_empty() { "version.txt".to_owned() } else { path });
        match std::fs::read(&file) {
            Ok(body) => {
                write_response(&mut stream, 200, "OK", &body);
                println!("  200 {} ({} bytes)", file.display(), body.len());
            }
            Err(_) => {
                write_response(&mut stream, 404, "Not Found", b"no existe");
                println!("  404 {}", file.display());
            }
        }
    }
}

fn write_response(stream: &mut std::net::TcpStream, code: u16, reason: &str, body: &[u8]) {
    let header = format!(
        "HTTP/1.1 {code} {reason}\r\nContent-Type: application/octet-stream\r\nCache-Control: no-store\r\nAccept-Ranges: none\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    drop(stream.set_nodelay(true));
    drop(stream.write_all(header.as_bytes()));
    // En bloques: un solo write de 12 MB bloquea con clientes de ventana chica.
    for chunk in body.chunks(64 * 1024) {
        if stream.write_all(chunk).is_err() {
            break;
        }
    }
    drop(stream.flush());
}

/// Levanta el servidor del modo bench: el manifiesto en `/version.txt` y el paquete en
/// cualquier otra ruta. `dir` sirve archivos reales de una carpeta publicada.
fn serve(payload: &[u8], dir: Option<&Path>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("loopback");
    let port = listener.local_addr().unwrap().port();
    let manifest = format!(
        "version=9.9.9\nurl=http://127.0.0.1:{port}/mi-app-9.9.9.exe\nsha256={}\nsize={}\nkind=exe\n",
        rune_kit::sha256_hex(payload),
        payload.len()
    );
    let payload = payload.to_vec();
    let dir = dir.map(Path::to_path_buf);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut request = [0u8; 2048];
            let read = stream.read(&mut request).unwrap_or(0);
            let head = String::from_utf8_lossy(&request[..read]).to_ascii_lowercase();
            if head.contains("get /version.txt") {
                write_response(&mut stream, 200, "OK", manifest.as_bytes());
                continue;
            }
            if let Some(dir) = &dir {
                let name = head.split_whitespace().nth(1).unwrap_or("/").trim_start_matches('/').to_owned();
                if let Ok(body) = std::fs::read(dir.join(&name)) {
                    write_response(&mut stream, 200, "OK", &body);
                    continue;
                }
            }
            write_response(&mut stream, 200, "OK", &payload);
        }
    });
    port
}

fn temp_dir(tag: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("rune-update-{tag}-{}-{n}", std::process::id()));
    drop(std::fs::remove_dir_all(&dir));
    drop(std::fs::create_dir_all(&dir));
    dir
}
