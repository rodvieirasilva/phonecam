pub mod compat;
pub mod parse;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::process::Command;
use std::time::Duration;

use tracing::warn;

use crate::config::validate_wifi_address;
use crate::util::run_command_with_timeout;
pub use compat::{
    AndroidCameraSupport, MIN_ANDROID_CAMERA_VERSION, UNSUPPORTED_ANDROID_HEADLINE,
    UnsupportedAndroidError, check_connected_device_camera_support,
    evaluate_android_camera_support, format_unsupported_android_message,
    format_unsupported_android_parts, parse_android_major_version,
    parse_scrcpy_unsupported_android,
};
pub use parse::{
    parse_adb_devices, parse_battery_info, parse_scrcpy_cameras, parse_scrcpy_version,
};

pub const MIN_SCRCPY_MAJOR: u32 = 3;
const ADB_CMD_TIMEOUT: Duration = Duration::from_secs(5);
const ADB_NET_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeviceInfo {
    pub serial: String,
    pub status: DeviceStatus,
    pub model: String,
    pub brand: String,
    pub android_version: String,
    pub battery_percent: Option<u32>,
    pub is_charging: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeviceStatus {
    Connected,
    Unauthorized,
    Offline,
    NotFound,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CameraInfo {
    pub id: u32,
    pub facing: String,
    pub resolution: String,
    pub fps_list: Vec<u32>,
    pub zoom_range: String,
}

/// Detect attached smartphone using ADB
pub fn detect_device() -> Result<DeviceInfo> {
    if which::which("adb").is_err() {
        anyhow::bail!("adb (Android Debug Bridge) is not installed. Please install android-tools.");
    }

    let mut cmd = Command::new("adb");
    cmd.args(["devices", "-l"]);
    let output = run_command_with_timeout(&mut cmd, ADB_CMD_TIMEOUT)
        .context("Failed to run 'adb devices -l'")?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    let (found_serial, status) = parse_adb_devices(&stdout);

    let serial = match found_serial {
        Some(s) => s,
        None => {
            return Ok(DeviceInfo {
                serial: String::new(),
                status: DeviceStatus::NotFound,
                model: "No device detected".to_string(),
                brand: "Unknown".to_string(),
                android_version: "Unknown".to_string(),
                battery_percent: None,
                is_charging: None,
            });
        }
    };

    if status != DeviceStatus::Connected {
        return Ok(DeviceInfo {
            serial,
            status,
            model: "Device waiting for authorization".to_string(),
            brand: "Android".to_string(),
            android_version: "Unknown".to_string(),
            battery_percent: None,
            is_charging: None,
        });
    }

    let model =
        get_prop(&serial, "ro.product.model").unwrap_or_else(|_| "Android Device".to_string());
    let brand = get_prop(&serial, "ro.product.brand").unwrap_or_else(|_| "Generic".to_string());
    let android_ver =
        get_prop(&serial, "ro.build.version.release").unwrap_or_else(|_| "Unknown".to_string());
    let (battery, charging) = get_battery(&serial);

    Ok(DeviceInfo {
        serial,
        status: DeviceStatus::Connected,
        model,
        brand,
        android_version: android_ver,
        battery_percent: battery,
        is_charging: charging,
    })
}

fn get_prop(serial: &str, prop: &str) -> Result<String> {
    let mut cmd = Command::new("adb");
    cmd.args(["-s", serial, "shell", "getprop", prop]);
    let output = run_command_with_timeout(&mut cmd, ADB_CMD_TIMEOUT)?;
    let val = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if val.is_empty() {
        anyhow::bail!("Property {} empty", prop);
    }
    Ok(val)
}

fn get_battery(serial: &str) -> (Option<u32>, Option<bool>) {
    let mut cmd = Command::new("adb");
    cmd.args(["-s", serial, "shell", "dumpsys", "battery"]);
    if let Ok(out) = run_command_with_timeout(&mut cmd, ADB_CMD_TIMEOUT) {
        let text = String::from_utf8_lossy(&out.stdout);
        parse_battery_info(&text)
    } else {
        (None, None)
    }
}

/// Verify that `scrcpy` is installed and meets the minimum version requirement (`>= 3.0`).
/// Returns `Ok(None)` if `scrcpy --version` does not emit a parseable `scrcpy X.Y` header
/// (for example, synthetic mock scripts in E2E tests).
pub fn check_scrcpy_version() -> Result<Option<(u32, u32, u32)>> {
    if which::which("scrcpy").is_err() {
        anyhow::bail!(
            "scrcpy is not installed (PhoneCam requires scrcpy >= 3.0 for camera streaming). \
             Run ./scripts/install-ubuntu-deps.sh or install scrcpy 3.x from https://github.com/Genymobile/scrcpy"
        );
    }

    let mut cmd = Command::new("scrcpy");
    cmd.arg("--version");
    let output = run_command_with_timeout(&mut cmd, ADB_CMD_TIMEOUT)
        .context("Failed to execute 'scrcpy --version'")?;
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    if let Some((maj, min, patch)) = parse_scrcpy_version(&combined) {
        if maj < MIN_SCRCPY_MAJOR {
            anyhow::bail!(
                "scrcpy {}.{}.{} is too old (PhoneCam requires scrcpy >= 3.0 for camera streaming; \
                 Ubuntu 24.04 apt ships 1.25). Run ./scripts/install-ubuntu-deps.sh or install scrcpy 3.x \
                 from https://github.com/Genymobile/scrcpy",
                maj,
                min,
                patch
            );
        }
        return Ok(Some((maj, min, patch)));
    }

    Ok(None)
}

/// Enumerate available phone cameras via scrcpy
pub fn list_cameras(serial: Option<&str>) -> Result<Vec<CameraInfo>> {
    let mut cmd = Command::new("scrcpy");
    if let Some(s) = serial {
        cmd.args(["-s", s]);
    }
    cmd.arg("--list-cameras");

    let output = run_command_with_timeout(&mut cmd, ADB_NET_TIMEOUT)
        .context("Failed to execute 'scrcpy --list-cameras'")?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let combined = format!("{}\n{}", stdout, stderr);
    let cameras = parse_scrcpy_cameras(&combined);

    if !output.status.success() && cameras.is_empty() {
        if let Some(detected_version) = parse_scrcpy_unsupported_android(&combined) {
            warn!(
                "scrcpy --list-cameras rejected device due to unsupported Android version:\n{}",
                combined.trim()
            );
            return Err(anyhow::Error::new(UnsupportedAndroidError {
                detected_version,
            }));
        }
        anyhow::bail!(
            "scrcpy --list-cameras failed ({}): {}",
            output.status,
            combined.trim()
        );
    }

    Ok(cameras)
}

/// Connect to Android device over Wi-Fi via ADB TCP/IP (e.g. "192.168.1.50:5555")
pub fn connect_wifi(ip_port: &str) -> Result<String> {
    let target = validate_wifi_address(ip_port)?;
    let mut cmd = Command::new("adb");
    cmd.args(["connect", &target]);
    let output = run_command_with_timeout(&mut cmd, ADB_NET_TIMEOUT)
        .context("Failed to run 'adb connect'")?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    let combined = if stderr.is_empty() {
        stdout.clone()
    } else {
        format!("{}\n{}", stdout, stderr)
    };
    let lower = combined.to_ascii_lowercase();

    let positive = lower.contains("connected to ") || lower.contains("already connected to ");
    let negative = lower.contains("unable to connect")
        || lower.contains("failed to connect")
        || lower.contains("cannot connect")
        || lower.contains("connection refused")
        || lower.contains("error:");

    if !output.status.success() || negative || !positive {
        anyhow::bail!("adb connect failed: {}", combined);
    }
    Ok(stdout)
}

/// Enable TCP/IP listening mode on currently connected USB device
pub fn enable_tcpip(port: u16) -> Result<String> {
    if port == 0 {
        anyhow::bail!("ADB TCP/IP port must be greater than 0");
    }
    let mut cmd = Command::new("adb");
    cmd.args(["tcpip", &port.to_string()]);
    let output =
        run_command_with_timeout(&mut cmd, ADB_CMD_TIMEOUT).context("Failed to run 'adb tcpip'")?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    let combined = if stderr.is_empty() {
        stdout.clone()
    } else {
        format!("{}\n{}", stdout, stderr)
    };

    if !output.status.success()
        || stdout.contains("error:")
        || stderr.contains("error:")
        || stdout.contains("no devices")
        || stderr.contains("no devices")
    {
        anyhow::bail!("adb tcpip failed: {}", combined);
    }
    Ok(stdout)
}

/// Disconnect from Android device over Wi-Fi
pub fn disconnect_wifi(ip_port: Option<&str>) -> Result<String> {
    let mut cmd = Command::new("adb");
    cmd.arg("disconnect");
    if let Some(target) = ip_port {
        let trimmed = target.trim();
        if !trimmed.is_empty() {
            let validated = validate_wifi_address(trimmed)?;
            cmd.arg(validated);
        }
    }
    let output = run_command_with_timeout(&mut cmd, ADB_CMD_TIMEOUT)
        .context("Failed to run 'adb disconnect'")?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    let combined = if stderr.is_empty() {
        stdout
    } else {
        format!("{}\n{}", stdout, stderr)
    };
    if !output.status.success() || combined.to_ascii_lowercase().contains("error:") {
        anyhow::bail!("adb disconnect failed: {}", combined);
    }
    Ok(combined)
}
