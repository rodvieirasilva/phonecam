use axum::{
    Json,
    extract::{Query, State},
    http::StatusCode,
};

use super::{
    CameraSelectPayload, FacingPayload, RotationPayload, RouterState, StatusQuery, StatusResponse,
};
use crate::adb::{DeviceInfo, DeviceStatus, detect_device, list_cameras};
use crate::config::{AppConfig, BuildInfo, build_info, validate_facing, validate_rotation};
use crate::pipeline::StreamState;
use crate::util::get_omarchy_accent;
use crate::v4l2::is_device_present;

type ApiError = (StatusCode, Json<serde_json::Value>);
type ApiResult = Result<Json<serde_json::Value>, ApiError>;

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

        StatusResponse {
            v4l2_device_present: is_device_present(config.video_nr),
            accent_color: get_omarchy_accent(),
            build: build_info(),
            device,
            cameras,
            config,
            is_streaming,
            is_standby,
        }
    })
    .await
    .expect("status worker panicked");

    Json(resp)
}

pub(crate) async fn start_stream(
    State(state): State<RouterState>,
    Json(config): Json<AppConfig>,
) -> ApiResult {
    if let Err(e) = config.validate() {
        return Err(json_err(StatusCode::BAD_REQUEST, e.to_string()));
    }

    let wifi_settle_ms = config.wifi_settle_ms;
    let app = state.app.clone();

    let result = tokio::task::spawn_blocking(move || {
        if let Ok(dev) = detect_device()
            && dev.status == DeviceStatus::NotFound
        {
            let ucfg = crate::config::UserStateConfig::load();
            let ip = ucfg.last_ip.trim();
            if !ip.is_empty() && crate::adb::connect_wifi(ip).is_ok() {
                std::thread::sleep(std::time::Duration::from_millis(wifi_settle_ms));
            }
        }
        app.stream_mgr.lock().unwrap().start(config)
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
    let result = tokio::task::spawn_blocking(move || app.stream_mgr.lock().unwrap().stop())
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

async fn mutate_config<T, F>(state: &RouterState, f: F) -> Result<T, ApiError>
where
    T: Send + 'static,
    F: FnOnce(&mut AppConfig) -> T + Send + 'static,
{
    let app = state.app.clone();
    tokio::task::spawn_blocking(move || {
        let mut mgr = app.stream_mgr.lock().unwrap();
        let mut out = None;
        mgr.update_config(|cfg| out = Some(f(cfg)))?;
        Ok::<T, anyhow::Error>(out.unwrap())
    })
    .await
    .map_err(|e| json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    .map_err(|e| json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

pub(crate) async fn toggle_flip_h(State(state): State<RouterState>) -> ApiResult {
    let new_val = mutate_config(&state, |cfg| {
        cfg.flip_h = !cfg.flip_h;
        cfg.flip_h
    })
    .await?;
    Ok(Json(
        serde_json::json!({ "success": true, "flip_h": new_val }),
    ))
}

pub(crate) async fn toggle_flip_v(State(state): State<RouterState>) -> ApiResult {
    let new_val = mutate_config(&state, |cfg| {
        cfg.flip_v = !cfg.flip_v;
        cfg.flip_v
    })
    .await?;
    Ok(Json(
        serde_json::json!({ "success": true, "flip_v": new_val }),
    ))
}

pub(crate) async fn set_rotation(
    State(state): State<RouterState>,
    Json(payload): Json<RotationPayload>,
) -> ApiResult {
    if let Err(e) = validate_rotation(payload.rotation) {
        return Err(json_err(StatusCode::BAD_REQUEST, e.to_string()));
    }
    let rot = payload.rotation;
    mutate_config(&state, move |cfg| {
        cfg.rotation = rot;
        cfg.flip_v = rot == 180;
    })
    .await?;
    Ok(Json(
        serde_json::json!({ "success": true, "rotation": rot }),
    ))
}

pub(crate) async fn toggle_invert(State(state): State<RouterState>) -> ApiResult {
    let new_val = mutate_config(&state, |cfg| {
        cfg.invert = !cfg.invert;
        cfg.invert
    })
    .await?;
    Ok(Json(
        serde_json::json!({ "success": true, "invert": new_val }),
    ))
}

pub(crate) async fn set_facing(
    State(state): State<RouterState>,
    Json(payload): Json<FacingPayload>,
) -> ApiResult {
    if let Err(e) = validate_facing(&payload.facing) {
        return Err(json_err(StatusCode::BAD_REQUEST, e.to_string()));
    }
    let facing_clone = payload.facing.clone();
    mutate_config(&state, move |cfg| {
        cfg.facing = payload.facing;
        cfg.camera_id = None;
    })
    .await?;
    Ok(Json(
        serde_json::json!({ "success": true, "facing": facing_clone }),
    ))
}

pub(crate) async fn select_camera(
    State(state): State<RouterState>,
    Json(payload): Json<CameraSelectPayload>,
) -> ApiResult {
    if let Err(e) = validate_facing(&payload.facing) {
        return Err(json_err(StatusCode::BAD_REQUEST, e.to_string()));
    }
    let id = payload.id;
    let facing = payload.facing.clone();
    mutate_config(&state, move |cfg| {
        cfg.camera_id = Some(payload.id);
        cfg.facing = payload.facing;
    })
    .await?;
    Ok(Json(
        serde_json::json!({ "success": true, "camera_id": id, "facing": facing }),
    ))
}

pub(crate) async fn get_logs(State(state): State<RouterState>) -> Json<Vec<String>> {
    let app = state.app.clone();
    let logs = tokio::task::spawn_blocking(move || {
        let mgr = app.stream_mgr.lock().unwrap();
        mgr.get_recent_logs(mgr.current_config().max_log_lines)
    })
    .await
    .unwrap_or_default();
    Json(logs)
}
