pub mod render;

use anyhow::{Context, Result};
use crossterm::{
    cursor,
    event::{self, Event, KeyEventKind},
    execute,
    style::ResetColor,
    terminal,
};
use std::io::stdout;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::adb::{DeviceStatus, detect_device};
use crate::config::AppConfig;
use crate::pipeline::recovery::probe_device_ready_for_reconnect;
use crate::pipeline::{StreamManager, StreamState};
pub use render::{
    format_dashboard, format_dashboard_with_state, render_dashboard, render_dashboard_with_state,
};

struct RawModeGuard;

fn restore_terminal_state() {
    let _ = terminal::disable_raw_mode();
    let mut out = stdout();
    let _ = execute!(out, cursor::Show, ResetColor);
}

impl Drop for RawModeGuard {
    fn drop(&mut self) {
        restore_terminal_state();
    }
}

fn interruptible_sleep(total: Duration, shutdown_flag: &AtomicBool) {
    let step = Duration::from_millis(100);
    let mut elapsed = Duration::ZERO;
    while elapsed < total && !shutdown_flag.load(Ordering::SeqCst) {
        let rem = total.saturating_sub(elapsed).min(step);
        std::thread::sleep(rem);
        elapsed += rem;
    }
}

pub fn run_tui(config: AppConfig) -> Result<()> {
    run_tui_with_shutdown(config, Arc::new(AtomicBool::new(false)))
}

pub fn run_tui_with_shutdown(config: AppConfig, shutdown_flag: Arc<AtomicBool>) -> Result<()> {
    println!("\nScanning for connected smartphone via ADB...");

    let device = loop {
        if shutdown_flag.load(Ordering::SeqCst) {
            return Ok(());
        }
        match detect_device() {
            Ok(dev) => match dev.status {
                DeviceStatus::Connected => break dev,
                DeviceStatus::Unauthorized => {
                    eprintln!("\n[WARN] Device unauthorized: {}", dev.serial);
                    eprintln!(
                        "   Please check your phone's screen and tap: 'Allow USB debugging'."
                    );
                    eprintln!("   Retrying in 2 seconds...");
                    interruptible_sleep(Duration::from_secs(2), &shutdown_flag);
                }
                DeviceStatus::NotFound => {
                    eprintln!("\n[INFO] No device detected");
                    eprintln!("   1. Connect your phone using a USB-C data cable.");
                    eprintln!("   2. Enable USB Debugging in Settings > Developer Options.");
                    eprintln!("   Retrying in 3 seconds (Press Ctrl+C to cancel)...");
                    interruptible_sleep(Duration::from_secs(3), &shutdown_flag);
                }
                DeviceStatus::Offline => {
                    eprintln!("\n[WARN] Device offline: {}", dev.serial);
                    eprintln!("   Reconnecting ADB server...");
                    let _ = std::process::Command::new("adb")
                        .args(["reconnect"])
                        .output();
                    interruptible_sleep(Duration::from_secs(2), &shutdown_flag);
                }
            },
            Err(e) => {
                eprintln!("\n[ERROR] ADB Error: {}", e);
                interruptible_sleep(Duration::from_secs(3), &shutdown_flag);
            }
        }
    };

    println!(
        "\n[OK] Connected: {} {} ({})",
        device.brand.to_uppercase(),
        device.model,
        device.serial
    );
    if let Some(pct) = device.battery_percent {
        println!(
            "Battery: {}%{}",
            pct,
            if device.is_charging.unwrap_or(false) {
                " (Charging)"
            } else {
                ""
            }
        );
    }

    let mgr = Arc::new(Mutex::new(StreamManager::new(config.clone())));
    println!(
        "Starting virtual webcam stream to {}...",
        config.video_device_path()
    );
    {
        let mut guard = mgr
            .lock()
            .map_err(|_| anyhow::anyhow!("Stream manager lock poisoned"))?;
        if let Err(e) = guard.start(config.clone()) {
            eprintln!("\n[ERROR] Failed to start camera stream: {}", e);
            return Err(e);
        }
    }

    // Ensure raw mode is always restored even on panic (including panic = "abort")
    let prev_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore_terminal_state();
        prev_hook(info);
    }));

    let mut last_state = StreamState::Running;
    render_dashboard_with_state(&device, &config, &last_state);

    terminal::enable_raw_mode().context("Failed to enable raw terminal mode")?;
    let _terminal_guard = RawModeGuard;

    // Background health monitor so keypress detection is never blocked by ADB/Wi-Fi probes
    let stop_monitor = Arc::new(AtomicBool::new(false));
    let stop_monitor_bg = stop_monitor.clone();
    let mgr_bg = mgr.clone();
    let health_ms = config.health_interval_ms.clamp(250, 2000);
    let monitor_handle = std::thread::spawn(move || {
        while !stop_monitor_bg.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(health_ms));
            if stop_monitor_bg.load(Ordering::SeqCst) {
                break;
            }
            let in_standby = {
                if let Ok(mut guard) = mgr_bg.lock() {
                    guard.check_running_health();
                    guard.is_standby()
                } else {
                    false
                }
            };
            if in_standby
                && !stop_monitor_bg.load(Ordering::SeqCst)
                && probe_device_ready_for_reconnect()
                && !stop_monitor_bg.load(Ordering::SeqCst)
                && let Ok(mut guard) = mgr_bg.lock()
            {
                guard.resume_from_standby();
            }
        }
    });

    let any_key_pressed = loop {
        if shutdown_flag.load(Ordering::SeqCst) {
            break false;
        }
        match event::poll(Duration::from_millis(150)) {
            Ok(true) => match event::read() {
                Ok(Event::Key(k)) if k.kind == KeyEventKind::Press => break true,
                Ok(Event::Resize(_, _)) => {
                    render_dashboard_with_state(&device, &config, &last_state);
                }
                Ok(_) => {}
                Err(_) => break false,
            },
            Ok(false) => {}
            Err(_) => break false,
        }
        if let Ok(guard) = mgr.try_lock()
            && *guard.state() != last_state
        {
            last_state = guard.state().clone();
            render_dashboard_with_state(&device, &config, &last_state);
        }
    };

    stop_monitor.store(true, Ordering::SeqCst);
    drop(_terminal_guard);
    println!();

    if any_key_pressed {
        println!("\nKey pressed: Stopping stream and detaching virtual device...");
    } else {
        println!("\nTermination signal received: Stopping stream and detaching virtual device...");
    }

    if let Ok(mut guard) = mgr.lock() {
        let _ = guard.stop();
    }
    let _ = monitor_handle.join();
    println!(
        "Virtual webcam {} detached cleanly. Done.\n",
        config.video_device_path()
    );

    Ok(())
}
