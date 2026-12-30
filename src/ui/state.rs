use adw::prelude::*;
use gtk4::glib;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::adb::UNSUPPORTED_ANDROID_HEADLINE;
use crate::config::UserStateConfig;
use crate::ui::client::LocalApiClient;
use crate::ui::widgets::UiWidgets;

pub type DynamicUiUpdater = Rc<dyn Fn(bool, &str, &str)>;

/// Show or hide the inline compatibility notice banner inside the Stream/Preview section.
pub fn apply_compatibility_notice(row: &adw::ActionRow, notice: Option<&str>) {
    match notice.map(str::trim).filter(|s| !s.is_empty()) {
        Some(msg) => {
            let (title, body) = if let Some(rest) = msg.strip_prefix(UNSUPPORTED_ANDROID_HEADLINE) {
                (UNSUPPORTED_ANDROID_HEADLINE, rest.trim())
            } else {
                (UNSUPPORTED_ANDROID_HEADLINE, msg)
            };
            row.set_title(&glib::markup_escape_text(title));
            row.set_subtitle(&glib::markup_escape_text(body));
            row.set_visible(true);
        }
        None => {
            row.set_subtitle("");
            row.set_visible(false);
        }
    }
}

pub fn make_dynamic_ui_updater(ui: &UiWidgets) -> DynamicUiUpdater {
    let btn_action_weak = ui.btn_stream_action.downgrade();
    let btn_preview_weak = ui.btn_preview.downgrade();
    let stream_row_weak = ui.stream_row.downgrade();
    let rear_btn_weak = ui.btn_camera_rear.downgrade();
    let front_btn_weak = ui.btn_camera_front.downgrade();
    let combo_lens_weak = ui.combo_camera_lens.downgrade();
    let combo_res_weak = ui.combo_resolution.downgrade();
    let combo_crop_weak = ui.combo_crop.downgrade();
    let combo_rot_weak = ui.combo_rotation.downgrade();
    let switch_as_weak = ui.switch_auto_start.downgrade();
    let btn_wifi_conn_weak = ui.btn_wifi_connect.downgrade();
    let btn_wifi_tcp_weak = ui.btn_wifi_tcpip.downgrade();
    let wifi_entry_weak = ui.wifi_entry.downgrade();
    let wifi_status_weak = ui.wifi_status_row.downgrade();

    Rc::new(move |streaming: bool, dev_status: &str, serial: &str| {
        if let (Some(btn), Some(s_row), Some(btn_prev)) = (
            btn_action_weak.upgrade(),
            stream_row_weak.upgrade(),
            btn_preview_weak.upgrade(),
        ) {
            if streaming {
                btn.set_label("Stop & Detach");
                btn.remove_css_class("suggested-action");
                btn.add_css_class("destructive-action");
                s_row.set_title("● VIRTUAL CAMERA ACTIVE");
                btn_prev.set_label("Open Preview");
            } else {
                btn.set_label("Start Webcam");
                btn.remove_css_class("destructive-action");
                btn.add_css_class("suggested-action");
                s_row.set_title("VIRTUAL CAMERA OFFLINE");
                btn_prev.set_label("Preview");
            }
        }

        let enable_settings = !streaming;
        for w in [
            rear_btn_weak.upgrade().map(|w| w.upcast::<gtk4::Widget>()),
            front_btn_weak.upgrade().map(|w| w.upcast::<gtk4::Widget>()),
            combo_lens_weak
                .upgrade()
                .map(|w| w.upcast::<gtk4::Widget>()),
            combo_res_weak.upgrade().map(|w| w.upcast::<gtk4::Widget>()),
            combo_crop_weak
                .upgrade()
                .map(|w| w.upcast::<gtk4::Widget>()),
            combo_rot_weak.upgrade().map(|w| w.upcast::<gtk4::Widget>()),
            switch_as_weak.upgrade().map(|w| w.upcast::<gtk4::Widget>()),
        ]
        .into_iter()
        .flatten()
        {
            w.set_sensitive(enable_settings);
        }

        let is_wifi = dev_status == "Connected" && (serial.contains(':') || serial.contains('.'));
        let is_usb = dev_status == "Connected" && !is_wifi;
        let safe_serial = glib::markup_escape_text(serial);

        if let (Some(btn_conn), Some(btn_tcp), Some(entry), Some(status_row)) = (
            btn_wifi_conn_weak.upgrade(),
            btn_wifi_tcp_weak.upgrade(),
            wifi_entry_weak.upgrade(),
            wifi_status_weak.upgrade(),
        ) {
            if streaming {
                btn_conn.set_sensitive(false);
                btn_tcp.set_sensitive(false);
                entry.set_sensitive(false);
            } else if is_wifi {
                btn_conn.set_label("Disconnect Wi-Fi");
                btn_conn.remove_css_class("suggested-action");
                btn_conn.add_css_class("destructive-action");
                btn_conn.set_sensitive(true);
                btn_tcp.set_sensitive(false);
                entry.set_sensitive(true);
                status_row.set_title("● WI-FI CONNECTED");
                status_row.set_subtitle(&format!("Connected wirelessly via ADB ({safe_serial})"));
            } else if is_usb {
                btn_conn.set_label("Connect Wi-Fi");
                btn_conn.remove_css_class("destructive-action");
                btn_conn.add_css_class("suggested-action");
                btn_tcp.set_sensitive(true);
                btn_conn.set_sensitive(true);
                entry.set_sensitive(true);
                status_row.set_title("USB LINK ACTIVE");
                status_row.set_subtitle(&format!(
                    "USB connected ({safe_serial}). Click 'Enable USB TCP/IP' to prepare wireless mode."
                ));
            } else if dev_status == "Unauthorized" {
                btn_conn.set_label("Connect Wi-Fi");
                btn_conn.remove_css_class("destructive-action");
                btn_conn.add_css_class("suggested-action");
                btn_tcp.set_sensitive(false);
                btn_conn.set_sensitive(false);
                entry.set_sensitive(false);
                status_row.set_title("DEVICE UNAUTHORIZED");
                status_row.set_subtitle("Unlock phone &amp; tap 'Allow' for USB debugging.");
            } else {
                btn_conn.set_label("Connect Wi-Fi");
                btn_conn.remove_css_class("destructive-action");
                btn_conn.add_css_class("suggested-action");
                btn_tcp.set_sensitive(false);
                btn_conn.set_sensitive(true);
                entry.set_sensitive(true);
                status_row.set_title("WI-FI DISCONNECTED");
                status_row.set_subtitle(
                    "Enter phone IP:port and click 'Connect Wi-Fi', or click 'Start Webcam' to auto-connect.",
                );
            }
        }
    })
}

