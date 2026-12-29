mod control_handlers;
mod handlers;
mod wifi_handlers;

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Request, State},
    http::{HeaderName, HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use tower_http::cors::{Any, CorsLayer};
use tower_http::trace::TraceLayer;
use tracing::Instrument;

use crate::adb::{CameraInfo, DeviceInfo};
use crate::config::{AppConfig, BuildInfo, DEFAULT_AUTH_HEADER};
use crate::pipeline::StreamManager;

const MAX_BODY_BYTES: usize = 64 * 1024;

pub struct AppState {
    pub stream_mgr: Mutex<StreamManager>,
    pub shutting_down: AtomicBool,
}

impl AppState {
    pub fn new(stream_mgr: StreamManager) -> Self {
        Self {
            stream_mgr: Mutex::new(stream_mgr),
            shutting_down: AtomicBool::new(false),
        }
    }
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

fn deserialize_double_option<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Deserialize::deserialize(deserializer).map(Some)
}

/// Safe HTTP DTO for `POST /api/start`: allows ONLY camera/stream parameters.
/// Infrastructure fields (`log_file`, `max_log_lines`, `video_nr`, `card_label`, `bind_host`,
/// `port`, `api_token`, `auth_header`, `cors_allowed_origins`) are immutable from HTTP.
/// Omitted optional fields (`camera_id`, `camera_ar`, `crop`) preserve existing config;
/// explicit JSON `null` clears them to `None`.
#[derive(Debug, Deserialize, Default)]
pub struct StartStreamPayload {
    pub facing: Option<String>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub camera_id: Option<Option<u32>>,
    pub resolution: Option<String>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub camera_ar: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub crop: Option<Option<String>>,
    pub fps: Option<u32>,
    pub flip_h: Option<bool>,
    pub flip_v: Option<bool>,
    pub rotation: Option<u32>,
    pub invert: Option<bool>,
    pub preview: Option<bool>,
    pub torch: Option<bool>,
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

/// Constant-time byte slice comparison to prevent timing side-channels on API tokens.
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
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
    if let Ok(custom_hdr) = HeaderName::from_bytes(auth_header.trim().as_bytes())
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
        .route("/api/toggle-flip-h", post(control_handlers::toggle_flip_h))
        .route("/api/toggle-flip-v", post(control_handlers::toggle_flip_v))
        .route("/api/toggle-torch", post(control_handlers::toggle_torch))
        .route("/api/set-rotation", post(control_handlers::set_rotation))
        .route("/api/toggle-invert", post(control_handlers::toggle_invert))
        .route("/api/set-facing", post(control_handlers::set_facing))
        .route("/api/select-camera", post(control_handlers::select_camera))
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
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .layer(TraceLayer::new_for_http())
        .layer(middleware::from_fn(attach_request_id))
        .with_state(router_state);

    if let Some(cors) = build_cors_layer(cors_allowed_origins, &effective_header) {
        router = router.layer(cors);
    }

    router
}

async fn attach_request_id(req: Request, next: Next) -> Response {
    let req_id = req
        .headers()
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_graphic()))
        .map(str::to_string)
        .unwrap_or_else(|| crate::util::generate_random_hex(8));

    let span = tracing::info_span!(
        "http_request",
        request_id = %req_id,
        method = %req.method(),
        path = %req.uri().path(),
    );
    let mut response = next.run(req).instrument(span).await;
    if let Ok(val) = HeaderValue::from_str(&req_id) {
        response
            .headers_mut()
            .insert(HeaderName::from_static("x-request-id"), val);
    }
    response
}

async fn require_api_token(State(state): State<RouterState>, req: Request, next: Next) -> Response {
    if let Some(ref expected) = state.api_token {
        let header_val = req
            .headers()
            .get(state.auth_header.as_str())
            .and_then(|v| v.to_str().ok())
            .map(str::trim);

        let provided = header_val.map(|v| v.strip_prefix("Bearer ").unwrap_or(v));
        let matches = provided
            .map(|p| constant_time_eq(p.as_bytes(), expected.as_bytes()))
            .unwrap_or(false);
        if !matches {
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
