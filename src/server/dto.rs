use serde::{Deserialize, Serialize};

use crate::adb::{AndroidCameraSupport, CameraInfo, DeviceInfo};
use crate::config::{AppConfig, BuildInfo};

#[derive(Serialize)]
pub struct StatusResponse {
    pub device: DeviceInfo,
    pub android_camera_support: AndroidCameraSupport,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compatibility_notice: Option<String>,
    pub cameras: Vec<CameraInfo>,
    pub config: AppConfig,
    pub is_streaming: bool,
    pub is_standby: bool,
    pub stream_state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stream_error: Option<String>,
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
