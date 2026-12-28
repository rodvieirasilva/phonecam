use adw::prelude::*;
use gtk4::glib;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tracing::info;

use crate::config::{AppConfig, UserStateConfig};
use crate::pipeline::spawn_preview_viewer;

pub use crate::ui::client::{LocalApiClient, http_get, http_post, parse_http_response};
pub use crate::ui::theme::{ThemePalette, apply_theme, build_theme_css, setup_theme_monitor};
use crate::ui::widgets::build_widgets;

pub fn run_gtk_app(port: u16) -> Result<(), Box<dyn std::error::Error>> {
    let cfg = AppConfig {
        port,
        ..AppConfig::default()
    };
    run_gtk_app_with_config(cfg, None, Arc::new(AtomicBool::new(false)))
}

pub fn run_gtk_app_with_config(
    config: AppConfig,
    api_token: Option<String>,
    shutdown_flag: Arc<AtomicBool>,
) -> Result<(), Box<dyn std::error::Error>> {
    info!(
        "Starting PhoneCam native GTK4/Adwaita application on {}:{}",
        config.bind_host, config.port
    );

    let app = adw::Application::builder()
        .application_id("com.omarchy.phonecam")
        .build();

    let cfg_rc = Rc::new(config);
    let token_rc = Rc::new(api_token);
    let shutdown_rc = shutdown_flag.clone();

    app.connect_activate(move |app| {
        if let Some(existing_window) = app.active_window() {
            existing_window.present();
            return;
        }

        let window = build_ui_window_with_config(Some(app), (*cfg_rc).clone(), (*token_rc).clone());
        window.present();

        // Poll shutdown flag so SIGINT/SIGTERM closes GTK cleanly and runs Rust Drop handlers
        let flag = shutdown_rc.clone();
        let app_weak = app.downgrade();
        glib::timeout_add_local(std::time::Duration::from_millis(200), move || {
            if flag.load(Ordering::SeqCst) {
                if let Some(a) = app_weak.upgrade() {
                    a.quit();
                }
                return glib::ControlFlow::Break;
            }
            glib::ControlFlow::Continue
        });
    });

    let empty_args: [&str; 0] = [];
    let _ = app.run_with_args(&empty_args);

    Ok(())
}

pub fn build_ui_window(app: Option<&adw::Application>, port: u16) -> adw::ApplicationWindow {
    let cfg = AppConfig {
        port,
        ..AppConfig::default()
    };
    build_ui_window_with_config(app, cfg, None)
}

