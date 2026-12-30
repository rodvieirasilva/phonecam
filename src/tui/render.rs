use crossterm::{
    cursor, execute,
    terminal::{self, Clear, ClearType},
};
use std::io::{Write, stdout};

use crate::adb::DeviceInfo;
use crate::config::AppConfig;
use crate::pipeline::StreamState;

const MIN_TUI_COLS: u16 = 68;
const MIN_TUI_ROWS: u16 = 16;

fn truncate_or_pad(s: &str, max_len: usize) -> String {
    let count = s.chars().count();
    if count > max_len {
        let keep = max_len.saturating_sub(3);
        let mut truncated: String = s.chars().take(keep).collect();
        truncated.push_str("...");
        truncated
    } else {
        format!("{:<width$}", s, width = max_len)
    }
}

fn box_line(content: &str, width: usize) -> String {
    let char_len = content.chars().count();
    let trimmed = if char_len > width {
        content.chars().take(width).collect::<String>()
    } else {
        content.to_string()
    };
    let pad = width.saturating_sub(trimmed.chars().count());
    format!("║  {}{:pad$}║", trimmed, "")
}

/// Format the dashboard into an array of lines, guaranteed to be exactly 68 chars wide.
pub fn format_dashboard(dev: &DeviceInfo, cfg: &AppConfig) -> Vec<String> {
    format_dashboard_with_state(dev, cfg, &StreamState::Running)
}

/// Format the dashboard reflecting the active `StreamState` (Running, Standby, Error).
pub fn format_dashboard_with_state(
    dev: &DeviceInfo,
    cfg: &AppConfig,
    state: &StreamState,
) -> Vec<String> {
    const CONTENT_WIDTH: usize = 64;
    let border_top = format!("╔{}╗", "═".repeat(CONTENT_WIDTH + 2));
    let border_mid = format!("╠{}╣", "═".repeat(CONTENT_WIDTH + 2));
    let border_bot = format!("╚{}╝", "═".repeat(CONTENT_WIDTH + 2));

    let version = env!("CARGO_PKG_VERSION");
    let sha = env!("PHONECAM_GIT_SHA");
    let raw_title = format!("PHONECAM VIRTUAL WEBCAM v{version} ({sha})");
    let title = if raw_title.chars().count() > CONTENT_WIDTH {
        raw_title.chars().take(CONTENT_WIDTH).collect::<String>()
    } else {
        raw_title
    };
    let title_chars = title.chars().count();
    let left_pad = CONTENT_WIDTH.saturating_sub(title_chars) / 2;
    let right_pad = CONTENT_WIDTH.saturating_sub(left_pad + title_chars);
    let centered_title = format!("{:left_pad$}{}{:right_pad$}", "", title, "");

    let dev_model = truncate_or_pad(&dev.model, 20);
    let dev_brand = truncate_or_pad(&dev.brand.to_uppercase(), 20);
    let serial = truncate_or_pad(&dev.serial, 20);
    let android = truncate_or_pad(&dev.android_version, 20);

    let bat_pct = dev.battery_percent.unwrap_or(0);
    let charging_str = if dev.is_charging.unwrap_or(false) {
        " (Charging)"
    } else {
        ""
    };
    let battery = truncate_or_pad(&format!("{bat_pct}%{charging_str}"), 20);
    let output = truncate_or_pad(&cfg.video_device_path(), 20);

    let camera = truncate_or_pad(&cfg.facing.to_uppercase(), 20);
    let res = truncate_or_pad(&cfg.resolution, 20);
    let fps = truncate_or_pad(&format!("{} FPS", cfg.fps), 20);
    let crop = truncate_or_pad(cfg.crop.as_deref().unwrap_or("None (Full)"), 20);

    let mirror_val = if cfg.flip_h { "ON" } else { "OFF" };
    let invert_val = if cfg.invert { "ON" } else { "OFF" };
    let flipv_val = if cfg.flip_v { "ON" } else { "OFF" };
    let effects_line = format!(
        "{:<10} Mirror: {:<6}  Invert: {:<6}  Flip-V: {:<6}",
        "Effects:", mirror_val, invert_val, flipv_val
    );

    let status_line = match state {
        StreamState::StandbyWaitingReconnect => {
            "Status:    ● STANDBY (Waiting for phone reconnect...)"
        }
        StreamState::UnsupportedDevice(_) => {
            "Status:    ! UNSUPPORTED PHONE (Requires Android 12+)"
        }
        StreamState::Error(_) => "Status:    ! STREAM ERROR (Check logs)",
        _ => "Status:    ● STREAMING LIVE (UVC Virtual Webcam Ready)",
    };

    vec![
        border_top,
        box_line(&centered_title, CONTENT_WIDTH),
        border_mid.clone(),
        box_line(
            &format!(
                "{:<10} {}  {:<10} {}",
                "Device:", dev_model, "Brand:", dev_brand
            ),
            CONTENT_WIDTH,
        ),
        box_line(
            &format!(
                "{:<10} {}  {:<10} {}",
                "Serial:", serial, "Android:", android
            ),
            CONTENT_WIDTH,
        ),
        box_line(
            &format!(
                "{:<10} {}  {:<10} {}",
                "Battery:", battery, "Output:", output
            ),
            CONTENT_WIDTH,
        ),
        border_mid.clone(),
        box_line(
            &format!("{:<10} {}  {:<10} {}", "Camera:", camera, "Size:", res),
            CONTENT_WIDTH,
        ),
        box_line(
            &format!("{:<10} {}  {:<10} {}", "FPS:", fps, "Crop:", crop),
            CONTENT_WIDTH,
        ),
        box_line(&effects_line, CONTENT_WIDTH),
        border_mid.clone(),
        box_line(status_line, CONTENT_WIDTH),
        box_line(
            "Compatible apps: Discord, Chromium, Firefox, Zoom, OBS, etc.",
            CONTENT_WIDTH,
        ),
        border_mid,
        box_line(
            "Press ANY KEY (or 'q' / Ctrl+C) to stop and auto-detach",
            CONTENT_WIDTH,
        ),
        border_bot,
    ]
}

