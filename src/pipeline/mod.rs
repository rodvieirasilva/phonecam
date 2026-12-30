pub mod args;
pub mod recovery;

use anyhow::{Context, Result};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::Duration;
use tracing::{info, warn};

use crate::config::AppConfig;
use crate::v4l2::{detach_loopback_device, setup_loopback_device_with_buffers};
pub use args::{
    build_ffmpeg_invert_args, build_scrcpy_args, spawn_preview_viewer, spawn_preview_viewer_checked,
};

const MAX_LOG_READ_BYTES: u64 = 128 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamState {
    Stopped,
    Starting,
    Running,
    StandbyWaitingReconnect,
    Error(String),
}

pub struct StreamManager {
    pub(crate) config: AppConfig,
    pub(crate) active_child: Option<Child>,
    pub(crate) ffmpeg_child: Option<Child>,
    pub(crate) standby_child: Option<Child>,
    pub(crate) preview_child: Option<Child>,
    pub(crate) state: StreamState,
    log_file_path: PathBuf,
}

impl StreamManager {
    pub fn new(config: AppConfig) -> Self {
        let log_file_path = config.resolved_log_file();
        Self {
            config,
            active_child: None,
            ffmpeg_child: None,
            standby_child: None,
            preview_child: None,
            state: StreamState::Stopped,
            log_file_path,
        }
    }

    pub fn current_config(&self) -> &AppConfig {
        &self.config
    }

    pub fn log_file_path(&self) -> &PathBuf {
        &self.log_file_path
    }

    /// Update configuration and restart stream if it is currently active
    pub fn update_config<F: FnOnce(&mut AppConfig)>(&mut self, f: F) -> Result<()> {
        let mut candidate = self.config.clone();
        f(&mut candidate);
        candidate.validate()?;
        self.config = candidate;
        self.log_file_path = self.config.resolved_log_file();
        if self.is_running() {
            let new_cfg = self.config.clone();
            self.start(new_cfg)?;
        }
        Ok(())
    }

    pub fn state(&self) -> &StreamState {
        &self.state
    }

    /// Check if currently in standby mode waiting for reconnection
    pub fn is_standby(&self) -> bool {
        self.state == StreamState::StandbyWaitingReconnect
    }

    pub fn is_running(&mut self) -> bool {
        let scrcpy_alive = match &mut self.active_child {
            Some(child) => match child.try_wait() {
                Ok(None) => true,
                Ok(Some(status)) => {
                    info!("Stream process exited with status: {}", status);
                    false
                }
                Err(e) => {
                    warn!("Error checking stream process: {}", e);
                    false
                }
            },
            None => false,
        };
        if !scrcpy_alive {
            return false;
        }
        if let Some(ffmpeg) = &mut self.ffmpeg_child {
            return match ffmpeg.try_wait() {
                Ok(None) => true,
                Ok(Some(status)) => {
                    info!("Invert ffmpeg filter exited with status: {}", status);
                    false
                }
                Err(e) => {
                    warn!("Error checking ffmpeg filter process: {}", e);
                    false
                }
            };
        }
        true
    }

    /// Stop active stream processes (scrcpy / ffmpeg / preview) without detaching the virtual device node
    pub fn stop_stream_processes(&mut self) {
        self.exit_standby();

        for slot in [
            &mut self.preview_child,
            &mut self.active_child,
            &mut self.ffmpeg_child,
        ] {
            if let Some(mut child) = slot.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }

        let dev_path = self.config.video_device_path();
        let _ = Command::new("pkill")
            .args([
                "-f",
                &format!("scrcpy.*--v4l2-sink={dev_path}($|[[:space:]])"),
            ])
            .output();
        self.state = StreamState::Stopped;
    }