pub fn build_ui_window_with_config(
    app: Option<&adw::Application>,
    runtime_cfg: AppConfig,
    api_token: Option<String>,
) -> adw::ApplicationWindow {
    let user_cfg = Rc::new(RefCell::new(UserStateConfig::load()));
    let initial_cfg = user_cfg.borrow().clone();
    let api_client = LocalApiClient::with_auth_header(
        runtime_cfg.bind_host.clone(),
        runtime_cfg.port,
        runtime_cfg.http_timeout_ms,
        api_token,
        runtime_cfg.auth_header.clone(),
    );

    let ui = build_widgets(app, &runtime_cfg, &initial_cfg);

    // Omarchy dynamic CSS theming
    let css_provider = gtk4::CssProvider::new();
    let current_palette = Rc::new(RefCell::new(ThemePalette::load_current()));
    apply_theme(&css_provider, &current_palette.borrow());
    if let Some(display) = gtk4::gdk::Display::default() {
        gtk4::style_context_add_provider_for_display(
            &display,
            &css_provider,
            gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
    let theme_monitors = setup_theme_monitor(&css_provider, &current_palette);

    let is_updating = Arc::new(AtomicBool::new(false));
    let is_streaming_state = Arc::new(AtomicBool::new(false));
    let poll_in_flight = Arc::new(AtomicBool::new(false));

    let btn_action_weak = ui.btn_stream_action.downgrade();
    let stream_row_weak = ui.stream_row.downgrade();
    let combo_rot_weak = ui.combo_rotation.downgrade();
    let switch_fliph_weak = ui.switch_flip_h.downgrade();
    let switch_inv_weak = ui.switch_invert.downgrade();
    let switch_torch_weak = ui.switch_torch.downgrade();
    let switch_as_weak = ui.switch_auto_start.downgrade();
    let btn_front_weak = ui.btn_camera_front.downgrade();
    let btn_rear_weak = ui.btn_camera_rear.downgrade();
    let combo_lens_weak = ui.combo_camera_lens.downgrade();
    let combo_res_weak = ui.combo_resolution.downgrade();
    let combo_crop_weak = ui.combo_crop.downgrade();
    let btn_preview_weak = ui.btn_preview.downgrade();
    let btn_wifi_conn_weak = ui.btn_wifi_connect.downgrade();
    let btn_wifi_tcp_weak = ui.btn_wifi_tcpip.downgrade();
    let wifi_entry_weak = ui.wifi_entry.downgrade();
    let wifi_status_weak = ui.wifi_status_row.downgrade();
    let dev_row_weak = ui.device_row.downgrade();
    let bat_lbl_weak = ui.battery_label.downgrade();
    let logs_row_weak = ui.logs_row.downgrade();

    // Consolidated Dynamic UI Sensitivities & Connection States
    let update_dynamic_ui = {
        let btn_action_weak = btn_action_weak.clone();
        let btn_preview_weak = btn_preview_weak.clone();
        let stream_row_weak = stream_row_weak.clone();
        let rear_btn_weak = btn_rear_weak.clone();
        let front_btn_weak = btn_front_weak.clone();
        let combo_lens_weak = combo_lens_weak.clone();
        let combo_res_weak = combo_res_weak.clone();
        let combo_crop_weak = combo_crop_weak.clone();
        let combo_rot_weak = combo_rot_weak.clone();
        let switch_as_weak = switch_as_weak.clone();
        let btn_wifi_conn_weak = btn_wifi_conn_weak.clone();
        let btn_wifi_tcp_weak = btn_wifi_tcp_weak.clone();
        let wifi_entry_weak = wifi_entry_weak.clone();
        let wifi_status_weak = wifi_status_weak.clone();

        move |streaming: bool, dev_status: &str, serial: &str| {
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

            let is_wifi =
                dev_status == "Connected" && (serial.contains(':') || serial.contains('.'));
            let is_usb = dev_status == "Connected" && !is_wifi;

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
                    status_row.set_subtitle(&format!("Connected wirelessly via ADB ({serial})"));
                } else if is_usb {
                    btn_conn.set_label("Connect Wi-Fi");
                    btn_conn.remove_css_class("destructive-action");
                    btn_conn.add_css_class("suggested-action");
                    btn_tcp.set_sensitive(true);
                    btn_conn.set_sensitive(true);
                    entry.set_sensitive(true);
                    status_row.set_title("USB LINK ACTIVE");
                    status_row.set_subtitle(&format!(
                        "USB connected ({serial}). Click 'Enable USB TCP/IP' to prepare wireless mode."
                    ));
                } else if dev_status == "Unauthorized" {
                    btn_conn.set_label("Connect Wi-Fi");
                    btn_conn.remove_css_class("destructive-action");
                    btn_conn.add_css_class("suggested-action");
                    btn_tcp.set_sensitive(false);
                    btn_conn.set_sensitive(false);
                    entry.set_sensitive(false);
                    status_row.set_title("DEVICE UNAUTHORIZED");
                    status_row.set_subtitle("Unlock phone & tap 'Allow' for USB debugging.");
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
        }
    };

    update_dynamic_ui(false, "NotFound", "");

    // Single shared status + logs snapshot applier (used by both Refresh and periodic poll)
    let apply_snapshot = {
        let dev_row_weak = dev_row_weak.clone();
        let bat_lbl_weak = bat_lbl_weak.clone();
        let logs_row_weak = logs_row_weak.clone();
        let combo_lens_weak = combo_lens_weak.clone();
        let is_streaming_state = is_streaming_state.clone();
        let is_updating = is_updating.clone();
        let user_cfg = user_cfg.clone();
        let update_ui = update_dynamic_ui.clone();

        Rc::new(
            move |status_opt: Option<serde_json::Value>, logs_opt: Option<serde_json::Value>| {
                if let Some(st) = status_opt {
                    if let Some(cams) = st.get("cameras").and_then(|c| c.as_array())
                        && !cams.is_empty()
                        && let Some(combo) = combo_lens_weak.upgrade()
                    {
                        let current_count = combo
                            .model()
                            .and_then(|m| m.downcast::<gtk4::StringList>().ok())
                            .map(|m| m.n_items())
                            .unwrap_or(0);
                        let target_count = cams.len() as u32 + 1;
                        if current_count != target_count {
                            let mut items = vec!["Default Camera".to_string()];
                            for c in cams {
                                let cid = c["id"].as_u64().unwrap_or(0);
                                let facing = c["facing"].as_str().unwrap_or("");
                                let res = c["resolution"].as_str().unwrap_or("");
                                items.push(format!("Camera {cid} ({facing}, {res})"));
                            }
                            let item_refs: Vec<&str> = items.iter().map(|s| s.as_str()).collect();
                            let new_model = gtk4::StringList::new(&item_refs);
                            combo.set_model(Some(&new_model));
                        }
                    }

                    if let (Some(row), Some(dev)) = (dev_row_weak.upgrade(), st.get("device")) {
                        let status = dev["status"].as_str().unwrap_or("NotFound");
                        let brand = dev["brand"].as_str().unwrap_or("");
                        let model = dev["model"].as_str().unwrap_or("");
                        let serial = dev["serial"].as_str().unwrap_or("");

                        if status == "Connected" {
                            row.set_title(&format!("{} {}", brand.to_uppercase(), model));
                            if serial.contains(':') || serial.contains('.') {
                                row.set_subtitle(&format!("● Connected via Wi-Fi ({serial})"));
                            } else {
                                row.set_subtitle(&format!("● Connected via USB ({serial})"));
                            }
                            if !serial.is_empty()
                                && user_cfg.borrow().last_device_serial.as_deref() != Some(serial)
                            {
                                user_cfg.borrow_mut().last_device_serial = Some(serial.to_string());
                                let _ = user_cfg.borrow().save();
                            }
                        } else if status == "Unauthorized" {
                            row.set_title("Unauthorized Device");
                            row.set_subtitle(
                                "Tap 'Allow' on your phone to authorize USB debugging",
                            );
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

                    is_updating.store(true, Ordering::SeqCst);
                    update_ui(streaming, dev_status, dev_serial);
                    is_updating.store(false, Ordering::SeqCst);
                }

                if let Some(logs) = logs_opt
                    && let (Some(row), Some(arr)) = (logs_row_weak.upgrade(), logs.as_array())
                    && let Some(last) = arr.last().and_then(|v| v.as_str())
                {
                    row.set_subtitle(&glib::markup_escape_text(last));
                }
            },
        )
    };

    // Non-blocking background poll helper
    let trigger_async_poll = {
        let api_client = api_client.clone();
        let poll_in_flight = poll_in_flight.clone();
        let apply_snapshot = apply_snapshot.clone();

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
    };

    // Start / Stop Stream Action
    let start_stop_handler = {
        let is_streaming = is_streaming_state.clone();
        let combo_rot_weak = combo_rot_weak.clone();
        let switch_fliph_weak = switch_fliph_weak.clone();
        let switch_inv_weak = switch_inv_weak.clone();
        let switch_torch_weak = switch_torch_weak.clone();
        let btn_front_weak = btn_front_weak.clone();
        let combo_res_weak = combo_res_weak.clone();
        let combo_crop_weak = combo_crop_weak.clone();
        let wifi_entry_weak = wifi_entry_weak.clone();
        let wifi_status_weak = wifi_status_weak.clone();
        let stream_row_weak = stream_row_weak.clone();
        let logs_row_weak = logs_row_weak.clone();
        let user_cfg = user_cfg.clone();
        let update_ui = update_dynamic_ui.clone();
        let client = api_client.clone();
        let base_cfg = runtime_cfg.clone();

        move || {
            let currently_streaming = is_streaming.load(Ordering::SeqCst);
            if currently_streaming {
                if let Err(err) = client.post("/api/stop", None) {
                    if let Some(row) = logs_row_weak.upgrade() {
                        row.set_subtitle(&glib::markup_escape_text(&format!("Stop failed: {err}")));
                    }
                    return;
                }
                is_streaming.store(false, Ordering::SeqCst);
                update_ui(false, "Connected", "");
            } else {
                // Save entered Wi-Fi IP so server-side auto-connect can use it if needed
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

                let res_idx = combo_res_weak.upgrade().map(|c| c.selected()).unwrap_or(0);
                let resolution = match res_idx {
                    1 => "1280x720",
                    2 => "3840x2160",
                    3 => "2560x1440",
                    _ => "1920x1080",
                };

                let crop_idx = combo_crop_weak.upgrade().map(|c| c.selected()).unwrap_or(0);
                let (camera_ar, crop) = match crop_idx {
                    1 => (Some("16:9"), None),
                    2 => (Some("4:3"), None),
                    3 => (Some("1:1"), None),
                    4 => (None, Some("1920:1080:0:0")),
                    _ => (None, None),
                };

                let rot_idx = combo_rot_weak.upgrade().map(|c| c.selected()).unwrap_or(0);
                let rotation = match rot_idx {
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
                let is_front = btn_front_weak
                    .upgrade()
                    .map(|b| b.has_css_class("suggested-action"))
                    .unwrap_or(false);
                let facing = if is_front { "front" } else { "back" };

                let camera_id = user_cfg
                    .borrow()
                    .camera_id
                    .as_deref()
                    .and_then(|s| s.parse::<u32>().ok());

                let mut payload_cfg = base_cfg.clone();
                payload_cfg.facing = facing.to_string();
                payload_cfg.camera_id = camera_id;
                payload_cfg.resolution = resolution.to_string();
                payload_cfg.camera_ar = camera_ar.map(|s| s.to_string());
                payload_cfg.crop = crop.map(|s| s.to_string());
                payload_cfg.flip_h = flip_h;
                payload_cfg.flip_v = rotation == 180;
                payload_cfg.rotation = rotation;
                payload_cfg.invert = invert;
                payload_cfg.torch = torch;
                payload_cfg.preview = false;

                let payload = serde_json::to_value(&payload_cfg).unwrap_or_default();
                match client.post("/api/start", Some(&payload)) {
                    Ok(_) => {
                        is_streaming.store(true, Ordering::SeqCst);
                        update_ui(true, "Connected", "");
                    }
                    Err(err) => {
                        is_streaming.store(false, Ordering::SeqCst);
                        if let Some(s_row) = stream_row_weak.upgrade() {
                            s_row.set_title("STREAM START FAILED");
                        }
                        if let Some(row) = logs_row_weak.upgrade() {
                            row.set_subtitle(&glib::markup_escape_text(&err));
                        }
                        if let Some(st_row) = wifi_status_weak.upgrade() {
                            st_row.set_subtitle(&glib::markup_escape_text(&err));
                        }
                    }
                }
            }
        }
    };

    let ssh_clone = start_stop_handler.clone();
    ui.btn_stream_action.connect_clicked(move |_| {
        ssh_clone();
    });

    let ssh_preview = start_stop_handler.clone();
    let is_streaming_for_preview = is_streaming_state.clone();
    let preview_child: Rc<RefCell<Option<std::process::Child>>> = Rc::new(RefCell::new(None));
    let preview_child_clone = preview_child.clone();
    let preview_dev_path = runtime_cfg.video_device_path();
    let startup_wait_ms = runtime_cfg.startup_wait_ms;

    ui.btn_preview.connect_clicked(move |_| {
        if let Some(mut child) = preview_child_clone.borrow_mut().take()
            && child.try_wait().ok() == Some(None)
        {
            let _ = child.kill();
            let _ = child.wait();
            return;
        }

        let is_running = is_streaming_for_preview.load(Ordering::SeqCst);
        if is_running {
            *preview_child_clone.borrow_mut() = spawn_preview_viewer(&preview_dev_path);
        } else {
            ssh_preview();
            let pc_ref = preview_child_clone.clone();
            let dev_clone = preview_dev_path.clone();
            glib::timeout_add_local_once(
                std::time::Duration::from_millis(startup_wait_ms),
                move || {
                    *pc_ref.borrow_mut() = spawn_preview_viewer(&dev_clone);
                },
            );
        }
    });

    // Switches & user config persistence
    let ucfg_as = user_cfg.clone();
    ui.switch_auto_start.connect_active_notify(move |sw| {
        ucfg_as.borrow_mut().auto_start = sw.is_active();
        let _ = ucfg_as.borrow().save();
    });

    let ucfg_rot = user_cfg.clone();
    let client_rot = api_client.clone();
    ui.combo_rotation.connect_selected_notify(move |combo| {
        let rot = match combo.selected() {
            1 => 90,
            2 => 180,
            3 => 270,
            _ => 0,
        };
        ucfg_rot.borrow_mut().rotation = rot;
        ucfg_rot.borrow_mut().flip_v = rot == 180;
        let _ = ucfg_rot.borrow().save();
        let _ = client_rot.post(
            "/api/set-rotation",
            Some(&serde_json::json!({ "rotation": rot })),
        );
    });

    let is_up_fliph = is_updating.clone();
    let ucfg_fliph = user_cfg.clone();
    let client_fliph = api_client.clone();
    ui.switch_flip_h.connect_active_notify(move |sw| {
        ucfg_fliph.borrow_mut().flip_h = sw.is_active();
        let _ = ucfg_fliph.borrow().save();
        if !is_up_fliph.load(Ordering::SeqCst) {
            let _ = client_fliph.post("/api/toggle-flip-h", None);
        }
    });

    let is_up_inv = is_updating.clone();
    let ucfg_inv = user_cfg.clone();
    let client_inv = api_client.clone();
    ui.switch_invert.connect_active_notify(move |sw| {
        ucfg_inv.borrow_mut().invert = sw.is_active();
        let _ = ucfg_inv.borrow().save();
        if !is_up_inv.load(Ordering::SeqCst) {
            let _ = client_inv.post("/api/toggle-invert", None);
        }
    });

    let ucfg_torch = user_cfg.clone();
    ui.switch_torch.connect_active_notify(move |sw| {
        ucfg_torch.borrow_mut().torch = sw.is_active();
        let _ = ucfg_torch.borrow().save();
    });

    let ucfg_res = user_cfg.clone();
    ui.combo_resolution.connect_selected_notify(move |combo| {
        let res = match combo.selected() {
            1 => "1280x720",
            2 => "3840x2160",
            3 => "2560x1440",
            _ => "1920x1080",
        };
        ucfg_res.borrow_mut().resolution = res.to_string();
        let _ = ucfg_res.borrow().save();
    });

    let ucfg_crop = user_cfg.clone();
    ui.combo_crop.connect_selected_notify(move |combo| {
        let (crop, ar) = match combo.selected() {
            1 => (None, Some("16:9")),
            2 => (None, Some("4:3")),
            3 => (None, Some("1:1")),
            4 => (Some("1920:1080:0:0"), None),
            _ => (None, None),
        };
        ucfg_crop.borrow_mut().crop = crop.map(|s| s.to_string());
        ucfg_crop.borrow_mut().camera_ar = ar.map(|s| s.to_string());
        let _ = ucfg_crop.borrow().save();
    });

    let ucfg_lens = user_cfg.clone();
    ui.combo_camera_lens.connect_selected_notify(move |combo| {
        let sel = combo.selected();
        if sel == 0 {
            ucfg_lens.borrow_mut().camera_id = None;
        } else if let Some(item) = combo
            .model()
            .and_then(|m| m.downcast::<gtk4::StringList>().ok())
            && let Some(str_val) = item.string(sel)
            && let Some(id_str) = str_val
                .strip_prefix("Camera ")
                .and_then(|s| s.split_whitespace().next())
        {
            ucfg_lens.borrow_mut().camera_id = Some(id_str.to_string());
        }
        let _ = ucfg_lens.borrow().save();
    });

    // Camera facing buttons
    let rear_btn_weak = ui.btn_camera_rear.downgrade();
    let front_btn_weak = ui.btn_camera_front.downgrade();
    let ucfg_rear = user_cfg.clone();
    let client_rear = api_client.clone();
    ui.btn_camera_rear.connect_clicked(move |_| {
        if let (Some(rear), Some(front)) = (rear_btn_weak.upgrade(), front_btn_weak.upgrade()) {
            rear.add_css_class("suggested-action");
            front.remove_css_class("suggested-action");
            ucfg_rear.borrow_mut().facing = "back".to_string();
            let _ = ucfg_rear.borrow().save();
            let _ = client_rear.post(
                "/api/set-facing",
                Some(&serde_json::json!({ "facing": "back" })),
            );
        }
    });

    let rear_btn_weak2 = ui.btn_camera_rear.downgrade();
    let front_btn_weak2 = ui.btn_camera_front.downgrade();
    let ucfg_front = user_cfg.clone();
    let client_front = api_client.clone();
    ui.btn_camera_front.connect_clicked(move |_| {
        if let (Some(rear), Some(front)) = (rear_btn_weak2.upgrade(), front_btn_weak2.upgrade()) {
            front.add_css_class("suggested-action");
            rear.remove_css_class("suggested-action");
            ucfg_front.borrow_mut().facing = "front".to_string();
            let _ = ucfg_front.borrow().save();
            let _ = client_front.post(
                "/api/set-facing",
                Some(&serde_json::json!({ "facing": "front" })),
            );
        }
    });

    // Wi-Fi ADB actions
    let wifi_entry_weak_click = ui.wifi_entry.downgrade();
    let wifi_status_weak_click = ui.wifi_status_row.downgrade();
    let btn_wifi_conn_weak_click = ui.btn_wifi_connect.downgrade();
    let ucfg_wifi = user_cfg.clone();
    let client_wifi = api_client.clone();
    let default_tcpip = runtime_cfg.adb_tcpip_port;
    ui.btn_wifi_connect.connect_clicked(move |_| {
        if let (Some(entry), Some(status_row), Some(btn)) = (
            wifi_entry_weak_click.upgrade(),
            wifi_status_weak_click.upgrade(),
            btn_wifi_conn_weak_click.upgrade(),
        ) {
            let is_disconnect = btn.label().as_deref() == Some("Disconnect Wi-Fi");
            if is_disconnect {
                btn.set_sensitive(false);
                status_row.set_subtitle("Disconnecting wireless ADB...");
                let _ = client_wifi.post("/api/disconnect-wifi", None);
                status_row.set_title("WI-FI DISCONNECTED");
                status_row.set_subtitle("Wireless link disconnected.");
                btn.set_label("Connect Wi-Fi");
                btn.remove_css_class("destructive-action");
                btn.add_css_class("suggested-action");
                btn.set_sensitive(true);
                return;
            }

            let addr = entry.text().trim().to_string();
            if addr.is_empty() {
                status_row.set_subtitle(&format!(
                    "Please enter phone IP (e.g. 192.168.1.50:{default_tcpip})"
                ));
                return;
            }
            btn.set_sensitive(false);
            status_row.set_subtitle(&format!("Connecting to {addr}..."));
            let full_addr = if addr.contains(':') {
                addr.clone()
            } else {
                format!("{addr}:{default_tcpip}")
            };
            ucfg_wifi.borrow_mut().remember_ip(&full_addr);
            let _ = ucfg_wifi.borrow().save();
            match client_wifi.post(
                "/api/connect-wifi",
                Some(&serde_json::json!({ "address": full_addr })),
            ) {
                Ok(val) => {
                    let msg = val["message"].as_str().unwrap_or("Connected");
                    status_row.set_title("● WI-FI CONNECTED");
                    status_row.set_subtitle(msg);
                    btn.set_label("Disconnect Wi-Fi");
                    btn.remove_css_class("suggested-action");
                    btn.add_css_class("destructive-action");
                    btn.set_sensitive(true);
                }
                Err(e) => {
                    status_row.set_title("WI-FI DISCONNECTED");
                    status_row.set_subtitle(&format!("Connection failed: {e}"));
                    btn.set_label("Connect Wi-Fi");
                    btn.remove_css_class("destructive-action");
                    btn.add_css_class("suggested-action");
                    btn.set_sensitive(true);
                }
            }
        }
    });

    let wifi_status_tcpip = ui.wifi_status_row.downgrade();
    let client_tcpip = api_client.clone();
    ui.btn_wifi_tcpip.connect_clicked(move |_| {
        if let Some(status_row) = wifi_status_tcpip.upgrade() {
            status_row.set_subtitle(&format!("Enabling TCP/IP mode on port {default_tcpip}..."));
            match client_tcpip.post(
                "/api/enable-tcpip",
                Some(&serde_json::json!({ "port": default_tcpip })),
            ) {
                Ok(val) => {
                    let msg = val["message"].as_str().unwrap_or("TCP/IP enabled");
                    status_row.set_subtitle(&format!("{msg}. You can now unplug USB!"));
                }
                Err(e) => {
                    status_row.set_subtitle(&format!("Failed: {e}. Is phone plugged via USB?"));
                }
            }
        }
    });

    let ucfg_entry = user_cfg.clone();
    ui.wifi_entry.connect_changed(move |entry| {
        let text = entry.text().trim().to_string();
        if !text.is_empty() && (text.contains('.') || text.contains(':')) {
            ucfg_entry.borrow_mut().remember_ip(&text);
            let _ = ucfg_entry.borrow().save();
        }
    });

    let btn_wifi_conn_for_enter = ui.btn_wifi_connect.downgrade();
    ui.wifi_entry.connect_activate(move |_| {
        if let Some(btn) = btn_wifi_conn_for_enter.upgrade() {
            btn.emit_clicked();
        }
    });

    // Refresh button triggers non-blocking poll with camera cache refresh
    let poll_for_refresh = trigger_async_poll.clone();
    ui.refresh_btn.connect_clicked(move |_| {
        poll_for_refresh(true);
    });

    // Periodic non-blocking telemetry timer
    let poll_for_timer = trigger_async_poll.clone();
    let dev_row_alive = ui.device_row.downgrade();
    let poll_interval = runtime_cfg.poll_interval_ms.max(250);
    glib::timeout_add_local(std::time::Duration::from_millis(poll_interval), move || {
        if dev_row_alive.upgrade().is_none() {
            return glib::ControlFlow::Break;
        }
        poll_for_timer(false);
        glib::ControlFlow::Continue
    });

    // Keyboard Shortcuts
    let key_controller = gtk4::EventControllerKey::new();
    let win_weak_key = ui.window.downgrade();
    let btn_action_key = ui.btn_stream_action.downgrade();
    key_controller.connect_key_pressed(move |_controller, key, _keycode, _modifier| match key {
        gtk4::gdk::Key::Escape | gtk4::gdk::Key::q => {
            if let Some(win) = win_weak_key.upgrade() {
                win.close();
            }
            glib::Propagation::Stop
        }
        gtk4::gdk::Key::space => {
            if let Some(btn) = btn_action_key.upgrade() {
                btn.emit_clicked();
            }
            glib::Propagation::Stop
        }
        _ => glib::Propagation::Proceed,
    });
    ui.window.add_controller(key_controller);

    // Auto-start webcam if configured via config.toml or --auto-start CLI flag
    if initial_cfg.auto_start || runtime_cfg.auto_start {
        let btn_auto = ui.btn_stream_action.clone();
        glib::timeout_add_local_once(std::time::Duration::from_millis(500), move || {
            btn_auto.emit_clicked();
        });
    }

    // Window Close Request: ensure clean teardown of virtual device and preview player
    let preview_child_close = preview_child.clone();
    let client_close = api_client;
    ui.window.connect_close_request(move |_| {
        let _ = &theme_monitors;
        if let Some(mut child) = preview_child_close.borrow_mut().take() {
            let _ = child.kill();
        }
        let _ = client_close.post("/api/stop", None);
        glib::Propagation::Proceed
    });

    ui.window
}

pub fn find_widget_by_name<W: glib::object::IsA<gtk4::Widget>>(
    root: &gtk4::Widget,
    name: &str,
) -> Option<W> {
    if root.widget_name() == name {
        return root.clone().downcast::<W>().ok();
    }
    let mut child = root.first_child();
    while let Some(c) = child {
        if let Some(found) = find_widget_by_name::<W>(&c, name) {
            return Some(found);
        }
        child = c.next_sibling();
    }
    None
}
