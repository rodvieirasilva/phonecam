use gtk4::glib;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream, ToSocketAddrs};
use std::time::Duration;

use crate::config::{DEFAULT_AUTH_HEADER, DEFAULT_BIND_HOST, DEFAULT_HTTP_TIMEOUT_MS};

#[derive(Debug, Clone)]
pub struct LocalApiClient {
    pub host: String,
    pub port: u16,
    pub timeout_ms: u64,
    pub api_token: Option<String>,
    pub auth_header: String,
}

impl LocalApiClient {
    pub fn new(host: String, port: u16, timeout_ms: u64, api_token: Option<String>) -> Self {
        Self::with_auth_header(
            host,
            port,
            timeout_ms,
            api_token,
            DEFAULT_AUTH_HEADER.to_string(),
        )
    }

    pub fn with_auth_header(
        host: String,
        port: u16,
        timeout_ms: u64,
        api_token: Option<String>,
        auth_header: String,
    ) -> Self {
        let hdr = auth_header.trim().to_string();
        Self {
            host,
            port,
            timeout_ms: timeout_ms.max(100),
            api_token: api_token.filter(|t| !t.trim().is_empty()),
            auth_header: if hdr.is_empty() {
                DEFAULT_AUTH_HEADER.to_string()
            } else {
                hdr
            },
        }
    }

    pub fn loopback(port: u16) -> Self {
        Self::new(
            DEFAULT_BIND_HOST.to_string(),
            port,
            DEFAULT_HTTP_TIMEOUT_MS,
            None,
        )
    }

    fn connect(&self) -> Result<TcpStream, String> {
        let timeout = Duration::from_millis(self.timeout_ms);
        let addrs: Vec<SocketAddr> = if let Ok(ip) = self.host.parse::<IpAddr>() {
            vec![SocketAddr::new(ip, self.port)]
        } else {
            (self.host.as_str(), self.port)
                .to_socket_addrs()
                .map(|it| it.collect())
                .unwrap_or_else(|_| {
                    vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), self.port)]
                })
        };

        let mut last_err = "No resolved socket address".to_string();
        for addr in addrs {
            match TcpStream::connect_timeout(&addr, timeout) {
                Ok(stream) => {
                    stream
                        .set_read_timeout(Some(timeout))
                        .map_err(|e| e.to_string())?;
                    stream
                        .set_write_timeout(Some(timeout))
                        .map_err(|e| e.to_string())?;
                    return Ok(stream);
                }
                Err(e) => last_err = e.to_string(),
            }
        }
        Err(last_err)
    }

    fn auth_header(&self) -> String {
        match self.api_token {
            Some(ref tok) if !tok.is_empty() => {
                if self.auth_header.eq_ignore_ascii_case("authorization") {
                    format!("Authorization: Bearer {tok}\r\n")
                } else {
                    format!("{}: {tok}\r\n", self.auth_header)
                }
            }
            _ => String::new(),
        }
    }

    fn host_header(&self) -> String {
        crate::util::format_socket_addr(&self.host, self.port)
    }

    pub fn get(&self, path: &str) -> Result<serde_json::Value, String> {
        let mut stream = self.connect()?;
        let req_id = crate::util::generate_random_hex(8);
        let req = format!(
            "GET {path} HTTP/1.1\r\nHost: {}\r\nX-Request-Id: {req_id}\r\n{}Connection: close\r\n\r\n",
            self.host_header(),
            self.auth_header()
        );
        stream
            .write_all(req.as_bytes())
            .map_err(|e| e.to_string())?;

        let mut resp = Vec::new();
        stream.read_to_end(&mut resp).map_err(|e| e.to_string())?;

        parse_http_response_bytes(&resp)
    }

    pub fn post(
        &self,
        path: &str,
        body: Option<&serde_json::Value>,
    ) -> Result<serde_json::Value, String> {
        let mut stream = self.connect()?;
        let req_id = crate::util::generate_random_hex(8);
        let (content_type_hdr, body_str) = match body {
            Some(b) => ("Content-Type: application/json\r\n", b.to_string()),
            None => ("", String::new()),
        };
        let req = format!(
            "POST {path} HTTP/1.1\r\nHost: {}\r\nX-Request-Id: {req_id}\r\n{}{content_type_hdr}Content-Length: {}\r\nConnection: close\r\n\r\n{}",
            self.host_header(),
            self.auth_header(),
            body_str.len(),
            body_str
        );
        stream
            .write_all(req.as_bytes())
            .map_err(|e| e.to_string())?;

        let mut resp = Vec::new();
        stream.read_to_end(&mut resp).map_err(|e| e.to_string())?;

        parse_http_response_bytes(&resp)
    }

    /// Execute a POST request on a background thread and deliver the result on the GTK main loop.
    pub fn post_async<F>(&self, path: &str, body: Option<serde_json::Value>, on_done: F)
    where
        F: FnOnce(Result<serde_json::Value, String>) + 'static,
    {
        let client = self.clone();
        let path_owned = path.to_string();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let res = client.post(&path_owned, body.as_ref());
            let _ = tx.send(res);
        });

        let mut cb_opt = Some(on_done);
        glib::timeout_add_local(Duration::from_millis(20), move || match rx.try_recv() {
            Ok(res) => {
                if let Some(cb) = cb_opt.take() {
                    cb(res);
                }
                glib::ControlFlow::Break
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
        });
    }
}

