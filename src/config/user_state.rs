use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use super::*;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UserStateConfig {
    #[serde(default = "default_last_ip")]
    pub last_ip: String,
    #[serde(default)]
    pub saved_ips: Vec<String>,
    #[serde(default = "default_facing")]
    pub facing: String,
    #[serde(default)]
    pub camera_id: Option<String>,
    #[serde(default = "default_resolution")]
    pub resolution: String,
    #[serde(default)]
    pub crop: Option<String>,
    #[serde(default)]
    pub camera_ar: Option<String>,
    #[serde(default)]
    pub flip_h: bool,
    #[serde(default)]
    pub flip_v: bool,
    #[serde(default)]
    pub rotation: u32,
    #[serde(default)]
    pub invert: bool,
    #[serde(default)]
    pub torch: bool,
    #[serde(default)]
    pub preview: bool,
    #[serde(default)]
    pub auto_start: bool,
    #[serde(default)]
    pub last_device_serial: Option<String>,
    #[serde(default)]
    pub use_credentials_file: bool,
    #[serde(default = "default_video_nr")]
    pub video_nr: u32,
    #[serde(default = "default_card_label")]
    pub card_label: String,
    #[serde(default = "default_v4l2_max_buffers")]
    pub v4l2_max_buffers: u32,
    #[serde(default = "default_bind_host")]
    pub bind_host: String,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default)]
    pub cors_allowed_origins: Vec<String>,
    #[serde(default = "default_adb_tcpip_port")]
    pub adb_tcpip_port: u16,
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
    #[serde(default = "default_log_level")]
    pub log_level: String,
    #[serde(default = "default_log_format")]
    pub log_format: String,
    #[serde(default)]
    pub log_file: Option<String>,
    #[serde(default = "default_accent")]
    pub default_accent: String,
    #[serde(default = "default_docs_url")]
    pub docs_url: String,
    #[serde(default = "default_api_token_mode")]
    pub api_token: String,
    #[serde(default = "default_auth_header")]
    pub auth_header: String,
}

impl Default for UserStateConfig {
    fn default() -> Self {
        Self {
            last_ip: default_last_ip(),
            saved_ips: Vec::new(),
            facing: default_facing(),
            camera_id: None,
            resolution: default_resolution(),
            crop: None,
            camera_ar: None,
            flip_h: false,
            flip_v: false,
            rotation: 0,
            invert: false,
            torch: false,
            preview: false,
            auto_start: false,
            last_device_serial: None,
            use_credentials_file: false,
            video_nr: DEFAULT_VIDEO_NR,
            card_label: DEFAULT_CARD_LABEL.to_string(),
            v4l2_max_buffers: DEFAULT_V4L2_MAX_BUFFERS,
            bind_host: DEFAULT_BIND_HOST.to_string(),
            port: DEFAULT_PORT,
            cors_allowed_origins: Vec::new(),
            adb_tcpip_port: DEFAULT_ADB_TCPIP_PORT,
            health_interval_ms: DEFAULT_HEALTH_INTERVAL_MS,
            poll_interval_ms: DEFAULT_POLL_INTERVAL_MS,
            http_timeout_ms: DEFAULT_HTTP_TIMEOUT_MS,
            startup_wait_ms: DEFAULT_STARTUP_WAIT_MS,
            wifi_settle_ms: DEFAULT_WIFI_SETTLE_MS,
            max_log_lines: DEFAULT_MAX_LOG_LINES,
            log_level: DEFAULT_LOG_LEVEL.to_string(),
            log_format: DEFAULT_LOG_FORMAT.to_string(),
            log_file: None,
            default_accent: DEFAULT_ACCENT_COLOR.to_string(),
            docs_url: DEFAULT_DOCS_URL.to_string(),
            api_token: DEFAULT_API_TOKEN_MODE.to_string(),
            auth_header: DEFAULT_AUTH_HEADER.to_string(),
        }
    }
}

impl UserStateConfig {
    pub fn config_file_path() -> PathBuf {
        crate::util::config_dir().join("config.toml")
    }

    pub fn template_str() -> &'static str {
        include_str!("../../config.example.toml")
    }

    /// Load user state configuration from disk (read-only unless migrating legacy `config.json`).
    pub fn load() -> Self {
        let path = Self::config_file_path();
        if let Ok(data) = std::fs::read_to_string(&path) {
            match toml::from_str::<Self>(&data) {
                Ok(cfg) => return cfg,
                Err(e) => {
                    tracing::warn!(
                        "Failed to parse {}: {} (backing up corrupt config and using defaults)",
                        path.display(),
                        e
                    );
                    let backup = path.with_extension("toml.bak");
                    if !backup.exists() {
                        let _ = std::fs::copy(&path, &backup);
                    }
                }
            }
        }

        let json_path = crate::util::config_dir().join("config.json");
        if let Ok(data) = std::fs::read_to_string(&json_path)
            && let Ok(cfg) = serde_json::from_str::<Self>(&data)
        {
            let _ = cfg.save();
            let _ = std::fs::remove_file(&json_path);
            return cfg;
        }

        toml::from_str(Self::template_str()).unwrap_or_default()
    }

    /// Atomically persist user state configuration to disk with `0600` permissions.
    pub fn save(&self) -> anyhow::Result<()> {
        let path = Self::config_file_path();
        let content = toml::to_string_pretty(self)?;
        crate::util::write_file_atomic_mode(&path, content.as_bytes(), 0o600)
    }

    pub fn remember_ip(&mut self, ip: &str) {
        let trimmed = ip.trim();
        if !trimmed.is_empty() {
            self.last_ip = trimmed.to_string();
            if !self.saved_ips.contains(&self.last_ip) {
                self.saved_ips.push(self.last_ip.clone());
            }
        }
    }

    pub fn resolved_docs_url(&self) -> String {
        if let Ok(url) = std::env::var("PHONECAM_DOCS_URL")
            && !url.trim().is_empty()
        {
            return url.trim().to_string();
        }
        self.docs_url.clone()
    }
}