pub fn make_async_poller(
    ui: &UiWidgets,
    api_client: LocalApiClient,
    user_cfg: Rc<RefCell<UserStateConfig>>,
    is_streaming_state: Arc<AtomicBool>,
    is_updating: Arc<AtomicBool>,
    update_ui: DynamicUiUpdater,
) -> Rc<dyn Fn(bool)> {
    let dev_row_weak = ui.device_row.downgrade();
    let bat_lbl_weak = ui.battery_label.downgrade();
    let logs_row_weak = ui.logs_row.downgrade();
    let combo_lens_weak = ui.combo_camera_lens.downgrade();
    let compat_row_weak = ui.compatibility_row.downgrade();
    let stream_row_weak = ui.stream_row.downgrade();
    let poll_in_flight = Arc::new(AtomicBool::new(false));

    let apply_snapshot = Rc::new(
        move |status_opt: Option<serde_json::Value>, logs_opt: Option<serde_json::Value>| {
            if let Some(st) = status_opt {
                if let Some(cams) = st.get("cameras").and_then(|c| c.as_array())
                    && let Some(combo) = combo_lens_weak.upgrade()
                {
                    let saved_cam_id = user_cfg.borrow().camera_id.clone();
                    let mut items = vec!["Default Camera".to_string()];
                    let mut target_idx: u32 = 0;
                    for (idx, c) in cams.iter().enumerate() {
                        let cid = c["id"].as_u64().unwrap_or(0);
                        let facing = c["facing"].as_str().unwrap_or("");
                        let res = c["resolution"].as_str().unwrap_or("");
                        if saved_cam_id.as_deref() == Some(&cid.to_string()) {
                            target_idx = idx as u32 + 1;
                        }
                        items.push(format!("Camera {cid} ({facing}, {res})"));
                    }
                    let current_items: Vec<String> = combo
                        .model()
                        .and_then(|m| m.downcast::<gtk4::StringList>().ok())
                        .map(|list| {
                            (0..list.n_items())
                                .filter_map(|i| list.string(i).map(|s| s.to_string()))
                                .collect()
                        })
                        .unwrap_or_default();
                    if current_items != items {
                        let refs: Vec<&str> = items.iter().map(|s| s.as_str()).collect();
                        // Guard with is_updating so set_model doesn't wipe saved camera_id
                        is_updating.store(true, Ordering::SeqCst);
                        combo.set_model(Some(&gtk4::StringList::new(&refs)));
                        combo.set_selected(target_idx);
                        is_updating.store(false, Ordering::SeqCst);
                    }
                }

                if let (Some(row), Some(dev)) = (dev_row_weak.upgrade(), st.get("device")) {
                    let status = dev["status"].as_str().unwrap_or("NotFound");
                    let brand = glib::markup_escape_text(
                        &dev["brand"].as_str().unwrap_or("").to_uppercase(),
                    );
                    let model = glib::markup_escape_text(dev["model"].as_str().unwrap_or(""));
                    let serial = dev["serial"].as_str().unwrap_or("");
                    let safe_serial = glib::markup_escape_text(serial);

                    if status == "Connected" {
                        row.set_title(&format!("{brand} {model}"));
                        if serial.contains(':') || serial.contains('.') {
                            row.set_subtitle(&format!("● Connected via Wi-Fi ({safe_serial})"));
                        } else {
                            row.set_subtitle(&format!("● Connected via USB ({safe_serial})"));
                        }
                        if !serial.is_empty()
                            && user_cfg.borrow().last_device_serial.as_deref() != Some(serial)
                        {
                            user_cfg.borrow_mut().last_device_serial = Some(serial.to_string());
                            let _ = user_cfg.borrow().save();
                        }
                    } else if status == "Unauthorized" {
                        row.set_title("Unauthorized Device");
                        row.set_subtitle("Tap 'Allow' on your phone to authorize USB debugging");
                    } else {
                        row.set_title("No smartphone detected");
                        row.set_subtitle("Connect phone via USB-C &amp; Enable USB Debugging");
                    }
                }

                if let Some(lbl) = bat_lbl_weak.upgrade() {
                    if let Some(b) = st["device"]["battery_percent"].as_u64() {
                        let chg = st["device"]["is_charging"].as_bool().unwrap_or(false);
                        lbl.set_label(&format!("{b}%{}", if chg { " (Charging)" } else { "" }));
                    } else {
                        lbl.set_label("");
                    }
                }

                let streaming = st["is_streaming"].as_bool().unwrap_or(false);
                is_streaming_state.store(streaming, Ordering::SeqCst);
                let dev_status = st
                    .get("device")
                    .and_then(|d| d["status"].as_str())
                    .unwrap_or("NotFound");
                let dev_serial = st
                    .get("device")
                    .and_then(|d| d["serial"].as_str())
                    .unwrap_or("");
                let compat_notice = st.get("compatibility_notice").and_then(|v| v.as_str());
                let has_compat_notice = compat_notice.is_some_and(|s| !s.trim().is_empty());

                is_updating.store(true, Ordering::SeqCst);
                update_ui(streaming, dev_status, dev_serial);
                is_updating.store(false, Ordering::SeqCst);

                if let Some(compat_row) = compat_row_weak.upgrade() {
                    apply_compatibility_notice(&compat_row, compat_notice);
                }
                if !streaming
                    && has_compat_notice
                    && let Some(s_row) = stream_row_weak.upgrade()
                {
                    s_row.set_title("PHONE CAMERA NOT SUPPORTED");
                }
                if has_compat_notice && let Some(row) = logs_row_weak.upgrade() {
                    row.set_subtitle("Camera streaming requires Android 12 or later");
                }
            }

            if let Some(logs) = logs_opt
                && let (Some(row), Some(arr)) = (logs_row_weak.upgrade(), logs.as_array())
                && let Some(last) = arr.last().and_then(|v| v.as_str())
            {
                let compat_visible = compat_row_weak
                    .upgrade()
                    .is_some_and(|r| r.property::<bool>("visible"));
                if !compat_visible {
                    row.set_subtitle(&glib::markup_escape_text(last));
                }
            }
        },
    );

    Rc::new(move |force_refresh: bool| {
        if poll_in_flight.swap(true, Ordering::SeqCst) {
            return;
        }
        let client = api_client.clone();
        let flag = poll_in_flight.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let path = if force_refresh {
            "/api/status?refresh=true"
        } else {
            "/api/status"
        };

        std::thread::spawn(move || {
            let status = client.get(path).ok();
            let logs = client.get("/api/logs").ok();
            let _ = tx.send((status, logs));
        });

        let apply = apply_snapshot.clone();
        glib::timeout_add_local(std::time::Duration::from_millis(25), move || {
            match rx.try_recv() {
                Ok((status, logs)) => {
                    flag.store(false, Ordering::SeqCst);
                    apply(status, logs);
                    glib::ControlFlow::Break
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    flag.store(false, Ordering::SeqCst);
                    glib::ControlFlow::Break
                }
            }
        });
    })
}
