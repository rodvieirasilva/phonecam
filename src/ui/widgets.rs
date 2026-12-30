use adw::prelude::*;

use crate::config::{AppConfig, UserStateConfig, build_info};
use crate::ui::widgets_camera::{
    CameraWidgets, build_camera_and_fx_groups, build_logs_and_build_group,
};

pub struct UiWidgets {
    pub window: adw::ApplicationWindow,
    pub refresh_btn: gtk4::Button,
    pub stream_row: adw::ActionRow,
    pub compatibility_row: adw::ActionRow,
    pub btn_stream_action: gtk4::Button,
    pub btn_preview: gtk4::Button,
    pub switch_auto_start: gtk4::Switch,
    pub device_row: adw::ActionRow,
    pub battery_label: gtk4::Label,
    pub wifi_entry: gtk4::Entry,
    pub btn_wifi_connect: gtk4::Button,
    pub btn_wifi_tcpip: gtk4::Button,
    pub wifi_status_row: adw::ActionRow,
    pub btn_camera_rear: gtk4::Button,
    pub btn_camera_front: gtk4::Button,
    pub combo_camera_lens: adw::ComboRow,
    pub combo_resolution: adw::ComboRow,
    pub combo_crop: adw::ComboRow,
    pub combo_rotation: adw::ComboRow,
    pub switch_flip_h: gtk4::Switch,
    pub switch_invert: gtk4::Switch,
    pub switch_torch: gtk4::Switch,
    pub logs_row: adw::ActionRow,
}

pub fn build_widgets(
    app: Option<&adw::Application>,
    runtime_cfg: &AppConfig,
    initial_cfg: &UserStateConfig,
) -> UiWidgets {
    let info = build_info();
    let window_title = format!("PhoneCam v{} — Smartphone Virtual Webcam", info.version);
    let mut builder = adw::ApplicationWindow::builder()
        .title(&window_title)
        .icon_name("phonecam")
        .default_width(560)
        .default_height(780);
    if let Some(a) = app {
        builder = builder.application(a);
    }
    let window = builder.build();
    window.set_widget_name("window-main");

    let header = adw::HeaderBar::new();
    let title = adw::WindowTitle::new(
        &format!("PhoneCam v{}", info.version),
        "Studio Smartphone Webcam for Omarchy",
    );
    header.set_title_widget(Some(&title));

    let refresh_btn = gtk4::Button::builder()
        .name("btn-refresh")
        .icon_name("view-refresh-symbolic")
        .tooltip_text("Refresh device, cameras & logs")
        .valign(gtk4::Align::Center)
        .build();

    let page = adw::PreferencesPage::new();
    let (stream_row, compatibility_row, btn_stream_action, btn_preview, switch_auto_start) =
        build_stream_group(&page, runtime_cfg, initial_cfg);
    let (device_row, battery_label, wifi_entry, btn_wifi_connect, btn_wifi_tcpip, wifi_status_row) =
        build_device_group(&page, &refresh_btn, runtime_cfg, initial_cfg);
    let CameraWidgets {
        btn_camera_rear,
        btn_camera_front,
        combo_camera_lens,
        combo_resolution,
        combo_crop,
        combo_rotation,
        switch_flip_h,
        switch_invert,
        switch_torch,
    } = build_camera_and_fx_groups(&page, runtime_cfg);
    let logs_row = build_logs_and_build_group(&page, &info);

    let content_box = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    content_box.append(&header);
    content_box.append(&page);
    window.set_content(Some(&content_box));

    UiWidgets {
        window,
        refresh_btn,
        stream_row,
        compatibility_row,
        btn_stream_action,
        btn_preview,
        switch_auto_start,
        device_row,
        battery_label,
        wifi_entry,
        btn_wifi_connect,
        btn_wifi_tcpip,
        wifi_status_row,
        btn_camera_rear,
        btn_camera_front,
        combo_camera_lens,
        combo_resolution,
        combo_crop,
        combo_rotation,
        switch_flip_h,
        switch_invert,
        switch_torch,
        logs_row,
    }
}

