//! Servidor HTTP/MCP ultraliviano para Windows 7 SP1.
//!
//! Escucha en `0.0.0.0:18765` (o `--port N`), atiende cada conexión en un hilo
//! y expone `/health`, `/screenshot.png` y `/mcp` (JSON-RPC 2.0).

mod base64;
mod http;
mod image;
mod mcp;
mod win32;

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::ExitCode;
use std::time::Duration;

use serde_json::json;

use crate::http::{Request, Response};

const DEFAULT_PORT: u16 = 18_765;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

fn main() -> ExitCode {
    let port = match parse_args() {
        Ok(Some(port)) => port,
        Ok(None) => {
            println!(
                "Uso: win7-guest-mcp.exe [--port N]\n\nPuerto predeterminado: {DEFAULT_PORT}"
            );
            return ExitCode::SUCCESS;
        }
        Err(error) => {
            eprintln!("Error: {error}");
            return ExitCode::from(2);
        }
    };

    let listener = match TcpListener::bind(("0.0.0.0", port)) {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("No se pudo escuchar en 0.0.0.0:{port}: {error}");
            return ExitCode::from(1);
        }
    };
    println!("win7-guest-mcp escuchando en 0.0.0.0:{port}");

    for incoming in listener.incoming() {
        match incoming {
            Ok(stream) => {
                let _worker = std::thread::spawn(move || handle_client(stream));
            }
            Err(error) => eprintln!("Error al aceptar conexión: {error}"),
        }
    }
    ExitCode::SUCCESS
}

/// Devuelve `Ok(None)` cuando el usuario pidió ayuda.
fn parse_args() -> Result<Option<u16>, String> {
    let mut port = DEFAULT_PORT;
    let mut help = false;
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "-h" | "--help" => help = true,
            "--port" => {
                let value = arguments
                    .next()
                    .ok_or_else(|| "falta el valor para --port".to_string())?;
                port = value
                    .parse::<u16>()
                    .map_err(|error| format!("puerto inválido '{value}': {error}"))?;
            }
            other => return Err(format!("opción desconocida: {other}")),
        }
    }
    if help {
        Ok(None)
    } else {
        Ok(Some(port))
    }
}

fn handle_client(mut stream: TcpStream) {
    if let Err(error) = stream.set_read_timeout(Some(REQUEST_TIMEOUT)) {
        eprintln!("No se pudo configurar el timeout de lectura: {error}");
    }
    if let Err(error) = stream.set_write_timeout(Some(REQUEST_TIMEOUT)) {
        eprintln!("No se pudo configurar el timeout de escritura: {error}");
    }
    match read_request(&mut stream) {
        Some(Ok(request)) => respond(&mut stream, route(&request)),
        Some(Err(response)) => respond(&mut stream, response),
        None => {}
    }
}

/// Lee hasta tener una petición completa. `None` indica conexión cerrada.
fn read_request(stream: &mut TcpStream) -> Option<Result<Request, Response>> {
    let limit = http::MAX_BODY + 16 * 1024;
    let mut buffer: Vec<u8> = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    loop {
        match http::parse_request(&buffer) {
            Ok(Some(request)) => return Some(Ok(request)),
            Ok(None) => {}
            Err(message) => {
                return Some(Err(Response::json(400, json!({"error": message}))));
            }
        }
        if buffer.len() >= limit {
            return Some(Err(Response::json(
                413,
                json!({"error": "petición demasiado grande"}),
            )));
        }
        match stream.read(&mut chunk) {
            Ok(0) => return None,
            Ok(count) => buffer.extend_from_slice(&chunk[..count]),
            Err(error) => {
                eprintln!("Error al leer petición: {error}");
                return None;
            }
        }
    }
}

fn respond(stream: &mut TcpStream, response: Response) {
    let bytes = response.render();
    if let Err(error) = stream.write_all(&bytes) {
        eprintln!("Error al responder: {error}");
    }
}

fn health() -> serde_json::Value {
    let (width, height) = win32::screen_size();
    json!({
        "ok": true,
        "os": "windows",
        "screen": [width, height],
        "pid": std::process::id()
    })
}

fn route(request: &Request) -> Response {
    let path = request.path.split('?').next().unwrap_or("");
    match (request.method.as_str(), path) {
        ("GET", "/health") => Response::json(200, health()),
        ("GET", "/screenshot.png") => match win32::capture_screen() {
            Ok(captured) => match image::encode_png(&captured) {
                Ok(png) => Response::png(200, png),
                Err(error) => Response::json(500, json!({"error": error})),
            },
            Err(error) => Response::json(500, json!({"error": error})),
        },
        ("POST", "/mcp") => match mcp::handle_jsonrpc(&request.body) {
            Some(value) => Response::json(200, value),
            None => Response::empty(200),
        },
        ("GET", "/") | ("GET", "/index.html") => Response::json(
            200,
            json!({
                "name": "win7-guest-mcp",
                "version": "0.1.0",
                "endpoints": ["/health", "/screenshot.png", "/mcp"]
            }),
        ),
        ("GET", _) => Response::json(404, json!({"error": "ruta no encontrada"})),
        ("POST", _) => Response::json(404, json!({"error": "ruta no encontrada"})),
        _ => Response::json(405, json!({"error": "método no permitido"})),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_port_is_18765() {
        assert_eq!(DEFAULT_PORT, 18_765);
    }

    #[test]
    fn health_contains_required_fields() {
        let value = health();
        assert_eq!(value["ok"], true);
        assert_eq!(value["os"], "windows");
        assert!(value["screen"].as_array().is_some_and(|a| a.len() == 2));
        assert!(value["pid"].as_u64().unwrap_or(0) > 0);
    }

    #[test]
    fn routes_known_endpoints() {
        let get = |path: &str, method: &str, body: &[u8]| Request {
            method: method.to_string(),
            path: path.to_string(),
            body: body.to_vec(),
        };
        let health_response = route(&get("/health", "GET", &[])).render();
        let rendered = String::from_utf8_lossy(&health_response);
        assert!(rendered.contains("200 OK"));
        assert!(rendered.contains("\"ok\":true"));

        let not_found = route(&get("/nada", "GET", &[]));
        assert!(String::from_utf8_lossy(&not_found.render()).contains("404 Not Found"));

        let initialize = br#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#;
        let mcp_response = route(&get("/mcp", "POST", initialize));
        assert!(String::from_utf8_lossy(&mcp_response.render()).contains("2024-11-05"));
    }
}
