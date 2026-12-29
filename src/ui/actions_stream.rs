use adw::prelude::*;
use gtk4::glib;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::config::{AppConfig, UserStateConfig};
use crate::pipeline::spawn_preview_viewer;
use crate::ui::client::LocalApiClient;
use crate::ui::widgets::UiWidgets;

fn replace_preview_child(
    slot: &RefCell<Option<std::process::Child>>,
    next: Option<std::process::Child>,
    logs_row: Option<adw::ActionRow>,
) {
    if let Some(mut old) = slot.borrow_mut().take() {
        let _ = old.kill();
        let _ = old.wait();
    }
    if next.is_none()
        && let Some(row) = logs_row
    {
        row.set_subtitle("Preview unavailable: install mpv or ffplay");
    }
    *slot.borrow_mut() = next;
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
    let logs_row_weak = ui.logs_row.downgrade();

    let is_streaming = is_streaming_state.clone();
    let action_in_flight = Arc::new(AtomicBool::new(false));
    let client = api_client.clone();
    let base_cfg = runtime_cfg.clone();

    let start_stop_handler: Rc<dyn Fn()> = Rc::new(move || {
        if action_in_flight.swap(true, Ordering::SeqCst) {
            return;
        }
        if let Some(btn) = btn_action_weak.upgrade() {
            btn.set_sensitive(false);
        }

        if is_streaming.load(Ordering::SeqCst) {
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
        let stream_row_cb = stream_row_weak.clone();
        let logs_cb = logs_row_weak.clone();
        let wifi_st_cb = wifi_status_weak.clone();
        let poll_cb = trigger_poll.clone();
        client.post_async("/api/start", Some(payload), move |res| {
            in_flight_cb.store(false, Ordering::SeqCst);
            if let Some(btn) = btn_cb.upgrade() {
                btn.set_sensitive(true);
            }
            match res {
                Ok(_) => {
                    streaming_cb.store(true, Ordering::SeqCst);
                    poll_cb(false);
                }
                Err(err) => {
                    streaming_cb.store(false, Ordering::SeqCst);
                    if let Some(s_row) = stream_row_cb.upgrade() {
                        s_row.set_title("STREAM START FAILED");
                    }
                    let escaped = glib::markup_escape_text(&err);
                    if let Some(row) = logs_cb.upgrade() {
                        row.set_subtitle(&escaped);
                    }
                    if let Some(st_row) = wifi_st_cb.upgrade() {
                        st_row.set_subtitle(&escaped);
                    }
                }
            }
        });
    });

    let ssh_clone = start_stop_handler.clone();
    ui.btn_stream_action.connect_clicked(move |_| ssh_clone());

    let preview_child: Rc<RefCell<Option<std::process::Child>>> = Rc::new(RefCell::new(None));
    let preview_pending = Arc::new(AtomicBool::new(false));
    let pc = preview_child.clone();
    let preview_dev_path = runtime_cfg.video_device_path();
    let startup_wait_ms = runtime_cfg.startup_wait_ms;
    let logs_for_preview = ui.logs_row.downgrade();

    ui.btn_preview.connect_clicked(move |_| {
        if let Some(mut child) = pc.borrow_mut().take()
            && child.try_wait().ok() == Some(None)
        {
            let _ = child.kill();
            let _ = child.wait();
            return;
        }
        if is_streaming_state.load(Ordering::SeqCst) {
            let child = spawn_preview_viewer(&preview_dev_path);
            replace_preview_child(&pc, child, logs_for_preview.upgrade());
        } else if !preview_pending.swap(true, Ordering::SeqCst) {
            start_stop_handler();
            let pc_ref = pc.clone();
            let pending_ref = preview_pending.clone();
            let dev_clone = preview_dev_path.clone();
            let streaming_ref = is_streaming_state.clone();
            let logs_cb = logs_for_preview.clone();
            glib::timeout_add_local_once(
                std::time::Duration::from_millis(startup_wait_ms),
                move || {
                    pending_ref.store(false, Ordering::SeqCst);
                    if streaming_ref.load(Ordering::SeqCst) {
                        let child = spawn_preview_viewer(&dev_clone);
                        replace_preview_child(&pc_ref, child, logs_cb.upgrade());
                    }
                },
            );
        }
    });

    preview_child
}
