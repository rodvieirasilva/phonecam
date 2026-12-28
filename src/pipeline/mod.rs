pub mod args;
pub mod recovery;

use anyhow::{Context, Result};
use std::fs::{self, File};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::Duration;
use tracing::{info, warn};

use crate::config::AppConfig;
use crate::v4l2::{detach_loopback_device, setup_loopback_device_with_buffers};
pub use args::{build_ffmpeg_invert_args, build_scrcpy_args, spawn_preview_viewer};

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
        if let Some(child) = &mut self.active_child {
            match child.try_wait() {
                Ok(None) => true,
                Ok(Some(status)) => {
                    info!("Stream process exited with status: {}", status);
                    false
                }
                Err(e) => {
                    warn!("Error checking stream process: {}", e);
                    false
                }
            }
        } else {
            false
        }
    }

    /// Stop active stream processes (scrcpy / ffmpeg / preview) without detaching the virtual device node
    pub fn stop_stream_processes(&mut self) {
        self.exit_standby();

        if let Some(mut child) = self.preview_child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        if let Some(mut child) = self.active_child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        if let Some(mut child) = self.ffmpeg_child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }

        let dev_path = self.config.video_device_path();
        let _ = Command::new("pkill")
            .args(["-f", &format!("scrcpy.*--v4l2-sink={}", dev_path)])
            .output();
    }

    /// Start or restart streaming with updated configuration
    pub fn start(&mut self, config: AppConfig) -> Result<()> {
        config.validate()?;
        self.stop_stream_processes();

        self.log_file_path = config.resolved_log_file();
        self.config = config;
        self.state = StreamState::Starting;

        let dev_path = setup_loopback_device_with_buffers(
            self.config.video_nr,
            &self.config.card_label,
            self.config.v4l2_max_buffers,
        )
        .context("Failed setting up v4l2 virtual device")?;

        let dev_str = dev_path.to_string_lossy().to_string();

        if let Some(parent) = self.log_file_path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("Failed creating log directory {}", parent.display()))?;
        }

        let log_file = File::create(&self.log_file_path).with_context(|| {
            format!("Failed to create log file {}", self.log_file_path.display())
        })?;
        let log_err = log_file
            .try_clone()
            .context("Failed cloning log file handle")?;

        info!("Starting scrcpy camera stream with sink: {}", dev_str);

        if self.config.invert {
            info!("Inversion active: routing scrcpy through ffmpeg negate filter");
            let scrcpy_args = build_scrcpy_args(&self.config, &dev_str, true);
            let mut scrcpy_child = Command::new("scrcpy")
                .args(&scrcpy_args)
                .stdout(Stdio::piped())
                .stderr(Stdio::from(log_err))
                .spawn()
                .context("Failed to spawn scrcpy for invert pipeline")?;

            let scrcpy_stdout = scrcpy_child
                .stdout
                .take()
                .context("Failed to capture scrcpy stdout")?;

            let ffmpeg_args = build_ffmpeg_invert_args(&dev_str);
            let ffmpeg_child = Command::new("ffmpeg")
                .args(&ffmpeg_args)
                .stdin(Stdio::from(scrcpy_stdout))
                .stdout(Stdio::null())
                .stderr(Stdio::from(log_file))
                .spawn()
                .context("Failed to spawn ffmpeg negate filter")?;

            self.active_child = Some(scrcpy_child);
            self.ffmpeg_child = Some(ffmpeg_child);
        } else {
            let scrcpy_args = build_scrcpy_args(&self.config, &dev_str, false);
            let child = Command::new("scrcpy")
                .args(&scrcpy_args)
                .stdout(Stdio::from(log_file))
                .stderr(Stdio::from(log_err))
                .spawn()
                .context("Failed to spawn scrcpy camera stream")?;
            self.active_child = Some(child);
        }

        std::thread::sleep(Duration::from_millis(self.config.startup_wait_ms));

        if !self.is_running() {
            let log_content = std::fs::read_to_string(&self.log_file_path).unwrap_or_default();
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

    /// Read the latest lines of logs
    pub fn get_recent_logs(&self, max_lines: usize) -> Vec<String> {
        if let Ok(content) = std::fs::read_to_string(&self.log_file_path) {
            let lines: Vec<String> = content.lines().map(|s| s.to_string()).collect();
            let start = lines.len().saturating_sub(max_lines);
            lines[start..].to_vec()
        } else {
            Vec::new()
        }
    }
}

impl Drop for StreamManager {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}
