use std::io::{Read, Write};
use std::net::TcpStream;
use std::net::ToSocketAddrs;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::observability::config::ObservabilityConfig;
use crate::observability::format::{OtlpLogRecord, build_otlp_payload};
use crate::observability::logging::SharedSink;

pub const BATCH_SIZE: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub body: String,
}

/// Standard base64 encoder (RFC 4648) for HTTP Basic auth.
pub fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let combined = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((combined >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((combined >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((combined >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(combined & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

pub fn basic_auth_header(user: Option<&str>, password: Option<&str>) -> Option<String> {
    let (user, password) = (user?, password?);
    if user.is_empty() && password.is_empty() {
        return None;
    }
    let encoded = base64_encode(format!("{user}:{password}").as_bytes());
    Some(format!("Basic {encoded}"))
}

struct ParsedHttpUrl<'a> {
    host: &'a str,
    port: u16,
    path: &'a str,
}

fn parse_http_url(endpoint: &str) -> Result<ParsedHttpUrl<'_>, String> {
    let endpoint = endpoint.trim();
    let rest = if let Some(rest) = endpoint.strip_prefix("http://") {
        rest
    } else if endpoint.starts_with("https://") {
        return Err(
            "https OTLP endpoint is not supported by the built-in HTTP exporter; use http:// or a local collector"
                .to_string(),
        );
    } else {
        return Err("unsupported OTLP endpoint scheme (expected http://)".to_string());
    };
    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if authority.is_empty() {
        return Err("OTLP endpoint has an empty host".to_string());
    }
    let (host, port) = if let Some(stripped) = authority.strip_prefix('[') {
        // IPv6 literal, e.g. [::1]:5080
        match stripped.split_once(']') {
            Some((host, tail)) => {
                let port = tail
                    .strip_prefix(':')
                    .map(|p| p.parse::<u16>().map_err(|e| e.to_string()))
                    .transpose()?
                    .unwrap_or(80);
                (host, port)
            }
            None => return Err("malformed IPv6 host in OTLP endpoint".to_string()),
        }
    } else if let Some((host, port_str)) = authority.rsplit_once(':') {
        let port = port_str
            .parse::<u16>()
            .map_err(|e| format!("invalid port in OTLP endpoint: {e}"))?;
        (host, port)
    } else {
        (authority, 80)
    };
    if host.is_empty() {
        return Err("OTLP endpoint has an empty host".to_string());
    }
    Ok(ParsedHttpUrl { host, port, path })
}

/// Minimal blocking HTTP/1.1 POST with a hard connect/read/write timeout.
/// Only used from the dedicated exporter worker thread.
pub fn http_post_json(
    endpoint: &str,
    headers: &[(&str, &str)],
    body: &str,
    timeout: Duration,
) -> Result<HttpResponse, String> {
    let parsed = parse_http_url(endpoint)?;
    let host_header = if parsed.port == 80 {
        parsed.host.to_string()
    } else {
        format!("{}:{}", parsed.host, parsed.port)
    };
    let addrs: Vec<_> = (parsed.host, parsed.port)
        .to_socket_addrs()
        .map_err(|e| format!("failed to resolve OTLP endpoint host: {e}"))?
        .collect();
    if addrs.is_empty() {
        return Err("OTLP endpoint resolved to no addresses".to_string());
    }
    let mut last_err: Option<String> = None;
    let mut stream: Option<TcpStream> = None;
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, timeout) {
            Ok(s) => {
                stream = Some(s);
                break;
            }
            Err(e) => last_err = Some(format!("{addr}: {e}")),
        }
    }
    let mut stream = stream.ok_or_else(|| {
        format!(
            "failed to connect to OTLP endpoint: {}",
            last_err.unwrap_or_else(|| "unknown error".to_string())
        )
    })?;
    stream
        .set_read_timeout(Some(timeout))
        .map_err(|e| format!("failed to set read timeout: {e}"))?;
    stream
        .set_write_timeout(Some(timeout))
        .map_err(|e| format!("failed to set write timeout: {e}"))?;

    let mut request = format!(
        "POST {} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
        parsed.path,
        host_header,
        body.len()
    );
    for (name, value) in headers {
        if !name.contains(['\r', '\n']) && !value.contains(['\r', '\n']) {
            request.push_str(&format!("{name}: {value}\r\n"));
        }
    }
    request.push_str("\r\n");
    request.push_str(body);

    stream
        .write_all(request.as_bytes())
        .map_err(|e| format!("failed to write HTTP request: {e}"))?;
    stream
        .flush()
        .map_err(|e| format!("failed to flush HTTP request: {e}"))?;

    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .map_err(|e| format!("failed to read HTTP response: {e}"))?;
    let (head_bytes, body_bytes) = split_http_head_body(&raw);
    let head = String::from_utf8_lossy(head_bytes);
    let status_line = head.lines().next().unwrap_or_default();
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| format!("malformed HTTP response status line: {status_line}"))?;
    let decoded = if head
        .to_ascii_lowercase()
        .contains("transfer-encoding: chunked")
    {
        decode_chunked_bytes(body_bytes)
    } else {
        body_bytes.to_vec()
    };
    Ok(HttpResponse {
        status,
        body: String::from_utf8_lossy(&decoded).into_owned(),
    })
}

fn split_http_head_body(raw: &[u8]) -> (&[u8], &[u8]) {
    if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
        (&raw[..pos], &raw[pos + 4..])
    } else if let Some(pos) = raw.windows(2).position(|w| w == b"\n\n") {
        (&raw[..pos], &raw[pos + 2..])
    } else {
        (raw, &[])
    }
}

fn decode_chunked_bytes(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    let mut rest = input;
    while let Some(line_end) = rest.windows(2).position(|w| w == b"\r\n") {
        let size_line = String::from_utf8_lossy(&rest[..line_end]);
        let size_hex = size_line.split(';').next().unwrap_or("").trim();
        let Ok(size) = usize::from_str_radix(size_hex, 16) else {
            break;
        };
        if size == 0 {
            break;
        }
        let data_start = line_end + 2;
        if rest.len() < data_start + size {
            out.extend_from_slice(&rest[data_start..]);
            break;
        }
        out.extend_from_slice(&rest[data_start..data_start + size]);
        let mut next = data_start + size;
        if rest[next..].starts_with(b"\r\n") {
            next += 2;
        } else if rest[next..].starts_with(b"\n") {
            next += 1;
        }
        rest = &rest[next..];
    }
    out
}

pub fn post_otlp_json(cfg: &ObservabilityConfig, payload: &Value) -> Result<HttpResponse, String> {
    let body = serde_json::to_string(payload)
        .map_err(|e| format!("failed to serialize OTLP payload: {e}"))?;
    let auth = basic_auth_header(cfg.user.as_deref(), cfg.password.as_deref());
    let mut headers: Vec<(&str, &str)> = vec![("stream-name", cfg.stream.as_str())];
    if let Some(auth) = &auth {
        headers.push(("Authorization", auth.as_str()));
    }
    http_post_json(
        &cfg.otlp_endpoint,
        &headers,
        &body,
        Duration::from_millis(cfg.http_timeout_ms),
    )
}

pub struct ExporterShared {
    queued: Mutex<usize>,
    condvar: Condvar,
    pub dropped: AtomicU64,
    pub sent: AtomicU64,
    pub failed: AtomicU64,
}

impl ExporterShared {
    fn new() -> Self {
        Self {
            queued: Mutex::new(0),
            condvar: Condvar::new(),
            dropped: AtomicU64::new(0),
            sent: AtomicU64::new(0),
            failed: AtomicU64::new(0),
        }
    }

    fn increment_queued(&self) {
        let mut queued = self.queued.lock().unwrap_or_else(|e| e.into_inner());
        *queued += 1;
    }

    fn decrement_queued(&self, count: usize) {
        let mut queued = self.queued.lock().unwrap_or_else(|e| e.into_inner());
        *queued = queued.saturating_sub(count);
        drop(queued);
        self.condvar.notify_all();
    }

    pub fn pending(&self) -> usize {
        *self.queued.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Wait until every enqueued record has been handed to the HTTP sender
    /// (success or failure), or the timeout expires.
    pub fn flush(&self, timeout: Duration) {
        let deadline = Instant::now() + timeout;
        let mut queued = self.queued.lock().unwrap_or_else(|e| e.into_inner());
        while *queued > 0 {
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            let (guard, result) = self
                .condvar
                .wait_timeout(queued, deadline - now)
                .unwrap_or_else(|e| e.into_inner());
            queued = guard;
            if result.timed_out() {
                break;
            }
        }
    }
}

#[derive(Clone)]
pub struct LogExporter {
    tx: SyncSender<OtlpLogRecord>,
    shared: Arc<ExporterShared>,
}

impl LogExporter {
    /// Start the background OTLP exporter thread.
    ///
    /// Returns `None` when `OBSERVABILITY_ENABLED` is false (no network, no thread)
    /// or if the worker thread cannot be spawned (the app keeps running).
    pub fn start(cfg: ObservabilityConfig, sink: Arc<SharedSink>) -> Option<Self> {
        if !cfg.enabled {
            return None;
        }
        let capacity = cfg.queue_capacity.max(1);
        let (tx, rx) = sync_channel::<OtlpLogRecord>(capacity);
        let shared = Arc::new(ExporterShared::new());
        let worker_shared = shared.clone();
        let worker_sink = sink.clone();
        let worker_cfg = cfg;
        let spawned = std::thread::Builder::new()
            .name("phonecam-otlp".to_string())
            .spawn(move || worker_loop(rx, worker_cfg, worker_shared, worker_sink));
        match spawned {
            Ok(_) => Some(Self { tx, shared }),
            Err(err) => {
                sink.internal_warning(
                    "failed to start observability exporter thread; telemetry export disabled",
                    &[("error", serde_json::json!(err.to_string()))],
                );
                None
            }
        }
    }

    pub fn shared(&self) -> Arc<ExporterShared> {
        self.shared.clone()
    }

    /// Non-blocking enqueue. Returns false when the bounded queue is full or
    /// the worker has gone away; the log line still reached the local sink.
    pub fn push(&self, record: OtlpLogRecord) -> bool {
        self.shared.increment_queued();
        match self.tx.try_send(record) {
            Ok(()) => true,
            Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => {
                self.shared.decrement_queued(1);
                false
            }
        }
    }
}

fn worker_loop(
    rx: Receiver<OtlpLogRecord>,
    cfg: ObservabilityConfig,
    shared: Arc<ExporterShared>,
    sink: Arc<SharedSink>,
) {
    let flush_interval = Duration::from_millis(cfg.flush_interval_ms.max(10));
    let mut batch: Vec<OtlpLogRecord> = Vec::with_capacity(BATCH_SIZE);
    loop {
        if batch.is_empty() {
            match rx.recv() {
                Ok(record) => batch.push(record),
                Err(_) => break,
            }
        }
        let started = Instant::now();
        while batch.len() < BATCH_SIZE {
            let elapsed = started.elapsed();
            if elapsed >= flush_interval {
                break;
            }
            let remaining = flush_interval - elapsed;
            match rx.recv_timeout(remaining) {
                Ok(record) => batch.push(record),
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        send_batch(&cfg, &batch, &shared, &sink);
        shared.decrement_queued(batch.len());
        batch.clear();
    }
    if !batch.is_empty() {
        send_batch(&cfg, &batch, &shared, &sink);
        shared.decrement_queued(batch.len());
    }
}

fn send_batch(
    cfg: &ObservabilityConfig,
    batch: &[OtlpLogRecord],
    shared: &ExporterShared,
    sink: &SharedSink,
) {
    if batch.is_empty() {
        return;
    }
    let payload = build_otlp_payload(cfg, batch);
    match post_otlp_json(cfg, &payload) {
        Ok(response) if (200..300).contains(&response.status) => {
            shared.sent.fetch_add(batch.len() as u64, Ordering::Relaxed);
        }
        Ok(response) => {
            shared.failed.fetch_add(1, Ordering::Relaxed);
            sink.internal_warning(
                "observability OTLP export was rejected by the backend",
                &[
                    ("http_status", serde_json::json!(response.status)),
                    ("records", serde_json::json!(batch.len())),
                    ("endpoint", serde_json::json!(cfg.otlp_endpoint)),
                ],
            );
        }
        Err(error) => {
            shared.failed.fetch_add(1, Ordering::Relaxed);
            sink.internal_warning(
                "observability OTLP export failed; records dropped",
                &[
                    ("error", serde_json::json!(error)),
                    ("records", serde_json::json!(batch.len())),
                    ("endpoint", serde_json::json!(cfg.otlp_endpoint)),
                ],
            );
        }
    }
}
