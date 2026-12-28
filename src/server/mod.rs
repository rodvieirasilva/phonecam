mod handlers;
mod wifi_handlers;

use axum::{
    Json, Router,
    extract::{Request, State},
    http::{HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use tower_http::cors::{Any, CorsLayer};

use crate::adb::{CameraInfo, DeviceInfo};
use crate::config::{AppConfig, BuildInfo, DEFAULT_AUTH_HEADER};
use crate::pipeline::StreamManager;

pub struct AppState {
    pub stream_mgr: Mutex<StreamManager>,
}

#[derive(Default)]
pub(crate) struct CameraCache {
    pub serial: Option<String>,
    pub cameras: Vec<CameraInfo>,
}

#[derive(Clone)]
pub(crate) struct RouterState {
    pub app: Arc<AppState>,
    pub camera_cache: Arc<Mutex<CameraCache>>,
    pub api_token: Option<String>,
    pub auth_header: String,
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
        .unwrap_or_else(|_| (Vec::new(), DEFAULT_AUTH_HEADER.to_string()));
    create_router_with_auth(state, &cors_origins, None, &auth_header)
}

pub fn create_router_with_options(
    state: Arc<AppState>,
    cors_allowed_origins: &[String],
    api_token: Option<String>,
) -> Router {
    create_router_with_auth(state, cors_allowed_origins, api_token, DEFAULT_AUTH_HEADER)
}

pub fn create_router_with_auth(
    state: Arc<AppState>,
    cors_allowed_origins: &[String],
    api_token: Option<String>,
    auth_header: &str,
) -> Router {
    let normalized_header = auth_header.trim().to_ascii_lowercase();
    let effective_header = if normalized_header.is_empty() {
        DEFAULT_AUTH_HEADER.to_string()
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
        .route("/api/status", get(handlers::get_status))
        .route("/api/start", post(handlers::start_stream))
        .route("/api/stop", post(handlers::stop_stream))
        .route("/api/toggle-flip-h", post(handlers::toggle_flip_h))
        .route("/api/toggle-flip-v", post(handlers::toggle_flip_v))
        .route("/api/set-rotation", post(handlers::set_rotation))
        .route("/api/toggle-invert", post(handlers::toggle_invert))
        .route("/api/set-facing", post(handlers::set_facing))
        .route("/api/select-camera", post(handlers::select_camera))
        .route(
            "/api/connect-wifi",
            post(wifi_handlers::connect_wifi_endpoint),
        )
        .route(
            "/api/disconnect-wifi",
            post(wifi_handlers::disconnect_wifi_endpoint),
        )
        .route(
            "/api/enable-tcpip",
            post(wifi_handlers::enable_tcpip_endpoint),
        )
        .route("/api/logs", get(handlers::get_logs))
        .route_layer(middleware::from_fn_with_state(
            router_state.clone(),
            require_api_token,
        ));

    let mut router = Router::new()
        .route("/healthz", get(handlers::healthz))
        .route("/version", get(handlers::version_endpoint))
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
