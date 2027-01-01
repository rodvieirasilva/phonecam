use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};

use crate::config::{BuildInfo, UserStateConfig};
use crate::observability::redact::Redactor;

pub const DEFAULT_SERVICE: &str = "phonecam";
pub const DEFAULT_ENV: &str = "homelab";
pub const DEFAULT_OTLP_ENDPOINT: &str = "http://observe.home.arpa/api/default/v1/logs";
pub const DEFAULT_STREAM: &str = "homelab_logs";
pub const DEFAULT_LOG_LEVEL: &str = "info";
pub const DEFAULT_LOG_FORMAT: &str = "json";
pub const DEFAULT_QUEUE_CAPACITY: usize = 1024;
pub const DEFAULT_FLUSH_INTERVAL_MS: u64 = 500;
pub const DEFAULT_HTTP_TIMEOUT_MS: u64 = 5000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogFormat {
    Json,
    Text,
}

impl LogFormat {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "json" => Some(Self::Json),
            "text" | "plain" | "console" => Some(Self::Text),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Json => "json",
            Self::Text => "text",
        }
    }
}

impl fmt::Display for LogFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Resolved observability configuration.
///
/// Every value comes from the environment (or project `.env`), a CLI flag, or
/// `config.toml`; nothing here is a hardcoded deployment identity.
#[derive(Clone, PartialEq, Eq)]
pub struct ObservabilityConfig {
    pub enabled: bool,
    pub service: String,
    pub env: String,
    pub host: String,
    pub version: String,
    pub git_sha: String,
    pub release_datetime: String,
    pub otlp_endpoint: String,
    pub stream: String,
    pub user: Option<String>,
    pub password: Option<String>,
    pub log_level: String,
    pub log_format: LogFormat,
    pub queue_capacity: usize,
    pub flush_interval_ms: u64,
    pub http_timeout_ms: u64,
}

impl fmt::Debug for ObservabilityConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ObservabilityConfig")
            .field("enabled", &self.enabled)
            .field("service", &self.service)
            .field("env", &self.env)
            .field("host", &self.host)
            .field("version", &self.version)
            .field("git_sha", &self.git_sha)
            .field("release_datetime", &self.release_datetime)
            .field("otlp_endpoint", &self.otlp_endpoint)
            .field("stream", &self.stream)
            .field("user", &self.user)
            .field("password", &self.password.as_ref().map(|_| "[REDACTED]"))
            .field("log_level", &self.log_level)
            .field("log_format", &self.log_format)
            .field("queue_capacity", &self.queue_capacity)
            .field("flush_interval_ms", &self.flush_interval_ms)
            .field("http_timeout_ms", &self.http_timeout_ms)
            .finish()
    }
}

/// Process environment plus optional project `.env` fallback.
///
/// Real process environment variables always win over `.env` values.
#[derive(Debug, Clone, Default)]
pub struct EnvSource {
    values: HashMap<String, String>,
}

impl EnvSource {
    pub fn from_map(values: HashMap<String, String>) -> Self {
        Self { values }
    }

    pub fn from_process() -> Self {
        Self::from_map(std::env::vars().collect())
    }

    /// Load `.env` (or `PHONECAM_ENV_FILE`), then overlay the real process
    /// environment. The `.env` file is never required and parse errors are ignored.
    pub fn from_process_with_dotenv() -> Self {
        let mut values = HashMap::new();
        let path = default_dotenv_path();
        if let Ok(content) = std::fs::read_to_string(&path) {
            values.extend(parse_dotenv(&content));
        }
        for (key, value) in std::env::vars() {
            values.insert(key, value);
        }
        Self { values }
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.values
            .get(key)
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
    }

    pub fn get_map(&self) -> &HashMap<String, String> {
        &self.values
    }
}

/// Resolve the `.env` file path: `PHONECAM_ENV_FILE`, then `./.env`, then
/// `${XDG_CONFIG_HOME:-~/.config}/phonecam/.env`.
pub fn default_dotenv_path() -> PathBuf {
    if let Ok(custom) = std::env::var("PHONECAM_ENV_FILE") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    let cwd = PathBuf::from(".env");
    if cwd.exists() {
        return cwd;
    }
    let xdg = crate::util::config_dir().join(".env");
    if xdg.exists() {
        return xdg;
    }
    cwd
}

/// Parse a `.env` file into key/value pairs (supports `export KEY=VAL`,
/// comments, blank lines and single/double quotes).
pub fn parse_dotenv(content: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line).trim();
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if key.is_empty() {
            continue;
        }
        let value = value.trim();
        let unquoted = if value.len() >= 2
            && ((value.starts_with('"') && value.ends_with('"'))
                || (value.starts_with('\'') && value.ends_with('\'')))
        {
            &value[1..value.len() - 1]
        } else {
            value
        };
        out.insert(key.to_string(), unquoted.to_string());
    }
    out
}

