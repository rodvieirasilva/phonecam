use anyhow::{Context, Result};
use clap::Parser;
use phonecam::{
    cli::Cli,
    commands::{build_runtime_config, handle_one_shot, init_logging},
    config::{AppConfig, UserStateConfig},
    pipeline::StreamManager,
    pipeline::recovery::probe_device_ready_for_reconnect,
    server::{AppState, create_router_with_auth},
    tui,
};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tracing::info;

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let user_cfg = UserStateConfig::load();
    let is_tui = cli.tui && !cli.gui;
    init_logging(cli.log_level.as_deref(), &user_cfg, is_tui);

    if handle_one_shot(&cli, &user_cfg)? {
        return Ok(());
    }

    let config = build_runtime_config(&cli, &user_cfg);
    config
        .validate()
        .context("Invalid PhoneCam configuration")?;

    let _instance_lock = match phonecam::instance::SingleInstanceLock::acquire() {
        Ok(lock) => lock,
        Err(e) => {
            eprintln!("{}", e);
            if !cli.tui && !cli.start {
                let _ = Command::new("hyprctl")
                    .args(["dispatch", "focuswindow", "PhoneCam"])
                    .output();
            }
            std::process::exit(1);
        }
    };

    if is_tui {
        let shutdown = spawn_signal_flag();
        return tokio::task::spawn_blocking(move || tui::run_tui_with_shutdown(config, shutdown))
            .await?;
    }

    if cli.start && !cli.gui {
        return run_headless(config).await;
    }

    run_gui(config).await
}

fn spawn_signal_flag() -> Arc<AtomicBool> {
    let flag = Arc::new(AtomicBool::new(false));
    let flag_sig = flag.clone();
    tokio::spawn(async move {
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
        flag_sig.store(true, Ordering::SeqCst);
    });
    flag
}

async fn run_headless(config: AppConfig) -> Result<()> {
    println!(
        "Starting virtual webcam stream headless to {}...",
        config.video_device_path()
    );
    let health_ms = config.health_interval_ms.max(200);
    let mut mgr = StreamManager::new(config.clone());
    mgr.start(config)?;
    println!("Streaming started with fault tolerance. Press Ctrl+C to stop.");
    let mut term_sig = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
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
    Ok(())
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

    let server_handle = tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });

    // Background health monitor probes ADB *outside* the stream_mgr mutex to avoid lock starvation
    let app_state_health = app_state.clone();
    let health_handle = tokio::spawn(async move {
        let mut interval = tokio::time::interval(tokio::time::Duration::from_millis(health_ms));
        loop {
            interval.tick().await;
            let state = app_state_health.clone();
            let _ = tokio::task::spawn_blocking(move || {
                let in_standby = if let Ok(mut mgr) = state.stream_mgr.lock() {
                    mgr.check_running_health();
                    mgr.is_standby()
                } else {
                    false
                };
                if in_standby
                    && probe_device_ready_for_reconnect()
                    && let Ok(mut mgr) = state.stream_mgr.lock()
                {
                    mgr.resume_from_standby();
                }
            })
            .await;
        }
    });

    let shutdown_flag = spawn_signal_flag();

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

    if let Ok(mut mgr) = app_state.stream_mgr.lock() {
        let _ = mgr.stop();
    }
    info!("PhoneCam shutdown completed.");

    Ok(())
}
