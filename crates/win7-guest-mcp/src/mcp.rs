//! Servidor MCP sobre JSON-RPC 2.0 y registro de herramientas Win7.

use std::os::windows::process::CommandExt;
use std::process::Command;

use serde_json::{Value, json};

use crate::base64;
use crate::image;
use crate::win32;

/// Versión del protocolo MCP anunciada en `initialize`.
pub const PROTOCOL_VERSION: &str = "2024-11-05";

/// `CREATE_NO_WINDOW`: evita que `cmd.exe` abra una consola visible en el escritorio.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Devuelve el catálogo de herramientas con sus `inputSchema`.
pub fn tools() -> Value {
    json!([
        {
            "name": "win7_health",
            "description": "Devuelve información del sistema invitado y resolución de pantalla.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false}
        },
        {
            "name": "win7_screenshot",
            "description": "Captura el escritorio Win7. Devuelve la imagen en base64 o la guarda en save_path.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "save_path": {"type": "string", "description": "Ruta opcional donde guardar el PNG; admite el prefijo %TEMP%."}
                },
                "additionalProperties": false
            }
        },
        {
            "name": "win7_list_windows",
            "description": "Lista las ventanas visibles con título, rectángulo y PID.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false}
        },
        {
            "name": "win7_click",
            "description": "Mueve el cursor y pulsa el botón indicado en las coordenadas dadas.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "x": {"type": "integer"},
                    "y": {"type": "integer"},
                    "button": {"type": "string", "enum": ["left", "right"]},
                    "double": {"type": "boolean"}
                },
                "required": ["x", "y"],
                "additionalProperties": false
            }
        },
        {
            "name": "win7_type",
            "description": "Escribe texto Unicode mediante eventos KEYEVENTF_UNICODE.",
            "inputSchema": {
                "type": "object",
                "properties": {"text": {"type": "string"}},
                "required": ["text"],
                "additionalProperties": false
            }
        },
        {
            "name": "win7_key",
            "description": "Pulsa y suelta una tecla por su código virtual (VK).",
            "inputSchema": {
                "type": "object",
                "properties": {"vk": {"type": "integer", "minimum": 0, "maximum": 255}},
                "required": ["vk"],
                "additionalProperties": false
            }
        },
        {
            "name": "win7_launch",
            "description": "Lanza un proceso y devuelve su PID.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": {"type": "string"},
                    "args": {"type": "array", "items": {"type": "string"}}
                },
                "required": ["path"],
                "additionalProperties": false
            }
        },
        {
            "name": "win7_exec",
            "description": "Ejecuta una línea de comandos con cmd.exe /C y devuelve código de salida, stdout y stderr.",
            "inputSchema": {
                "type": "object",
                "properties": {"command": {"type": "string"}},
                "required": ["command"],
                "additionalProperties": false
            }
        },
        {
            "name": "win7_read_file",
            "description": "Lee un archivo de texto UTF-8; admite el prefijo %TEMP%.",
            "inputSchema": {
                "type": "object",
                "properties": {"path": {"type": "string"}},
                "required": ["path"],
                "additionalProperties": false
            }
        }
    ])
}

/// Procesa un mensaje JSON-RPC 2.0.
///
/// Devuelve `None` para notificaciones, que no producen respuesta.
pub fn handle_jsonrpc(body: &[u8]) -> Option<Value> {
    let request: Value = match serde_json::from_slice(body) {
        Ok(value) => value,
        Err(error) => {
            return Some(error_response(
                Value::Null,
                -32700,
                format!("error de parseo: {error}"),
            ));
        }
    };

    if request.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return Some(error_response(
            Value::Null,
            -32600,
            "jsonrpc debe ser \"2.0\"".to_string(),
        ));
    }

    let id = request.get("id").cloned().unwrap_or(Value::Null);
    let notification = request.get("id").is_none_or(Value::is_null);
    let method = match request.get("method").and_then(Value::as_str) {
        Some(method) => method,
        None => {
            return Some(error_response(id, -32600, "falta 'method'".to_string()));
        }
    };

    let result = match method {
        "initialize" => json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "win7-guest-mcp", "version": "0.1.0"}
        }),
        "notifications/initialized" => return None,
        "tools/list" => json!({"tools": tools()}),
        "tools/call" => {
            let params = request.get("params").cloned().unwrap_or_else(|| json!({}));
            call_from_params(&params)
        }
        _ => {
            return Some(error_response(
                id,
                -32601,
                format!("método desconocido: {method}"),
            ));
        }
    };

    if notification {
        None
    } else {
        Some(success_response(id, result))
    }
}

