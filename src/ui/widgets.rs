use adw::prelude::*;

use crate::config::{AppConfig, UserStateConfig, build_info};

pub struct UiWidgets {
    pub window: adw::ApplicationWindow,
    pub refresh_btn: gtk4::Button,
    pub stream_row: adw::ActionRow,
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
    let dev_path = runtime_cfg.video_device_path();

    // 1. Virtual Webcam Device Group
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

    // 2. Smartphone Device & Wireless Connection Group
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
    dev_suffix_box.append(&refresh_btn);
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

    // 3. Camera Selection & Sensor Group
    let camera_group = adw::PreferencesGroup::builder()
        .title("Camera Selection &amp; Sensor")
        .name("group-camera")
        .build();

    let facing_row = adw::ActionRow::builder()
        .title("Camera Facing")
        .subtitle("Select rear primary or front selfie camera")
        .build();

    let is_facing_front = initial_cfg.facing == "front";
    let btn_camera_rear = gtk4::Button::builder()
        .name("btn-camera-rear")
        .label("Rear (Back)")
        .valign(gtk4::Align::Center)
        .css_classes(if !is_facing_front {
            vec!["suggested-action"]
        } else {
            vec![]
        })
        .build();

    let btn_camera_front = gtk4::Button::builder()
        .name("btn-camera-front")
        .label("Selfie (Front)")
        .valign(gtk4::Align::Center)
        .css_classes(if is_facing_front {
            vec!["suggested-action"]
        } else {
            vec![]
        })
        .build();

    let facing_btn_box = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    facing_btn_box.append(&btn_camera_rear);
    facing_btn_box.append(&btn_camera_front);
    facing_row.add_suffix(&facing_btn_box);
    camera_group.add(&facing_row);

    let lens_strings = gtk4::StringList::new(&["Default Camera"]);
    let combo_camera_lens = adw::ComboRow::builder()
        .name("combo-camera-lens")
        .title("Specific Lens Sensor")
        .model(&lens_strings)
        .build();
    camera_group.add(&combo_camera_lens);
    page.add(&camera_group);

    // 4. Geometry, Cut & Resize Group
    let geom_group = adw::PreferencesGroup::builder()
        .title("Cut (Crop) &amp; Resize")
        .name("group-geometry")
        .build();

    let res_strings = gtk4::StringList::new(&[
        "1920x1080 (1080p FHD)",
        "1280x720 (720p HD)",
        "3840x2160 (4K UHD)",
        "2560x1440 (2K QHD)",
    ]);
    let initial_res_idx = match initial_cfg.resolution.as_str() {
        "1280x720" => 1,
        "3840x2160" => 2,
        "2560x1440" => 3,
        _ => 0,
    };
    let combo_resolution = adw::ComboRow::builder()
        .name("combo-resolution")
        .title("Resolution (Resize)")
        .model(&res_strings)
        .selected(initial_res_idx)
        .build();
    geom_group.add(&combo_resolution);

    let crop_strings = gtk4::StringList::new(&[
        "Full Sensor (Native)",
        "16:9 Widescreen Crop",
        "4:3 Standard Crop",
        "1:1 Square (Avatar)",
        "Custom 1080p Center Cut",
    ]);
    let initial_crop_idx = match initial_cfg
        .crop
        .as_deref()
        .or(initial_cfg.camera_ar.as_deref())
    {
        Some("16:9") => 1,
        Some("4:3") => 2,
        Some("1:1") => 3,
        Some("custom") | Some("1920:1080:0:0") => 4,
        _ => 0,
    };
    let combo_crop = adw::ComboRow::builder()
        .name("combo-crop")
        .title("Framing / Cut (Crop)")
        .model(&crop_strings)
        .selected(initial_crop_idx)
        .build();
    geom_group.add(&combo_crop);
    page.add(&geom_group);

    // 5. Transformations & Filters Group
    let fx_group = adw::PreferencesGroup::builder()
        .title("Transform, Invert &amp; Filters")
        .name("group-transforms")
        .build();

    let rotation_strings = gtk4::StringList::new(&[
        "0° (Normal)",
        "90° (Clockwise)",
        "180° (Inverted)",
        "270° (Counter-Clockwise)",
    ]);
    let initial_rot_idx = match initial_cfg.rotation {
        90 => 1,
        180 => 2,
        270 => 3,
        _ => {
            if initial_cfg.flip_v {
                2
            } else {
                0
            }
        }
    };
    let combo_rotation = adw::ComboRow::builder()
        .name("combo-rotation")
        .title("Rotation Angle")
        .subtitle("Clockwise camera sensor rotation (0°, 90°, 180°, 270°)")
        .model(&rotation_strings)
        .selected(initial_rot_idx)
        .build();
    fx_group.add(&combo_rotation);

    let switch_flip_h = gtk4::Switch::builder()
        .name("switch-flip-h")
        .active(initial_cfg.flip_h)
        .valign(gtk4::Align::Center)
        .build();
    let row_flip_h = adw::ActionRow::builder()
        .title("Mirror (Flip Horizontal)")
        .subtitle("Natural webcam orientation")
        .activatable_widget(&switch_flip_h)
        .build();
    row_flip_h.add_suffix(&switch_flip_h);
    fx_group.add(&row_flip_h);

    let switch_invert = gtk4::Switch::builder()
        .name("switch-invert")
        .active(initial_cfg.invert)
        .valign(gtk4::Align::Center)
        .build();
    let row_invert = adw::ActionRow::builder()
        .title("Invert Colors (Negative)")
        .subtitle("Hardware ffmpeg color inversion filter")
        .activatable_widget(&switch_invert)
        .build();
    row_invert.add_suffix(&switch_invert);
    fx_group.add(&row_invert);

    let switch_torch = gtk4::Switch::builder()
        .name("switch-torch")
        .active(initial_cfg.torch)
        .valign(gtk4::Align::Center)
        .build();
    let row_torch = adw::ActionRow::builder()
        .title("Camera Torch (Flashlight)")
        .subtitle("Rear lens studio lighting")
        .activatable_widget(&switch_torch)
        .build();
    row_torch.add_suffix(&switch_torch);
    fx_group.add(&row_torch);
    page.add(&fx_group);

    // 6. Live Console, Diagnostics & Build Metadata
    let logs_group = adw::PreferencesGroup::builder()
        .title("Logs &amp; Diagnostics")
        .description("Press ESC or 'q' to stop &amp; detach. Space to toggle stream.")
        .name("group-logs")
        .build();

    let logs_row = adw::ActionRow::builder()
        .name("row-logs")
        .title("Recent Activity")
        .subtitle("Ready")
        .build();
    logs_group.add(&logs_row);

    let build_row = adw::ActionRow::builder()
        .name("row-build-info")
        .title("Build Info")
        .subtitle(info.short_label())
        .build();
    let release_link_btn = gtk4::LinkButton::builder()
        .name("link-release")
        .uri(&info.release_url)
        .label("Release ↗")
        .valign(gtk4::Align::Center)
        .build();
    build_row.add_suffix(&release_link_btn);
    logs_group.add(&build_row);
    page.add(&logs_group);

    let content_box = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    content_box.append(&header);
    content_box.append(&page);
    window.set_content(Some(&content_box));

    UiWidgets {
        window,
        refresh_btn,
        stream_row,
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
