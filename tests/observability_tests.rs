use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::{Duration, Instant, UNIX_EPOCH};

use phonecam::config::UserStateConfig;
use phonecam::observability::config::{
    EnvSource, LogFormat, normalize_filter_level, parse_dotenv, resolve_log_format,
    resolve_log_level, resolve_observability_config,
};
use phonecam::observability::exporter::{LogExporter, base64_encode, basic_auth_header};
use phonecam::observability::format::{
    MAX_FIELD_LEN, OtlpLogRecord, build_log_record, build_otlp_payload,
    build_otlp_payload_for_record, format_text_line, json_line, sanitize_text,
    timestamp_from_system_time,
};
use phonecam::observability::logging::{LogSink, SharedSink};
use phonecam::observability::redact::Redactor;
use serde_json::{Value, json};

fn empty_env() -> EnvSource {
    EnvSource::from_map(HashMap::new())
}

fn env_with(pairs: &[(&str, &str)]) -> EnvSource {
    let mut map = HashMap::new();
    for (key, value) in pairs {
        map.insert((*key).to_string(), (*value).to_string());
    }
    EnvSource::from_map(map)
}

fn sample_config() -> phonecam::observability::ObservabilityConfig {
    let mut map = HashMap::new();
    map.insert("OBSERVABILITY_HOST".to_string(), "testhost".to_string());
    map.insert("OBSERVABILITY_VERSION".to_string(), "1.2.3".to_string());
    map.insert("OBSERVABILITY_GIT_SHA".to_string(), "abc1234".to_string());
    map.insert(
        "OBSERVABILITY_RELEASE_DATETIME".to_string(),
        "2027-01-01T00:00:00Z".to_string(),
    );
    resolve_observability_config(
        None,
        None,
        &UserStateConfig::default(),
        &EnvSource::from_map(map),
    )
}

#[test]
fn test_observability_config_defaults() {
    let env = empty_env();
    let cfg = resolve_observability_config(None, None, &UserStateConfig::default(), &env);
    assert!(!cfg.enabled);
    assert_eq!(cfg.service, "phonecam");
    assert_eq!(cfg.env, "homelab");
    assert!(!cfg.host.is_empty());
    assert_eq!(cfg.version, env!("CARGO_PKG_VERSION"));
    assert!(!cfg.git_sha.is_empty());
    assert!(!cfg.release_datetime.is_empty());
    assert_eq!(
        cfg.otlp_endpoint,
        "http://observe.home.arpa/api/default/v1/logs"
    );
    assert_eq!(cfg.stream, "homelab_logs");
    assert_eq!(cfg.log_level, "info");
    assert_eq!(cfg.log_format, LogFormat::Json);
    assert_eq!(cfg.queue_capacity, 1024);
    assert_eq!(cfg.flush_interval_ms, 500);
    assert_eq!(cfg.http_timeout_ms, 5000);
    assert_eq!(cfg.user, None);
    assert_eq!(cfg.password, None);
}

#[test]
fn test_observability_config_env_overrides_and_debug_redaction() {
    let env = env_with(&[
        ("OBSERVABILITY_ENABLED", "true"),
        ("OBSERVABILITY_SERVICE", "phonecam-test"),
        ("OBSERVABILITY_ENV", "stg"),
        ("OBSERVABILITY_HOST", "customhost"),
        ("OBSERVABILITY_VERSION", "9.9.9"),
        ("OBSERVABILITY_GIT_SHA", "deadbeef"),
        ("OBSERVABILITY_RELEASE_DATETIME", "2027-02-03T04:05:06Z"),
        (
            "OBSERVABILITY_OTLP_ENDPOINT",
            "http://127.0.0.1:4318/v1/logs",
        ),
        ("OBSERVABILITY_STREAM", "custom_logs"),
        ("OBSERVABILITY_QUEUE_CAPACITY", "32"),
        ("OBSERVABILITY_FLUSH_INTERVAL_MS", "100"),
        ("OBSERVABILITY_HTTP_TIMEOUT_MS", "750"),
        ("OBSERVABILITY_LOG_LEVEL", "debug"),
        ("LOG_LEVEL", "warn"),
        ("OBSERVABILITY_LOG_FORMAT", "text"),
        ("LOG_FORMAT", "json"),
        ("OPENOBSERVE_USER", "tester"),
        ("OPENOBSERVE_PASSWORD", "s3cr3t-password"),
    ]);
    let cfg = resolve_observability_config(None, None, &UserStateConfig::default(), &env);
    assert!(cfg.enabled);
    assert_eq!(cfg.service, "phonecam-test");
    assert_eq!(cfg.env, "stg");
    assert_eq!(cfg.host, "customhost");
    assert_eq!(cfg.version, "9.9.9");
    assert_eq!(cfg.git_sha, "deadbeef");
    assert_eq!(cfg.release_datetime, "2027-02-03T04:05:06Z");
    assert_eq!(cfg.otlp_endpoint, "http://127.0.0.1:4318/v1/logs");
    assert_eq!(cfg.stream, "custom_logs");
    assert_eq!(cfg.queue_capacity, 32);
    assert_eq!(cfg.flush_interval_ms, 100);
    assert_eq!(cfg.http_timeout_ms, 750);
    assert_eq!(cfg.log_level, "debug");
    assert_eq!(cfg.log_format, LogFormat::Text);
    assert_eq!(cfg.user.as_deref(), Some("tester"));
    assert_eq!(cfg.password.as_deref(), Some("s3cr3t-password"));

    let debug = format!("{cfg:?}");
    assert!(!debug.contains("s3cr3t-password"));
    assert!(debug.contains("[REDACTED]"));

    // CLI overrides every env/config source.
    let cli_cfg = resolve_observability_config(
        Some("trace"),
        Some("json"),
        &UserStateConfig::default(),
        &env,
    );
    assert_eq!(cli_cfg.log_level, "trace");
    assert_eq!(cli_cfg.log_format, LogFormat::Json);
}