pub fn render_dashboard(dev: &DeviceInfo, cfg: &AppConfig) {
    render_dashboard_with_state(dev, cfg, &StreamState::Running);
}

pub fn render_dashboard_with_state(dev: &DeviceInfo, cfg: &AppConfig, state: &StreamState) {
    let mut out = stdout();
    let _ = execute!(out, Clear(ClearType::All), cursor::MoveTo(0, 0));

    if let Ok((cols, rows)) = terminal::size()
        && cols > 0
        && rows > 0
        && (cols < MIN_TUI_COLS || rows < MIN_TUI_ROWS)
    {
        let _ = write!(
            out,
            "PhoneCam v{} — Terminal too small ({cols}x{rows}, need >= {MIN_TUI_COLS}x{MIN_TUI_ROWS}). Press any key to detach.\r\n",
            env!("CARGO_PKG_VERSION")
        );
        let _ = out.flush();
        return;
    }

    let lines = format_dashboard_with_state(dev, cfg, state);
    for line in lines {
        let _ = write!(out, "{line}\r\n");
    }

    let _ = out.flush();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adb::DeviceStatus;

    #[test]
    fn test_format_dashboard_alignment_standard() {
        let dev = DeviceInfo {
            serial: "RFCH000000D".to_string(),
            status: DeviceStatus::Connected,
            model: "Pixel 8 Pro".to_string(),
            brand: "Google".to_string(),
            android_version: "15".to_string(),
            battery_percent: Some(95),
            is_charging: Some(true),
        };
        let cfg = AppConfig::default();

        let lines = format_dashboard(&dev, &cfg);
        assert_eq!(lines.len(), 16);
        for (i, line) in lines.iter().enumerate() {
            assert_eq!(
                line.chars().count(),
                68,
                "Line {i} width mismatch: '{line}'"
            );
        }
    }

    #[test]
    fn test_format_dashboard_alignment_long_strings_overflow() {
        let dev = DeviceInfo {
            serial: "SUPER_LONG_SERIAL_NUMBER_THAT_WOULD_OVERFLOW_EVERYTHING".to_string(),
            status: DeviceStatus::Connected,
            model: "Samsung Galaxy S24 Ultra Titanium 512GB Enterprise Edition".to_string(),
            brand: "Samsung Electronics Worldwide Mobile Division".to_string(),
            android_version: "15.0.0_r35_preview_developer_build".to_string(),
            battery_percent: Some(100),
            is_charging: Some(false),
        };
        let cfg = AppConfig {
            resolution: "3840x2160 (4K UHD Ultra High Definition)".to_string(),
            crop: Some("Custom Ultra Widescreen 32:9 Center Cut".to_string()),
            ..Default::default()
        };

        for (i, line) in format_dashboard(&dev, &cfg).iter().enumerate() {
            assert_eq!(line.chars().count(), 68, "Overflow line {i}: '{line}'");
        }
    }

    #[test]
    fn test_format_dashboard_alignment_empty_strings() {
        let dev = DeviceInfo {
            serial: String::new(),
            status: DeviceStatus::Connected,
            model: String::new(),
            brand: String::new(),
            android_version: String::new(),
            battery_percent: None,
            is_charging: None,
        };
        let cfg = AppConfig {
            crop: None,
            ..Default::default()
        };

        for (i, line) in format_dashboard(&dev, &cfg).iter().enumerate() {
            assert_eq!(line.chars().count(), 68, "Empty line {i}: '{line}'");
        }
    }

    #[test]
    fn test_format_dashboard_standby_state() {
        let dev = DeviceInfo {
            serial: "MOCK1".to_string(),
            status: DeviceStatus::Connected,
            model: "Pixel".to_string(),
            brand: "Google".to_string(),
            android_version: "15".to_string(),
            battery_percent: Some(80),
            is_charging: Some(false),
        };
        let cfg = AppConfig::default();
        let lines = format_dashboard_with_state(&dev, &cfg, &StreamState::StandbyWaitingReconnect);
        assert!(lines.iter().any(|l| l.contains("STANDBY")));
        for line in &lines {
            assert_eq!(line.chars().count(), 68);
        }
    }
}
