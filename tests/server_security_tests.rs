use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use std::sync::{Arc, Mutex};
use tower::ServiceExt;

use phonecam::config::AppConfig;
use phonecam::pipeline::StreamManager;
use phonecam::server::{
    AppState, create_router, create_router_with_auth, create_router_with_options,
};

fn setup_default_app() -> axum::Router {
    let cfg = AppConfig::default();
    let state = Arc::new(AppState {
        stream_mgr: Mutex::new(StreamManager::new(cfg)),
    });
    create_router(state)
}

#[tokio::test]
async fn test_cors_strict_by_default_and_configurable() {
    // 1. Default strict mode: no Access-Control-Allow-Origin header emitted
    let default_app = setup_default_app();
    let req = Request::builder()
        .uri("/healthz")
        .method("GET")
        .header("Origin", "https://evil.example.com")
        .body(Body::empty())
        .unwrap();
    let res = default_app.oneshot(req).await.unwrap();
    assert!(res.headers().get("access-control-allow-origin").is_none());

    // 2. Explicit allowed origin: allows configured origin only
    let cfg = AppConfig::default();
    let state = Arc::new(AppState {
        stream_mgr: Mutex::new(StreamManager::new(cfg)),
    });
    let allowed = vec!["http://localhost:3000".to_string()];
    let app = create_router_with_options(state, &allowed, None);

    let req_ok = Request::builder()
        .uri("/healthz")
        .method("GET")
        .header("Origin", "http://localhost:3000")
        .body(Body::empty())
        .unwrap();
    let res_ok = app.clone().oneshot(req_ok).await.unwrap();
    assert_eq!(
        res_ok
            .headers()
            .get("access-control-allow-origin")
            .and_then(|v| v.to_str().ok()),
        Some("http://localhost:3000")
    );

    let req_blocked = Request::builder()
        .uri("/healthz")
        .method("GET")
        .header("Origin", "https://evil.example.com")
        .body(Body::empty())
        .unwrap();
    let res_blocked = app.oneshot(req_blocked).await.unwrap();
    assert!(
        res_blocked
            .headers()
            .get("access-control-allow-origin")
            .is_none()
    );
}

#[tokio::test]
async fn test_api_bearer_token_authentication() {
    let cfg = AppConfig::default();
    let state = Arc::new(AppState {
        stream_mgr: Mutex::new(StreamManager::new(cfg)),
    });
    let app = create_router_with_options(state, &[], Some("secret-token-123".to_string()));

    // Missing token -> 401
    let res_unauth = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/logs")
                .method("GET")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_unauth.status(), StatusCode::UNAUTHORIZED);

    // Valid token -> 200
    let res_auth = app
        .oneshot(
            Request::builder()
                .uri("/api/logs")
                .method("GET")
                .header("Authorization", "Bearer secret-token-123")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_auth.status(), StatusCode::OK);
}

#[tokio::test]
async fn test_custom_auth_header_and_disabled_auth_modes() {
    // 1. Custom header (e.g. X-API-Key) with fixed code
    let cfg = AppConfig::default();
    let state = Arc::new(AppState {
        stream_mgr: Mutex::new(StreamManager::new(cfg)),
    });
    let app_custom =
        create_router_with_auth(state, &[], Some("fixed-key-99".to_string()), "X-API-Key");

    let res_missing = app_custom
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/logs")
                .method("GET")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_missing.status(), StatusCode::UNAUTHORIZED);

    let res_ok = app_custom
        .oneshot(
            Request::builder()
                .uri("/api/logs")
                .method("GET")
                .header("X-API-Key", "fixed-key-99")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_ok.status(), StatusCode::OK);

    // 2. Empty/disabled token -> open without auth header
    let cfg2 = AppConfig::default();
    let state2 = Arc::new(AppState {
        stream_mgr: Mutex::new(StreamManager::new(cfg2)),
    });
    let app_open = create_router_with_auth(state2, &[], Some(String::new()), "authorization");
    let res_open = app_open
        .oneshot(
            Request::builder()
                .uri("/api/logs")
                .method("GET")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_open.status(), StatusCode::OK);
}

#[tokio::test]
async fn test_input_validation_rejects_malicious_payloads() {
    let app = setup_default_app();

    // Invalid facing
    let res_facing = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/set-facing")
                .method("POST")
                .header("Content-Type", "application/json")
                .body(Body::from(r#"{"facing":"--evil"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_facing.status(), StatusCode::BAD_REQUEST);

    // Invalid rotation
    let res_rot = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/set-rotation")
                .method("POST")
                .header("Content-Type", "application/json")
                .body(Body::from(r#"{"rotation":45}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_rot.status(), StatusCode::BAD_REQUEST);

    // Invalid resolution + attempt to inject log_file on /api/start
    let res_start = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/start")
                .method("POST")
                .header("Content-Type", "application/json")
                .body(Body::from(
                    r#"{"resolution":"invalid","log_file":"/etc/passwd","max_log_lines":9999}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_start.status(), StatusCode::BAD_REQUEST);
    assert!(res_start.headers().get("x-request-id").is_some());

    // Invalid Wi-Fi address injection attempt
    let res_wifi = app
        .oneshot(
            Request::builder()
                .uri("/api/connect-wifi")
                .method("POST")
                .header("Content-Type", "application/json")
                .body(Body::from(r#"{"address":"-s 127.0.0.1"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_wifi.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn test_status_never_leaks_api_token_and_start_cannot_mutate_log_file() {
    use http_body_util::BodyExt;

    let cfg = AppConfig {
        api_token: "super-secret-fixed-token-999".to_string(),
        ..Default::default()
    };
    let expected_log_path = cfg.resolved_log_file();
    let state = Arc::new(AppState {
        stream_mgr: Mutex::new(StreamManager::new(cfg)),
    });
    let app = create_router(state.clone());

    // 1. GET /api/status must NEVER serialize api_token
    let status_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/status")
                .method("GET")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(status_res.status(), StatusCode::OK);
    let body = status_res.into_body().collect().await.unwrap().to_bytes();
    let text = String::from_utf8_lossy(&body);
    assert!(!text.contains("super-secret-fixed-token-999"));

    // 2. POST /api/start cannot overwrite log_file_path even if attacker passes log_file
    let _ = app
        .oneshot(
            Request::builder()
                .uri("/api/start")
                .method("POST")
                .header("Content-Type", "application/json")
                .body(Body::from(
                    r#"{"facing":"invalid","log_file":"/etc/passwd","video_nr":99}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let mgr = state.stream_mgr.lock().unwrap();
    assert_eq!(*mgr.log_file_path(), expected_log_path);
}