#[test]
fn test_log_level_and_format_precedence() {
    let user_cfg = UserStateConfig {
        log_level: "error".to_string(),
        log_format: "json".to_string(),
        ..Default::default()
    };
    let env = env_with(&[("LOG_LEVEL", "warn"), ("LOG_FORMAT", "text")]);
    assert_eq!(resolve_log_level(None, &user_cfg, &env), "warn");
    assert_eq!(resolve_log_format(None, &user_cfg, &env), LogFormat::Text);

    let env2 = env_with(&[
        ("LOG_LEVEL", "warn"),
        ("OBSERVABILITY_LOG_LEVEL", "debug"),
        ("LOG_FORMAT", "text"),
        ("OBSERVABILITY_LOG_FORMAT", "json"),
    ]);
    assert_eq!(resolve_log_level(None, &user_cfg, &env2), "debug");
    assert_eq!(resolve_log_format(None, &user_cfg, &env2), LogFormat::Json);

    assert_eq!(normalize_filter_level("silent"), "off");
    assert_eq!(normalize_filter_level("WARNING"), "warn");
    assert_eq!(normalize_filter_level("info"), "info");
}

#[test]
fn test_dotenv_parsing_and_template_log_format() {
    let parsed = parse_dotenv(
        "# comment\n\nexport OBSERVABILITY_ENABLED=true\nLOG_FORMAT=\"text\"\nQUOTED='value with spaces'\nINVALID LINE\n",
    );
    assert_eq!(
        parsed.get("OBSERVABILITY_ENABLED").map(String::as_str),
        Some("true")
    );
    assert_eq!(parsed.get("LOG_FORMAT").map(String::as_str), Some("text"));
    assert_eq!(
        parsed.get("QUOTED").map(String::as_str),
        Some("value with spaces")
    );
    assert!(!parsed.contains_key("INVALID LINE"));

    let template: UserStateConfig =
        toml::from_str(UserStateConfig::template_str()).expect("config template must parse");
    assert_eq!(template.log_format, "json");
    assert_eq!(template.log_level, "info");
}

#[test]
fn test_redaction_text_patterns() {
    let redactor = Redactor::new(vec!["known-super-secret".to_string()]);
    let raw = concat!(
        "Authorization: Bearer abc123token\n",
        "password=hunter2\n",
        "url=http://alice:urlpass@example.com/cb?access_token=qtok&page=2\n",
        "cookie=sid=cookievalue\n",
        "known-super-secret\n",
        "-----BEGIN RSA PRIVATE KEY-----\nMIIEsecretkeymaterial\n-----END RSA PRIVATE KEY-----\n",
        "tail ok"
    );
    let out = redactor.redact_text(raw);
    for leaked in [
        "abc123token",
        "hunter2",
        "alice:urlpass",
        "urlpass",
        "qtok",
        "cookievalue",
        "known-super-secret",
        "MIIEsecretkeymaterial",
    ] {
        assert!(!out.contains(leaked), "leaked {leaked} in: {out}");
    }
    assert!(out.contains("[REDACTED]"));
    assert!(out.contains("page=2"));
    assert!(out.contains("tail ok"));
}

