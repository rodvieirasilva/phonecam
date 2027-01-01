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
    util::format_socket_addr,
};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tracing::info;

fn main() -> Result<()> {
    let workers = std::thread::available_parallelism()
        .map(|n| n.get().max(2))
        .unwrap_or(2);
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(workers)
        .enable_all()
        .build()
        .context("Failed to initialize Tokio runtime")?;
    let result = rt.block_on(async_main());
    if let Err(err) = &result {
        phonecam::observability::log_anyhow_error(err);
    }
    phonecam::observability::flush(Duration::from_millis(2000));
    result
}

async fn async_main() -> Result<()> {
    let cli = Cli::parse();
    let user_cfg = UserStateConfig::load();
    let is_tui = cli.tui && !cli.gui;
    init_logging(
        cli.log_level.as_deref(),
        cli.log_format.as_deref(),
        cli.log_file.as_deref(),
        &user_cfg,
        is_tui,
    );
    let mode = if is_tui {
        "tui"
    } else if cli.start {
        "headless"
    } else if cli.gui {
        "gui"
    } else {
        "cli"
    };
    info!(event_name = "app.startup", mode = %mode, "PhoneCam starting");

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
                focus_existing_gui_window();
            }
            std::process::exit(1);
        }
    };

    // Defense-in-depth panic hook ensuring virtual webcam teardown even on unexpected panic
    let panic_video_nr = config.video_nr;
    let prev_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let payload = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| (*s).to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "unknown panic payload".to_string());
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown location".to_string());
        phonecam::observability::log_error(&phonecam::observability::ExceptionRecord::new(
            "panic",
            format!("{payload} ({location})"),
            std::backtrace::Backtrace::force_capture().to_string(),
        ));
        let _ = phonecam::v4l2::detach_loopback_device(panic_video_nr);
        prev_hook(info);
    }));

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

fn focus_existing_gui_window() {
    if which::which("hyprctl").is_ok() {
        let _ = Command::new("hyprctl")
            .args(["dispatch", "focuswindow", "PhoneCam"])
            .output();
    } else if which::which("gdbus").is_ok() {
        let _ = Command::new("gdbus")
            .args([
                "call",
                "--session",
                "--dest",
                "com.omarchy.phonecam",
                "--object-path",
                "/com/omarchy/phonecam",
                "--method",
                "org.freedesktop.Application.Activate",
                "{}",
            ])
            .output();
    }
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
            _ = tokio::time::sleep(Duration::from_millis(health_ms)) => {
                let _ = mgr.check_and_recover();
            }
        }
    }
    mgr.stop()?;
    Ok(())
}

async fn run_gui(config: AppConfig) -> Result<()> {
    let bind_addr = format_socket_addr(&config.bind_host, config.port);
    info!("Starting PhoneCam native GTK4 GUI on {}", bind_addr);

    let api_token = config.resolve_api_token();
    let auth_header = config.auth_header.clone();
    let cors_origins = config.cors_allowed_origins.clone();
    let health_ms = config.health_interval_ms.max(200);

    let app_state = Arc::new(AppState::new(StreamManager::new(config.clone())));

    let router = create_router_with_auth(
        app_state.clone(),
        &cors_origins,
        api_token.clone(),
        &auth_header,
    );
    let listener = tokio::net::TcpListener::bind(&bind_addr)
        .await
        .with_context(|| format!("Failed to bind local IPC server to {}", bind_addr))?;

    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
    let server_handle = tokio::spawn(async move {
        let _ = axum::serve(listener, router)
            .with_graceful_shutdown(async move {
                let _ = shutdown_rx.await;
            })
            .await;
    });

    // Background health monitor with exponential backoff + Delay missed-tick behavior
    let app_state_health = app_state.clone();
    let health_handle = tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_millis(health_ms));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut consecutive_failures: u32 = 0;
        let mut next_retry_at = Instant::now();

        loop {
            interval.tick().await;
            if app_state_health.shutting_down.load(Ordering::SeqCst) {
                break;
            }
            let state = app_state_health.clone();
            let now = Instant::now();
            let should_try_reconnect = now >= next_retry_at;
            let outcome = tokio::task::spawn_blocking(move || {
                if state.shutting_down.load(Ordering::SeqCst) {
                    return None;
                }
                let in_standby = if let Ok(mut mgr) = state.stream_mgr.lock() {
                    mgr.check_running_health();
                    mgr.is_standby()
                } else {
                    false
                };
                if in_standby
                    && should_try_reconnect
                    && !state.shutting_down.load(Ordering::SeqCst)
                    && probe_device_ready_for_reconnect()
                    && !state.shutting_down.load(Ordering::SeqCst)
                    && let Ok(mut mgr) = state.stream_mgr.lock()
                {
                    if state.shutting_down.load(Ordering::SeqCst) {
                        return None;
                    }
                    return Some(mgr.resume_from_standby());
                }
                None
            })
            .await
            .ok()
            .flatten();

            match outcome {
                Some(true) => {
                    consecutive_failures = 0;
                    next_retry_at = Instant::now();
                }
                Some(false) => {
                    consecutive_failures = consecutive_failures.saturating_add(1).min(4);
                    let base_ms = 1000u64 << consecutive_failures; // 2s, 4s, 8s, 16s
                    let jitter_ms = (std::process::id() as u64 * 37) % 400;
                    next_retry_at = Instant::now() + Duration::from_millis(base_ms + jitter_ms);
                }
                None => {}
            }
        }
    });

    let shutdown_flag = spawn_signal_flag();

    #[cfg(feature = "gui")]
    {
        info!("Launching native GTK4/Adwaita desktop window...");
        let flag = shutdown_flag.clone();
        tokio::task::block_in_place(move || {
            let _ = phonecam::ui::run_desktop_ui_with_config(config, api_token, flag);
        });
    }
    #[cfg(not(feature = "gui"))]
    {
        let _ = (&config, &api_token, &shutdown_flag);
        eprintln!(
            "Notice: PhoneCam was compiled without native GTK4 GUI support. Run with --tui instead."
        );
    }

    // Signal shutdown first so in-flight HTTP/health tasks cannot start a new stream after stop()
    app_state.shutting_down.store(true, Ordering::SeqCst);
    health_handle.abort();
    let _ = shutdown_tx.send(());
    let _ = tokio::time::timeout(Duration::from_secs(2), server_handle).await;

    if let Ok(mut mgr) = app_state.stream_mgr.lock() {
        let _ = mgr.stop();
    }
    info!("PhoneCam shutdown completed.");

    Ok(())
}
