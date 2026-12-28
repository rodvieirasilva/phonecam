pub mod render;

use anyhow::{Context, Result};
use crossterm::{
    cursor,
    event::{self, Event},
    execute,
    style::ResetColor,
    terminal,
};
use std::io::stdout;
use std::time::Duration;

use crate::adb::{DeviceStatus, detect_device};
use crate::config::AppConfig;
use crate::pipeline::StreamManager;
pub use render::{
    format_dashboard, format_dashboard_with_state, render_dashboard, render_dashboard_with_state,
};

struct RawModeGuard;

impl Drop for RawModeGuard {
    fn drop(&mut self) {
        let _ = terminal::disable_raw_mode();
        let mut out = stdout();
        let _ = execute!(out, cursor::Show, ResetColor);
    }
}

pub fn run_tui(config: AppConfig) -> Result<()> {
    println!("\nScanning for connected smartphone via ADB...");

    let device = loop {
        match detect_device() {
            Ok(dev) => match dev.status {
                DeviceStatus::Connected => break dev,
                DeviceStatus::Unauthorized => {
                    eprintln!("\n[WARN] Device unauthorized: {}", dev.serial);
                    eprintln!(
                        "   Please check your phone's screen and tap: 'Allow USB debugging'."
                    );
                    eprintln!("   Retrying in 2 seconds...");
                    std::thread::sleep(Duration::from_secs(2));
                }
                DeviceStatus::NotFound => {
                    eprintln!("\n[INFO] No device detected");
                    eprintln!("   1. Connect your phone using a USB-C data cable.");
                    eprintln!("   2. Enable USB Debugging in Settings > Developer Options.");
                    eprintln!("   Retrying in 3 seconds (Press Ctrl+C to cancel)...");
                    std::thread::sleep(Duration::from_secs(3));
                }
                DeviceStatus::Offline => {
                    eprintln!("\n[WARN] Device offline: {}", dev.serial);
                    eprintln!("   Reconnecting ADB server...");
                    let _ = std::process::Command::new("adb")
                        .args(["reconnect"])
                        .output();
                    std::thread::sleep(Duration::from_secs(2));
                }
            },
            Err(e) => {
                eprintln!("\n[ERROR] ADB Error: {}", e);
                std::thread::sleep(Duration::from_secs(3));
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

    let mut mgr = StreamManager::new(config.clone());

    println!(
        "Starting virtual webcam stream to {}...",
        config.video_device_path()
    );
    if let Err(e) = mgr.start(config.clone()) {
        eprintln!("\n[ERROR] Failed to start camera stream: {}", e);
        return Err(e);
    }

    let mut last_state = mgr.state().clone();
    render_dashboard_with_state(&device, &config, &last_state);

    terminal::enable_raw_mode().context("Failed to enable raw terminal mode")?;
    let _terminal_guard = RawModeGuard;

    let poll_ms = config.health_interval_ms.clamp(200, 2000);
    let any_key_pressed = loop {
        if event::poll(Duration::from_millis(poll_ms))? {
            match event::read()? {
                Event::Key(_) => break true,
                Event::Resize(_, _) => {
                    render_dashboard_with_state(&device, &config, mgr.state());
                }
                _ => {}
            }
        }

        let _ = mgr.check_and_recover();
        if *mgr.state() != last_state {
            last_state = mgr.state().clone();
            render_dashboard_with_state(&device, &config, &last_state);
        }
    };

    drop(_terminal_guard);
    println!();

    if any_key_pressed {
        println!("\nKey pressed: Stopping stream and detaching virtual device...");
    } else {
        println!("\nStream process terminated.");
    }

    let _ = mgr.stop();
    println!(
        "Virtual webcam {} detached cleanly. Done.\n",
        config.video_device_path()
    );

    Ok(())
}
