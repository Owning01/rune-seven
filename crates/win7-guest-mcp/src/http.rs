//! Analizador HTTP/1.1 minimalista para peticiones con `Content-Length`.
//!
//! No hay streaming ni keep-alive: cada conexión atiende una petición y se
//! cierra. Eso basta para un cliente MCP local y mantiene el código pequeño.

/// Tamaño máximo del cuerpo aceptado (8 MiB).
pub const MAX_BODY: usize = 8 * 1024 * 1024;

/// Petición HTTP ya completa.
#[derive(Debug, Clone)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub body: Vec<u8>,
}

/// Respuesta HTTP que se serializa antes de escribirla al socket.
#[derive(Debug, Clone)]
pub struct Response {
    status: u16,
    content_type: &'static str,
    body: Vec<u8>,
}

impl Response {
    /// Crea una respuesta JSON a partir de un valor de `serde_json`.
    pub fn json(status: u16, value: serde_json::Value) -> Self {
        let body = match serde_json::to_vec(&value) {
            Ok(bytes) => bytes,
            Err(error) => format!("{{\"error\":\"serialización JSON: {error}\"}}").into_bytes(),
        };
        Self {
            status,
            content_type: "application/json; charset=utf-8",
            body,
        }
    }

    /// Crea una respuesta PNG.
    pub fn png(status: u16, body: Vec<u8>) -> Self {
        Self {
            status,
            content_type: "image/png",
            body,
        }
    }

    /// Crea una respuesta sin cuerpo.
    pub fn empty(status: u16) -> Self {
        Self {
            status,
            content_type: "application/json; charset=utf-8",
            body: Vec::new(),
        }
    }

    /// Serializa la respuesta con cabeceras HTTP/1.1 y `Connection: close`.
    pub fn render(&self) -> Vec<u8> {
        let mut out = format!(
            "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n",
            self.status,
            reason(self.status),
            self.content_type,
            self.body.len()
        )
        .into_bytes();
        out.extend_from_slice(&self.body);
        out
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        500 => "Internal Server Error",
        _ => "Status",
    }
}

/// Parsea `data`. Devuelve `Ok(None)` si faltan cabeceras o cuerpo.
pub fn parse_request(data: &[u8]) -> Result<Option<Request>, String> {
    let Some(header_end) = find(data, b"\r\n\r\n") else {
        return Ok(None);
    };
    let head = std::str::from_utf8(&data[..header_end])
        .map_err(|error| format!("cabeceras no UTF-8: {error}"))?;
    let mut lines = head.split("\r\n");
    let request_line = lines
        .next()
        .ok_or_else(|| "falta la línea de petición".to_string())?;
    let mut parts = request_line.split_whitespace();
    let method = parts
        .next()
        .ok_or_else(|| "falta el método HTTP".to_string())?
        .to_string();
    let path = parts
        .next()
        .ok_or_else(|| "falta la ruta HTTP".to_string())?
        .to_string();
    if method.is_empty() || path.is_empty() {
        return Err("petición HTTP vacía".to_string());
    }

    let mut content_length = 0usize;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if name.trim().eq_ignore_ascii_case("content-length") {
            let parsed = value
                .trim()
                .parse::<usize>()
                .map_err(|error| format!("Content-Length inválido: {error}"))?;
            if parsed > MAX_BODY {
                return Err(format!("cuerpo demasiado grande: {parsed} bytes"));
            }
            content_length = parsed;
        }
    }

    let body_start = header_end + 4;
    let body_end = body_start
        .checked_add(content_length)
        .ok_or_else(|| "longitud de cuerpo desbordada".to_string())?;
    if data.len() < body_end {
        return Ok(None);
    }
    Ok(Some(Request {
        method,
        path,
        body: data[body_start..body_end].to_vec(),
    }))
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    (0..=haystack.len() - needle.len()).find(|&index| &haystack[index..index + needle.len()] == needle)
}

#[cfg(test)]
mod tests {
    use super::{parse_request, reason};

    #[test]
    fn parses_get_without_body() {
        let parsed = parse_request(b"GET /health HTTP/1.1\r\nHost: localhost\r\n\r\n");
        let request = parsed.expect("petición GET válida").expect("petición completa");
        assert_eq!(request.method, "GET");
        assert_eq!(request.path, "/health");
        assert!(request.body.is_empty());
    }

    #[test]
    fn waits_for_the_full_body() {
        let partial = b"POST /mcp HTTP/1.1\r\nContent-Length: 5\r\n\r\nab";
        assert!(parse_request(partial).expect("cabeceras válidas").is_none());
        let full = b"POST /mcp HTTP/1.1\r\nContent-Length: 5\r\n\r\nabcde";
        let request = parse_request(full).expect("petición válida").expect("cuerpo completo");
        assert_eq!(request.body, b"abcde");
    }

    #[test]
    fn rejects_oversized_body() {
        let data = b"POST /mcp HTTP/1.1\r\nContent-Length: 9000000\r\n\r\n";
        assert!(parse_request(data).is_err());
    }

    #[test]
    fn renders_response_with_content_length() {
        let response = super::Response::json(200, serde_json::json!({"ok": true}));
        let rendered = response.render();
        let text = String::from_utf8_lossy(&rendered);
        assert!(text.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(text.contains("Content-Length: 11\r\n"));
        assert!(text.ends_with("{\"ok\":true}"));
        assert_eq!(reason(404), "Not Found");
    }
}
