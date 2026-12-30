mod checks;
mod phone;

use serde::{Deserialize, Serialize};
use std::fs;

use checks::{
    check_binary, check_passwordless_v4l2, check_preview_player, check_scrcpy, check_secure_boot,
    check_v4l2, check_v4l2_helper,
};
use phone::check_connected_phone;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckStatus {
    Pass,
    Warn,
    Fail,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoctorCheck {
    pub name: String,
    pub required: bool,
    pub status: CheckStatus,
    pub detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

impl DoctorCheck {
    pub(crate) fn new(
        name: &str,
        required: bool,
        status: CheckStatus,
        detail: impl Into<String>,
        hint: Option<&str>,
    ) -> Self {
        Self {
            name: name.to_string(),
            required,
            status,
            detail: detail.into(),
            hint: hint.map(str::to_string),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoctorReport {
    pub os: String,
    pub video_device: String,
    pub ok: bool,
    pub checks: Vec<DoctorCheck>,
}

impl DoctorReport {
    pub fn from_checks(os: String, video_device: String, checks: Vec<DoctorCheck>) -> Self {
        let ok = checks
            .iter()
            .all(|c| !c.required || c.status != CheckStatus::Fail);
        Self {
            os,
            video_device,
            ok,
            checks,
        }
    }

    pub fn render_human(&self) -> String {
        let mut out = format!(
            "PhoneCam Doctor — {}\nTarget virtual device: {}\n\n",
            self.os, self.video_device
        );
        for check in &self.checks {
            let tag = match check.status {
                CheckStatus::Pass => "PASS",
                CheckStatus::Warn => "WARN",
                CheckStatus::Fail => "FAIL",
            };
            let opt = if check.required { "" } else { " (optional)" };
            out.push_str(&format!(
                "  [{tag}] {}{}: {}\n",
                check.name, opt, check.detail
            ));
            if let Some(ref hint) = check.hint {
                out.push_str(&format!("         hint: {}\n", hint));
            }
        }
        out.push_str(if self.ok {
            "\nResult: OK (all required PC-side checks passed; camera streaming also requires a phone running Android 12 or later)\n"
        } else {
            "\nResult: FAILED (one or more required checks failed)\n"
        });
        out
    }
}

/// Extract `PRETTY_NAME` from `/etc/os-release` content.
pub fn parse_os_release_pretty_name(content: &str) -> Option<String> {
    content.lines().find_map(|line| {
        let val = line.trim().strip_prefix("PRETTY_NAME=")?;
        let cleaned = val.trim().trim_matches(['"', '\'']);
        (!cleaned.is_empty()).then(|| cleaned.to_string())
    })
}

fn detect_os_name() -> String {
    fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|c| parse_os_release_pretty_name(&c))
        .unwrap_or_else(|| format!("Linux ({})", std::env::consts::ARCH))
}

/// Run system diagnostics for PhoneCam dependencies, kernel module, and desktop tooling.
pub fn run_doctor(video_nr: u32) -> DoctorReport {
    let os = detect_os_name();
    let video_device = format!("/dev/video{}", video_nr);
    let checks = vec![
        DoctorCheck::new("os", false, CheckStatus::Pass, os.clone(), None),
        check_binary(
            "adb",
            true,
            "Install android-tools (Arch) or adb (Ubuntu: sudo apt install adb)",
        ),
        check_scrcpy(),
        check_binary(
            "ffmpeg",
            true,
            "Install ffmpeg (sudo apt install ffmpeg / sudo pacman -S ffmpeg)",
        ),
        check_v4l2(video_nr),
        check_v4l2_helper(),
        check_passwordless_v4l2(),
        check_binary(
            "wpctl",
            false,
            "Optional WirePlumber tool for automatic default camera routing",
        ),
        check_preview_player(),
        check_secure_boot(),
        check_connected_phone(),
    ];

    DoctorReport::from_checks(os, video_device, checks)
}
