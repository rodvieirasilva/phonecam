use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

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
pub const DEFAULT_HTTP_TIMEOUT_MS: u64 = 1500;
pub const DEFAULT_STARTUP_WAIT_MS: u64 = 800;
pub const DEFAULT_WIFI_SETTLE_MS: u64 = 600;
pub const DEFAULT_MAX_LOG_LINES: usize = 60;
pub const DEFAULT_LOG_LEVEL: &str = "info";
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

fn default_video_nr() -> u32 {
    DEFAULT_VIDEO_NR
}
fn default_card_label() -> String {
    DEFAULT_CARD_LABEL.to_string()
}
fn default_bind_host() -> String {
    DEFAULT_BIND_HOST.to_string()
}
fn default_port() -> u16 {
    DEFAULT_PORT
}
fn default_adb_tcpip_port() -> u16 {
    DEFAULT_ADB_TCPIP_PORT
}
fn default_v4l2_max_buffers() -> u32 {
    DEFAULT_V4L2_MAX_BUFFERS
}
fn default_health_interval_ms() -> u64 {
    DEFAULT_HEALTH_INTERVAL_MS
}
fn default_poll_interval_ms() -> u64 {
    DEFAULT_POLL_INTERVAL_MS
}
fn default_http_timeout_ms() -> u64 {
    DEFAULT_HTTP_TIMEOUT_MS
}
fn default_startup_wait_ms() -> u64 {
    DEFAULT_STARTUP_WAIT_MS
}
fn default_wifi_settle_ms() -> u64 {
    DEFAULT_WIFI_SETTLE_MS
}
fn default_max_log_lines() -> usize {
    DEFAULT_MAX_LOG_LINES
}
fn default_log_level() -> String {
    DEFAULT_LOG_LEVEL.to_string()
}
fn default_accent() -> String {
    DEFAULT_ACCENT_COLOR.to_string()
}
fn default_docs_url() -> String {
    DEFAULT_DOCS_URL.to_string()
}
fn default_api_token_mode() -> String {
    DEFAULT_API_TOKEN_MODE.to_string()
}
fn default_auth_header() -> String {
    DEFAULT_AUTH_HEADER.to_string()
}
fn default_last_ip() -> String {
    format!("192.168.1.50:{DEFAULT_ADB_TCPIP_PORT}")
}
fn default_facing() -> String {
    DEFAULT_FACING.to_string()
}
fn default_resolution() -> String {
    DEFAULT_RESOLUTION.to_string()
}
fn default_fps() -> u32 {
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
    #[serde(default = "default_api_token_mode")]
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

    /// Strictly validate every runtime configuration field before invoking subprocesses.
    pub fn validate(&self) -> Result<()> {
        if self.video_nr > 128 {
            bail!(
                "Invalid video_nr '{}': must be between 0 and 128",
                self.video_nr
            );
        }
        validate_card_label(&self.card_label)?;
        validate_facing(&self.facing)?;
        validate_resolution(&self.resolution)?;
        validate_rotation(self.rotation)?;
        if self.fps == 0 || self.fps > 240 {
            bail!("Invalid fps '{}': must be between 1 and 240", self.fps);
        }
        if let Some(ref ar) = self.camera_ar {
            validate_camera_ar(ar)?;
        }
        if let Some(ref crop) = self.crop {
            validate_crop(crop)?;
        }
        if self.v4l2_max_buffers == 0 || self.v4l2_max_buffers > 32 {
            bail!(
                "Invalid v4l2_max_buffers '{}': must be between 1 and 32",
                self.v4l2_max_buffers
            );
        }
        validate_bind_host(&self.bind_host)?;
        validate_auth_header(&self.auth_header)?;
        Ok(())
    }

    /// Resolve the effective runtime API token from `api_token`:
    /// - `""` / `"none"` / `"disabled"` -> `None` (no auth header required)
    /// - `"random"` -> freshly generated 32-hex random token
    /// - any other non-empty string -> fixed user-configured token
    pub fn resolve_api_token(&self) -> Option<String> {
        resolve_api_token_value(&self.api_token)
    }
}

/// Resolve a configured token spec (`"random"`, `""`/`"none"`/`"disabled"`, or fixed token).
pub fn resolve_api_token_value(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("none")
        || trimmed.eq_ignore_ascii_case("disabled")
    {
        None
    } else if trimmed.eq_ignore_ascii_case("random") {
        Some(crate::util::generate_random_hex(16))
    } else {
        Some(trimmed.to_string())
    }
}

