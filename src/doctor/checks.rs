use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use super::{CheckStatus, DoctorCheck};
use crate::adb::{MIN_SCRCPY_MAJOR, parse_scrcpy_version};
use crate::installer::V4L2_HELPER_PATH;
use crate::util::run_command_with_timeout;
use crate::v4l2::{is_device_present, is_module_loaded, resolve_system_tool};

const PROBE_TIMEOUT: Duration = Duration::from_secs(4);
const MODINFO_CANDIDATES: &[&str] = &["/usr/sbin/modinfo", "/sbin/modinfo", "/usr/bin/modinfo"];

pub(crate) fn check_binary(name: &str, required: bool, missing_hint: &str) -> DoctorCheck {
    match which::which(name) {
        Ok(path) => DoctorCheck::new(
            name,
            required,
            CheckStatus::Pass,
            path.display().to_string(),
            None,
        ),
        Err(_) => {
            let status = if required {
                CheckStatus::Fail
            } else {
                CheckStatus::Warn
            };
            DoctorCheck::new(
                name,
                required,
                status,
                format!("{name} not found in PATH"),
                Some(missing_hint),
            )
        }
    }
}

pub(crate) fn check_scrcpy() -> DoctorCheck {
    let Ok(path) = which::which("scrcpy") else {
        return DoctorCheck::new(
            "scrcpy",
            true,
            CheckStatus::Fail,
            "scrcpy not found in PATH",
            Some("Install scrcpy >= 3.0 (on Ubuntu 24.04 run ./scripts/install-ubuntu-deps.sh)"),
        );
    };

    let mut cmd = Command::new(&path);
    cmd.arg("--version");
    match run_command_with_timeout(&mut cmd, PROBE_TIMEOUT) {
        Ok(output) => {
            let combined = format!(
                "{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            match parse_scrcpy_version(&combined) {
                Some((maj, min, patch)) if maj >= MIN_SCRCPY_MAJOR => DoctorCheck::new(
                    "scrcpy",
                    true,
                    CheckStatus::Pass,
                    format!("{} (v{}.{}.{})", path.display(), maj, min, patch),
                    None,
                ),
                Some((maj, min, patch)) => DoctorCheck::new(
                    "scrcpy",
                    true,
                    CheckStatus::Fail,
                    format!(
                        "{} (v{}.{}.{} is below required >= 3.0)",
                        path.display(),
                        maj,
                        min,
                        patch
                    ),
                    Some(
                        "Ubuntu 24.04 apt ships scrcpy 1.25. Run ./scripts/install-ubuntu-deps.sh or install scrcpy 3.x from https://github.com/Genymobile/scrcpy",
                    ),
                ),
                None => DoctorCheck::new(
                    "scrcpy",
                    true,
                    CheckStatus::Warn,
                    format!("{} (version could not be parsed)", path.display()),
                    Some("Verify `scrcpy --version` reports >= 3.0"),
                ),
            }
        }
        Err(e) => DoctorCheck::new(
            "scrcpy",
            true,
            CheckStatus::Fail,
            format!("Failed to run '{} --version': {}", path.display(), e),
            Some("Ensure scrcpy >= 3.0 is installed and executable"),
        ),
    }
}

pub(crate) fn check_v4l2(video_nr: u32) -> DoctorCheck {
    let dev_path = format!("/dev/video{}", video_nr);
    let loaded = is_module_loaded();

    if is_device_present(video_nr) {
        if fs::OpenOptions::new().write(true).open(&dev_path).is_ok() {
            let note = if loaded {
                "module loaded"
            } else {
                "device node active"
            };
            return DoctorCheck::new(
                "v4l2loopback",
                true,
                CheckStatus::Pass,
                format!("{dev_path} present and writable ({note})"),
                None,
            );
        }
        let hint = format!(
            "Run 'sudo phonecam install' or add your user to the video group (chmod 666 {dev_path})"
        );
        return DoctorCheck::new(
            "v4l2loopback",
            true,
            CheckStatus::Fail,
            format!("{dev_path} exists but is not writable by current user"),
            Some(&hint),
        );
    }

    let modinfo_bin = resolve_system_tool(MODINFO_CANDIDATES, "modinfo");
    let module_installed = Command::new(&modinfo_bin)
        .arg("v4l2loopback")
        .output()
        .is_ok_and(|o| o.status.success());

    if loaded || module_installed {
        let hint =
            format!("To pre-create manually: sudo modprobe v4l2loopback video_nr={video_nr}");
        DoctorCheck::new(
            "v4l2loopback",
            true,
            CheckStatus::Warn,
            format!("v4l2loopback module available, {dev_path} will be created on stream start"),
            Some(&hint),
        )
    } else {
        DoctorCheck::new(
            "v4l2loopback",
            true,
            CheckStatus::Fail,
            format!("v4l2loopback kernel module not found and {dev_path} is absent"),
            Some(
                "Install v4l2loopback-dkms and matching kernel headers (linux-headers-$(uname -r))",
            ),
        )
    }
}