/// Parse an HTTP/1.1 response string, enforcing 2xx status codes and decoding chunked/plain JSON bodies.
pub fn parse_http_response(raw: &str) -> Result<serde_json::Value, String> {
    parse_http_response_bytes(raw.as_bytes())
}

/// Parse raw HTTP/1.1 response bytes safely across multi-byte UTF-8 chunk boundaries.
pub fn parse_http_response_bytes(raw: &[u8]) -> Result<serde_json::Value, String> {
    let Some(split_pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") else {
        return Err("Invalid HTTP response (missing header separator)".to_string());
    };
    let head = String::from_utf8_lossy(&raw[..split_pos]);
    let raw_body = &raw[split_pos + 4..];

    let status_line = head.lines().next().unwrap_or("");
    let status_code: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| format!("Malformed HTTP status line: '{status_line}'"))?;

    let is_chunked = head.lines().any(|line| {
        let lower = line.to_ascii_lowercase();
        lower.starts_with("transfer-encoding:") && lower.contains("chunked")
    });

    let decoded_bytes = if is_chunked {
        decode_chunked_bytes(raw_body)
    } else {
        raw_body.to_vec()
    };
    let decoded_body = String::from_utf8_lossy(&decoded_bytes);

    let trimmed = decoded_body.trim();
    if !(200..300).contains(&status_code) {
        if let Ok(json) = serde_json::from_str::<serde_json::Value>(trimmed)
            && let Some(err_msg) = json.get("error").and_then(|v| v.as_str())
        {
            return Err(format!("HTTP {status_code}: {err_msg}"));
        }
        return Err(format!(
            "HTTP {status_code}: {}",
            if trimmed.is_empty() {
                status_line
            } else {
                trimmed
            }
        ));
    }

    if trimmed.is_empty() {
        return Ok(serde_json::json!({ "success": true }));
    }

    serde_json::from_str(trimmed)
        .map_err(|e| format!("Invalid JSON response (HTTP {status_code}): {e}"))
}

fn decode_chunked_bytes(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut rest = raw;
    while let Some(crlf) = rest.windows(2).position(|w| w == b"\r\n") {
        let size_line = String::from_utf8_lossy(&rest[..crlf]);
        let size_hex = size_line.split(';').next().unwrap_or("").trim();
        let Ok(size) = usize::from_str_radix(size_hex, 16) else {
            break;
        };
        if size == 0 {
            break;
        }
        let after_size = &rest[crlf + 2..];
        if after_size.len() < size {
            out.extend_from_slice(after_size);
            break;
        }
        out.extend_from_slice(&after_size[..size]);
        rest = after_size[size..].strip_prefix(b"\r\n").unwrap_or_default();
    }
    out
}

pub fn http_get(port: u16, path: &str) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    LocalApiClient::loopback(port)
        .get(path)
        .map_err(|e| e.into())
}

pub fn http_post(
    port: u16,
    path: &str,
    body: Option<&serde_json::Value>,
) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    LocalApiClient::loopback(port)
        .post(path, body)
        .map_err(|e| e.into())
}
