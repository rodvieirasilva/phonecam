pub mod runtime;
pub mod user_state;
pub mod validation;

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub use runtime::build_runtime_config;
pub use user_state::UserStateConfig;
pub use validation::{
    parse_cors_origins_csv, resolve_api_token_value, validate_api_token, validate_auth_header,
    validate_bind_host, validate_camera_ar, validate_card_label, validate_crop, validate_facing,
    validate_resolution, validate_rotation, validate_wifi_address,
};

pub const DEFAULT_VIDEO_NR: u32 = 10;
pub const DEFAULT_CARD_LABEL: &str = "PhoneCam Virtual Camera";
pub const DEFAULT_FACING: &str = "back";
pub const DEFAULT_RESOLUTION: &str = "1920x1080";
pub const DEFAULT_FPS: u32 = 30;
pub const DEFAULT_BIND_HOST: &str = "127.0.0.1";
pub const DEFAULT_PORT: u16 = 41789;
pub const DEFAULT_ADB_TCPIP_PORT: u16 = 5555;
pub const DEFAULT_V4L2_MAX_BUFFERS: u32 = 2;
pub const DEFAULT_HEALTH_INTERVAL_MS: u64 = 1000;
pub const DEFAULT_POLL_INTERVAL_MS: u64 = 1500;
pub const DEFAULT_HTTP_TIMEOUT_MS: u64 = 8000;
pub const DEFAULT_STARTUP_WAIT_MS: u64 = 800;
pub const DEFAULT_WIFI_SETTLE_MS: u64 = 600;
pub const DEFAULT_MAX_LOG_LINES: usize = 60;
pub const DEFAULT_LOG_LEVEL: &str = "info";
pub const DEFAULT_LOG_FORMAT: &str = "json";
pub const DEFAULT_ACCENT_COLOR: &str = "#7aa2f7";
pub const DEFAULT_DOCS_URL: &str = "https://github.com/rom1v/scrcpy/blob/master/doc/connection.md";
pub const DEFAULT_API_TOKEN_MODE: &str = "random";
pub const DEFAULT_AUTH_HEADER: &str = "authorization";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BuildInfo {
    pub version: String,
    pub git_sha: String,
    pub build_timestamp: String,
    pub release_url: String,
}

impl BuildInfo {
    pub fn short_label(&self) -> String {
        format!(
            "v{} ({}, {})",
            self.version, self.git_sha, self.build_timestamp
        )
    }
}

pub fn build_info() -> BuildInfo {
    let version = env!("CARGO_PKG_VERSION").to_string();
    let git_sha = env!("PHONECAM_GIT_SHA").to_string();
    let build_timestamp = env!("PHONECAM_BUILD_TIMESTAMP").to_string();
    let repo_url = env!("PHONECAM_REPO_URL");
    BuildInfo {
        release_url: format!("{repo_url}/releases/tag/v{version}"),
        version,
        git_sha,
        build_timestamp,
    }
}