pub(crate) fn check_v4l2_helper() -> DoctorCheck {
    if Path::new(V4L2_HELPER_PATH).is_file() {
        DoctorCheck::new(
            "v4l2_helper",
            false,
            CheckStatus::Pass,
            format!("{V4L2_HELPER_PATH} installed"),
            None,
        )
    } else {
        DoctorCheck::new(
            "v4l2_helper",
            false,
            CheckStatus::Warn,
            format!("{V4L2_HELPER_PATH} not installed"),
            Some("Run 'sudo phonecam install' for zero-password v4l2loopback load/unload"),
        )
    }
}

pub(crate) fn check_passwordless_v4l2() -> DoctorCheck {
    if !Path::new(V4L2_HELPER_PATH).is_file() {
        return DoctorCheck::new(
            "passwordless_v4l2",
            false,
            CheckStatus::Warn,
            "Helper not installed",
            Some("Install PhoneCam .deb or run 'sudo phonecam install'"),
        );
    }
    let mut cmd = Command::new("sudo");
    cmd.args(["-n", "-l", V4L2_HELPER_PATH]);
    match run_command_with_timeout(&mut cmd, PROBE_TIMEOUT) {
        Ok(out) if out.status.success() => DoctorCheck::new(
            "passwordless_v4l2",
            false,
            CheckStatus::Pass,
            "NOPASSWD sudoers rule active for current user",
            None,
        ),
        _ => DoctorCheck::new(
            "passwordless_v4l2",
            false,
            CheckStatus::Warn,
            "No passwordless sudoers rule for current user (Stop stays non-interactive)",
            Some(
                "Add your user to the 'video' group (`sudo usermod -aG video $USER`) or run `sudo phonecam install`",
            ),
        ),
    }
}

pub(crate) fn check_preview_player() -> DoctorCheck {
    for bin in ["mpv", "ffplay"] {
        if let Ok(path) = which::which(bin) {
            return DoctorCheck::new(
                "preview_player",
                false,
                CheckStatus::Pass,
                format!("{bin} ({})", path.display()),
                None,
            );
        }
    }
    DoctorCheck::new(
        "preview_player",
        false,
        CheckStatus::Warn,
        "Neither mpv nor ffplay found in PATH",
        Some("Install mpv or ffmpeg for the local preview window"),
    )
}

pub(crate) fn check_secure_boot() -> DoctorCheck {
    let Ok(mokutil) = which::which("mokutil") else {
        return DoctorCheck::new(
            "secure_boot",
            false,
            CheckStatus::Pass,
            "mokutil not installed (Secure Boot state not checked)",
            None,
        );
    };

    let mut cmd = Command::new(mokutil);
    cmd.arg("--sb-state");
    match run_command_with_timeout(&mut cmd, PROBE_TIMEOUT) {
        Ok(output) => {
            let text = format!(
                "{} {}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            )
            .trim()
            .to_string();
            if text.to_ascii_lowercase().contains("secureboot enabled") {
                DoctorCheck::new(
                    "secure_boot",
                    false,
                    CheckStatus::Warn,
                    "UEFI Secure Boot is enabled",
                    Some(
                        "Unsigned v4l2loopback DKMS modules may fail with 'Key was rejected by service'. Enroll a MOK key (sudo update-secureboot-policy --enroll-key) or disable Secure Boot.",
                    ),
                )
            } else {
                let detail = if text.is_empty() {
                    "Secure Boot disabled or unsupported".to_string()
                } else {
                    text
                };
                DoctorCheck::new("secure_boot", false, CheckStatus::Pass, detail, None)
            }
        }
        Err(_) => DoctorCheck::new(
            "secure_boot",
            false,
            CheckStatus::Pass,
            "Secure Boot state unavailable",
            None,
        ),
    }
}
