use anyhow::Result;
use std::process::{Command, Stdio};
use std::time::Duration;
use tracing::info;

use super::{StreamManager, StreamState};

impl StreamManager {
    /// Enter standby mode (e.g. when USB cable is unplugged or Wi-Fi dropped).
    /// Keeps `/dev/video*` active with a continuous blank video feed
    /// so client applications (OBS, Discord, Zoom, Brave) don't crash or lose the device.
    pub fn enter_standby(&mut self) -> Result<()> {
        if self.standby_child.is_some() {
            return Ok(());
        }

        info!(
            "Phone disconnected: entering standby mode with blank frame loop on {}",
            self.config.video_device_path()
        );
        let dev_str = self.config.video_device_path();

        let standby = Command::new("ffmpeg")
            .args([
                "-re",
                "-f",
                "lavfi",
                "-i",
                &format!(
                    "color=c=black:s={}:r={}",
                    self.config.resolution, self.config.fps
                ),
                "-f",
                "v4l2",
                "-pix_fmt",
                "yuv420p",
                &dev_str,
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok();

        self.standby_child = standby;
        self.state = StreamState::StandbyWaitingReconnect;
        Ok(())
    }

    /// Exit standby mode and terminate the blank frame generator
    pub fn exit_standby(&mut self) {
        if let Some(mut child) = self.standby_child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    /// Check health and perform automatic recovery when cable is reconnected
    pub fn check_and_recover(&mut self) -> Result<()> {
        match self.state {
            StreamState::Running => {
                if !self.is_running() {
                    info!(
                        "Stream process exited unexpectedly (cable unplugged or Wi-Fi drop); entering standby mode..."
                    );
                    if let Some(mut child) = self.active_child.take() {
                        let _ = child.kill();
                        let _ = child.wait();
                    }
                    if let Some(mut child) = self.ffmpeg_child.take() {
                        let _ = child.kill();
                        let _ = child.wait();
                    }
                    let _ = self.enter_standby();
                }
            }
            StreamState::StandbyWaitingReconnect => {
                let dev_res = crate::adb::detect_device();
                let is_connected = match dev_res {
                    Ok(ref d) => d.status == crate::adb::DeviceStatus::Connected,
                    _ => false,
                };

                if is_connected {
                    info!("Phone reconnected! Exiting standby and resuming live stream...");
                    self.exit_standby();
                    std::thread::sleep(Duration::from_millis(150));
                    let cfg = self.config.clone();
                    let _ = self.start(cfg);
                } else {
                    let state_cfg = crate::config::UserStateConfig::load();
                    if !state_cfg.last_ip.is_empty() {
                        let _ = crate::adb::connect_wifi(&state_cfg.last_ip);
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
}
