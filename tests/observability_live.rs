use std::collections::BTreeMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use phonecam::config::UserStateConfig;
use phonecam::observability::config::{EnvSource, known_secrets, resolve_observability_config};
use phonecam::observability::exporter::{basic_auth_header, http_post_json, post_otlp_json};
use phonecam::observability::format::{
    build_log_record, build_otlp_payload_for_record, now_timestamp,
};
use phonecam::observability::redact::Redactor;
use serde_json::{Value, json};

const DEFAULT_SEARCH_URL: &str = "http://observe.home.arpa/api/default/_search?type=logs";

/// Builds the OTLP/HTTP JSON payload for a sample phonecam log, posts it to the
/// live OpenObserve endpoint using OPENOBSERVE_USER/OPENOBSERVE_PASSWORD, then
/// queries `homelab_logs` until the row for process='phonecam' is visible.
///
/// Run with:
///   set -a; source /home/rvs/.credentials; set +a
///   cargo test --test observability_live -- --ignored --nocapture
#[test]
#[ignore = "requires live OpenObserve credentials and network access"]
fn live_send_sample_log_to_openobserve_and_query() {
    let env = EnvSource::from_process_with_dotenv();
    let user = env
        .get("OPENOBSERVE_USER")
        .expect("OPENOBSERVE_USER must be set")
        .to_string();
    let password = env
        .get("OPENOBSERVE_PASSWORD")
        .expect("OPENOBSERVE_PASSWORD must be set")
        .to_string();
    let cfg = resolve_observability_config(None, None, &UserStateConfig::default(), &env);
    let redactor = Redactor::new(known_secrets(&cfg, &env));

    let marker = format!("phonecam otlp live validation {}", std::process::id());
    let mut fields = BTreeMap::new();
    fields.insert("request_id".to_string(), json!("live-validation-1"));
    fields.insert("endpoint".to_string(), json!("/api/status"));
    fields.insert("http_method".to_string(), json!("GET"));
    fields.insert("http_status".to_string(), json!(200));
    fields.insert("duration_ms".to_string(), json!(1.5));

    let (timestamp, unix_nanos) = now_timestamp();
    let record = build_log_record(
        &cfg,
        &redactor,
        &timestamp,
        "info",
        "phonecam::observability_live",
        &marker,
        &fields,
    );
    let payload = build_otlp_payload_for_record(&cfg, &record, &unix_nanos);
    println!(
        "OTLP payload:\n{}",
        serde_json::to_string_pretty(&payload).expect("payload serialization")
    );

    let post_response = post_otlp_json(&cfg, &payload).expect("OTLP POST failed");
    println!(
        "OTLP POST status={} body={}",
        post_response.status, post_response.body
    );
    assert!(
        (200..300).contains(&post_response.status),
        "unexpected OTLP POST status {}: {}",
        post_response.status,
        post_response.body
    );

    let search_url = env
        .get("OBSERVABILITY_SEARCH_URL")
        .unwrap_or(DEFAULT_SEARCH_URL);
    let auth = basic_auth_header(Some(&user), Some(&password)).expect("basic auth header");
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let start_time = now_secs.saturating_sub(900) * 1_000_000;
    let end_time = (now_secs + 60) * 1_000_000;
    let sql = format!(
        "SELECT * FROM \"homelab_logs\" WHERE process = '{}' ORDER BY _timestamp DESC",
        cfg.service
    );
    let search_body = json!({
        "query": {
            "sql": sql,
            "start_time": start_time,
            "end_time": end_time,
            "from": 0,
            "size": 20
        }
    })
    .to_string();
    let search_headers = [("Authorization", auth.as_str())];

    let mut found: Option<Value> = None;
    for attempt in 1..=30 {
        let response = http_post_json(
            search_url,
            &search_headers,
            &search_body,
            Duration::from_secs(5),
        )
        .expect("OpenObserve search request failed");
        let parsed: Value = serde_json::from_str(&response.body)
            .unwrap_or_else(|_| json!({ "raw": response.body }));
        if let Some(hits) = parsed.get("hits").and_then(Value::as_array)
            && let Some(hit) = hits.iter().find(|hit| {
                hit.get("message")
                    .and_then(Value::as_str)
                    .is_some_and(|m| m.contains(&marker))
                    || hit
                        .get("body")
                        .and_then(Value::as_str)
                        .is_some_and(|m| m.contains(&marker))
            })
        {
            println!(
                "query attempt {attempt} matched hit:\n{}",
                serde_json::to_string_pretty(hit).unwrap_or_default()
            );
            found = Some(hit.clone());
            break;
        }
        println!(
            "query attempt {attempt}: not visible yet (status={}, hits={})",
            response.status,
            parsed
                .get("hits")
                .and_then(Value::as_array)
                .map(|hits| hits.len())
                .unwrap_or(0)
        );
        std::thread::sleep(Duration::from_secs(1));
    }

    let hit = found.expect("sample log not found in OpenObserve homelab_logs within timeout");
    println!(
        "validated hit:\n{}",
        serde_json::to_string_pretty(&hit).unwrap_or_default()
    );
    assert_eq!(hit["process"], Value::String(cfg.service.clone()));
    assert_eq!(hit["service"], Value::String(cfg.service.clone()));
    assert_eq!(hit["level"], Value::String("info".to_string()));
    let message = hit["message"].as_str().unwrap_or_default();
    assert!(message.contains(&marker), "message was {message}");
    assert_eq!(
        hit["request_id"],
        Value::String("live-validation-1".to_string())
    );
    assert_eq!(hit["http_method"], Value::String("GET".to_string()));
    assert_eq!(hit["http_status"], json!(200));
    assert!(hit["duration_ms"].is_number());
}