pub fn validate_auth_header(header_name: &str) -> Result<()> {
    let trimmed = header_name.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        bail!("Invalid auth_header: must be 1..64 ASCII HTTP token characters");
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    {
        bail!(
            "Invalid auth_header '{}': only ASCII letters, digits, '-' and '_' are allowed",
            header_name
        );
    }
    Ok(())
}

pub fn validate_facing(facing: &str) -> Result<()> {
    match facing {
        "back" | "front" | "external" => Ok(()),
        _ => bail!(
            "Invalid camera facing '{}': expected 'back', 'front', or 'external'",
            facing
        ),
    }
}

pub fn validate_rotation(rotation: u32) -> Result<()> {
    match rotation {
        0 | 90 | 180 | 270 => Ok(()),
        _ => bail!(
            "Invalid rotation '{}': expected one of 0, 90, 180, 270",
            rotation
        ),
    }
}

pub fn validate_resolution(res: &str) -> Result<()> {
    let Some((w_str, h_str)) = res.split_once('x') else {
        bail!(
            "Invalid resolution '{}': expected WIDTHxHEIGHT (e.g. 1920x1080)",
            res
        );
    };
    let w: u32 = w_str
        .parse()
        .map_err(|_| anyhow::anyhow!("Invalid resolution width in '{}'", res))?;
    let h: u32 = h_str
        .parse()
        .map_err(|_| anyhow::anyhow!("Invalid resolution height in '{}'", res))?;
    if !(64..=7680).contains(&w) || !(64..=4320).contains(&h) {
        bail!(
            "Resolution '{}' out of supported bounds (64x64..7680x4320)",
            res
        );
    }
    Ok(())
}

pub fn validate_camera_ar(ar: &str) -> Result<()> {
    if ar == "sensor" {
        return Ok(());
    }
    if let Some((a, b)) = ar.split_once(':')
        && a.parse::<u32>().is_ok_and(|v| v > 0)
        && b.parse::<u32>().is_ok_and(|v| v > 0)
    {
        return Ok(());
    }
    if ar.parse::<f32>().is_ok_and(|v| v > 0.0 && v.is_finite()) {
        return Ok(());
    }
    bail!(
        "Invalid camera_ar '{}': expected 'sensor', W:H (e.g. 16:9), or positive float",
        ar
    );
}

pub fn validate_crop(crop: &str) -> Result<()> {
    let parts: Vec<&str> = crop.split(':').collect();
    if parts.len() != 4 || !parts.iter().all(|p| p.parse::<u32>().is_ok()) {
        bail!(
            "Invalid crop '{}': expected width:height:x:y integers",
            crop
        );
    }
    Ok(())
}

pub fn validate_card_label(label: &str) -> Result<()> {
    let trimmed = label.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        bail!("Invalid card_label: must be 1..64 characters");
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.' | '(' | ')'))
    {
        bail!(
            "Invalid card_label '{}': contains unsupported characters",
            label
        );
    }
    Ok(())
}

pub fn validate_wifi_address(addr: &str) -> Result<String> {
    let trimmed = addr.trim();
    if trimmed.is_empty() || trimmed.len() > 253 {
        bail!("Target IP or HOST:PORT is empty or too long");
    }
    if trimmed.starts_with('-') {
        bail!("Target address '{}' must not start with '-'", trimmed);
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | ':' | '-' | '[' | ']'))
    {
        bail!("Target address '{}' contains invalid characters", trimmed);
    }
    Ok(trimmed.to_string())
}

pub fn validate_bind_host(host: &str) -> Result<()> {
    let trimmed = host.trim();
    if trimmed.is_empty() {
        bail!("bind_host cannot be empty");
    }
    if trimmed.parse::<std::net::IpAddr>().is_ok() || trimmed == "localhost" {
        return Ok(());
    }
    bail!(
        "Invalid bind_host '{}': expected an IP address (e.g. 127.0.0.1) or 'localhost'",
        host
    );
}

/// Parse comma-separated CORS origins (e.g. `PHONECAM_CORS_ORIGINS`).
pub fn parse_cors_origins_csv(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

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
            saved_ips: vec![default_last_ip()],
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
        include_str!("../config.example.toml")
    }

    /// Load user state configuration from disk (read-only unless migrating legacy `config.json`).
    pub fn load() -> Self {
        let path = Self::config_file_path();
        if let Ok(data) = std::fs::read_to_string(&path)
            && let Ok(cfg) = toml::from_str::<Self>(&data)
        {
            return cfg;
        }

        // Migrate from old config.json if present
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

    /// Atomically persist user state configuration to disk.
    pub fn save(&self) -> anyhow::Result<()> {
        let path = Self::config_file_path();
        let content = toml::to_string_pretty(self)?;
        crate::util::write_file_atomic(&path, content.as_bytes())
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