#[test]
fn test_redaction_nested_json() {
    let redactor = Redactor::new(vec!["runtime-secret-42".to_string()]);
    let mut value = json!({
        "level": "info",
        "message": "login password=hunter2 runtime-secret-42",
        "user": {
            "name": "alice",
            "password": "p1",
            "nested": { "api_key": "key1" }
        },
        "headers": {
            "Authorization": "Bearer bearer-value",
            "Cookie": "sid=xyz"
        },
        "url": "http://alice:hunter2@example.com/callback?token=abc&page=1",
        "stacktrace": "Error: boom\n  at app.rs:1\npassword=stackpass",
        "items": [
            { "secret": "item-secret" },
            "token=inline-token",
            "safe-item"
        ],
        "safe": "hello"
    });
    redactor.redact_value(&mut value);
    let serialized = value.to_string();
    for leaked in [
        "hunter2",
        "p1",
        "key1",
        "bearer-value",
        "sid=xyz",
        "token=abc",
        "stackpass",
        "item-secret",
        "inline-token",
        "runtime-secret-42",
    ] {
        assert!(
            !serialized.contains(leaked),
            "leaked {leaked} in: {serialized}"
        );
    }
    assert_eq!(
        value["user"]["password"],
        Value::String("[REDACTED]".to_string())
    );
    assert_eq!(
        value["user"]["nested"]["api_key"],
        Value::String("[REDACTED]".to_string())
    );
    assert_eq!(value["safe"], Value::String("hello".to_string()));
    assert!(serialized.contains("page=1"));
    assert!(serialized.contains("safe-item"));
}

#[test]
fn test_build_log_record_has_mandatory_fields_and_aliases() {
    let cfg = sample_config();
    let redactor = Redactor::new(Vec::new());
    let mut fields = BTreeMap::new();
    fields.insert("request_id".to_string(), json!("req-123"));
    fields.insert("method".to_string(), json!("POST"));
    fields.insert("path".to_string(), json!("/api/start"));
    fields.insert("http_status".to_string(), json!(200));
    fields.insert("duration_ms".to_string(), json!(12.5));
    fields.insert("password".to_string(), json!("hunter2"));

    let record = build_log_record(
        &cfg,
        &redactor,
        "2027-01-01T00:00:00.000Z",
        "INFO",
        "phonecam::test",
        "Stream started",
        &fields,
    );
    assert_eq!(record["timestamp"], "2027-01-01T00:00:00.000Z");
    assert_eq!(record["observed_timestamp"], "2027-01-01T00:00:00.000Z");
    assert_eq!(record["level"], "info");
    assert_eq!(record["severity_text"], "INFO");
    assert_eq!(record["severity_number"], 9);
    assert_eq!(record["service"], "phonecam");
    assert_eq!(record["env"], "homelab");
    assert_eq!(record["host"], "testhost");
    assert_eq!(record["version"], "1.2.3");
    assert_eq!(record["git_sha"], "abc1234");
    assert_eq!(record["release_datetime"], "2027-01-01T00:00:00Z");
    assert_eq!(record["logger"], "phonecam::test");
    assert_eq!(record["message"], "Stream started");
    assert_eq!(record["request_id"], "req-123");
    assert_eq!(record["method"], "POST");
    assert_eq!(record["http_method"], "POST");
    assert_eq!(record["path"], "/api/start");
    assert_eq!(record["endpoint"], "/api/start");
    assert_eq!(record["http_status"], 200);
    assert_eq!(record["duration_ms"], 12.5);
    assert_eq!(record["password"], "[REDACTED]");

    let text = format_text_line(&record);
    assert!(text.contains("INFO phonecam::test: Stream started"));
    assert!(text.contains("service=phonecam"));
}