pub fn parse_bool(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

pub fn os_hostname() -> String {
    let mut buf = [0u8; 256];
    let rc = unsafe { libc::gethostname(buf.as_mut_ptr() as *mut libc::c_char, buf.len()) };
    if rc == 0 {
        let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
        let name = String::from_utf8_lossy(&buf[..end]).trim().to_string();
        if !name.is_empty() {
            return name;
        }
    }
    "localhost".to_string()
}

/// Resolve log level precedence:
/// CLI `--log-level` > `OBSERVABILITY_LOG_LEVEL` > `LOG_LEVEL` > `RUST_LOG`
/// > `config.toml` `log_level` > `info`.
pub fn resolve_log_level(
    cli_level: Option<&str>,
    user_cfg: &UserStateConfig,
    env: &EnvSource,
) -> String {
    [
        cli_level,
        env.get("OBSERVABILITY_LOG_LEVEL"),
        env.get("LOG_LEVEL"),
        env.get("RUST_LOG"),
        Some(user_cfg.log_level.as_str()),
        Some(DEFAULT_LOG_LEVEL),
    ]
    .into_iter()
    .flatten()
    .map(str::trim)
    .find(|value| !value.is_empty())
    .unwrap_or(DEFAULT_LOG_LEVEL)
    .to_string()
}

/// Resolve log format precedence:
/// CLI `--log-format` > `OBSERVABILITY_LOG_FORMAT` > `LOG_FORMAT`
/// > `config.toml` `log_format` > `json`.
pub fn resolve_log_format(
    cli_format: Option<&str>,
    user_cfg: &UserStateConfig,
    env: &EnvSource,
) -> LogFormat {
    let candidates = [
        cli_format,
        env.get("OBSERVABILITY_LOG_FORMAT"),
        env.get("LOG_FORMAT"),
        Some(user_cfg.log_format.as_str()),
    ];
    candidates
        .into_iter()
        .flatten()
        .find_map(LogFormat::parse)
        .unwrap_or(LogFormat::Json)
}

/// Normalize a configured log level into a valid `EnvFilter` directive.
pub fn normalize_filter_level(level: &str) -> String {
    let trimmed = level.trim();
    if trimmed.eq_ignore_ascii_case("silent") || trimmed.eq_ignore_ascii_case("off") {
        "off".to_string()
    } else if trimmed.eq_ignore_ascii_case("warning") {
        "warn".to_string()
    } else if trimmed.is_empty() {
        DEFAULT_LOG_LEVEL.to_string()
    } else {
        trimmed.to_string()
    }
}

/// Build the full resolved observability config from CLI overrides,
/// `config.toml`, process environment and `.env` fallbacks.
pub fn resolve_observability_config(
    cli_level: Option<&str>,
    cli_format: Option<&str>,
    user_cfg: &UserStateConfig,
    env: &EnvSource,
) -> ObservabilityConfig {
    let info: BuildInfo = crate::config::build_info();
    let service = env
        .get("OBSERVABILITY_SERVICE")
        .unwrap_or(DEFAULT_SERVICE)
        .to_string();
    let environment = env
        .get("OBSERVABILITY_ENV")
        .unwrap_or(DEFAULT_ENV)
        .to_string();
    let host = env
        .get("OBSERVABILITY_HOST")
        .map(str::to_string)
        .unwrap_or_else(os_hostname);
    let version = env
        .get("OBSERVABILITY_VERSION")
        .map(str::to_string)
        .unwrap_or_else(|| info.version.clone());
    let git_sha = env
        .get("OBSERVABILITY_GIT_SHA")
        .map(str::to_string)
        .unwrap_or_else(|| info.git_sha.clone());
    let release_datetime = env
        .get("OBSERVABILITY_RELEASE_DATETIME")
        .map(str::to_string)
        .unwrap_or_else(|| info.build_timestamp.clone());
    let enabled = env
        .get("OBSERVABILITY_ENABLED")
        .map(parse_bool)
        .unwrap_or(false);
    let otlp_endpoint = env
        .get("OBSERVABILITY_OTLP_ENDPOINT")
        .unwrap_or(DEFAULT_OTLP_ENDPOINT)
        .to_string();
    let stream = env
        .get("OBSERVABILITY_STREAM")
        .unwrap_or(DEFAULT_STREAM)
        .to_string();
    let user = env.get("OPENOBSERVE_USER").map(str::to_string);
    let password = env.get("OPENOBSERVE_PASSWORD").map(str::to_string);
    let log_level = resolve_log_level(cli_level, user_cfg, env);
    let log_format = resolve_log_format(cli_format, user_cfg, env);
    let queue_capacity = env
        .get("OBSERVABILITY_QUEUE_CAPACITY")
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|v| *v > 0)
        .unwrap_or(DEFAULT_QUEUE_CAPACITY);
    let flush_interval_ms = env
        .get("OBSERVABILITY_FLUSH_INTERVAL_MS")
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|v| *v > 0)
        .unwrap_or(DEFAULT_FLUSH_INTERVAL_MS);
    let http_timeout_ms = env
        .get("OBSERVABILITY_HTTP_TIMEOUT_MS")
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|v| *v > 0)
        .unwrap_or(DEFAULT_HTTP_TIMEOUT_MS);

    ObservabilityConfig {
        enabled,
        service,
        env: environment,
        host,
        version,
        git_sha,
        release_datetime,
        otlp_endpoint,
        stream,
        user,
        password,
        log_level,
        log_format,
        queue_capacity,
        flush_interval_ms,
        http_timeout_ms,
    }
}

/// Known runtime secrets to redact anywhere in log output.
pub fn known_secrets(cfg: &ObservabilityConfig, env: &EnvSource) -> Vec<String> {
    let mut secrets = Vec::new();
    if let Some(password) = &cfg.password {
        secrets.push(password.clone());
    }
    if let Some(password) = env.get("OPENOBSERVE_PASSWORD") {
        secrets.push(password.to_string());
    }
    if let Some(token) = env.get("PHONECAM_API_TOKEN")
        && token != "random"
        && token != "none"
    {
        secrets.push(token.to_string());
    }
    secrets
}

/// Load a `.env` file at an explicit path (used by tests and tooling).
pub fn load_dotenv_from(path: &Path) -> HashMap<String, String> {
    std::fs::read_to_string(path)
        .map(|content| parse_dotenv(&content))
        .unwrap_or_default()
}

/// Build a redactor from the resolved config and environment.
pub fn redactor_for(cfg: &ObservabilityConfig, env: &EnvSource) -> Redactor {
    Redactor::new(known_secrets(cfg, env))
}
