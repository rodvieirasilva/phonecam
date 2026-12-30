use anyhow::Result;
use std::process::{Command, Stdio};
use std::time::Duration;
use tracing::{info, warn};

use crate::adb::UnsupportedAndroidError;

use super::{StreamManager, StreamState};

/// Probe whether a smartphone is connected over ADB without holding any StreamManager lock.
pub fn probe_device_ready_for_reconnect() -> bool {
    let is_connected = matches!(
        crate::adb::detect_device(),
        Ok(ref d) if d.status == crate::adb::DeviceStatus::Connected
    );
    if is_connected {
        return true;
    }

    let state_cfg = crate::config::UserStateConfig::load();
    let ip = state_cfg.last_ip.trim();
    if !ip.is_empty() && crate::adb::connect_wifi(ip).is_ok() {
        return matches!(
            crate::adb::detect_device(),
            Ok(ref d) if d.status == crate::adb::DeviceStatus::Connected
        );
    }
    false
}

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

    /// Transition from Running -> Standby if the stream died unexpectedly (fast, lock-safe).
    /// Confirmed unsupported Android (< 12) failures transition to `UnsupportedDevice` instead
    /// of entering standby so PhoneCam does not spin in an endless restart loop.
    pub fn check_running_health(&mut self) {
        if self.state == StreamState::Running && !self.is_running() {
            if self.inspect_exit_for_unsupported_android().is_some() {
                return;
            }
            info!(
                "Stream process exited unexpectedly (cable unplugged or Wi-Fi drop); entering standby mode..."
            );
            for slot in [&mut self.active_child, &mut self.ffmpeg_child] {
                if let Some(mut child) = slot.take() {
                    let _ = child.kill();
                    let _ = child.wait();
                }
            }
            let _ = self.enter_standby();
        }
    }

    /// Attempt to resume live streaming from standby; returns `true` on success.
    /// Re-enters standby if startup fails transiently, but stops retrying if the connected
    /// phone is confirmed to run an unsupported Android version (< 12).
    pub fn resume_from_standby(&mut self) -> bool {
        if self.state != StreamState::StandbyWaitingReconnect {
            return false;
        }
        info!("Phone reconnected! Exiting standby and resuming live stream...");
        self.exit_standby();
        std::thread::sleep(Duration::from_millis(150));
        let cfg = self.config.clone();
        if let Err(e) = self.start(cfg) {
            if e.downcast_ref::<UnsupportedAndroidError>().is_some() || self.is_unsupported_device()
            {
                warn!(
                    "Stopping reconnect retries: connected phone is unsupported for camera mirroring ({})",
                    e
                );
                return false;
            }
            warn!(
                "Reconnect stream start failed transiently ({}); staying in standby to retry",
                e
            );
            let _ = self.enter_standby();
            return false;
        }
        true
    }

    /// Check health and perform automatic recovery when cable is reconnected.
    pub fn check_and_recover(&mut self) -> Result<()> {
        match self.state {
            StreamState::Running => self.check_running_health(),
            StreamState::StandbyWaitingReconnect if probe_device_ready_for_reconnect() => {
                let _ = self.resume_from_standby();
            }
            _ => {}
        }
        Ok(())
    }
}