#[test]
fn test_error_record_exception_fields_redacted_and_one_line() {
    let cfg = sample_config();
    let redactor = Redactor::new(vec!["runtime-secret-42".to_string()]);
    let mut fields = BTreeMap::new();
    fields.insert("exception_type".to_string(), json!("std::io::Error"));
    fields.insert(
        "exception_message".to_string(),
        json!("open failed: password=hunter2 runtime-secret-42"),
    );
    fields.insert(
        "exception_stacktrace".to_string(),
        json!("Error: boom\n  at main.rs:10:5\nAuthorization: Bearer abc123token"),
    );
    fields.insert("request_id".to_string(), json!("req-err-1"));

    let record = build_log_record(
        &cfg,
        &redactor,
        "2027-01-01T00:00:00.000Z",
        "error",
        "phonecam::test",
        "exception",
        &fields,
    );
    assert_eq!(record["level"], "error");
    assert_eq!(record["event_name"], "exception");
    assert_eq!(record["exception"]["type"], "std::io::Error");
    let exc_message = record["exception"]["message"].as_str().unwrap();
    let exc_stack = record["exception"]["stacktrace"].as_str().unwrap();
    assert!(!exc_message.contains("hunter2"));
    assert!(!exc_message.contains("runtime-secret-42"));
    assert!(!exc_stack.contains("abc123token"));
    assert!(exc_message.contains("[REDACTED]"));
    assert!(exc_stack.contains("\\n"));
    let line = json_line(&record);
    assert!(!line.contains('\n'));
    assert!(!line.contains('\r'));
    assert!(!line.contains("hunter2"));
    assert!(!line.contains("abc123token"));
    let parsed: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(parsed["request_id"], "req-err-1");
}

#[test]
fn test_otlp_payload_serialization_for_sample_log() {
    let cfg = sample_config();
    let redactor = Redactor::new(Vec::new());
    let mut fields = BTreeMap::new();
    fields.insert("request_id".to_string(), json!("req-otlp-1"));
    fields.insert("endpoint".to_string(), json!("/api/status"));
    fields.insert("http_method".to_string(), json!("GET"));
    fields.insert("http_status".to_string(), json!(200));
    fields.insert("duration_ms".to_string(), json!(3.25));

    let record = build_log_record(
        &cfg,
        &redactor,
        "2027-01-01T00:00:00.000Z",
        "info",
        "phonecam::server",
        "HTTP request completed",
        &fields,
    );
    let payload = build_otlp_payload_for_record(&cfg, &record, "1798761600000000000");

    let resource_attrs = payload["resourceLogs"][0]["resource"]["attributes"]
        .as_array()
        .unwrap();
    let find_attr = |key: &str| -> Option<String> {
        resource_attrs
            .iter()
            .find(|attr| attr["key"] == key)
            .and_then(|attr| attr["value"]["stringValue"].as_str())
            .map(str::to_string)
    };
    assert_eq!(find_attr("service.name").as_deref(), Some("phonecam"));
    assert_eq!(find_attr("host.name").as_deref(), Some("testhost"));
    assert_eq!(
        find_attr("deployment.environment.name").as_deref(),
        Some("homelab")
    );
    assert_eq!(find_attr("service.version").as_deref(), Some("1.2.3"));
    assert_eq!(find_attr("vcs.revision").as_deref(), Some("abc1234"));
    assert_eq!(
        find_attr("release.datetime").as_deref(),
        Some("2027-01-01T00:00:00Z")
    );

    let log_records = payload["resourceLogs"][0]["scopeLogs"][0]["logRecords"]
        .as_array()
        .unwrap();
    assert_eq!(log_records.len(), 1);
    let rec = &log_records[0];
    assert_eq!(rec["timeUnixNano"], "1798761600000000000");
    assert_eq!(rec["severityText"], "INFO");
    assert_eq!(rec["severityNumber"], 9);
    let attrs = rec["attributes"].as_array().unwrap();
    assert!(
        attrs
            .iter()
            .any(|a| a["key"] == "process" && a["value"]["stringValue"] == "phonecam")
    );
    let body = rec["body"]["stringValue"].as_str().unwrap();
    let parsed: Value = serde_json::from_str(body).unwrap();
    assert_eq!(parsed, record);
    assert_eq!(parsed["request_id"], "req-otlp-1");
    assert_eq!(parsed["http_status"], 200);

    // Serialized payload is a single valid JSON document.
    let serialized = serde_json::to_string(&payload).unwrap();
    assert!(!serialized.contains('\n'));
    let reparsed: Value = serde_json::from_str(&serialized).unwrap();
    assert_eq!(reparsed, payload);
}

