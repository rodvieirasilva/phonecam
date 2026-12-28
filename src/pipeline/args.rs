use std::process::{Child, Command};
use tracing::warn;

use crate::config::AppConfig;

/// Pure helper function to build command arguments for scrcpy
pub fn build_scrcpy_args(config: &AppConfig, sink_or_record: &str, is_pipe: bool) -> Vec<String> {
    let mut args = vec![
        "--video-source=camera".to_string(),
        format!("--camera-size={}", config.resolution),
        format!("--camera-fps={}", config.fps),
        format!("--capture-orientation={}", config.orientation_flag()),
        "--no-audio".to_string(),
    ];

    // scrcpy strictly forbids specifying BOTH --camera-id and --camera-facing
    if let Some(id) = config.camera_id {
        args.push(format!("--camera-id={}", id));
    } else {
        args.push(format!("--camera-facing={}", config.facing));
    }

    if let Some(ref ar) = config.camera_ar {
        args.push(format!("--camera-ar={}", ar));
    }
    if let Some(ref crop) = config.crop {
        args.push(format!("--crop={}", crop));
    }
    if config.torch {
        args.push("--camera-torch".to_string());
    }
    args.push("--no-window".to_string());
    args.push("--no-control".to_string());
    args.push("--no-playback".to_string());

    if is_pipe {
        args.push("-r".to_string());
        args.push("-".to_string());
        args.push("--record-format=mkv".to_string());
    } else {
        args.push(format!("--v4l2-sink={}", sink_or_record));
    }

    args
}

/// Pure helper function to build ffmpeg negate args
pub fn build_ffmpeg_invert_args(sink: &str) -> Vec<String> {
    vec![
        "-y".to_string(),
        "-f".to_string(),
        "matroska".to_string(),
        "-i".to_string(),
        "-".to_string(),
        "-vf".to_string(),
        "negate".to_string(),
        "-f".to_string(),
        "v4l2".to_string(),
        "-pix_fmt".to_string(),
        "yuv420p".to_string(),
        sink.to_string(),
    ]
}

/// Spawn a low-latency desktop preview window for the given v4l2 sink path.
pub fn spawn_preview_viewer(dev_path: &str) -> Option<Child> {
    if which::which("mpv").is_ok() {
        Command::new("mpv")
            .args([
                "--title=PhoneCam Preview",
                "--profile=low-latency",
                "--untimed",
                &format!("av://v4l2:{dev_path}"),
            ])
            .spawn()
            .ok()
    } else if which::which("ffplay").is_ok() {
        Command::new("ffplay")
            .args([
                "-window_title",
                "PhoneCam Preview",
                "-fflags",
                "nobuffer",
                "-f",
                "v4l2",
                dev_path,
            ])
            .spawn()
            .ok()
    } else {
        warn!("Neither mpv nor ffplay is installed; preview window unavailable.");
        None
    }
}
