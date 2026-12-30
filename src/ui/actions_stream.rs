use adw::prelude::*;
use gtk4::glib;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::adb::UNSUPPORTED_ANDROID_HEADLINE;
use crate::config::{AppConfig, UserStateConfig};
use crate::ui::client::LocalApiClient;
use crate::ui::preview::launch_preview_async;
use crate::ui::state::apply_compatibility_notice;
use crate::ui::widgets::UiWidgets;

fn strip_http_status_prefix(err: &str) -> &str {
    if let Some(rest) = err.strip_prefix("HTTP ")
        && let Some((_, msg)) = rest.split_once(": ")
    {
        return msg.trim();
    }
    err.trim()
}

pub fn wire_stream_and_preview_actions(
    ui: &UiWidgets,
    runtime_cfg: &AppConfig,
    api_client: &LocalApiClient,
    user_cfg: Rc<RefCell<UserStateConfig>>,
    is_streaming_state: Arc<AtomicBool>,
    trigger_poll: Rc<dyn Fn(bool)>,
) -> Rc<RefCell<Option<std::process::Child>>> {
    let btn_action_weak = ui.btn_stream_action.downgrade();
    let btn_preview_weak = ui.btn_preview.downgrade();
    let combo_rot_weak = ui.combo_rotation.downgrade();
    let switch_fliph_weak = ui.switch_flip_h.downgrade();
    let switch_inv_weak = ui.switch_invert.downgrade();
    let switch_torch_weak = ui.switch_torch.downgrade();
    let btn_front_weak = ui.btn_camera_front.downgrade();
    let combo_res_weak = ui.combo_resolution.downgrade();
    let combo_crop_weak = ui.combo_crop.downgrade();
    let wifi_entry_weak = ui.wifi_entry.downgrade();
    let wifi_status_weak = ui.wifi_status_row.downgrade();
    let stream_row_weak = ui.stream_row.downgrade();
    let compat_row_weak = ui.compatibility_row.downgrade();
    let logs_row_weak = ui.logs_row.downgrade();

    let preview_child: Rc<RefCell<Option<std::process::Child>>> = Rc::new(RefCell::new(None));
    let open_preview_after_start = Arc::new(AtomicBool::new(false));
    let preview_launching = Arc::new(AtomicBool::new(false));

    let is_streaming = is_streaming_state.clone();
    let action_in_flight = Arc::new(AtomicBool::new(false));
    let client = api_client.clone();
    let base_cfg = runtime_cfg.clone();
    let pc_for_start = preview_child.clone();
    let pending_prev_for_start = open_preview_after_start.clone();
    let launching_for_start = preview_launching.clone();
    let dev_path_for_start = runtime_cfg.video_device_path();

    let start_stop_handler: Rc<dyn Fn()> = Rc::new(move || {
        if action_in_flight.swap(true, Ordering::SeqCst) {
            return;
        }
        if let Some(btn) = btn_action_weak.upgrade() {
            btn.set_sensitive(false);
        }

        if is_streaming.load(Ordering::SeqCst) {
            pending_prev_for_start.store(false, Ordering::SeqCst);
            if let Some(mut child) = pc_for_start.borrow_mut().take() {
                let _ = child.kill();
                let _ = child.wait();
            }
            let in_flight_cb = action_in_flight.clone();
            let streaming_cb = is_streaming.clone();
            let btn_cb = btn_action_weak.clone();
            let logs_cb = logs_row_weak.clone();
            let poll_cb = trigger_poll.clone();
            client.post_async("/api/stop", None, move |res| {
                in_flight_cb.store(false, Ordering::SeqCst);
                if let Some(btn) = btn_cb.upgrade() {
                    btn.set_sensitive(true);
                }
                match res {
                    Ok(_) => {
                        streaming_cb.store(false, Ordering::SeqCst);
                        poll_cb(false);
                    }
                    Err(err) => {
                        if let Some(row) = logs_cb.upgrade() {
                            row.set_subtitle(&glib::markup_escape_text(&format!(
                                "Stop failed: {err}"
                            )));
                        }
                    }
                }
            });
            return;
        }

        let entered_ip = wifi_entry_weak
            .upgrade()
            .map(|e| e.text().trim().to_string())
            .unwrap_or_default();
        if !entered_ip.is_empty() {
            let full_addr = if entered_ip.contains(':') {
                entered_ip
            } else {
                format!("{entered_ip}:{}", base_cfg.adb_tcpip_port)
            };
            user_cfg.borrow_mut().remember_ip(&full_addr);
            let _ = user_cfg.borrow().save();
        }

        let resolution = match combo_res_weak.upgrade().map(|c| c.selected()).unwrap_or(0) {
            1 => "1280x720",
            2 => "3840x2160",
            3 => "2560x1440",
            _ => "1920x1080",
        };
        let (camera_ar, crop) = match combo_crop_weak.upgrade().map(|c| c.selected()).unwrap_or(0) {
            1 => (Some("16:9"), None),
            2 => (Some("4:3"), None),
            3 => (Some("1:1"), None),
            4 => (None, Some("1920:1080:0:0")),
            _ => (None, None),
        };
        let rotation = match combo_rot_weak.upgrade().map(|c| c.selected()).unwrap_or(0) {
            1 => 90,
            2 => 180,
            3 => 270,
            _ => 0,
        };
        let flip_h = switch_fliph_weak
            .upgrade()
            .map(|s| s.is_active())
            .unwrap_or(false);
        let invert = switch_inv_weak
            .upgrade()
            .map(|s| s.is_active())
            .unwrap_or(false);
        let torch = switch_torch_weak
            .upgrade()
            .map(|s| s.is_active())
            .unwrap_or(false);
        let facing = if btn_front_weak
            .upgrade()
            .map(|b| b.has_css_class("suggested-action"))
            .unwrap_or(false)
        {
            "front"
        } else {
            "back"
        };
        let camera_id = user_cfg
            .borrow()
            .camera_id
            .as_deref()
            .and_then(|s| s.parse::<u32>().ok());

        let payload = serde_json::json!({
            "facing": facing,
            "camera_id": camera_id,
            "resolution": resolution,
            "camera_ar": camera_ar,
            "crop": crop,
            "fps": base_cfg.fps,
            "flip_h": flip_h,
            "flip_v": rotation == 180,
            "rotation": rotation,
            "invert": invert,
            "preview": false,
            "torch": torch,
        });

        let in_flight_cb = action_in_flight.clone();
        let streaming_cb = is_streaming.clone();
        let btn_cb = btn_action_weak.clone();
        let btn_prev_cb = btn_preview_weak.clone();
        let stream_row_cb = stream_row_weak.clone();
        let compat_row_cb = compat_row_weak.clone();
        let logs_cb = logs_row_weak.clone();
        let wifi_st_cb = wifi_status_weak.clone();
        let poll_cb = trigger_poll.clone();
        let pc_cb = pc_for_start.clone();
        let pending_prev_cb = pending_prev_for_start.clone();
        let launching_cb = launching_for_start.clone();
        let dev_cb = dev_path_for_start.clone();
        let client_for_preview = client.clone();

        client.post_async("/api/start", Some(payload), move |res| {
            in_flight_cb.store(false, Ordering::SeqCst);
            if let Some(btn) = btn_cb.upgrade() {
                btn.set_sensitive(true);
            }
            match res {
                Ok(_) => {
                    streaming_cb.store(true, Ordering::SeqCst);
                    if let Some(compat) = compat_row_cb.upgrade() {
                        apply_compatibility_notice(&compat, None);
                    }
                    poll_cb(false);
                    if pending_prev_cb.swap(false, Ordering::SeqCst) {
                        launch_preview_async(
                            dev_cb,
                            client_for_preview,
                            pc_cb,
                            launching_cb,
                            streaming_cb,
                            stream_row_cb,
                            compat_row_cb,
                            logs_cb,
                            btn_prev_cb,
                        );
                    }
                }
                Err(err) => {
                    pending_prev_cb.store(false, Ordering::SeqCst);
                    streaming_cb.store(false, Ordering::SeqCst);
                    let cleaned = strip_http_status_prefix(&err);
                    if cleaned.contains(UNSUPPORTED_ANDROID_HEADLINE)
                        || err.starts_with("HTTP 422:")
                    {
                        if let Some(s_row) = stream_row_cb.upgrade() {
                            s_row.set_title("PHONE CAMERA NOT SUPPORTED");
                        }
                        if let Some(compat) = compat_row_cb.upgrade() {
                            apply_compatibility_notice(&compat, Some(cleaned));
                        }
                        if let Some(row) = logs_cb.upgrade() {
                            row.set_subtitle("Camera streaming requires Android 12 or later");
                        }
                    } else {
                        if let Some(s_row) = stream_row_cb.upgrade() {
                            s_row.set_title("STREAM START FAILED");
                        }
                        let escaped = glib::markup_escape_text(cleaned);
                        if let Some(row) = logs_cb.upgrade() {
                            row.set_subtitle(&escaped);
                        }
                        if let Some(st_row) = wifi_st_cb.upgrade() {
                            st_row.set_subtitle(&escaped);
                        }
                    }
                }
            }
        });
    });

    let ssh_clone = start_stop_handler.clone();
    ui.btn_stream_action.connect_clicked(move |_| ssh_clone());

    let pc = preview_child.clone();
    let preview_dev_path = runtime_cfg.video_device_path();
    let preview_client = api_client.clone();
    let stream_for_preview = ui.stream_row.downgrade();
    let compat_for_preview = ui.compatibility_row.downgrade();
    let logs_for_preview = ui.logs_row.downgrade();
    let btn_prev_for_click = ui.btn_preview.downgrade();

    ui.btn_preview.connect_clicked(move |_| {
        if let Some(mut child) = pc.borrow_mut().take()
            && child.try_wait().ok() == Some(None)
        {
            let _ = child.kill();
            let _ = child.wait();
            if let Some(row) = logs_for_preview.upgrade() {
                row.set_subtitle("Preview closed");
            }
            return;
        }
        if is_streaming_state.load(Ordering::SeqCst) {
            launch_preview_async(
                preview_dev_path.clone(),
                preview_client.clone(),
                pc.clone(),
                preview_launching.clone(),
                is_streaming_state.clone(),
                stream_for_preview.clone(),
                compat_for_preview.clone(),
                logs_for_preview.clone(),
                btn_prev_for_click.clone(),
            );
        } else {
            open_preview_after_start.store(true, Ordering::SeqCst);
            if let Some(row) = logs_for_preview.upgrade() {
                row.set_subtitle("Starting webcam stream for preview...");
            }
            start_stop_handler();
        }
    });

    preview_child
}
