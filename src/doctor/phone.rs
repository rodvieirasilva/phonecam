use super::{CheckStatus, DoctorCheck};
use crate::adb::{
    AndroidCameraSupport, DeviceStatus, MIN_ANDROID_CAMERA_VERSION, detect_device,
    evaluate_android_camera_support, format_unsupported_android_message,
};

pub(crate) fn check_connected_phone() -> DoctorCheck {
    match detect_device() {
        Ok(dev) => match dev.status {
            DeviceStatus::Connected => {
                let label = format!("{} {}", dev.brand, dev.model).trim().to_string();
                match evaluate_android_camera_support(&dev.android_version) {
                    AndroidCameraSupport::Supported { detected_version } => DoctorCheck::new(
                        "phone",
                        false,
                        CheckStatus::Pass,
                        format!(
                            "{label} (Android {detected_version} — camera mirroring supported)"
                        ),
                        None,
                    ),
                    AndroidCameraSupport::Unsupported { detected_version } => {
                        let ver_text = detected_version
                            .map(|v| format!("Android {v}"))
                            .unwrap_or_else(|| "unsupported Android version".to_string());
                        let hint = format_unsupported_android_message(detected_version);
                        DoctorCheck::new(
                            "phone",
                            false,
                            CheckStatus::Warn,
                            format!(
                                "{label} ({ver_text} — camera mirroring requires Android {MIN_ANDROID_CAMERA_VERSION}+)"
                            ),
                            Some(&hint),
                        )
                    }
                    AndroidCameraSupport::Unknown => DoctorCheck::new(
                        "phone",
                        false,
                        CheckStatus::Warn,
                        format!(
                            "{label} (Android version unknown — camera mirroring requires Android {MIN_ANDROID_CAMERA_VERSION}+)"
                        ),
                        Some(
                            "Verify the phone runs Android 12 or later in Settings > About phone.",
                        ),
                    ),
                }
            }
            DeviceStatus::Unauthorized => DoctorCheck::new(
                "phone",
                false,
                CheckStatus::Warn,
                format!(
                    "Phone {} detected but unauthorized (Android version not verified)",
                    dev.serial
                ),
                Some(
                    "Unlock the phone and tap 'Allow' for USB debugging (Android 12+ required for camera streaming).",
                ),
            ),
            DeviceStatus::Offline => DoctorCheck::new(
                "phone",
                false,
                CheckStatus::Warn,
                format!(
                    "Phone {} is offline (Android version not verified)",
                    dev.serial
                ),
                Some(
                    "Reconnect the USB cable or run 'adb reconnect' (Android 12+ required for camera streaming).",
                ),
            ),
            DeviceStatus::NotFound => DoctorCheck::new(
                "phone",
                false,
                CheckStatus::Warn,
                "No phone connected via ADB (PC-side checks only)",
                Some(
                    "Connect a smartphone running Android 12 or later with USB Debugging enabled.",
                ),
            ),
        },
        Err(_) => DoctorCheck::new(
            "phone",
            false,
            CheckStatus::Warn,
            "Could not query connected phone via ADB (PC-side checks only)",
            Some("Connect a smartphone running Android 12 or later once adb is installed."),
        ),
    }
}
