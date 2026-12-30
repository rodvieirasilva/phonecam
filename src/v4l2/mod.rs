mod probe;
mod wireplumber;

use anyhow::Result;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use tracing::{info, warn};

use crate::config::{
    DEFAULT_CARD_LABEL, DEFAULT_V4L2_MAX_BUFFERS, DEFAULT_VIDEO_NR, validate_card_label,
};
use crate::installer::V4L2_HELPER_PATH;
use crate::util::{is_sudo_auth_refusal, run_elevated, run_elevated_non_interactive};

pub use probe::{
    format_modprobe_error_hint, is_capture_ready, is_device_present, is_module_loaded,
    resolve_system_tool, wait_for_capture_ready,
};
pub use wireplumber::{
    parse_wpctl_video_source_id, set_as_default_camera, set_as_default_camera_by_label,
};

const MODPROBE_CANDIDATES: &[&str] = &["/usr/sbin/modprobe", "/sbin/modprobe", "/usr/bin/modprobe"];
const RMMOD_CANDIDATES: &[&str] = &["/usr/sbin/rmmod", "/sbin/rmmod", "/usr/bin/rmmod"];
const CHMOD_CANDIDATES: &[&str] = &["/usr/bin/chmod", "/bin/chmod"];

fn has_v4l2_helper() -> bool {
    Path::new(V4L2_HELPER_PATH).exists()
}

fn is_default_device(video_nr: u32, card_label: &str, max_buffers: u32) -> bool {
    video_nr == DEFAULT_VIDEO_NR
        && card_label == DEFAULT_CARD_LABEL
        && max_buffers == DEFAULT_V4L2_MAX_BUFFERS
}

fn elevate_chmod_device(video_nr: u32, dev_path: &str) -> Result<String> {
    if video_nr == DEFAULT_VIDEO_NR && has_v4l2_helper() {
        return run_elevated(V4L2_HELPER_PATH, &["chmod"]);
    }
    let chmod_bin = resolve_system_tool(CHMOD_CANDIDATES, "chmod");
    run_elevated(&chmod_bin, &["666", dev_path])
}

fn elevate_unload_module_non_interactive() -> Result<String> {
    if has_v4l2_helper() {
        return run_elevated_non_interactive(V4L2_HELPER_PATH, &["unload"]);
    }
    let rmmod_bin = resolve_system_tool(RMMOD_CANDIDATES, "rmmod");
    run_elevated_non_interactive(&rmmod_bin, &["v4l2loopback"])
}

fn ensure_device_writable(video_nr: u32, dev_path: &str, dev_buf: &Path) -> Result<()> {
    if fs::OpenOptions::new().write(true).open(dev_buf).is_ok() {
        return Ok(());
    }
    let chmod_res = elevate_chmod_device(video_nr, dev_path);
    if fs::OpenOptions::new().write(true).open(dev_buf).is_ok() {
        return Ok(());
    }
    match chmod_res {
        Err(e) => anyhow::bail!(
            "Virtual device {} is not writable and chmod failed: {}",
            dev_path,
            e
        ),
        Ok(_) => anyhow::bail!(
            "Virtual device {} is still not writable after chmod 666",
            dev_path
        ),
    }
}

/// Ensure that v4l2loopback is loaded and the video device is ready.
pub fn setup_loopback_device(video_nr: u32, card_label: &str) -> Result<PathBuf> {
    setup_loopback_device_with_buffers(video_nr, card_label, DEFAULT_V4L2_MAX_BUFFERS)
}

