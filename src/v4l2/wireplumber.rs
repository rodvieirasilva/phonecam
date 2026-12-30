use std::process::Command;

use crate::config::DEFAULT_CARD_LABEL;

/// Parse `wpctl status` output to find the PipeWire Video Source node ID for `card_label`.
pub fn parse_wpctl_video_source_id(text: &str, card_label: &str) -> Option<u32> {
    let mut in_video = false;
    let mut in_sources = false;

    for line in text.lines() {
        let trimmed = line.trim();
        if !line.starts_with(' ')
            && !line.starts_with('\t')
            && !line.starts_with('├')
            && !line.starts_with('│')
            && !line.starts_with('└')
            && !trimmed.is_empty()
        {
            in_video = trimmed == "Video";
            in_sources = false;
            continue;
        }
        if !in_video {
            continue;
        }
        if trimmed.contains("Sources:") {
            in_sources = true;
            continue;
        }
        if in_sources
            && (trimmed.contains("Filters:")
                || trimmed.contains("Streams:")
                || trimmed.contains("Sinks:")
                || trimmed.contains("Settings"))
        {
            in_sources = false;
            continue;
        }
        if in_sources && (trimmed.contains(card_label) || trimmed.contains("PhoneCam")) {
            for part in trimmed.split_whitespace() {
                let cleaned = part.trim_end_matches('.');
                if let Ok(id) = cleaned.parse::<u32>() {
                    return Some(id);
                }
            }
        }
    }
    None
}

/// Automatically configure PhoneCam as the default camera in PipeWire / WirePlumber
pub fn set_as_default_camera() {
    set_as_default_camera_by_label(DEFAULT_CARD_LABEL);
}

/// Automatically configure the named virtual camera as the default camera in PipeWire / WirePlumber
pub fn set_as_default_camera_by_label(card_label: &str) {
    if let Ok(output) = Command::new("wpctl").arg("status").output() {
        let text = String::from_utf8_lossy(&output.stdout);
        if let Some(id) = parse_wpctl_video_source_id(&text, card_label) {
            let _ = Command::new("wpctl")
                .args(["set-default", &id.to_string()])
                .output();
        }
    }
}