fn success_response(id: Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn error_response(id: Value, code: i64, message: String) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

fn call_from_params(params: &Value) -> Value {
    let name = params.get("name").and_then(Value::as_str).unwrap_or("");
    let arguments = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
    match call_tool(name, &arguments) {
        Ok(content) => {
            let items = if content.is_array() {
                content
            } else {
                json!([content])
            };
            json!({"content": items})
        }
        Err(message) => json!({
            "content": [text_content(&message)],
            "isError": true
        }),
    }
}

fn text_content(text: &str) -> Value {
    json!({"type": "text", "text": text})
}

fn json_text(value: &Value) -> Value {
    text_content(&value.to_string())
}

fn required_str(args: &Value, key: &str) -> Result<String, String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| format!("se requiere el parámetro de texto '{key}'"))
}

fn optional_str(args: &Value, key: &str) -> Option<String> {
    args.get(key).and_then(Value::as_str).map(str::to_string)
}

fn required_i64(args: &Value, key: &str) -> Result<i64, String> {
    args.get(key)
        .and_then(Value::as_i64)
        .ok_or_else(|| format!("se requiere el parámetro entero '{key}'"))
}

fn optional_bool(args: &Value, key: &str) -> bool {
    args.get(key).and_then(Value::as_bool).unwrap_or(false)
}

/// Sustituye `%TEMP%` al inicio de una ruta por el valor de la variable TEMP.
fn expand_temp(path: &str) -> String {
    if path
        .get(..6)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("%TEMP%"))
    {
        let base = std::env::var_os("TEMP")
            .map(|value| value.to_string_lossy().into_owned())
            .unwrap_or_else(|| String::from("C:\\Windows\\Temp"));
        format!("{base}{}", &path[6..])
    } else {
        path.to_string()
    }
}