/// Ensure v4l2loopback is loaded with a configurable `max_buffers` value.
pub fn setup_loopback_device_with_buffers(
    video_nr: u32,
    card_label: &str,
    max_buffers: u32,
) -> Result<PathBuf> {
    if video_nr > 128 {
        anyhow::bail!("Invalid video_nr '{}': must be between 0 and 128", video_nr);
    }
    validate_card_label(card_label)?;
    if max_buffers == 0 || max_buffers > 32 {
        anyhow::bail!(
            "Invalid max_buffers '{}': must be between 1 and 32",
            max_buffers
        );
    }

    let dev_path = format!("/dev/video{}", video_nr);
    let dev_buf = PathBuf::from(&dev_path);

    if is_device_present(video_nr) {
        info!("Virtual video device {} already exists", dev_path);
        ensure_device_writable(video_nr, &dev_path, &dev_buf)?;
        set_as_default_camera_by_label(card_label);
        return Ok(dev_buf);
    }

    if is_module_loaded() {
        info!(
            "v4l2loopback is loaded without {}, reloading cleanly...",
            dev_path
        );
        let _ = elevate_unload_module_non_interactive();
    }

    info!(
        "Loading v4l2loopback kernel module for device {} ('{}')...",
        dev_path, card_label
    );

    let output = if is_default_device(video_nr, card_label, max_buffers) && has_v4l2_helper() {
        run_elevated(V4L2_HELPER_PATH, &["load"])
    } else {
        let nr_arg = format!("video_nr={}", video_nr);
        let label_arg = format!("card_label={}", card_label);
        let buffers_arg = format!("max_buffers={}", max_buffers);
        let modprobe_bin = resolve_system_tool(MODPROBE_CANDIDATES, "modprobe");
        run_elevated(
            &modprobe_bin,
            &[
                "v4l2loopback",
                "devices=1",
                &nr_arg,
                &label_arg,
                "exclusive_caps=1",
                &buffers_arg,
            ],
        )
    }
    .map_err(|e| {
        anyhow::anyhow!(
            "Failed to modprobe v4l2loopback: {}",
            format_modprobe_error_hint(&e.to_string())
        )
    })?;

    info!("Module loaded: {}", output.trim());

    for _ in 0..20 {
        if dev_buf.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }

    if !dev_buf.exists() {
        anyhow::bail!("Virtual device {} was not created after modprobe", dev_path);
    }

    ensure_device_writable(video_nr, &dev_path, &dev_buf)?;
    set_as_default_camera_by_label(card_label);

    info!("Virtual device {} initialized successfully", dev_path);
    Ok(dev_buf)
}

fn active_device_holders(dev_path: &str) -> Option<String> {
    Command::new("fuser")
        .arg(dev_path)
        .output()
        .ok()
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Safely unload the v4l2loopback module and detach the virtual device.
/// Never kills unrelated consumer applications (OBS, Discord, browsers) holding `/dev/video*`.
pub fn detach_loopback_device(video_nr: u32) -> Result<()> {
    let dev_path = format!("/dev/video{}", video_nr);
    info!("Detaching virtual video device {}...", dev_path);

    if !is_module_loaded() && !is_device_present(video_nr) {
        info!("Device {} already detached", dev_path);
        return Ok(());
    }

    let patterns = [
        format!("scrcpy.*--v4l2-sink={dev_path}($|[[:space:]])"),
        format!("ffmpeg.*(negate|color=c=black).*{dev_path}($|[[:space:]])"),
        format!("mpv.*PhoneCam Preview.*{dev_path}($|[[:space:]])"),
        format!("ffplay.*PhoneCam Preview.*{dev_path}($|[[:space:]])"),
    ];
    for pat in &patterns {
        let _ = Command::new("pkill").args(["-f", pat]).output();
    }

    // Give signalled PhoneCam processes a brief window to release /dev/videoN before rmmod
    for _ in 0..10 {
        if active_device_holders(&dev_path).is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }

    let holders = active_device_holders(&dev_path);
    if let Some(ref pids) = holders {
        warn!(
            "External consumer PIDs still holding {} ({}); skipping forceful kill",
            dev_path, pids
        );
    }

    // Strictly non-interactive unload so Stop/window-close/TUI-exit NEVER trigger a Polkit/sudo prompt
    match elevate_unload_module_non_interactive() {
        Ok(_) => {
            info!("Successfully unloaded v4l2loopback kernel module");
            Ok(())
        }
        Err(e) => {
            let err_str = e.to_string();
            if holders.is_some() || !is_module_loaded() || is_sudo_auth_refusal(&err_str) {
                info!(
                    "Stream stopped cleanly; skipping v4l2loopback module unload ({})",
                    err_str
                );
                Ok(())
            } else {
                warn!("rmmod v4l2loopback returned: {}", err_str);
                Ok(())
            }
        }
    }
}