#[test]
fn test_otlp_payload_batch_and_text_format_is_json_body() {
    let cfg = sample_config();
    let record = json!({
        "timestamp": "2027-01-01T00:00:00.000Z",
        "level": "warn",
        "message": "hello"
    });
    let payload = build_otlp_payload_for_record(&cfg, &record, "123");
    assert_eq!(
        payload["resourceLogs"][0]["scopeLogs"][0]["logRecords"][0]["severityText"],
        "WARN"
    );

    let records = vec![
        OtlpLogRecord::from_record("1", "info", "{\"message\":\"a\"}"),
        OtlpLogRecord::from_record("2", "warn", "{\"message\":\"b\"}"),
    ];
    let batch = build_otlp_payload(&cfg, &records);
    assert_eq!(
        batch["resourceLogs"][0]["scopeLogs"][0]["logRecords"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let text = format_text_line(&record);
    assert!(text.starts_with("2027-01-01T00:00:00.000Z WARN"));
}

#[test]
fn test_base64_and_basic_auth_header() {
    assert_eq!(base64_encode(b""), "");
    assert_eq!(base64_encode(b"f"), "Zg==");
    assert_eq!(base64_encode(b"fo"), "Zm8=");
    assert_eq!(base64_encode(b"foo"), "Zm9v");
    assert_eq!(base64_encode(b"user:pass"), "dXNlcjpwYXNz");
    assert_eq!(
        basic_auth_header(Some("user"), Some("pass")).as_deref(),
        Some("Basic dXNlcjpwYXNz")
    );
    assert_eq!(basic_auth_header(None, Some("pass")), None);
    assert_eq!(basic_auth_header(Some("user"), None), None);
}

#[test]
fn test_sanitize_text_and_timestamp() {
    assert_eq!(sanitize_text("a\nb\r\nc\t"), "a\\nb\\r\\nc\\t");
    let long = "x".repeat(MAX_FIELD_LEN + 500);
    let sanitized = sanitize_text(&long);
    assert!(sanitized.ends_with("...[truncated]"));
    assert!(sanitized.len() <= MAX_FIELD_LEN + "...[truncated]".len());

    let (rfc, nanos) = timestamp_from_system_time(UNIX_EPOCH);
    assert_eq!(rfc, "1970-01-01T00:00:00.000Z");
    assert_eq!(nanos, "0");

    let (rfc2, nanos2) =
        timestamp_from_system_time(UNIX_EPOCH + Duration::from_millis(1_700_000_000_123));
    assert_eq!(rfc2, "2023-11-14T22:13:20.123Z");
    assert_eq!(nanos2, "1700000000123000000");
}

#[test]
fn test_disabled_exporter_is_not_started() {
    let cfg = sample_config();
    assert!(!cfg.enabled);
    let redactor = Redactor::new(Vec::new());
    let sink = Arc::new(SharedSink::new(
        LogSink::Sink,
        Arc::new(cfg.clone()),
        Arc::new(redactor),
    ));
    let exporter = LogExporter::start(cfg, sink);
    assert!(exporter.is_none());
}

#[test]
fn test_exporter_queue_is_bounded_and_non_blocking_when_backend_unreachable() {
    let mut env = HashMap::new();
    env.insert("OBSERVABILITY_ENABLED".to_string(), "true".to_string());
    env.insert("OBSERVABILITY_HOST".to_string(), "testhost".to_string());
    env.insert(
        "OBSERVABILITY_OTLP_ENDPOINT".to_string(),
        "http://127.0.0.1:1/api/default/v1/logs".to_string(),
    );
    env.insert("OBSERVABILITY_QUEUE_CAPACITY".to_string(), "2".to_string());
    env.insert(
        "OBSERVABILITY_FLUSH_INTERVAL_MS".to_string(),
        "10".to_string(),
    );
    env.insert(
        "OBSERVABILITY_HTTP_TIMEOUT_MS".to_string(),
        "100".to_string(),
    );
    let cfg = resolve_observability_config(
        None,
        None,
        &UserStateConfig::default(),
        &EnvSource::from_map(env),
    );
    let redactor = Redactor::new(Vec::new());
    let sink = Arc::new(SharedSink::new(
        LogSink::Sink,
        Arc::new(cfg.clone()),
        Arc::new(redactor),
    ));
    let exporter = LogExporter::start(cfg, sink).expect("exporter should start");

    let started = Instant::now();
    let mut rejected = 0usize;
    for idx in 0..500 {
        let record = OtlpLogRecord::from_record(
            &idx.to_string(),
            "info",
            "{\"level\":\"info\",\"message\":\"backpressure test\"}",
        );
        if !exporter.push(record) {
            rejected += 1;
        }
    }
    let elapsed = started.elapsed();
    assert!(
        elapsed < Duration::from_millis(500),
        "pushing logs blocked for {elapsed:?}"
    );
    assert!(rejected > 0, "bounded queue must reject when full");
    exporter.shared().flush(Duration::from_millis(500));
}
