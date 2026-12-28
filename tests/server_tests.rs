use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use http_body_util::BodyExt;
use std::sync::{Arc, Mutex};
use tower::ServiceExt;

use phonecam::config::AppConfig;
use phonecam::pipeline::StreamManager;
use phonecam::server::{AppState, create_router};

fn setup_test_app() -> (axum::Router, Arc<AppState>) {
    let cfg = AppConfig::default();
    let stream_mgr = Mutex::new(StreamManager::new(cfg));
    let state = Arc::new(AppState { stream_mgr });
    let router = create_router(state.clone());
    (router, state)
}

#[tokio::test]
async fn test_get_status_endpoint() {
    let (app, _) = setup_test_app();

    let request = Request::builder()
        .uri("/api/status")
        .method("GET")
        .body(Body::empty())
        .unwrap();

    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let body = response.into_body().collect().await.unwrap().to_bytes();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();

    assert!(json.get("device").is_some());
    assert!(json.get("config").is_some());
    assert!(json.get("accent_color").is_some());
    assert_eq!(json["config"]["facing"], "back");
}

#[tokio::test]
async fn test_toggle_flip_h_endpoint() {
    let (app, state) = setup_test_app();

    let request = Request::builder()
        .uri("/api/toggle-flip-h")
        .method("POST")
        .body(Body::empty())
        .unwrap();

    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let body = response.into_body().collect().await.unwrap().to_bytes();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["flip_h"], true);

    let mgr = state.stream_mgr.lock().unwrap();
    assert!(mgr.current_config().flip_h);
}

#[tokio::test]
async fn test_toggle_flip_v_endpoint() {
    let (app, state) = setup_test_app();

    let request = Request::builder()
        .uri("/api/toggle-flip-v")
        .method("POST")
        .body(Body::empty())
        .unwrap();

    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let body = response.into_body().collect().await.unwrap().to_bytes();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["flip_v"], true);

    let mgr = state.stream_mgr.lock().unwrap();
    assert!(mgr.current_config().flip_v);
}

#[tokio::test]
async fn test_toggle_invert_endpoint() {
    let (app, state) = setup_test_app();

    let request = Request::builder()
        .uri("/api/toggle-invert")
        .method("POST")
        .body(Body::empty())
        .unwrap();

    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let body = response.into_body().collect().await.unwrap().to_bytes();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["invert"], true);

    let mgr = state.stream_mgr.lock().unwrap();
    assert!(mgr.current_config().invert);
}

#[tokio::test]
async fn test_set_facing_endpoint() {
    let (app, state) = setup_test_app();

    let payload = serde_json::json!({ "facing": "front" }).to_string();
    let request = Request::builder()
        .uri("/api/set-facing")
        .method("POST")
        .header("Content-Type", "application/json")
        .body(Body::from(payload))
        .unwrap();

    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let mgr = state.stream_mgr.lock().unwrap();
    assert_eq!(mgr.current_config().facing, "front");
}

#[tokio::test]
async fn test_select_camera_endpoint() {
    let (app, state) = setup_test_app();

    let payload = serde_json::json!({ "id": 2, "facing": "back" }).to_string();
    let request = Request::builder()
        .uri("/api/select-camera")
        .method("POST")
        .header("Content-Type", "application/json")
        .body(Body::from(payload))
        .unwrap();

    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let mgr = state.stream_mgr.lock().unwrap();
    assert_eq!(mgr.current_config().camera_id, Some(2));
    assert_eq!(mgr.current_config().facing, "back");
}

#[tokio::test]
async fn test_get_logs_endpoint() {
    let (app, _) = setup_test_app();

    let request = Request::builder()
        .uri("/api/logs")
        .method("GET")
        .body(Body::empty())
        .unwrap();

    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let body = response.into_body().collect().await.unwrap().to_bytes();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert!(json.is_array());
}

#[tokio::test]
async fn test_connect_wifi_endpoint_invalid_ip() {
    let (app, _) = setup_test_app();

    let request = Request::builder()
        .uri("/api/connect-wifi")
        .method("POST")
        .header("Content-Type", "application/json")
        .body(Body::from(r#"{"address": "127.0.0.1:9999"}"#))
        .unwrap();

    let response = app.oneshot(request).await.unwrap();
    // Since 9999 is unlikely to be listening ADB, it either returns 400 or handled gracefully
    assert!(response.status() == StatusCode::BAD_REQUEST || response.status() == StatusCode::OK);
}

#[tokio::test]
async fn test_enable_tcpip_endpoint() {
    let (app, _) = setup_test_app();

    let request = Request::builder()
        .uri("/api/enable-tcpip")
        .method("POST")
        .header("Content-Type", "application/json")
        .body(Body::empty())
        .unwrap();

    let response = app.oneshot(request).await.unwrap();
    assert!(response.status() == StatusCode::BAD_REQUEST || response.status() == StatusCode::OK);
}

#[tokio::test]
async fn test_healthz_and_version_endpoints() {
    let (app, _) = setup_test_app();

    let health_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/healthz")
                .method("GET")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(health_res.status(), StatusCode::OK);

    let ver_res = app
        .oneshot(
            Request::builder()
                .uri("/version")
                .method("GET")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ver_res.status(), StatusCode::OK);
    let body = ver_res.into_body().collect().await.unwrap().to_bytes();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["version"], env!("CARGO_PKG_VERSION"));
    assert!(json.get("git_sha").is_some());
    assert!(json.get("build_timestamp").is_some());
}

#[tokio::test]
async fn test_cors_strict_by_default_and_configurable() {
    use phonecam::server::create_router_with_options;

    // 1. Default strict mode: no Access-Control-Allow-Origin header emitted
    let (default_app, _) = setup_test_app();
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
    use phonecam::server::create_router_with_options;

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
    use phonecam::server::create_router_with_auth;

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
    let (app, _) = setup_test_app();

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

    // Invalid card_label injection attempt on /api/start
    let bad_cfg = AppConfig {
        card_label: "Cam; rm -rf /".to_string(),
        ..Default::default()
    };
    let res_start = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/start")
                .method("POST")
                .header("Content-Type", "application/json")
                .body(Body::from(serde_json::to_string(&bad_cfg).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_start.status(), StatusCode::BAD_REQUEST);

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
async fn test_disconnect_wifi_endpoint() {
    let (app, _) = setup_test_app();

    let request = Request::builder()
        .uri("/api/disconnect-wifi")
        .method("POST")
        .header("Content-Type", "application/json")
        .body(Body::from(r#"{"address": "127.0.0.1:5555"}"#))
        .unwrap();

    let response = app.oneshot(request).await.unwrap();
    assert!(response.status() == StatusCode::BAD_REQUEST || response.status() == StatusCode::OK);
}
