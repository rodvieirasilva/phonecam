use crate::cli::Cli;
use crate::config::{AppConfig, DEFAULT_FPS, UserStateConfig, parse_cors_origins_csv};

/// Merge runtime config with strict precedence: CLI flags > Env vars > config.toml > Defaults.
pub fn build_runtime_config(cli: &Cli, user_cfg: &UserStateConfig) -> AppConfig {
    let cors_allowed_origins = if !cli.cors_origins.is_empty() {
        cli.cors_origins
            .iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    } else if let Ok(env_cors) = std::env::var("PHONECAM_CORS_ORIGINS") {
        parse_cors_origins_csv(&env_cors)
    } else {
        user_cfg.cors_allowed_origins.clone()
    };

    let startup_wait_ms = std::env::var("PHONECAM_STARTUP_WAIT_MS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(user_cfg.startup_wait_ms);
    let wifi_settle_ms = std::env::var("PHONECAM_WIFI_SETTLE_MS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(user_cfg.wifi_settle_ms);
    let max_log_lines = std::env::var("PHONECAM_MAX_LOG_LINES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(user_cfg.max_log_lines);

    let camera_id = cli
        .camera_id
        .or_else(|| user_cfg.camera_id.as_deref().and_then(|s| s.parse().ok()));

    AppConfig {
        video_nr: cli.video_nr.unwrap_or(user_cfg.video_nr),
        card_label: cli
            .card_label
            .clone()
            .unwrap_or_else(|| user_cfg.card_label.clone()),
        facing: cli
            .facing
            .clone()
            .unwrap_or_else(|| user_cfg.facing.clone()),
        camera_id,
        resolution: cli
            .res
            .clone()
            .unwrap_or_else(|| user_cfg.resolution.clone()),
        camera_ar: cli.camera_ar.clone().or_else(|| user_cfg.camera_ar.clone()),
        crop: cli.crop.clone().or_else(|| user_cfg.crop.clone()),
        fps: cli.fps.unwrap_or(DEFAULT_FPS),
        flip_h: cli.mirror || user_cfg.flip_h,
        flip_v: cli.flip_v || user_cfg.flip_v,
        rotation: cli.rotation.unwrap_or(user_cfg.rotation),
        invert: cli.invert || user_cfg.invert,
        preview: cli.preview || user_cfg.preview,
        torch: cli.torch || user_cfg.torch,
        port: cli.port.unwrap_or(user_cfg.port),
        bind_host: cli
            .bind_host
            .clone()
            .unwrap_or_else(|| user_cfg.bind_host.clone()),
        cors_allowed_origins,
        adb_tcpip_port: cli.adb_tcpip_port.unwrap_or(user_cfg.adb_tcpip_port),
        v4l2_max_buffers: cli.v4l2_max_buffers.unwrap_or(user_cfg.v4l2_max_buffers),
        health_interval_ms: cli
            .health_interval_ms
            .unwrap_or(user_cfg.health_interval_ms),
        poll_interval_ms: cli.poll_interval_ms.unwrap_or(user_cfg.poll_interval_ms),
        http_timeout_ms: cli.http_timeout_ms.unwrap_or(user_cfg.http_timeout_ms),
        startup_wait_ms,
        wifi_settle_ms,
        max_log_lines,
        log_file: cli.log_file.clone().or_else(|| user_cfg.log_file.clone()),
        auto_start: cli.auto_start || user_cfg.auto_start,
        api_token: cli
            .api_token
            .clone()
            .unwrap_or_else(|| user_cfg.api_token.clone()),
        auth_header: cli
            .auth_header
            .clone()
            .unwrap_or_else(|| user_cfg.auth_header.clone()),
    }
}