pub(crate) fn default_video_nr() -> u32 {
    DEFAULT_VIDEO_NR
}
pub(crate) fn default_card_label() -> String {
    DEFAULT_CARD_LABEL.to_string()
}
pub(crate) fn default_bind_host() -> String {
    DEFAULT_BIND_HOST.to_string()
}
pub(crate) fn default_port() -> u16 {
    DEFAULT_PORT
}
pub(crate) fn default_adb_tcpip_port() -> u16 {
    DEFAULT_ADB_TCPIP_PORT
}
pub(crate) fn default_v4l2_max_buffers() -> u32 {
    DEFAULT_V4L2_MAX_BUFFERS
}
pub(crate) fn default_health_interval_ms() -> u64 {
    DEFAULT_HEALTH_INTERVAL_MS
}
pub(crate) fn default_poll_interval_ms() -> u64 {
    DEFAULT_POLL_INTERVAL_MS
}
pub(crate) fn default_http_timeout_ms() -> u64 {
    DEFAULT_HTTP_TIMEOUT_MS
}
pub(crate) fn default_startup_wait_ms() -> u64 {
    DEFAULT_STARTUP_WAIT_MS
}
pub(crate) fn default_wifi_settle_ms() -> u64 {
    DEFAULT_WIFI_SETTLE_MS
}
pub(crate) fn default_max_log_lines() -> usize {
    DEFAULT_MAX_LOG_LINES
}
pub(crate) fn default_log_level() -> String {
    DEFAULT_LOG_LEVEL.to_string()
}
pub(crate) fn default_log_format() -> String {
    DEFAULT_LOG_FORMAT.to_string()
}
pub(crate) fn default_accent() -> String {
    DEFAULT_ACCENT_COLOR.to_string()
}
pub(crate) fn default_docs_url() -> String {
    DEFAULT_DOCS_URL.to_string()
}
pub(crate) fn default_api_token_mode() -> String {
    DEFAULT_API_TOKEN_MODE.to_string()
}
pub(crate) fn default_auth_header() -> String {
    DEFAULT_AUTH_HEADER.to_string()
}
pub(crate) fn default_last_ip() -> String {
    String::new()
}
pub(crate) fn default_facing() -> String {
    DEFAULT_FACING.to_string()
}
pub(crate) fn default_resolution() -> String {
    DEFAULT_RESOLUTION.to_string()
}
pub(crate) fn default_fps() -> u32 {
    DEFAULT_FPS
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AppConfig {
    #[serde(default = "default_video_nr")]
    pub video_nr: u32,
    #[serde(default = "default_card_label")]
    pub card_label: String,
    #[serde(default = "default_facing")]
    pub facing: String,
    #[serde(default)]
    pub camera_id: Option<u32>,
    #[serde(default = "default_resolution")]
    pub resolution: String,
    #[serde(default)]
    pub camera_ar: Option<String>,
    #[serde(default)]
    pub crop: Option<String>,
    #[serde(default = "default_fps")]
    pub fps: u32,
    #[serde(default)]
    pub flip_h: bool,
    #[serde(default)]
    pub flip_v: bool,
    #[serde(default)]
    pub rotation: u32,
    #[serde(default)]
    pub invert: bool,
    #[serde(default)]
    pub preview: bool,
    #[serde(default)]
    pub torch: bool,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default = "default_bind_host")]
    pub bind_host: String,
    #[serde(default)]
    pub cors_allowed_origins: Vec<String>,
    #[serde(default = "default_adb_tcpip_port")]
    pub adb_tcpip_port: u16,
    #[serde(default = "default_v4l2_max_buffers")]
    pub v4l2_max_buffers: u32,
    #[serde(default = "default_health_interval_ms")]
    pub health_interval_ms: u64,
    #[serde(default = "default_poll_interval_ms")]
    pub poll_interval_ms: u64,
    #[serde(default = "default_http_timeout_ms")]
    pub http_timeout_ms: u64,
    #[serde(default = "default_startup_wait_ms")]
    pub startup_wait_ms: u64,
    #[serde(default = "default_wifi_settle_ms")]
    pub wifi_settle_ms: u64,
    #[serde(default = "default_max_log_lines")]
    pub max_log_lines: usize,
    #[serde(default)]
    pub log_file: Option<String>,
    #[serde(default)]
    pub auto_start: bool,
    #[serde(skip_serializing, default = "default_api_token_mode")]
    pub api_token: String,
    #[serde(default = "default_auth_header")]
    pub auth_header: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            video_nr: DEFAULT_VIDEO_NR,
            card_label: DEFAULT_CARD_LABEL.to_string(),
            facing: DEFAULT_FACING.to_string(),
            camera_id: None,
            resolution: DEFAULT_RESOLUTION.to_string(),
            camera_ar: None,
            crop: None,
            fps: DEFAULT_FPS,
            flip_h: false,
            flip_v: false,
            rotation: 0,
            invert: false,
            preview: false,
            torch: false,
            port: DEFAULT_PORT,
            bind_host: DEFAULT_BIND_HOST.to_string(),
            cors_allowed_origins: Vec::new(),
            adb_tcpip_port: DEFAULT_ADB_TCPIP_PORT,
            v4l2_max_buffers: DEFAULT_V4L2_MAX_BUFFERS,
            health_interval_ms: DEFAULT_HEALTH_INTERVAL_MS,
            poll_interval_ms: DEFAULT_POLL_INTERVAL_MS,
            http_timeout_ms: DEFAULT_HTTP_TIMEOUT_MS,
            startup_wait_ms: DEFAULT_STARTUP_WAIT_MS,
            wifi_settle_ms: DEFAULT_WIFI_SETTLE_MS,
            max_log_lines: DEFAULT_MAX_LOG_LINES,
            log_file: None,
            auto_start: false,
            api_token: DEFAULT_API_TOKEN_MODE.to_string(),
            auth_header: DEFAULT_AUTH_HEADER.to_string(),
        }
    }
}

impl AppConfig {
    pub fn video_device_path(&self) -> String {
        format!("/dev/video{}", self.video_nr)
    }

    pub fn resolved_log_file(&self) -> PathBuf {
        if let Some(ref custom) = self.log_file
            && !custom.trim().is_empty()
        {
            return PathBuf::from(custom.trim());
        }
        crate::util::default_log_file()
    }

    /// Calculate capture orientation flag for scrcpy
    pub fn orientation_flag(&self) -> &'static str {
        let rot = if self.rotation != 0 {
            self.rotation
        } else if self.flip_v {
            180
        } else {
            0
        };

        match (self.flip_h, rot) {
            (false, 0) => "0",
            (false, 90) => "90",
            (false, 180) => "180",
            (false, 270) => "270",
            (true, 0) => "flip0",
            (true, 90) => "flip90",
            (true, 180) => "flip180",
            (true, 270) => "flip270",
            _ => "0",
        }
    }

    /// Resolve effective API token from `api_token` (`"random"`, `""`/`"none"`, or fixed secret).
    pub fn resolve_api_token(&self) -> Option<String> {
        resolve_api_token_value(&self.api_token)
    }
}
