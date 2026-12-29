use adw::prelude::*;
use gtk4::glib;
use std::cell::RefCell;
use std::rc::Rc;

use crate::config::{AppConfig, UserStateConfig};
use crate::ui::client::LocalApiClient;
use crate::ui::widgets::UiWidgets;

pub fn wire_wifi_actions(
    ui: &UiWidgets,
    runtime_cfg: &AppConfig,
    api_client: &LocalApiClient,
    user_cfg: Rc<RefCell<UserStateConfig>>,
) {
    let wifi_entry_weak = ui.wifi_entry.downgrade();
    let wifi_status_weak = ui.wifi_status_row.downgrade();
    let btn_wifi_weak = ui.btn_wifi_connect.downgrade();
    let ucfg_wifi = user_cfg.clone();
    let client_wifi = api_client.clone();
    let default_tcpip = runtime_cfg.adb_tcpip_port;

    ui.btn_wifi_connect.connect_clicked(move |_| {
        let (Some(entry), Some(status_row), Some(btn)) = (
            wifi_entry_weak.upgrade(),
            wifi_status_weak.upgrade(),
            btn_wifi_weak.upgrade(),
        ) else {
            return;
        };

        if btn.label().as_deref() == Some("Disconnect Wi-Fi") {
            btn.set_sensitive(false);
            status_row.set_subtitle("Disconnecting wireless ADB...");
            let status_cb = wifi_status_weak.clone();
            let btn_cb = btn_wifi_weak.clone();
            client_wifi.post_async("/api/disconnect-wifi", None, move |res| {
                if let (Some(sr), Some(b)) = (status_cb.upgrade(), btn_cb.upgrade()) {
                    match res {
                        Ok(_) => {
                            sr.set_title("WI-FI DISCONNECTED");
                            sr.set_subtitle("Wireless link disconnected.");
                            b.set_label("Connect Wi-Fi");
                            b.remove_css_class("destructive-action");
                            b.add_css_class("suggested-action");
                        }
                        Err(e) => {
                            sr.set_subtitle(&glib::markup_escape_text(&format!(
                                "Disconnect failed: {e}"
                            )));
                        }
                    }
                    b.set_sensitive(true);
                }
            });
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
        status_row.set_subtitle(&glib::markup_escape_text(&format!(
            "Connecting to {addr}..."
        )));
        let full_addr = if addr.contains(':') {
            addr
        } else {
            format!("{addr}:{default_tcpip}")
        };
        ucfg_wifi.borrow_mut().remember_ip(&full_addr);
        let _ = ucfg_wifi.borrow().save();

        let status_cb = wifi_status_weak.clone();
        let btn_cb = btn_wifi_weak.clone();
        client_wifi.post_async(
            "/api/connect-wifi",
            Some(serde_json::json!({ "address": full_addr })),
            move |res| {
                let (Some(sr), Some(b)) = (status_cb.upgrade(), btn_cb.upgrade()) else {
                    return;
                };
                match res {
                    Ok(val) => {
                        sr.set_title("● WI-FI CONNECTED");
                        let msg = val["message"].as_str().unwrap_or("Connected");
                        sr.set_subtitle(&glib::markup_escape_text(msg));
                        b.set_label("Disconnect Wi-Fi");
                        b.remove_css_class("suggested-action");
                        b.add_css_class("destructive-action");
                    }
                    Err(e) => {
                        sr.set_title("WI-FI DISCONNECTED");
                        sr.set_subtitle(&glib::markup_escape_text(&format!(
                            "Connection failed: {e}"
                        )));
                        b.set_label("Connect Wi-Fi");
                        b.remove_css_class("destructive-action");
                        b.add_css_class("suggested-action");
                    }
                }
                b.set_sensitive(true);
            },
        );
    });

    let wifi_status_tcpip = ui.wifi_status_row.downgrade();
    let client_tcpip = api_client.clone();
    ui.btn_wifi_tcpip.connect_clicked(move |_| {
        if let Some(status_row) = wifi_status_tcpip.upgrade() {
            status_row.set_subtitle(&format!("Enabling TCP/IP mode on port {default_tcpip}..."));
            let status_cb = wifi_status_tcpip.clone();
            client_tcpip.post_async(
                "/api/enable-tcpip",
                Some(serde_json::json!({ "port": default_tcpip })),
                move |res| {
                    if let Some(sr) = status_cb.upgrade() {
                        match res {
                            Ok(val) => {
                                let msg = val["message"].as_str().unwrap_or("TCP/IP enabled");
                                sr.set_subtitle(&glib::markup_escape_text(&format!(
                                    "{msg}. You can now unplug USB!"
                                )));
                            }
                            Err(e) => {
                                sr.set_subtitle(&glib::markup_escape_text(&format!(
                                    "Failed: {e}. Is phone plugged via USB?"
                                )));
                            }
                        }
                    }
                },
            );
        }
    });

    let btn_wifi_enter = ui.btn_wifi_connect.downgrade();
    ui.wifi_entry.connect_activate(move |_| {
        if let Some(btn) = btn_wifi_enter.upgrade() {
            btn.emit_clicked();
        }
    });
}
