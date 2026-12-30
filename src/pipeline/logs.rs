use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use tracing::warn;

use super::{StreamManager, StreamState};
use crate::adb::{format_unsupported_android_message, parse_scrcpy_unsupported_android};

const MAX_LOG_READ_BYTES: u64 = 128 * 1024;

impl StreamManager {
    /// If a running stream exited because scrcpy rejected an unsupported Android version (< 12),
    /// clean up child processes, transition to `UnsupportedDevice` (never standby), and return
    /// the friendly user message. Returns `None` for running streams or unrelated/transient exits.
    pub fn inspect_exit_for_unsupported_android(&mut self) -> Option<String> {
        if self.state != StreamState::Running || self.is_running() {
            return None;
        }
        let log_content = self.get_recent_logs(40).join("\n");
        let detected_ver = parse_scrcpy_unsupported_android(&log_content)?;

        warn!(
            "Stream exited due to unsupported Android version (< 12); stopping without standby retry. Full scrcpy log:\n{}",
            log_content
        );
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
        let msg = format_unsupported_android_message(detected_ver);
        self.state = StreamState::UnsupportedDevice(msg.clone());
        Some(msg)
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
