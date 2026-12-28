use anyhow::{Context, Result};
use clap::Parser;
use phonecam::{
    adb,
    cli::{Cli, Commands},
    config::{AppConfig, UserStateConfig, build_info, parse_cors_origins_csv},
    pipeline::StreamManager,
    server::{AppState, create_router_with_auth},
    tui, v4l2,
};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tracing::info;

fn init_logging(cli_level: Option<&str>, user_cfg: &UserStateConfig) {
    let resolved_level = cli_level
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            std::env::var("RUST_LOG")
                .ok()
                .filter(|s| !s.trim().is_empty())
        })
        .unwrap_or_else(|| user_cfg.log_level.clone());

    let filter_str = if resolved_level.eq_ignore_ascii_case("silent") {
        "off".to_string()
    } else {
        resolved_level
    };

    let filter = tracing_subscriber::EnvFilter::try_new(&filter_str)
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));

    let _ = tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(filter)
        .try_init();
}

fn build_runtime_config(cli: &Cli, user_cfg: &UserStateConfig) -> AppConfig {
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

    AppConfig {
        video_nr: cli.video_nr,
        card_label: cli
            .card_label
            .clone()
            .unwrap_or_else(|| user_cfg.card_label.clone()),
        facing: cli.facing.clone(),
        camera_id: cli.camera_id,
        resolution: cli.res.clone(),
        camera_ar: cli.camera_ar.clone(),
        crop: cli.crop.clone(),
        fps: cli.fps,
        flip_h: cli.mirror,
        flip_v: cli.flip_v,
        rotation: cli.rotation,
        invert: cli.invert,
        preview: cli.preview,
        torch: cli.torch,
        port: cli.port,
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

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let user_cfg = UserStateConfig::load();
    init_logging(cli.log_level.as_deref(), &user_cfg);

    // Subcommands: version / install / uninstall
    if let Some(cmd) = cli.command {
        match cmd {
            Commands::Version { json } => {
                let info = build_info();
                if json || cli.json {
                    println!("{}", serde_json::to_string_pretty(&info)?);
                } else {
                    println!("phonecam {}", info.short_label());
                    println!("Release: {}", info.release_url);
                }
                return Ok(());
            }
            Commands::Install { user, dry_run } => {
                phonecam::installer::Installer::install_with_options(!user, dry_run)?;
                return Ok(());
            }
            Commands::Uninstall { user, dry_run } => {
                phonecam::installer::Installer::uninstall_with_options(!user, dry_run)?;
                return Ok(());
            }
        }
    }

    let default_tcpip_port = cli.adb_tcpip_port.unwrap_or(user_cfg.adb_tcpip_port);

    // 0. Wi-Fi ADB Connect & TCP/IP Actions
    if let Some(ref addr) = cli.wifi {
        eprintln!("Connecting to phone via ADB Wi-Fi at {}...", addr);
        match adb::connect_wifi(addr) {
            Ok(msg) => {
                if cli.json {
                    println!(
                        "{}",
                        serde_json::json!({ "success": true, "address": addr, "message": msg })
                    );
                } else {
                    println!("✓ {}", msg);
                }
                return Ok(());
            }
            Err(e) => {
                if cli.json {
                    println!(
                        "{}",
                        serde_json::json!({ "success": false, "address": addr, "error": e.to_string() })
                    );
                } else {
                    eprintln!("❌ Failed to connect: {}", e);
                }
                std::process::exit(1);
            }
        }
    }

    if let Some(port_opt) = cli.tcpip {
        let port = port_opt.unwrap_or(default_tcpip_port);
        eprintln!(
            "Switching connected device to ADB TCP/IP mode on port {}...",
            port
        );
        match adb::enable_tcpip(port) {
            Ok(msg) => {
                if cli.json {
                    println!(
                        "{}",
                        serde_json::json!({ "success": true, "port": port, "message": msg })
                    );
                } else {
                    println!("✓ {}", msg);
                    println!("You can now unplug the USB cable and run:");
                    println!("  phonecam --wifi <PHONE_IP>:{}", port);
                }
                return Ok(());
            }
            Err(e) => {
                if cli.json {
                    println!(
                        "{}",
                        serde_json::json!({ "success": false, "port": port, "error": e.to_string() })
                    );
                } else {
                    eprintln!("❌ Failed to enable TCP/IP mode: {}", e);
                }
                std::process::exit(1);
            }
        }
    }

    // 1. Status action
    if cli.status {
        let v4l2_present = v4l2::is_device_present(cli.video_nr);
        if cli.json {
            match adb::detect_device() {
                Ok(dev) => {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&serde_json::json!({
                            "device": dev,
                            "video_nr": cli.video_nr,
                            "video_device": format!("/dev/video{}", cli.video_nr),
                            "v4l2_device_present": v4l2_present,
                            "build": build_info(),
                        }))?
                    );
                    return Ok(());
                }
                Err(e) => {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&serde_json::json!({
                            "error": e.to_string(),
                            "video_nr": cli.video_nr,
                            "v4l2_device_present": v4l2_present,
                        }))?
                    );
                    std::process::exit(1);
                }
            }
        }

        println!("Checking device connection...");
        let detect_res = adb::detect_device();
        match &detect_res {
            Ok(dev) => {
                println!("Device: {} {} ({:?})", dev.brand, dev.model, dev.status);
                println!("Serial: {}", dev.serial);
                println!("Android: {}", dev.android_version);
                if let Some(b) = dev.battery_percent {
                    println!("Battery: {}%", b);
                }
            }
            Err(e) => eprintln!("Error detecting device: {}", e),
        }
        println!(
            "Virtual device /dev/video{}: {}",
            cli.video_nr,
            if v4l2_present {
                "Present"
            } else {
                "Not created"
            }
        );
        if detect_res.is_err() {
            std::process::exit(1);
        }
        return Ok(());
    }

    // 2. List cameras action
    if cli.list_cameras {
        if !cli.json {
            println!("Querying phone cameras via scrcpy...");
        }
        match adb::list_cameras(None) {
            Ok(cams) => {
                if cli.json {
                    println!("{}", serde_json::to_string_pretty(&cams)?);
                } else if cams.is_empty() {
                    println!("No cameras reported by phone.");
                } else {
                    println!("\nAvailable phone cameras:");
                    for cam in cams {
                        println!(
                            "  Camera ID {}: facing={:<5} res={:<12} zoom={:<8} fps={:?}",
                            cam.id, cam.facing, cam.resolution, cam.zoom_range, cam.fps_list
                        );
                    }
                }
                return Ok(());
            }
            Err(e) => {
                if cli.json {
                    println!("{}", serde_json::json!({ "error": e.to_string() }));
                } else {
                    eprintln!("Error querying cameras: {}", e);
                }
                std::process::exit(1);
            }
        }
    }

    // 3. Detach action
    if cli.detach {
        println!("Detaching virtual webcam and terminating active streams...");
        let _ = v4l2::detach_loopback_device(cli.video_nr);
        println!("✓ Done.");
        return Ok(());
    }

    // Build and validate configuration (CLI > Env > config.toml > Defaults)
    let config = build_runtime_config(&cli, &user_cfg);
    config
        .validate()
        .context("Invalid PhoneCam configuration")?;

    // Exclusive persistent modes: TUI, headless stream, or desktop GUI
    let _instance_lock = match phonecam::instance::SingleInstanceLock::acquire() {
        Ok(lock) => lock,
        Err(e) => {
            eprintln!("{}", e);
            if !cli.tui && !cli.start {
                // Focus running GUI instance if running on Hyprland
                let _ = Command::new("hyprctl")
                    .args(["dispatch", "focuswindow", "PhoneCam"])
                    .output();
            }
            std::process::exit(1);
        }
    };

    // 4. Interactive TUI mode (auto-detach on any key)
    if cli.tui && !cli.gui {
        return tui::run_tui(config);
    }

    // 5. Headless Start mode
    if cli.start && !cli.gui {
        println!(
            "Starting virtual webcam stream headless to {}...",
            config.video_device_path()
        );
        let health_ms = config.health_interval_ms.max(200);
        let mut mgr = StreamManager::new(config.clone());
        mgr.start(config)?;
        println!("Streaming started with fault tolerance. Press Ctrl+C to stop.");
        let mut term_sig =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
        let mut hup_sig = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::hangup())?;

        loop {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => break,
                _ = term_sig.recv() => break,
                _ = hup_sig.recv() => break,
                _ = tokio::time::sleep(tokio::time::Duration::from_millis(health_ms)) => {
                    let _ = mgr.check_and_recover();
                }
            }
        }
        mgr.stop()?;
        return Ok(());
    }

    // 6. GUI mode (Default desktop behavior)
    run_gui(config).await
}