fn build_stream_group(
    page: &adw::PreferencesPage,
    runtime_cfg: &AppConfig,
    initial_cfg: &UserStateConfig,
) -> (
    adw::ActionRow,
    adw::ActionRow,
    gtk4::Button,
    gtk4::Button,
    gtk4::Switch,
) {
    let dev_path = runtime_cfg.video_device_path();
    let stream_group = adw::PreferencesGroup::builder()
        .title(format!("Virtual Device {dev_path}"))
        .name("group-stream")
        .build();

    let stream_row = adw::ActionRow::builder()
        .name("text-stream-status")
        .title("VIRTUAL CAMERA OFFLINE")
        .subtitle(format!("Device node: {dev_path} (v4l2loopback)"))
        .build();

    let btn_stream_action = gtk4::Button::builder()
        .name("btn-stream-action")
        .label("Start Webcam")
        .valign(gtk4::Align::Center)
        .css_classes(["suggested-action"])
        .tooltip_text("Start virtual camera stream (auto-connects to saved Wi-Fi if needed)")
        .build();

    let btn_preview = gtk4::Button::builder()
        .name("btn-preview")
        .label("Preview")
        .valign(gtk4::Align::Center)
        .tooltip_text(format!("Open real-time desktop preview of {dev_path}"))
        .build();

    let stream_btn_box = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    stream_btn_box.append(&btn_stream_action);
    stream_btn_box.append(&btn_preview);
    stream_row.add_suffix(&stream_btn_box);
    stream_group.add(&stream_row);

    let compatibility_icon = gtk4::Image::builder()
        .icon_name("dialog-warning-symbolic")
        .valign(gtk4::Align::Start)
        .margin_top(4)
        .build();
    let compatibility_row = adw::ActionRow::builder()
        .name("row-compatibility-notice")
        .title(crate::adb::UNSUPPORTED_ANDROID_HEADLINE)
        .subtitle("")
        .title_lines(0)
        .subtitle_lines(0)
        .visible(false)
        .build();
    compatibility_row.add_prefix(&compatibility_icon);
    stream_group.add(&compatibility_row);

    let switch_auto_start = gtk4::Switch::builder()
        .name("switch-auto-start")
        .active(initial_cfg.auto_start || runtime_cfg.auto_start)
        .valign(gtk4::Align::Center)
        .build();

    let row_auto_start = adw::ActionRow::builder()
        .name("row-auto-start")
        .title("Auto-start Webcam on Launch")
        .subtitle("Automatically activate camera stream when PhoneCam opens")
        .activatable_widget(&switch_auto_start)
        .build();
    row_auto_start.add_suffix(&switch_auto_start);
    stream_group.add(&row_auto_start);
    page.add(&stream_group);

    (
        stream_row,
        compatibility_row,
        btn_stream_action,
        btn_preview,
        switch_auto_start,
    )
}

fn build_device_group(
    page: &adw::PreferencesPage,
    refresh_btn: &gtk4::Button,
    runtime_cfg: &AppConfig,
    initial_cfg: &UserStateConfig,
) -> (
    adw::ActionRow,
    gtk4::Label,
    gtk4::Entry,
    gtk4::Button,
    gtk4::Button,
    adw::ActionRow,
) {
    let device_group = adw::PreferencesGroup::builder()
        .title("Smartphone Device")
        .description("USB-C or Wireless ADB Connection")
        .name("group-device")
        .build();

    let device_row = adw::ActionRow::builder()
        .name("text-device-name")
        .title("Detecting Smartphone...")
        .subtitle("Connect phone via USB-C or Wi-Fi ADB")
        .build();

    let battery_label = gtk4::Label::builder()
        .name("text-battery")
        .label("")
        .css_classes(["dim-label"])
        .valign(gtk4::Align::Center)
        .build();

    let dev_suffix_box = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    dev_suffix_box.append(&battery_label);
    dev_suffix_box.append(refresh_btn);
    device_row.add_suffix(&dev_suffix_box);
    device_group.add(&device_row);

    let default_tcpip = runtime_cfg.adb_tcpip_port;
    let wifi_entry = gtk4::Entry::builder()
        .name("input-wifi-address")
        .placeholder_text(format!("192.168.1.50:{default_tcpip}"))
        .text(&initial_cfg.last_ip)
        .valign(gtk4::Align::Center)
        .hexpand(true)
        .build();

    let wifi_entry_row = adw::ActionRow::builder()
        .title("Wireless IP:Port")
        .activatable_widget(&wifi_entry)
        .build();
    wifi_entry_row.add_suffix(&wifi_entry);
    device_group.add(&wifi_entry_row);

    let wifi_actions_row = adw::ActionRow::builder()
        .name("row-wifi-actions")
        .title("Wireless Pairing Actions")
        .build();

    let btn_wifi_connect = gtk4::Button::builder()
        .name("btn-wifi-connect")
        .label("Connect Wi-Fi")
        .valign(gtk4::Align::Center)
        .css_classes(["suggested-action"])
        .build();

    let btn_wifi_tcpip = gtk4::Button::builder()
        .name("btn-wifi-tcpip")
        .label("Enable USB TCP/IP")
        .valign(gtk4::Align::Center)
        .tooltip_text(format!(
            "Switches USB-connected phone to port {default_tcpip} for wireless disconnection"
        ))
        .build();

    let wifi_btn_box = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    wifi_btn_box.append(&btn_wifi_tcpip);
    wifi_btn_box.append(&btn_wifi_connect);
    wifi_actions_row.add_suffix(&wifi_btn_box);
    device_group.add(&wifi_actions_row);

    let doc_link_row = adw::ActionRow::builder()
        .name("row-adb-docs")
        .title("Setup Guide")
        .subtitle("Learn how to enable USB Debugging &amp; Wireless ADB on Android")
        .build();

    let doc_link_btn = gtk4::LinkButton::builder()
        .name("link-adb-docs")
        .uri(initial_cfg.resolved_docs_url())
        .label("View Guide ↗")
        .valign(gtk4::Align::Center)
        .build();
    doc_link_row.add_suffix(&doc_link_btn);
    device_group.add(&doc_link_row);

    let wifi_status_row = adw::ActionRow::builder()
        .name("text-wifi-status")
        .title("WI-FI DISCONNECTED")
        .subtitle("Connect phone via USB once and click 'Enable USB TCP/IP', then unplug cable and click 'Connect Wi-Fi'.")
        .build();
    device_group.add(&wifi_status_row);
    page.add(&device_group);

    (
        device_row,
        battery_label,
        wifi_entry,
        btn_wifi_connect,
        btn_wifi_tcpip,
        wifi_status_row,
    )
}
