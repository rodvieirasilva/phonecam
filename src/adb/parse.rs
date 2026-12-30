use super::{CameraInfo, DeviceStatus};

/// Parse raw output of `adb devices -l` into serial and DeviceStatus.
/// Prioritizes Connected (`device`) over `unauthorized` over `offline` so stale
/// Wi-Fi entries do not shadow an actively connected phone.
pub fn parse_adb_devices(stdout: &str) -> (Option<String>, DeviceStatus) {
    let mut best: Option<(u8, String, DeviceStatus)> = None;

    for line in stdout.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with("List of devices") || line.starts_with('*') {
            continue;
        }

        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 2 {
            let serial = parts[0];
            let (rank, st) = match parts[1] {
                "device" => (3, DeviceStatus::Connected),
                "unauthorized" => (2, DeviceStatus::Unauthorized),
                "offline" => (1, DeviceStatus::Offline),
                _ => continue,
            };
            if best.as_ref().is_none_or(|(r, _, _)| rank > *r) {
                best = Some((rank, serial.to_string(), st));
                if rank == 3 {
                    break;
                }
            }
        }
    }

    match best {
        Some((_, serial, status)) => (Some(serial), status),
        None => (None, DeviceStatus::NotFound),
    }
}

/// Parse raw output of `dumpsys battery` into level percentage and charging state
pub fn parse_battery_info(output: &str) -> (Option<u32>, Option<bool>) {
    let mut level = None;
    let mut charging = None;

    for line in output.lines() {
        let line = line.trim();
        if line.starts_with("level:") {
            if let Some(val_str) = line.split(':').nth(1) {
                level = val_str.trim().parse::<u32>().ok();
            }
        } else if line.starts_with("status:") {
            // 2 = Charging, 5 = Full
            if let Some(val_str) = line.split(':').nth(1)
                && let Ok(st) = val_str.trim().parse::<u32>()
            {
                charging = Some(st == 2 || st == 5);
            }
        }
    }
    (level, charging)
}

/// Parse `scrcpy --version` output into `(major, minor, patch)`.
/// Handles lines such as `scrcpy 3.1 <https://github.com/Genymobile/scrcpy>` or `scrcpy 1.25`.
pub fn parse_scrcpy_version(output: &str) -> Option<(u32, u32, u32)> {
    for line in output.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("scrcpy ")
            && let Some(ver_token) = rest.split_whitespace().next()
        {
            let ver_clean = ver_token
                .trim_start_matches('v')
                .split(['-', '+'])
                .next()
                .unwrap_or("");
            let mut parts = ver_clean.split('.');
            if let Some(major) = parts.next().and_then(|p| p.parse::<u32>().ok()) {
                let minor = parts
                    .next()
                    .and_then(|p| p.parse::<u32>().ok())
                    .unwrap_or(0);
                let patch = parts
                    .next()
                    .and_then(|p| p.parse::<u32>().ok())
                    .unwrap_or(0);
                return Some((major, minor, patch));
            }
        }
    }
    None
}

/// Parse camera enumeration from `scrcpy --list-cameras`
pub fn parse_scrcpy_cameras(combined_output: &str) -> Vec<CameraInfo> {
    let mut cameras = Vec::new();

    for line in combined_output.lines() {
        let line = line.trim();
        if line.contains("--camera-id=")
            && let Some(start) = line.find("--camera-id=")
        {
            let rest = &line[start + "--camera-id=".len()..];
            let id_str = rest.split_whitespace().next().unwrap_or("0");
            let id = id_str.parse::<u32>().unwrap_or(0);

            let facing = if line.contains("(front") {
                "front".to_string()
            } else if line.contains("(back") {
                "back".to_string()
            } else {
                "external".to_string()
            };

            let mut resolution = "Unknown".to_string();
            if let Some(paren_start) = line.find('(')
                && let Some(rel_end) = line[paren_start + 1..].find(')')
            {
                let inner = &line[paren_start + 1..paren_start + 1 + rel_end];
                for part in inner.split(',') {
                    let part = part.trim();
                    if part.contains('x') && part.chars().all(|c| c.is_ascii_digit() || c == 'x') {
                        resolution = part.to_string();
                        break;
                    }
                }
            }

            let mut fps_list = Vec::new();
            if let Some(fps_start) = line.find("fps={")
                && let Some(fps_end) = line[fps_start..].find('}')
            {
                let fps_str = &line[fps_start + 5..fps_start + fps_end];
                for fps_val in fps_str.split(',') {
                    if let Ok(v) = fps_val.trim().parse::<u32>() {
                        fps_list.push(v);
                    }
                }
            }

            let mut zoom_range = "1.0x".to_string();
            if let Some(zoom_start) = line.find("zoom-range=[")
                && let Some(zoom_end) = line[zoom_start..].find(']')
            {
                zoom_range = line[zoom_start + 12..zoom_start + zoom_end]
                    .trim()
                    .to_string();
            }

            cameras.push(CameraInfo {
                id,
                facing,
                resolution,
                fps_list,
                zoom_range,
            });
        }
    }

    cameras
}
