use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value, json};

use crate::observability::config::{LogFormat, ObservabilityConfig};
use crate::observability::redact::Redactor;

pub const MAX_FIELD_LEN: usize = 16 * 1024;
const TRUNCATION_SUFFIX: &str = "...[truncated]";

/// Format a `SystemTime` as UTC RFC 3339 (millisecond precision) and the
/// matching OTLP `timeUnixNano` string.
pub fn timestamp_from_system_time(time: SystemTime) -> (String, String) {
    let duration = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    let secs = duration.as_secs() as i64;
    let nanos = duration.subsec_nanos() as u128;
    let total_nanos = (secs as u128) * 1_000_000_000 + nanos;
    let rfc3339 = format_rfc3339_seconds(secs, duration.subsec_millis());
    (rfc3339, total_nanos.to_string())
}

pub fn now_timestamp() -> (String, String) {
    timestamp_from_system_time(SystemTime::now())
}

pub fn format_rfc3339_seconds(unix_secs: i64, millis: u32) -> String {
    let days = unix_secs.div_euclid(86_400);
    let secs_of_day = unix_secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = secs_of_day / 3600;
    let minute = (secs_of_day % 3600) / 60;
    let second = secs_of_day % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z")
}

/// Convert days since 1970-01-01 into a civil (year, month, day).
/// Howard Hinnant's `civil_from_days` algorithm.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    (year, month as u32, day as u32)
}

pub fn normalize_level(level: &str) -> String {
    match level.trim().to_ascii_lowercase().as_str() {
        "warning" | "wrn" => "warn".to_string(),
        "err" => "error".to_string(),
        "critical" | "crit" | "ftl" => "fatal".to_string(),
        "inf" => "info".to_string(),
        "dbg" => "debug".to_string(),
        "trc" => "trace".to_string(),
        other if !other.is_empty() => other.to_string(),
        _ => "info".to_string(),
    }
}

pub fn severity_text(level: &str) -> String {
    normalize_level(level).to_ascii_uppercase()
}

/// OpenTelemetry `SeverityNumber` for the log level.
pub fn severity_number(level: &str) -> u8 {
    match normalize_level(level).as_str() {
        "trace" => 1,
        "debug" => 5,
        "info" => 9,
        "warn" => 13,
        "error" => 17,
        "fatal" => 21,
        _ => 9,
    }
}

/// Escape CR/LF and control characters, and bound the field length so a single
/// event is always one bounded line (log-injection / log-flooding defense).
pub fn sanitize_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len().min(MAX_FIELD_LEN));
    for ch in input.chars() {
        match ch {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {
                out.push_str(&format!("\\u{{{:x}}}", c as u32));
            }
            c => out.push(c),
        }
        if out.len() >= MAX_FIELD_LEN {
            break;
        }
    }
    if out.chars().count() > MAX_FIELD_LEN {
        out = out.chars().take(MAX_FIELD_LEN).collect();
    }
    if out.len() > MAX_FIELD_LEN {
        out.truncate(MAX_FIELD_LEN);
        while !out.is_char_boundary(out.len()) {
            out.pop();
        }
    }
    if input.chars().count() > MAX_FIELD_LEN {
        out.push_str(TRUNCATION_SUFFIX);
    }
    out
}

pub fn sanitize_value(value: &mut Value) {
    match value {
        Value::String(text) => {
            *text = sanitize_text(text);
        }
        Value::Array(items) => {
            for item in items {
                sanitize_value(item);
            }
        }
        Value::Object(map) => {
            for item in map.values_mut() {
                sanitize_value(item);
            }
        }
        _ => {}
    }
}

