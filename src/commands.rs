use anyhow::Result;

use crate::adb;
use crate::cli::{Cli, Commands};
use crate::config::{UserStateConfig, build_info};
use crate::v4l2;

pub use crate::config::build_runtime_config;
pub use crate::observability::init_logging;

/// Handle one-shot CLI commands/actions. Returns `Ok(true)` if handled and process should exit.
pub fn handle_one_shot(cli: &Cli, user_cfg: &UserStateConfig) -> Result<bool> {
    if let Some(ref cmd) = cli.command {
        match cmd {
            Commands::Version { json } => {
                let info = build_info();
                if *json || cli.json {
                    println!("{}", serde_json::to_string_pretty(&info)?);
                } else {
                    println!("phonecam {}", info.short_label());
                    println!("Release: {}", info.release_url);
                }
                return Ok(true);
            }
            Commands::Doctor { json } => {
                let video_nr = cli.video_nr.unwrap_or(user_cfg.video_nr);
                let report = crate::doctor::run_doctor(video_nr);
                if *json || cli.json {
                    println!("{}", serde_json::to_string_pretty(&report)?);
                } else {
                    print!("{}", report.render_human());
                }
                if !report.ok {
                    std::process::exit(1);
                }
                return Ok(true);
            }
            Commands::Install { user, dry_run } => {
                crate::installer::Installer::install_with_options(!*user, *dry_run)?;
                return Ok(true);
            }
            Commands::Uninstall { user, dry_run } => {
                crate::installer::Installer::uninstall_with_options(!*user, *dry_run)?;
                return Ok(true);
            }
        }
    }

    let default_tcpip_port = cli.adb_tcpip_port.unwrap_or(user_cfg.adb_tcpip_port);
    let effective_video_nr = cli.video_nr.unwrap_or(user_cfg.video_nr);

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
                return Ok(true);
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
                return Ok(true);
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

    if cli.status {
        run_status(effective_video_nr, cli.json)?;
        return Ok(true);
    }

    if cli.list_cameras {
        run_list_cameras(cli.json)?;
        return Ok(true);
    }

    if cli.detach {
        if !cli.json {
            println!("Detaching virtual webcam and terminating active streams...");
        }
        match v4l2::detach_loopback_device(effective_video_nr) {
            Ok(()) => {
                if cli.json {
                    println!(
                        "{}",
                        serde_json::json!({
                            "success": true,
                            "video_nr": effective_video_nr,
                            "video_device": format!("/dev/video{}", effective_video_nr),
                        })
                    );
                } else {
                    println!("✓ Done.");
                }
                return Ok(true);
            }
            Err(e) => {
                if cli.json {
                    println!(
                        "{}",
                        serde_json::json!({
                            "success": false,
                            "video_nr": effective_video_nr,
                            "error": e.to_string(),
                        })
                    );
                } else {
                    eprintln!("❌ Failed to detach virtual webcam: {}", e);
                }
                std::process::exit(1);
            }
        }
    }

    Ok(false)
}

fn run_status(video_nr: u32, json: bool) -> Result<()> {
    let v4l2_present = v4l2::is_device_present(video_nr);
    if json {
        match adb::detect_device() {
            Ok(dev) => {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "device": dev,
                        "video_nr": video_nr,
                        "video_device": format!("/dev/video{}", video_nr),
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
                        "video_nr": video_nr,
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
        video_nr,
        if v4l2_present {
            "Present"
        } else {
            "Not created"
        }
    );
    if detect_res.is_err() {
        std::process::exit(1);
    }
    Ok(())
}

fn run_list_cameras(json: bool) -> Result<()> {
    if !json {
        println!("Querying phone cameras via scrcpy...");
    }
    match adb::list_cameras(None) {
        Ok(cams) => {
            if json {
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
            Ok(())
        }
        Err(e) => {
            if json {
                println!("{}", serde_json::json!({ "error": e.to_string() }));
            } else {
                eprintln!("Error querying cameras: {}", e);
            }
            std::process::exit(1);
        }
    }
}