/// Ejecuta una herramienta y devuelve su contenido MCP.
pub fn call_tool(name: &str, args: &Value) -> Result<Value, String> {
    match name {
        "win7_health" => {
            let (width, height) = win32::screen_size();
            Ok(json_text(&json!({
                "ok": true,
                "os": "windows",
                "screen": [width, height],
                "pid": std::process::id()
            })))
        }
        "win7_screenshot" => {
            let captured = win32::capture_screen()?;
            let png = image::encode_png(&captured)?;
            match optional_str(args, "save_path") {
                Some(raw_path) => {
                    let path = expand_temp(&raw_path);
                    std::fs::write(&path, &png)
                        .map_err(|error| format!("no se pudo escribir {path}: {error}"))?;
                    Ok(json_text(&json!({
                        "path": path,
                        "width": captured.width,
                        "height": captured.height,
                        "bytes": png.len()
                    })))
                }
                None => Ok(json!([
                    {
                        "type": "image",
                        "data": base64::encode(&png),
                        "mimeType": "image/png"
                    },
                    json_text(&json!({
                        "width": captured.width,
                        "height": captured.height,
                        "bytes": png.len()
                    }))
                ])),
            }
        }
        "win7_list_windows" => {
            let windows = serde_json::to_value(win32::list_windows()?)
                .map_err(|error| format!("no se pudo serializar ventanas: {error}"))?;
            Ok(json_text(&windows))
        }
        "win7_click" => {
            let x = required_i64(args, "x")?;
            let y = required_i64(args, "y")?;
            let x = i32::try_from(x).map_err(|_| "'x' fuera de rango".to_string())?;
            let y = i32::try_from(y).map_err(|_| "'y' fuera de rango".to_string())?;
            win32::click(x, y, optional_str(args, "button").as_deref(), optional_bool(args, "double"))?;
            Ok(json_text(&json!({
                "ok": true,
                "x": x,
                "y": y,
                "button": optional_str(args, "button").unwrap_or_else(|| "left".to_string()),
                "double": optional_bool(args, "double")
            })))
        }
        "win7_type" => {
            let text = required_str(args, "text")?;
            let units = win32::type_text(&text)?;
            Ok(json_text(&json!({"ok": true, "utf16_units": units})))
        }
        "win7_key" => {
            let vk = required_i64(args, "vk")?;
            let vk = u16::try_from(vk).map_err(|_| "'vk' fuera de rango (0..255)".to_string())?;
            win32::press_key(vk)?;
            Ok(json_text(&json!({"ok": true, "vk": vk})))
        }
        "win7_launch" => {
            let path = required_str(args, "path")?;
            let mut values: Vec<String> = Vec::new();
            if let Some(items) = args.get("args") {
                let array = items
                    .as_array()
                    .ok_or_else(|| "'args' debe ser una lista de texto".to_string())?;
                for item in array {
                    let text = item
                        .as_str()
                        .ok_or_else(|| "'args' debe contener solo texto".to_string())?;
                    values.push(text.to_string());
                }
            }
            let child = Command::new(&path)
                .args(&values)
                .spawn()
                .map_err(|error| format!("no se pudo lanzar {path}: {error}"))?;
            Ok(json_text(&json!({"ok": true, "pid": child.id()})))
        }
        "win7_exec" => {
            let command = required_str(args, "command")?;
            let output = Command::new("cmd.exe")
                .arg("/C")
                .arg(&command)
                .creation_flags(CREATE_NO_WINDOW)
                .output()
                .map_err(|error| format!("no se pudo ejecutar cmd.exe: {error}"))?;
            Ok(json_text(&json!({
                "ok": true,
                "exit_code": output.status.code().unwrap_or(-1),
                "stdout": String::from_utf8_lossy(&output.stdout),
                "stderr": String::from_utf8_lossy(&output.stderr)
            })))
        }
        "win7_read_file" => {
            let raw_path = required_str(args, "path")?;
            let path = expand_temp(&raw_path);
            let bytes = std::fs::read(&path)
                .map_err(|error| format!("no se pudo leer {path}: {error}"))?;
            let content = String::from_utf8(bytes)
                .map_err(|error| format!("{path} no es UTF-8 válido: {error}"))?;
            Ok(json_text(&json!({
                "ok": true,
                "path": path,
                "content": content,
                "bytes": content.len()
            })))
        }
        other => Err(format!("herramienta desconocida: {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(body: &str) -> Value {
        let response = handle_jsonrpc(body.as_bytes());
        assert!(response.is_some(), "la petición debe producir respuesta");
        response.unwrap_or_default()
    }

    #[test]
    fn initialize_advertises_mcp_protocol() {
        let response = request(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05"}}"#,
        );
        assert_eq!(response["result"]["protocolVersion"], PROTOCOL_VERSION);
        assert_eq!(response["result"]["capabilities"]["tools"], json!({}));
        assert_eq!(response["result"]["serverInfo"]["name"], "win7-guest-mcp");
        assert_eq!(response["result"]["serverInfo"]["version"], "0.1.0");
    }

    #[test]
    fn tools_list_has_schemas() {
        let response = request(r#"{"jsonrpc":"2.0","id":7,"method":"tools/list"}"#);
        let empty: Vec<Value> = Vec::new();
        let list = response["result"]["tools"].as_array().unwrap_or(&empty);
        assert_eq!(list.len(), 9);
        for tool in list {
            assert!(tool["name"].is_string());
            assert_eq!(tool["inputSchema"]["type"], "object");
        }
    }

    #[test]
    fn notifications_do_not_get_a_response() {
        assert!(handle_jsonrpc(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
    }

    #[test]
    fn unknown_method_returns_jsonrpc_error() {
        let response = request(r#"{"jsonrpc":"2.0","id":3,"method":"nope"}"#);
        assert_eq!(response["error"]["code"], -32601);
    }

    #[test]
    fn health_tool_reports_screen() {
        let response = request(
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"win7_health","arguments":{}}}"#,
        );
        let text = response["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or("");
        let value: Value = serde_json::from_str(text).unwrap_or_default();
        assert_eq!(value["ok"], true);
        assert_eq!(value["os"], "windows");
        assert!(value["screen"][0].as_u64().unwrap_or(0) > 0);
    }

    #[test]
    fn expand_temp_replaces_only_the_prefix() {
        let expanded = expand_temp("%TEMP%\\captura.png");
        assert!(expanded.ends_with("\\captura.png"));
        assert!(!expanded.starts_with("%TEMP%"));
        assert_eq!(expand_temp("C:\\datos.txt"), "C:\\datos.txt");
    }
}