fn value_as_message(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// Build the canonical flat JSON log record shared by the text and OTLP paths.
#[allow(clippy::too_many_arguments)]
pub fn build_log_record(
    cfg: &ObservabilityConfig,
    redactor: &Redactor,
    timestamp: &str,
    level: &str,
    logger: &str,
    message: &str,
    fields: &BTreeMap<String, Value>,
) -> Value {
    let level = normalize_level(level);
    let mut event_fields = fields.clone();
    event_fields.remove("message");

    let exception = extract_exception(&mut event_fields);

    let mut record = Map::new();
    record.insert(
        "timestamp".to_string(),
        Value::String(timestamp.to_string()),
    );
    record.insert(
        "observed_timestamp".to_string(),
        Value::String(timestamp.to_string()),
    );
    record.insert("level".to_string(), Value::String(level.clone()));
    record.insert(
        "severity_text".to_string(),
        Value::String(severity_text(&level)),
    );
    record.insert(
        "severity_number".to_string(),
        Value::Number(severity_number(&level).into()),
    );
    record.insert("service".to_string(), Value::String(cfg.service.clone()));
    record.insert("env".to_string(), Value::String(cfg.env.clone()));
    record.insert("host".to_string(), Value::String(cfg.host.clone()));
    record.insert("version".to_string(), Value::String(cfg.version.clone()));
    record.insert("git_sha".to_string(), Value::String(cfg.git_sha.clone()));
    record.insert(
        "release_datetime".to_string(),
        Value::String(cfg.release_datetime.clone()),
    );
    record.insert("logger".to_string(), Value::String(logger.to_string()));
    record.insert("message".to_string(), Value::String(message.to_string()));

    for (key, value) in event_fields {
        record.insert(key, value);
    }

    // Keep the existing span aliases and add the canonical request fields.
    if let Some(method) = record.get("method").cloned()
        && !record.contains_key("http_method")
    {
        record.insert("http_method".to_string(), method);
    }
    if let Some(path) = record.get("path").cloned()
        && !record.contains_key("endpoint")
    {
        record.insert("endpoint".to_string(), path);
    }
    if let Some(uri) = record.get("uri").cloned()
        && !record.contains_key("endpoint")
    {
        record.insert("endpoint".to_string(), uri);
    }

    if let Some(exception) = exception {
        if !record.contains_key("event_name") {
            record.insert(
                "event_name".to_string(),
                Value::String("exception".to_string()),
            );
        }
        record.insert("exception".to_string(), exception);
    }

    let mut value = Value::Object(record);
    redactor.redact_value(&mut value);
    sanitize_value(&mut value);
    value
}

fn extract_exception(fields: &mut BTreeMap<String, Value>) -> Option<Value> {
    let explicit = fields.remove("exception");
    let type_name = fields
        .remove("exception_type")
        .or_else(|| fields.remove("exception.type"));
    let message = fields
        .remove("exception_message")
        .or_else(|| fields.remove("exception.message"));
    let stacktrace = fields
        .remove("exception_stacktrace")
        .or_else(|| fields.remove("exception.stacktrace"));

    if type_name.is_none() && message.is_none() && stacktrace.is_none() {
        return explicit;
    }
    if let Some(existing) = explicit {
        // If a caller passed both, prefer the explicit object but fill missing pieces.
        return Some(existing);
    }
    Some(json!({
        "type": type_name.map(|v| value_as_message(&v)).unwrap_or_else(|| "Error".to_string()),
        "message": message.map(|v| value_as_message(&v)).unwrap_or_default(),
        "stacktrace": stacktrace.map(|v| value_as_message(&v)).unwrap_or_default(),
    }))
}

pub fn json_line(record: &Value) -> String {
    serde_json::to_string(record).unwrap_or_else(|_| {
        "{\"level\":\"error\",\"message\":\"failed to serialize log record\"}".to_string()
    })
}

/// Human-readable single-line text format.
pub fn format_text_line(record: &Value) -> String {
    let ts = record
        .get("timestamp")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let level = record
        .get("level")
        .and_then(Value::as_str)
        .unwrap_or("info")
        .to_ascii_uppercase();
    let logger = record
        .get("logger")
        .and_then(Value::as_str)
        .unwrap_or("phonecam");
    let message = record
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let mut out = format!("{ts} {level} {logger}: {message}");
    if let Some(map) = record.as_object() {
        for key in [
            "service",
            "env",
            "host",
            "version",
            "git_sha",
            "release_datetime",
        ] {
            if let Some(value) = map.get(key) {
                out.push_str(&format!(" {key}={}", scalar_to_text(value)));
            }
        }
        for (key, value) in map {
            if matches!(
                key.as_str(),
                "timestamp"
                    | "observed_timestamp"
                    | "level"
                    | "severity_text"
                    | "severity_number"
                    | "logger"
                    | "message"
                    | "service"
                    | "env"
                    | "host"
                    | "version"
                    | "git_sha"
                    | "release_datetime"
            ) {
                continue;
            }
            out.push_str(&format!(" {key}={}", scalar_to_text(value)));
        }
    }
    out
}

fn scalar_to_text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// One OTLP log record ready to be placed in an OTLP/HTTP JSON payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OtlpLogRecord {
    pub time_unix_nano: String,
    pub observed_time_unix_nano: String,
    pub severity_text: String,
    pub severity_number: u8,
    pub body: String,
}

