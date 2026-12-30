use serde::{Deserialize, Serialize};
use std::fmt;
use tracing::warn;

use super::{DeviceStatus, detect_device};

pub const MIN_ANDROID_CAMERA_VERSION: u32 = 12;
pub const UNSUPPORTED_ANDROID_HEADLINE: &str = "This phone can’t stream its camera with PhoneCam.";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum AndroidCameraSupport {
    Supported { detected_version: u32 },
    Unsupported { detected_version: Option<u32> },
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsupportedAndroidError {
    pub detected_version: Option<u32>,
}

impl fmt::Display for UnsupportedAndroidError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&format_unsupported_android_message(self.detected_version))
    }
}

impl std::error::Error for UnsupportedAndroidError {}

/// Parse the leading Android major version number from `ro.build.version.release`
/// or a `(Android N)` tag. Returns `None` if the version cannot be determined reliably.
pub fn parse_android_major_version(raw: &str) -> Option<u32> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let stripped = trimmed
        .strip_prefix("Android ")
        .or_else(|| trimmed.strip_prefix("android "))
        .unwrap_or(trimmed)
        .trim();
    let digits: String = stripped
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    if digits.is_empty() {
        return None;
    }
    let rest = &stripped[digits.len()..];
    // Reject tokens that look like identifiers/serials rather than version strings
    if let Some(first) = rest.chars().next()
        && !matches!(first, '.' | '-' | '_' | ' ' | 'L' | 'l' | ')')
    {
        return None;
    }
    digits.parse::<u32>().ok().filter(|&v| v > 0)
}

/// Evaluate whether a phone's `android_version` string supports scrcpy camera mirroring (Android 12+).
pub fn evaluate_android_camera_support(android_version: &str) -> AndroidCameraSupport {
    match parse_android_major_version(android_version) {
        Some(v) if v < MIN_ANDROID_CAMERA_VERSION => AndroidCameraSupport::Unsupported {
            detected_version: Some(v),
        },
        Some(v) => AndroidCameraSupport::Supported {
            detected_version: v,
        },
        None => AndroidCameraSupport::Unknown,
    }
}

/// Detect scrcpy's explicit Android < 12 camera mirroring rejection in stderr/log output.
/// Returns `Some(Some(11))` when a specific Android version was also reported in
/// `[server] INFO: Device: ... (Android 11)`, `Some(None)` if unsupported without a reliable
/// version number, or `None` for any unrelated error.
pub fn parse_scrcpy_unsupported_android(output: &str) -> Option<Option<u32>> {
    let lower = output.to_ascii_lowercase();
    if !lower.contains("camera mirroring is not supported before android 12") {
        return None;
    }

    let mut detected = None;
    for line in output.lines() {
        let line_lower = line.to_ascii_lowercase();
        if let Some(idx) = line_lower.find("(android ") {
            let after = &line[idx + 1..];
            let inside = after.split(')').next().unwrap_or("");
            if let Some(v) = parse_android_major_version(inside) {
                detected = Some(v);
                break;
            }
        }
    }

    Some(detected)
}

/// Format the headline and body for the user-facing unsupported Android compatibility notice.
pub fn format_unsupported_android_parts(detected_version: Option<u32>) -> (&'static str, String) {
    let detail = match detected_version {
        Some(ver) => format!(
            "Camera streaming requires Android {MIN_ANDROID_CAMERA_VERSION} or later; this phone is running Android {ver}. Upgrade the phone’s Android version if an update is available, or connect a phone running Android {MIN_ANDROID_CAMERA_VERSION} or later. Your webcam setup on this computer is OK."
        ),
        None => format!(
            "Camera streaming requires Android {MIN_ANDROID_CAMERA_VERSION} or later, and this phone’s Android version isn’t supported. Upgrade the phone’s Android version if an update is available, or connect a phone running Android {MIN_ANDROID_CAMERA_VERSION} or later. Your webcam setup on this computer is OK."
        ),
    };
    (UNSUPPORTED_ANDROID_HEADLINE, detail)
}

/// Format the single-string friendly message for unsupported Android versions.
pub fn format_unsupported_android_message(detected_version: Option<u32>) -> String {
    let (headline, body) = format_unsupported_android_parts(detected_version);
    format!("{headline} {body}")
}

/// Check whether the currently connected ADB device is confirmed to run an Android version
/// below 12 (unsupported for scrcpy camera mirroring). Returns `None` when no device is
/// connected, the version cannot be determined reliably, or the device runs Android 12+.
pub fn check_connected_device_camera_support() -> Option<UnsupportedAndroidError> {
    let Ok(dev) = detect_device() else {
        return None;
    };
    if dev.status != DeviceStatus::Connected {
        return None;
    }
    match evaluate_android_camera_support(&dev.android_version) {
        AndroidCameraSupport::Unsupported { detected_version } => {
            warn!(
                "Connected device {} {} ({}) reports Android '{}' (< {}); camera mirroring is unsupported",
                dev.brand, dev.model, dev.serial, dev.android_version, MIN_ANDROID_CAMERA_VERSION
            );
            Some(UnsupportedAndroidError { detected_version })
        }
        AndroidCameraSupport::Supported { .. } | AndroidCameraSupport::Unknown => None,
    }
}
