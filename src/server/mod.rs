mod control_handlers;
mod dto;
mod handlers;
mod status_handlers;
mod wifi_handlers;

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Request, State},
    http::{HeaderName, HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use tower_http::cors::{Any, CorsLayer};
use tower_http::trace::TraceLayer;
use tracing::Instrument;

use crate::adb::CameraInfo;
use crate::config::DEFAULT_AUTH_HEADER;
use crate::pipeline::StreamManager;
pub use dto::{
    CameraSelectPayload, EnableTcpipPayload, FacingPayload, RotationPayload, StartStreamPayload,
    StatusQuery, StatusResponse, WifiConnectPayload, WifiDisconnectPayload,
};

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
        .route("/api/status", get(status_handlers::get_status))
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
        .route("/api/logs", get(status_handlers::get_logs))
        .route_layer(middleware::from_fn_with_state(
            router_state.clone(),
            require_api_token,
        ));

    let mut router = Router::new()
        .route("/healthz", get(status_handlers::healthz))
        .route("/version", get(status_handlers::version_endpoint))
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

    let started = std::time::Instant::now();
    let method = req.method().to_string();
    let path = req.uri().path().to_string();
    let span = tracing::info_span!(
        "http_request",
        request_id = %req_id,
        method = %method,
        path = %path,
    );
    let mut response = next.run(req).instrument(span).await;
    let status = response.status();
    let duration_ms = started.elapsed().as_secs_f64() * 1000.0;
    if path == "/healthz" {
        tracing::debug!(
            event_name = "http.request.completed",
            request_id = %req_id,
            endpoint = %path,
            http_method = %method,
            http_status = status.as_u16(),
            duration_ms,
            "HTTP request completed"
        );
    } else {
        tracing::info!(
            event_name = "http.request.completed",
            request_id = %req_id,
            endpoint = %path,
            http_method = %method,
            http_status = status.as_u16(),
            duration_ms,
            "HTTP request completed"
        );
    }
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
