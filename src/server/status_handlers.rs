use axum::{
    Json,
    extract::{Query, State},
    http::StatusCode,
};

use super::handlers::{ApiError, json_err};
use super::{RouterState, StatusQuery, StatusResponse};
use crate::adb::{
    AndroidCameraSupport, DeviceInfo, DeviceStatus, detect_device, evaluate_android_camera_support,
    format_unsupported_android_message, list_cameras,
};
use crate::config::{BuildInfo, build_info};
use crate::pipeline::StreamState;
use crate::util::get_omarchy_accent;
use crate::v4l2::is_device_present;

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

    let resp =
        tokio::task::spawn_blocking(move || -> Result<StatusResponse, String> {
            let device = detect_device().unwrap_or_else(|_| DeviceInfo {
                serial: String::new(),
                status: DeviceStatus::NotFound,
                model: "Unknown".to_string(),
                brand: "Unknown".to_string(),
                android_version: "Unknown".to_string(),
                battery_percent: None,
                is_charging: None,
            });

            let mut android_camera_support = if device.status == DeviceStatus::Connected {
                evaluate_android_camera_support(&device.android_version)
            } else {
                AndroidCameraSupport::Unknown
            };

            let (
                is_streaming,
                is_standby,
                stream_state,
                stream_error,
                mgr_unsupported_notice,
                config,
            ) = {
                let mut mgr = app
                    .stream_mgr
                    .lock()
                    .map_err(|_| "Stream manager state lock poisoned".to_string())?;
                // Immediately classify an Android < 12 scrcpy exit if the process already died
                let _ = mgr.inspect_exit_for_unsupported_android();
                // Clear stale unsupported-device state once the old phone is unplugged or replaced
                if mgr.is_unsupported_device()
                    && (device.status == DeviceStatus::NotFound
                        || matches!(
                            android_camera_support,
                            AndroidCameraSupport::Supported { .. }
                        ))
                {
                    mgr.clear_unsupported_device();
                }

                let standby = *mgr.state() == StreamState::StandbyWaitingReconnect;
                let streaming = mgr.is_running() || standby;
                let (st_label, st_err, unsup_msg) = match mgr.state() {
                    StreamState::Stopped => ("stopped", None, None),
                    StreamState::Starting => ("starting", None, None),
                    StreamState::Running => ("running", None, None),
                    StreamState::StandbyWaitingReconnect => ("standby", None, None),
                    StreamState::UnsupportedDevice(msg) => {
                        ("unsupported_device", Some(msg.clone()), Some(msg.clone()))
                    }
                    StreamState::Error(msg) => ("error", Some(msg.clone()), None),
                };
                let cfg = mgr.current_config().clone();
                (
                    streaming,
                    standby,
                    st_label.to_string(),
                    st_err,
                    unsup_msg,
                    cfg,
                )
            };

            let compatibility_notice = match &android_camera_support {
                AndroidCameraSupport::Unsupported { detected_version } => {
                    Some(format_unsupported_android_message(*detected_version))
                }
                _ => mgr_unsupported_notice,
            };
            if compatibility_notice.is_some()
                && matches!(android_camera_support, AndroidCameraSupport::Unknown)
            {
                android_camera_support = AndroidCameraSupport::Unsupported {
                    detected_version: None,
                };
            }

            let skip_camera_probe = matches!(
                android_camera_support,
                AndroidCameraSupport::Unsupported { .. }
            );

            let cameras = if device.status == DeviceStatus::Connected
                && !device.serial.is_empty()
                && !skip_camera_probe
            {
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
                android_camera_support,
                compatibility_notice,
                cameras,
                config,
                is_streaming,
                is_standby,
                stream_state,
                stream_error,
            })
        })
        .await
        .map_err(|e| json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| json_err(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    Ok(Json(resp))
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
