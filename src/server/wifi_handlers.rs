use axum::{Json, extract::State, http::StatusCode};

use super::handlers::json_err;
use super::{EnableTcpipPayload, RouterState, WifiConnectPayload, WifiDisconnectPayload};
use crate::config::{DEFAULT_ADB_TCPIP_PORT, validate_wifi_address};

pub(crate) async fn connect_wifi_endpoint(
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

pub(crate) async fn disconnect_wifi_endpoint(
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

pub(crate) async fn enable_tcpip_endpoint(
    State(state): State<RouterState>,
    payload: Option<Json<EnableTcpipPayload>>,
) -> (StatusCode, Json<serde_json::Value>) {
    let default_port = state
        .app
        .stream_mgr
        .lock()
        .map(|m| m.current_config().adb_tcpip_port)
        .unwrap_or(DEFAULT_ADB_TCPIP_PORT);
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
