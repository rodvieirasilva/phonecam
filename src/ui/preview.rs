use adw::prelude::*;
use gtk4::glib;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::pipeline::spawn_preview_viewer_checked;
use crate::ui::client::LocalApiClient;
use crate::ui::state::apply_compatibility_notice;
use crate::v4l2::is_capture_ready;

enum PreviewOutcome {
    Opened(std::process::Child),
    UnsupportedDevice(String),
    Failed(String),
}

fn wait_and_launch_preview(dev_path: &str, client: &LocalApiClient) -> PreviewOutcome {
    let deadline = Instant::now() + Duration::from_secs(6);
    let mut last_status_check = Instant::now() - Duration::from_secs(1);

    loop {
        if is_capture_ready(dev_path) {
            break;
        }
        if last_status_check.elapsed() >= Duration::from_millis(300) {
            last_status_check = Instant::now();
            if let Ok(st) = client.get("/api/status") {
                if let Some(notice) = st.get("compatibility_notice").and_then(|v| v.as_str()) {
                    return PreviewOutcome::UnsupportedDevice(notice.to_string());
                }
                if !st["is_streaming"].as_bool().unwrap_or(false) {
                    let msg = st
                        .get("stream_error")
                        .and_then(|v| v.as_str())
                        .map(str::to_string)
                        .unwrap_or_else(|| {
                            "Webcam stream stopped before video frames arrived.".to_string()
                        });
                    return PreviewOutcome::Failed(msg);
                }
            }
        }
        if Instant::now() >= deadline {
            // One final status check before falling back to preview launch so we never
            // report misleading mpv/ffplay errors if scrcpy exited due to Android < 12.
            if let Ok(st) = client.get("/api/status") {
                if let Some(notice) = st.get("compatibility_notice").and_then(|v| v.as_str()) {
                    return PreviewOutcome::UnsupportedDevice(notice.to_string());
                }
                if !st["is_streaming"].as_bool().unwrap_or(false) {
                    let msg = st
                        .get("stream_error")
                        .and_then(|v| v.as_str())
                        .map(str::to_string)
                        .unwrap_or_else(|| {
                            "Webcam stream stopped before video frames arrived.".to_string()
                        });
                    return PreviewOutcome::Failed(msg);
                }
            }
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }

    match spawn_preview_viewer_checked(dev_path, Duration::ZERO) {
        Ok(child) => PreviewOutcome::Opened(child),
        Err(err) => {
            // If scrcpy died right as preview opened, check whether it was an unsupported phone
            if let Ok(st) = client.get("/api/status")
                && let Some(notice) = st.get("compatibility_notice").and_then(|v| v.as_str())
            {
                return PreviewOutcome::UnsupportedDevice(notice.to_string());
            }
            PreviewOutcome::Failed(err)
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn launch_preview_async(
    dev_path: String,
    client: LocalApiClient,
    preview_slot: Rc<RefCell<Option<std::process::Child>>>,
    preview_launching: Arc<AtomicBool>,
    is_streaming_state: Arc<AtomicBool>,
    stream_row_weak: glib::WeakRef<adw::ActionRow>,
    compat_row_weak: glib::WeakRef<adw::ActionRow>,
    logs_row_weak: glib::WeakRef<adw::ActionRow>,
    btn_preview_weak: glib::WeakRef<gtk4::Button>,
) {
    if preview_launching.swap(true, Ordering::SeqCst) {
        return;
    }
    if let Some(row) = logs_row_weak.upgrade() {
        row.set_subtitle("Opening preview window (waiting for video frames)...");
    }
    if let Some(btn) = btn_preview_weak.upgrade() {
        btn.set_sensitive(false);
    }

    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let res = wait_and_launch_preview(&dev_path, &client);
        let _ = tx.send(res);
    });

    glib::timeout_add_local(Duration::from_millis(40), move || match rx.try_recv() {
        Ok(res) => {
            preview_launching.store(false, Ordering::SeqCst);
            if let Some(btn) = btn_preview_weak.upgrade() {
                btn.set_sensitive(true);
            }
            match res {
                PreviewOutcome::Opened(child) => {
                    if let Some(mut old) = preview_slot.borrow_mut().take() {
                        let _ = old.kill();
                        let _ = old.wait();
                    }
                    *preview_slot.borrow_mut() = Some(child);
                    if let Some(compat) = compat_row_weak.upgrade() {
                        apply_compatibility_notice(&compat, None);
                    }
                    if let Some(row) = logs_row_weak.upgrade() {
                        row.set_subtitle("Preview window active");
                    }
                }
                PreviewOutcome::UnsupportedDevice(notice) => {
                    is_streaming_state.store(false, Ordering::SeqCst);
                    if let Some(s_row) = stream_row_weak.upgrade() {
                        s_row.set_title("PHONE CAMERA NOT SUPPORTED");
                    }
                    if let Some(compat) = compat_row_weak.upgrade() {
                        apply_compatibility_notice(&compat, Some(&notice));
                    }
                    if let Some(row) = logs_row_weak.upgrade() {
                        row.set_subtitle("Camera streaming requires Android 12 or later");
                    }
                }
                PreviewOutcome::Failed(err) => {
                    if let Some(row) = logs_row_weak.upgrade() {
                        row.set_subtitle(&glib::markup_escape_text(&err));
                    }
                }
            }
            glib::ControlFlow::Break
        }
        Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
        Err(std::sync::mpsc::TryRecvError::Disconnected) => {
            preview_launching.store(false, Ordering::SeqCst);
            if let Some(btn) = btn_preview_weak.upgrade() {
                btn.set_sensitive(true);
            }
            glib::ControlFlow::Break
        }
    });
}