async fn run_gui(config: AppConfig) -> Result<()> {
    info!(
        "Starting PhoneCam native GTK4 GUI on {}:{}",
        config.bind_host, config.port
    );

    let api_token = config.resolve_api_token();
    let auth_header = config.auth_header.clone();

    let bind_addr = format!("{}:{}", config.bind_host, config.port);
    let cors_origins = config.cors_allowed_origins.clone();
    let health_ms = config.health_interval_ms.max(200);

    let stream_mgr = Mutex::new(StreamManager::new(config.clone()));
    let app_state = Arc::new(AppState { stream_mgr });

    let router = create_router_with_auth(
        app_state.clone(),
        &cors_origins,
        api_token.clone(),
        &auth_header,
    );
    let listener = tokio::net::TcpListener::bind(&bind_addr)
        .await
        .with_context(|| format!("Failed to bind local IPC server to {}", bind_addr))?;

    // Spawn the local API server in the background
    let server_handle = tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });

    // Spawn background fault-tolerance health monitor using spawn_blocking
    let app_state_health = app_state.clone();
    let health_handle = tokio::spawn(async move {
        let mut interval = tokio::time::interval(tokio::time::Duration::from_millis(health_ms));
        loop {
            interval.tick().await;
            let state = app_state_health.clone();
            let _ = tokio::task::spawn_blocking(move || {
                if let Ok(mut mgr) = state.stream_mgr.lock() {
                    let _ = mgr.check_and_recover();
                }
            })
            .await;
        }
    });

    // Handle termination signals (SIGINT, SIGTERM, SIGHUP) gracefully so Drop runs cleanly
    let shutdown_flag = Arc::new(AtomicBool::new(false));
    let shutdown_flag_sig = shutdown_flag.clone();
    let app_state_term = app_state.clone();
    let signal_handle = tokio::spawn(async move {
        let mut term_sig =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).ok();
        let mut hup_sig =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::hangup()).ok();
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {},
            _ = async {
                if let Some(ref mut sig) = term_sig {
                    sig.recv().await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {},
            _ = async {
                if let Some(ref mut sig) = hup_sig {
                    sig.recv().await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {},
        }
        info!("Termination signal received, requesting graceful GUI shutdown...");
        shutdown_flag_sig.store(true, Ordering::SeqCst);
        let state = app_state_term.clone();
        let _ = tokio::task::spawn_blocking(move || {
            if let Ok(mut mgr) = state.stream_mgr.lock() {
                let _ = mgr.stop();
            }
        })
        .await;
    });

    #[cfg(feature = "gui")]
    {
        info!("Launching native GTK4/Adwaita desktop window...");
        let _ = phonecam::ui::run_desktop_ui_with_config(config, api_token, shutdown_flag.clone());
    }
    #[cfg(not(feature = "gui"))]
    {
        let _ = (&config, &api_token, &shutdown_flag);
        eprintln!(
            "Notice: PhoneCam was compiled without native GTK4 GUI support. Run with --tui instead."
        );
    }

    health_handle.abort();
    server_handle.abort();
    signal_handle.abort();

    // Clean teardown when GUI closes
    if let Ok(mut mgr) = app_state.stream_mgr.lock() {
        let _ = mgr.stop();
    }
    info!("PhoneCam shutdown completed.");

    Ok(())
}
