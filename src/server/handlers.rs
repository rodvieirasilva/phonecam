use axum::{
    Json,
    extract::{Query, State},
    http::StatusCode,
};
use std::sync::atomic::Ordering;

use super::{RouterState, StartStreamPayload, StatusQuery, StatusResponse};
use crate::adb::{DeviceInfo, DeviceStatus, detect_device, list_cameras};
use crate::config::{AppConfig, BuildInfo, build_info};
use crate::pipeline::StreamState;
use crate::util::get_omarchy_accent;
use crate::v4l2::is_device_present;

pub(crate) type ApiError = (StatusCode, Json<serde_json::Value>);
pub(crate) type ApiResult = Result<Json<serde_json::Value>, ApiError>;

pub(crate) fn json_err(status: StatusCode, msg: impl Into<String>) -> ApiError {
    (
        status,
        Json(serde_json::json!({ "success": false, "error": msg.into() })),
    )
}

pub(crate) async fn healthz() -> Json<serde_json::Value> {
    Json(serde_json::json!({ "status": "ok" }))
}

pub(crate) async fn version_endpoint() -> Json<BuildInfo> {
    Json(build_info())
}

pub(crate) async fn get_status(
    State(state): State<RouterState>,
    Query(query): Query<StatusQuery>,
) -> Result<Json<StatusResponse>, ApiError> {
    let app = state.app.clone();
    let cache = state.camera_cache.clone();
    let force_refresh = query.refresh;

    let resp = tokio::task::spawn_blocking(move || -> Result<StatusResponse, String> {
        let (is_streaming, is_standby, config) = {
            let mut mgr = app
                .stream_mgr
                .lock()
                .map_err(|_| "Stream manager state lock poisoned".to_string())?;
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
            let cached = cache.lock().ok().and_then(|guard| {
                if !force_refresh && guard.serial.as_deref() == Some(device.serial.as_str()) {
                    Some(guard.cameras.clone())
                } else {
                    None
                }
            });
            match cached {
                Some(cams) => cams,
                None => match list_cameras(Some(&device.serial)) {
                    Ok(fetched) => {
                        if !fetched.is_empty()
                            && let Ok(mut guard) = cache.lock()
                        {
                            guard.serial = Some(device.serial.clone());
                            guard.cameras = fetched.clone();
                        }
                        fetched
                    }
                    Err(_) => Vec::new(),
                },
            }
        } else {
            if let Ok(mut guard) = cache.lock() {
                guard.serial = None;
                guard.cameras.clear();
            }
            Vec::new()
        };

        Ok(StatusResponse {
            v4l2_device_present: is_device_present(config.video_nr),
            accent_color: get_omarchy_accent(),
            build: build_info(),
            device,
            cameras,
            config,
            is_streaming,
            is_standby,
        })
    })
    .await
    .map_err(|e| json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    .map_err(|e| json_err(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    Ok(Json(resp))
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
        Err(e) => Err(json_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Failed to start stream: {}", e),
        )),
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

pub(crate) async fn get_logs(State(state): State<RouterState>) -> Json<Vec<String>> {
    let app = state.app.clone();
    let logs = tokio::task::spawn_blocking(move || {
        let Ok(mgr) = app.stream_mgr.lock() else {
            return Vec::new();
        };
        mgr.get_recent_logs(mgr.current_config().max_log_lines)
    })
    .await
    .unwrap_or_default();
    Json(logs)
}
