use std::process::{Child, Command, Stdio};
use std::time::Duration;
use tracing::{info, warn};

use crate::config::AppConfig;
use crate::v4l2::wait_for_capture_ready;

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

fn try_spawn_and_verify(mut cmd: Command, label: &str) -> Result<Child, String> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{label} failed to spawn: {e}"))?;

    // Wait briefly to catch immediate open/VO errors (e.g. v4l2 device not ready or GPU/VO issue)
    std::thread::sleep(Duration::from_millis(450));
    match child.try_wait() {
        Ok(None) => Ok(child),
        Ok(Some(status)) => {
            let mut err_buf = String::new();
            if let Some(mut stderr) = child.stderr.take() {
                use std::io::Read;
                let _ = stderr.read_to_string(&mut err_buf);
            }
            let detail = err_buf.lines().last().unwrap_or("").trim();
            if detail.is_empty() {
                Err(format!("{label} exited immediately ({status})"))
            } else {
                Err(format!("{label} exited ({status}): {detail}"))
            }
        }
        Err(e) => Err(format!("Failed checking {label} process: {e}")),
    }
}

/// Wait for `/dev/videoN` capture readiness (required for `v4l2loopback` `exclusive_caps=1`),
/// then launch a low-latency preview window (`mpv`, with automatic fallback to `ffplay`).
pub fn spawn_preview_viewer_checked(
    dev_path: &str,
    ready_timeout: Duration,
) -> Result<Child, String> {
    if !ready_timeout.is_zero() && !wait_for_capture_ready(dev_path, ready_timeout) {
        warn!(
            "Timed out waiting for {} capture readiness; attempting preview anyway",
            dev_path
        );
    }

    let mut errors = Vec::new();

    if which::which("mpv").is_ok() {
        let mut cmd = Command::new("mpv");
        cmd.args([
            "--title=PhoneCam Preview",
            "--profile=low-latency",
            "--untimed",
            "--no-cache",
            "--force-window=immediate",
            &format!("av://v4l2:{dev_path}"),
        ]);
        match try_spawn_and_verify(cmd, "mpv") {
            Ok(child) => {
                info!("Opened preview window via mpv for {}", dev_path);
                return Ok(child);
            }
            Err(e) => {
                warn!("mpv preview failed ({}); trying ffplay fallback", e);
                errors.push(e);
            }
        }
    }

    if which::which("ffplay").is_ok() {
        let mut cmd = Command::new("ffplay");
        cmd.args([
            "-window_title",
            "PhoneCam Preview",
            "-fflags",
            "nobuffer",
            "-flags",
            "low_delay",
            "-f",
            "v4l2",
            dev_path,
        ]);
        match try_spawn_and_verify(cmd, "ffplay") {
            Ok(child) => {
                info!("Opened preview window via ffplay for {}", dev_path);
                return Ok(child);
            }
            Err(e) => {
                warn!("ffplay preview failed: {}", e);
                errors.push(e);
            }
        }
    }

    if errors.is_empty() {
        let msg = "Preview unavailable: install mpv or ffplay".to_string();
        warn!("{}", msg);
        Err(msg)
    } else {
        Err(format!("Preview failed ({})", errors.join("; ")))
    }
}

/// Spawn a low-latency desktop preview window for the given v4l2 sink path.
pub fn spawn_preview_viewer(dev_path: &str) -> Option<Child> {
    spawn_preview_viewer_checked(dev_path, Duration::from_secs(5)).ok()
}
