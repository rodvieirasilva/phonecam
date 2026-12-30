use axum::{Json, extract::State, http::StatusCode};
use std::sync::atomic::Ordering;

use super::{RouterState, StartStreamPayload};
use crate::adb::{DeviceStatus, UnsupportedAndroidError, detect_device};
use crate::config::AppConfig;

pub(crate) type ApiError = (StatusCode, Json<serde_json::Value>);
pub(crate) type ApiResult = Result<Json<serde_json::Value>, ApiError>;

pub(crate) fn json_err(status: StatusCode, msg: impl Into<String>) -> ApiError {
    (
        status,
        Json(serde_json::json!({ "success": false, "error": msg.into() })),
    )
}

fn apply_start_payload(config: &mut AppConfig, payload: &StartStreamPayload) {
    if let Some(ref facing) = payload.facing {
        config.facing = facing.clone();
    }
    if let Some(cam_id) = payload.camera_id {
        config.camera_id = cam_id;
    }
    if let Some(ref res) = payload.resolution {
        config.resolution = res.clone();
    }
    if let Some(ref ar) = payload.camera_ar {
        config.camera_ar = ar.clone();
    }
    if let Some(ref crop) = payload.crop {
        config.crop = crop.clone();
    }
    if let Some(fps) = payload.fps {
        config.fps = fps;
    }
    if let Some(flip_h) = payload.flip_h {
        config.flip_h = flip_h;
    }
    if let Some(flip_v) = payload.flip_v {
        config.flip_v = flip_v;
    }
    if let Some(rotation) = payload.rotation {
        config.rotation = rotation;
    }
    if let Some(invert) = payload.invert {
        config.invert = invert;
    }
    if let Some(preview) = payload.preview {
        config.preview = preview;
    }
    if let Some(torch) = payload.torch {
        config.torch = torch;
    }
}

pub(crate) async fn start_stream(
    State(state): State<RouterState>,
    Json(payload): Json<StartStreamPayload>,
) -> ApiResult {
    if state.app.shutting_down.load(Ordering::SeqCst) {
        return Err(json_err(
            StatusCode::SERVICE_UNAVAILABLE,
            "Server is shutting down",
        ));
    }

    let mut preview_cfg = state
        .app
        .stream_mgr
        .lock()
        .map_err(|_| json_err(StatusCode::INTERNAL_SERVER_ERROR, "Stream lock poisoned"))?
        .current_config()
        .clone();

    apply_start_payload(&mut preview_cfg, &payload);
    if let Err(e) = preview_cfg.validate() {
        return Err(json_err(StatusCode::BAD_REQUEST, e.to_string()));
    }

    let wifi_settle_ms = preview_cfg.wifi_settle_ms;
    let app = state.app.clone();

    let result = tokio::task::spawn_blocking(move || {
        // Perform ADB Wi-Fi auto-connect outside the stream_mgr mutex
        if !app.shutting_down.load(Ordering::SeqCst)
            && let Ok(dev) = detect_device()
            && dev.status == DeviceStatus::NotFound
        {
            let ucfg = crate::config::UserStateConfig::load();
            let ip = ucfg.last_ip.trim();
            if !ip.is_empty() && crate::adb::connect_wifi(ip).is_ok() {
                std::thread::sleep(std::time::Duration::from_millis(wifi_settle_ms));
            }
        }
        let mut mgr = app
            .stream_mgr
            .lock()
            .map_err(|_| anyhow::anyhow!("Stream manager state lock poisoned"))?;
        if app.shutting_down.load(Ordering::SeqCst) {
            anyhow::bail!("Server is shutting down");
        }
        // Re-merge against latest config so concurrent toggles/facing updates are preserved
        let mut merged = mgr.current_config().clone();
        apply_start_payload(&mut merged, &payload);
        merged.validate()?;
        mgr.start(merged)
    })
    .await
    .map_err(|e| json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    match result {
        Ok(_) => Ok(Json(
            serde_json::json!({ "success": true, "message": "Stream started" }),
        )),
        Err(e) => {
            if e.downcast_ref::<UnsupportedAndroidError>().is_some() {
                return Err((
                    StatusCode::UNPROCESSABLE_ENTITY,
                    Json(serde_json::json!({
                        "success": false,
                        "error_code": "unsupported_android_version",
                        "error": e.to_string(),
                    })),
                ));
            }
            Err(json_err(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Failed to start stream: {}", e),
            ))
        }
    }
}

pub(crate) async fn stop_stream(State(state): State<RouterState>) -> ApiResult {
    let app = state.app.clone();
    let result = tokio::task::spawn_blocking(move || {
        let mut mgr = app
            .stream_mgr
            .lock()
            .map_err(|_| anyhow::anyhow!("Stream manager state lock poisoned"))?;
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
