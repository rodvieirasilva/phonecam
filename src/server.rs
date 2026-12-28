use axum::{
    Json, Router,
    extract::{Query, Request, State},
    http::{HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use tower_http::cors::{Any, CorsLayer};

use crate::adb::{CameraInfo, DeviceInfo, DeviceStatus, detect_device, list_cameras};
use crate::config::{
    AppConfig, BuildInfo, build_info, validate_facing, validate_rotation, validate_wifi_address,
};
use crate::pipeline::{StreamManager, StreamState};
use crate::util::get_omarchy_accent;
use crate::v4l2::is_device_present;

pub struct AppState {
    pub stream_mgr: Mutex<StreamManager>,
}

#[derive(Default)]
struct CameraCache {
    serial: Option<String>,
    cameras: Vec<CameraInfo>,
}

#[derive(Clone)]
struct RouterState {
    app: Arc<AppState>,
    camera_cache: Arc<Mutex<CameraCache>>,
    api_token: Option<String>,
    auth_header: String,
}

#[derive(Serialize)]
pub struct StatusResponse {
    pub device: DeviceInfo,
    pub cameras: Vec<CameraInfo>,
    pub config: AppConfig,
    pub is_streaming: bool,
    pub is_standby: bool,
    pub v4l2_device_present: bool,
    pub accent_color: String,
    pub build: BuildInfo,
}

#[derive(Deserialize, Default)]
pub struct StatusQuery {
    #[serde(default)]
    pub refresh: bool,
}

#[derive(Deserialize)]
pub struct FacingPayload {
    pub facing: String,
}

#[derive(Deserialize)]
pub struct CameraSelectPayload {
    pub id: u32,
    pub facing: String,
}

#[derive(Deserialize)]
pub struct WifiConnectPayload {
    pub address: String,
}

#[derive(Deserialize, Default)]
pub struct WifiDisconnectPayload {
    pub address: Option<String>,
}

#[derive(Deserialize)]
pub struct RotationPayload {
    pub rotation: u32,
}

#[derive(Deserialize, Default)]
pub struct EnableTcpipPayload {
    pub port: Option<u16>,
}

/// Build an optional CORS layer from explicit configuration.
/// Empty `allowed_origins` means NO permissive CORS header is emitted (strict default).
pub fn build_cors_layer(allowed_origins: &[String], auth_header: &str) -> Option<CorsLayer> {
    let cleaned: Vec<&str> = allowed_origins
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    if cleaned.is_empty() {
        return None;
    }

    let methods = [Method::GET, Method::POST, Method::OPTIONS];
    let mut headers = vec![header::CONTENT_TYPE, header::AUTHORIZATION];
    if let Ok(custom_hdr) = header::HeaderName::from_bytes(auth_header.trim().as_bytes())
        && !headers.contains(&custom_hdr)
    {
        headers.push(custom_hdr);
    }

    if cleaned.contains(&"*") {
        return Some(
            CorsLayer::new()
                .allow_origin(Any)
                .allow_methods(methods)
                .allow_headers(headers),
        );
    }

    let valid_origins: Vec<HeaderValue> = cleaned
        .into_iter()
        .filter_map(|origin| HeaderValue::from_str(origin).ok())
        .collect();

    if valid_origins.is_empty() {
        return None;
    }

    Some(
        CorsLayer::new()
            .allow_origin(valid_origins)
            .allow_methods(methods)
            .allow_headers(headers),
    )
}

pub fn create_router(state: Arc<AppState>) -> Router {
    let (cors_origins, auth_header) = state
        .stream_mgr
        .lock()
        .map(|m| {
            let c = m.current_config();
            (c.cors_allowed_origins.clone(), c.auth_header.clone())
        })
        .unwrap_or_else(|_| (Vec::new(), crate::config::DEFAULT_AUTH_HEADER.to_string()));
    create_router_with_auth(state, &cors_origins, None, &auth_header)
}

pub fn create_router_with_options(
    state: Arc<AppState>,
    cors_allowed_origins: &[String],
    api_token: Option<String>,
) -> Router {
    create_router_with_auth(
        state,
        cors_allowed_origins,
        api_token,
        crate::config::DEFAULT_AUTH_HEADER,
    )
}

pub fn create_router_with_auth(
    state: Arc<AppState>,
    cors_allowed_origins: &[String],
    api_token: Option<String>,
    auth_header: &str,
) -> Router {
    let normalized_header = auth_header.trim().to_ascii_lowercase();
    let effective_header = if normalized_header.is_empty() {
        crate::config::DEFAULT_AUTH_HEADER.to_string()
    } else {
        normalized_header
    };

    let router_state = RouterState {
        app: state,
        camera_cache: Arc::new(Mutex::new(CameraCache::default())),
        api_token: api_token.filter(|t| !t.trim().is_empty()),
        auth_header: effective_header.clone(),
    };

    let api_routes = Router::new()
        .route("/api/status", get(get_status))
        .route("/api/start", post(start_stream))
        .route("/api/stop", post(stop_stream))
        .route("/api/toggle-flip-h", post(toggle_flip_h))
        .route("/api/toggle-flip-v", post(toggle_flip_v))
        .route("/api/set-rotation", post(set_rotation))
        .route("/api/toggle-invert", post(toggle_invert))
        .route("/api/set-facing", post(set_facing))
        .route("/api/select-camera", post(select_camera))
        .route("/api/connect-wifi", post(connect_wifi_endpoint))
        .route("/api/disconnect-wifi", post(disconnect_wifi_endpoint))
        .route("/api/enable-tcpip", post(enable_tcpip_endpoint))
        .route("/api/logs", get(get_logs))
        .route_layer(middleware::from_fn_with_state(
            router_state.clone(),
            require_api_token,
        ));

    let mut router = Router::new()
        .route("/healthz", get(healthz))
        .route("/version", get(version_endpoint))
        .merge(api_routes)
        .with_state(router_state);

    if let Some(cors) = build_cors_layer(cors_allowed_origins, &effective_header) {
        router = router.layer(cors);
    }

    router
}

async fn require_api_token(State(state): State<RouterState>, req: Request, next: Next) -> Response {
    if let Some(ref expected) = state.api_token {
        let header_val = req
            .headers()
            .get(state.auth_header.as_str())
            .and_then(|v| v.to_str().ok())
            .map(str::trim);

        let provided = header_val.map(|v| v.strip_prefix("Bearer ").unwrap_or(v));
        if provided != Some(expected.as_str()) {
            return (
                StatusCode::UNAUTHORIZED,
                Json(serde_json::json!({
                    "success": false,
                    "error": format!("Unauthorized: missing or invalid '{}' header", state.auth_header)
                })),
            )
                .into_response();
        }
    }
    next.run(req).await
}

fn json_err(status: StatusCode, msg: impl Into<String>) -> (StatusCode, Json<serde_json::Value>) {
    (
        status,
        Json(serde_json::json!({ "success": false, "error": msg.into() })),
    )
}

async fn healthz() -> Json<serde_json::Value> {
    Json(serde_json::json!({ "status": "ok" }))
}

async fn version_endpoint() -> Json<BuildInfo> {
    Json(build_info())
}

async fn get_status(
    State(state): State<RouterState>,
    Query(query): Query<StatusQuery>,
) -> Json<StatusResponse> {
    let app = state.app.clone();
    let cache = state.camera_cache.clone();
    let force_refresh = query.refresh;

    let resp = tokio::task::spawn_blocking(move || {
        let (is_streaming, is_standby, config) = {
            let mut mgr = app.stream_mgr.lock().unwrap();
            let _ = mgr.check_and_recover();
            let standby = *mgr.state() == StreamState::StandbyWaitingReconnect;
            let streaming = mgr.is_running() || standby;
            let cfg = mgr.current_config().clone();
            (streaming, standby, cfg)
        };

        let device = detect_device().unwrap_or_else(|_| DeviceInfo {
            serial: String::new(),
            status: DeviceStatus::NotFound,
            model: "Unknown".to_string(),
            brand: "Unknown".to_string(),
            android_version: "Unknown".to_string(),
            battery_percent: None,
            is_charging: None,
        });

        let cameras = if device.status == DeviceStatus::Connected && !device.serial.is_empty() {
            let cached = {
                let guard = cache.lock().unwrap();
                if !force_refresh && guard.serial.as_deref() == Some(device.serial.as_str()) {
                    Some(guard.cameras.clone())
                } else {
                    None
                }
            };
            match cached {
                Some(cams) => cams,
                None => {
                    let fetched = list_cameras(Some(&device.serial)).unwrap_or_default();
                    let mut guard = cache.lock().unwrap();
                    guard.serial = Some(device.serial.clone());
                    guard.cameras = fetched.clone();
                    fetched
                }
            }
        } else {
            let mut guard = cache.lock().unwrap();
            guard.serial = None;
            guard.cameras.clear();
            Vec::new()
        };

        let v4l2_device_present = is_device_present(config.video_nr);
        let accent_color = get_omarchy_accent();

        StatusResponse {
            device,
            cameras,
            config,
            is_streaming,
            is_standby,
            v4l2_device_present,
            accent_color,
            build: build_info(),
        }
    })
    .await
    .expect("status worker panicked");

    Json(resp)
}

async fn start_stream(
    State(state): State<RouterState>,
    Json(config): Json<AppConfig>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    if let Err(e) = config.validate() {
        return Err(json_err(StatusCode::BAD_REQUEST, e.to_string()));
    }

    let wifi_settle_ms = config.wifi_settle_ms;
    let app = state.app.clone();

    let result = tokio::task::spawn_blocking(move || {
        // If no device is currently connected, attempt auto-connecting via saved Wi-Fi IP
        if let Ok(dev) = detect_device()
            && dev.status == DeviceStatus::NotFound
        {
            let ucfg = crate::config::UserStateConfig::load();
            let ip = ucfg.last_ip.trim();
            if !ip.is_empty() && crate::adb::connect_wifi(ip).is_ok() {
                std::thread::sleep(std::time::Duration::from_millis(wifi_settle_ms));
            }
        }

        let mut mgr = app.stream_mgr.lock().unwrap();
        mgr.start(config)
    })
    .await
    .map_err(|e| json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    match result {
        Ok(_) => Ok(Json(
            serde_json::json!({ "success": true, "message": "Stream started" }),
        )),
        Err(e) => Err(json_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Failed to start stream: {}", e),
        )),
    }
}

async fn stop_stream(
    State(state): State<RouterState>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let app = state.app.clone();
    let result = tokio::task::spawn_blocking(move || {
        let mut mgr = app.stream_mgr.lock().unwrap();
        mgr.stop()
    })
    .await
    .map_err(|e| json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    match result {
        Ok(_) => Ok(Json(
            serde_json::json!({ "success": true, "message": "Stream stopped and detached" }),
        )),
        Err(e) => Err(json_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Failed to stop stream: {}", e),
        )),
    }
}

async fn toggle_flip_h(
    State(state): State<RouterState>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let app = state.app.clone();
    let new_val = tokio::task::spawn_blocking(move || {
        let mut mgr = app.stream_mgr.lock().unwrap();
        let mut val = false;
        mgr.update_config(|cfg| {
            cfg.flip_h = !cfg.flip_h;
            val = cfg.flip_h;
        })?;
        Ok::<bool, anyhow::Error>(val)
    })
    .await
    .map_err(|e| json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    .map_err(|e| json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    Ok(Json(
        serde_json::json!({ "success": true, "flip_h": new_val }),
    ))
}

async fn toggle_flip_v(
    State(state): State<RouterState>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let app = state.app.clone();
    let new_val = tokio::task::spawn_blocking(move || {
        let mut mgr = app.stream_mgr.lock().unwrap();
        let mut val = false;
        mgr.update_config(|cfg| {
            cfg.flip_v = !cfg.flip_v;
            val = cfg.flip_v;
        })?;
        Ok::<bool, anyhow::Error>(val)
    })
    .await
    .map_err(|e| json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    .map_err(|e| json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    Ok(Json(
        serde_json::json!({ "success": true, "flip_v": new_val }),
    ))
}

async fn set_rotation(
    State(state): State<RouterState>,
    Json(payload): Json<RotationPayload>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    if let Err(e) = validate_rotation(payload.rotation) {
        return Err(json_err(StatusCode::BAD_REQUEST, e.to_string()));
    }

    let app = state.app.clone();
    let rot = payload.rotation;
    tokio::task::spawn_blocking(move || {
        let mut mgr = app.stream_mgr.lock().unwrap();
        mgr.update_config(|cfg| {
            cfg.rotation = rot;
            cfg.flip_v = rot == 180;
        })
    })
    .await
    .map_err(|e| json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    .map_err(|e| json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    Ok(Json(
        serde_json::json!({ "success": true, "rotation": rot }),
    ))
}

async fn toggle_invert(
    State(state): State<RouterState>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let app = state.app.clone();
    let new_val = tokio::task::spawn_blocking(move || {
        let mut mgr = app.stream_mgr.lock().unwrap();
        let mut val = false;
        mgr.update_config(|cfg| {
            cfg.invert = !cfg.invert;
            val = cfg.invert;
        })?;
        Ok::<bool, anyhow::Error>(val)
    })
    .await
    .map_err(|e| json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    .map_err(|e| json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    Ok(Json(
        serde_json::json!({ "success": true, "invert": new_val }),
    ))
}

async fn set_facing(
    State(state): State<RouterState>,
    Json(payload): Json<FacingPayload>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    if let Err(e) = validate_facing(&payload.facing) {
        return Err(json_err(StatusCode::BAD_REQUEST, e.to_string()));
    }

    let app = state.app.clone();
    let facing_clone = payload.facing.clone();
    tokio::task::spawn_blocking(move || {
        let mut mgr = app.stream_mgr.lock().unwrap();
        mgr.update_config(|cfg| {
            cfg.facing = payload.facing;
            cfg.camera_id = None;
        })
    })
    .await
    .map_err(|e| json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    .map_err(|e| json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    Ok(Json(
        serde_json::json!({ "success": true, "facing": facing_clone }),
    ))
}

async fn select_camera(
    State(state): State<RouterState>,
    Json(payload): Json<CameraSelectPayload>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    if let Err(e) = validate_facing(&payload.facing) {
        return Err(json_err(StatusCode::BAD_REQUEST, e.to_string()));
    }

    let app = state.app.clone();
    let id = payload.id;
    let facing = payload.facing.clone();
    tokio::task::spawn_blocking(move || {
        let mut mgr = app.stream_mgr.lock().unwrap();
        mgr.update_config(|cfg| {
            cfg.camera_id = Some(payload.id);
            cfg.facing = payload.facing;
        })
    })
    .await
    .map_err(|e| json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    .map_err(|e| json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    Ok(Json(
        serde_json::json!({ "success": true, "camera_id": id, "facing": facing }),
    ))
}

async fn get_logs(State(state): State<RouterState>) -> Json<Vec<String>> {
    let app = state.app.clone();
    let logs = tokio::task::spawn_blocking(move || {
        let mgr = app.stream_mgr.lock().unwrap();
        let max_lines = mgr.current_config().max_log_lines;
        mgr.get_recent_logs(max_lines)
    })
    .await
    .unwrap_or_default();
    Json(logs)
}

async fn connect_wifi_endpoint(
    Json(payload): Json<WifiConnectPayload>,
) -> (StatusCode, Json<serde_json::Value>) {
    let addr = match validate_wifi_address(&payload.address) {
        Ok(a) => a,
        Err(e) => return json_err(StatusCode::BAD_REQUEST, e.to_string()),
    };

    match tokio::task::spawn_blocking(move || crate::adb::connect_wifi(&addr)).await {
        Ok(Ok(msg)) => (
            StatusCode::OK,
            Json(serde_json::json!({ "success": true, "message": msg })),
        ),
        Ok(Err(e)) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
        Err(e) => json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn disconnect_wifi_endpoint(
    payload: Option<Json<WifiDisconnectPayload>>,
) -> (StatusCode, Json<serde_json::Value>) {
    let addr = payload.and_then(|p| p.address.clone());
    if let Some(ref a) = addr
        && !a.trim().is_empty()
        && let Err(e) = validate_wifi_address(a)
    {
        return json_err(StatusCode::BAD_REQUEST, e.to_string());
    }

    match tokio::task::spawn_blocking(move || crate::adb::disconnect_wifi(addr.as_deref())).await {
        Ok(Ok(msg)) => (
            StatusCode::OK,
            Json(serde_json::json!({ "success": true, "message": msg })),
        ),
        Ok(Err(e)) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
        Err(e) => json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn enable_tcpip_endpoint(
    State(state): State<RouterState>,
    payload: Option<Json<EnableTcpipPayload>>,
) -> (StatusCode, Json<serde_json::Value>) {
    let default_port = state
        .app
        .stream_mgr
        .lock()
        .map(|m| m.current_config().adb_tcpip_port)
        .unwrap_or(crate::config::DEFAULT_ADB_TCPIP_PORT);
    let port = payload.and_then(|p| p.port).unwrap_or(default_port);

    match tokio::task::spawn_blocking(move || crate::adb::enable_tcpip(port)).await {
        Ok(Ok(msg)) => (
            StatusCode::OK,
            Json(serde_json::json!({ "success": true, "message": msg })),
        ),
        Ok(Err(e)) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
        Err(e) => json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}