impl OtlpLogRecord {
    pub fn from_record(time_unix_nano: &str, level: &str, json_body: &str) -> Self {
        Self {
            time_unix_nano: time_unix_nano.to_string(),
            observed_time_unix_nano: time_unix_nano.to_string(),
            severity_text: severity_text(level),
            severity_number: severity_number(level),
            body: json_body.to_string(),
        }
    }
}

fn otlp_attribute(key: &str, value: &str) -> Value {
    json!({
        "key": key,
        "value": { "stringValue": value }
    })
}

/// Build an OTLP/HTTP JSON `ExportLogsServiceRequest` payload whose log bodies
/// are the one-line JSON records and whose resource carries the service identity.
pub fn build_otlp_payload(cfg: &ObservabilityConfig, records: &[OtlpLogRecord]) -> Value {
    let resource_attributes = vec![
        otlp_attribute("service.name", &cfg.service),
        otlp_attribute("host.name", &cfg.host),
        otlp_attribute("deployment.environment.name", &cfg.env),
        otlp_attribute("service.version", &cfg.version),
        otlp_attribute("service.instance.id", &cfg.host),
        otlp_attribute("vcs.revision", &cfg.git_sha),
        otlp_attribute("release.datetime", &cfg.release_datetime),
    ];

    let log_records: Vec<Value> = records
        .iter()
        .map(|record| {
            json!({
                "timeUnixNano": record.time_unix_nano,
                "observedTimeUnixNano": record.observed_time_unix_nano,
                "severityText": record.severity_text,
                "severityNumber": record.severity_number,
                "body": { "stringValue": record.body },
                "attributes": [
                    otlp_attribute("process", &cfg.service)
                ]
            })
        })
        .collect();

    json!({
        "resourceLogs": [{
            "resource": {
                "attributes": resource_attributes
            },
            "scopeLogs": [{
                "scope": {
                    "name": "phonecam",
                    "version": cfg.version
                },
                "logRecords": log_records
            }]
        }]
    })
}

/// Build the OTLP payload for a sample log record (used by tests and tooling).
pub fn build_otlp_payload_for_record(
    cfg: &ObservabilityConfig,
    record: &Value,
    time_unix_nano: &str,
) -> Value {
    let level = record
        .get("level")
        .and_then(Value::as_str)
        .unwrap_or("info");
    let body = json_line(record);
    build_otlp_payload(
        cfg,
        &[OtlpLogRecord::from_record(time_unix_nano, level, &body)],
    )
}

/// Whether the configured display format is JSON.
pub fn is_json_format(format: LogFormat) -> bool {
    matches!(format, LogFormat::Json)
}