    /// Start or restart streaming with updated configuration
    pub fn start(&mut self, config: AppConfig) -> Result<()> {
        config.validate()?;
        self.stop_stream_processes();

        if let Err(e) = crate::adb::check_scrcpy_version() {
            self.state = StreamState::Error(e.to_string());
            return Err(e);
        }

        let target_log = config.resolved_log_file();
        let dev_path = match setup_loopback_device_with_buffers(
            config.video_nr,
            &config.card_label,
            config.v4l2_max_buffers,
        )
        .context("Failed setting up v4l2 virtual device")
        {
            Ok(p) => p,
            Err(e) => {
                self.state = StreamState::Error(e.to_string());
                return Err(e);
            }
        };

        if let Some(parent) = target_log.parent()
            && let Err(e) = fs::create_dir_all(parent)
                .with_context(|| format!("Failed creating log directory {}", parent.display()))
        {
            self.state = StreamState::Error(e.to_string());
            return Err(e);
        }

        let log_file = match File::create(&target_log)
            .with_context(|| format!("Failed to create log file {}", target_log.display()))
        {
            Ok(f) => f,
            Err(e) => {
                self.state = StreamState::Error(e.to_string());
                return Err(e);
            }
        };
        let log_err = match log_file
            .try_clone()
            .context("Failed cloning log file handle")
        {
            Ok(f) => f,
            Err(e) => {
                self.state = StreamState::Error(e.to_string());
                return Err(e);
            }
        };

        self.log_file_path = target_log;
        self.config = config;
        self.state = StreamState::Starting;

        let dev_str = dev_path.to_string_lossy().to_string();
        info!("Starting scrcpy camera stream with sink: {}", dev_str);

        if self.config.invert {
            info!("Inversion active: routing scrcpy through ffmpeg negate filter");
            let scrcpy_args = build_scrcpy_args(&self.config, &dev_str, true);
            let mut scrcpy_child = match Command::new("scrcpy")
                .args(&scrcpy_args)
                .stdout(Stdio::piped())
                .stderr(Stdio::from(log_err))
                .spawn()
                .context("Failed to spawn scrcpy for invert pipeline")
            {
                Ok(c) => c,
                Err(e) => {
                    self.state = StreamState::Error(e.to_string());
                    return Err(e);
                }
            };

            let scrcpy_stdout = match scrcpy_child.stdout.take() {
                Some(s) => s,
                None => {
                    let _ = scrcpy_child.kill();
                    let _ = scrcpy_child.wait();
                    let err_msg = "Failed to capture scrcpy stdout".to_string();
                    self.state = StreamState::Error(err_msg.clone());
                    anyhow::bail!(err_msg);
                }
            };

            let ffmpeg_args = build_ffmpeg_invert_args(&dev_str);
            let ffmpeg_child = match Command::new("ffmpeg")
                .args(&ffmpeg_args)
                .stdin(Stdio::from(scrcpy_stdout))
                .stdout(Stdio::null())
                .stderr(Stdio::from(log_file))
                .spawn()
            {
                Ok(c) => c,
                Err(e) => {
                    let _ = scrcpy_child.kill();
                    let _ = scrcpy_child.wait();
                    let err =
                        anyhow::Error::from(e).context("Failed to spawn ffmpeg negate filter");
                    self.state = StreamState::Error(err.to_string());
                    return Err(err);
                }
            };

            self.active_child = Some(scrcpy_child);
            self.ffmpeg_child = Some(ffmpeg_child);
        } else {
            let scrcpy_args = build_scrcpy_args(&self.config, &dev_str, false);
            let child = match Command::new("scrcpy")
                .args(&scrcpy_args)
                .stdout(Stdio::from(log_file))
                .stderr(Stdio::from(log_err))
                .spawn()
                .context("Failed to spawn scrcpy camera stream")
            {
                Ok(c) => c,
                Err(e) => {
                    self.state = StreamState::Error(e.to_string());
                    return Err(e);
                }
            };
            self.active_child = Some(child);
        }

        std::thread::sleep(Duration::from_millis(self.config.startup_wait_ms));

        if !self.is_running() {
            // Reap/kill any surviving half of the pipeline (e.g., scrcpy or ffmpeg in invert mode)
            self.stop_stream_processes();
            let log_content = self.get_recent_logs(40).join("\n");
            let err_msg = format!("scrcpy failed to start. Log: {}", log_content);
            self.state = StreamState::Error(err_msg.clone());
            anyhow::bail!(err_msg);
        }

        self.state = StreamState::Running;
        if self.config.preview {
            self.preview_child = spawn_preview_viewer(&dev_str);
        }
        info!("Camera stream is running cleanly on {}", dev_str);
        Ok(())
    }

    /// Stop streaming and detach virtual device
    pub fn stop(&mut self) -> Result<()> {
        info!("Stopping camera stream...");
        self.stop_stream_processes();
        self.state = StreamState::Stopped;
        let _ = detach_loopback_device(self.config.video_nr);
        info!("Camera stream stopped and virtual device detached.");
        Ok(())
    }

    /// Read the tail of the log file (bounded to `MAX_LOG_READ_BYTES` and safe across UTF-8 boundaries).
    pub fn get_recent_logs(&self, max_lines: usize) -> Vec<String> {
        let Ok(mut file) = File::open(&self.log_file_path) else {
            return Vec::new();
        };
        let mut did_seek = false;
        if let Ok(meta) = file.metadata()
            && meta.len() > MAX_LOG_READ_BYTES
            && file
                .seek(SeekFrom::End(-(MAX_LOG_READ_BYTES as i64)))
                .is_ok()
        {
            did_seek = true;
        }
        let mut bytes = Vec::new();
        if file.read_to_end(&mut bytes).is_err() {
            return Vec::new();
        }
        let lossy = String::from_utf8_lossy(&bytes);
        let text = if did_seek {
            match lossy.find('\n') {
                Some(idx) => &lossy[idx + 1..],
                None => lossy.as_ref(),
            }
        } else {
            lossy.as_ref()
        };
        let lines: Vec<String> = text.lines().map(str::to_string).collect();
        let start = lines.len().saturating_sub(max_lines);
        lines[start..].to_vec()
    }
}

impl Drop for StreamManager {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}
