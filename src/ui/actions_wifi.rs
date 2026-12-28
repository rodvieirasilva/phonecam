use adw::prelude::*;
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
            addr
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
                status_row.set_title("● WI-FI CONNECTED");
                status_row.set_subtitle(val["message"].as_str().unwrap_or("Connected"));
                btn.set_label("Disconnect Wi-Fi");
                btn.remove_css_class("suggested-action");
                btn.add_css_class("destructive-action");
            }
            Err(e) => {
                status_row.set_title("WI-FI DISCONNECTED");
                status_row.set_subtitle(&format!("Connection failed: {e}"));
                btn.set_label("Connect Wi-Fi");
                btn.remove_css_class("destructive-action");
                btn.add_css_class("suggested-action");
            }
        }
        btn.set_sensitive(true);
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

    let ucfg_entry = user_cfg;
    ui.wifi_entry.connect_changed(move |entry| {
        let text = entry.text().trim().to_string();
        if !text.is_empty() && (text.contains('.') || text.contains(':')) {
            ucfg_entry.borrow_mut().remember_ip(&text);
            let _ = ucfg_entry.borrow().save();
        }
    });

    let btn_wifi_enter = ui.btn_wifi_connect.downgrade();
    ui.wifi_entry.connect_activate(move |_| {
        if let Some(btn) = btn_wifi_enter.upgrade() {
            btn.emit_clicked();
        }
    });
}
