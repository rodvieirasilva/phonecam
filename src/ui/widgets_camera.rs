use adw::prelude::*;

use crate::config::{BuildInfo, UserStateConfig};

pub struct CameraWidgets {
    pub btn_camera_rear: gtk4::Button,
    pub btn_camera_front: gtk4::Button,
    pub combo_camera_lens: adw::ComboRow,
    pub combo_resolution: adw::ComboRow,
    pub combo_crop: adw::ComboRow,
    pub combo_rotation: adw::ComboRow,
    pub switch_flip_h: gtk4::Switch,
    pub switch_invert: gtk4::Switch,
    pub switch_torch: gtk4::Switch,
}

pub fn build_camera_and_fx_groups(
    page: &adw::PreferencesPage,
    initial_cfg: &UserStateConfig,
) -> CameraWidgets {
    // Camera Selection & Sensor Group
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

    // Geometry, Cut & Resize Group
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

    // Transformations & Filters Group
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
        _ if initial_cfg.flip_v => 2,
        _ => 0,
    };
    let combo_rotation = adw::ComboRow::builder()
        .name("combo-rotation")
        .title("Rotation Angle")
        .subtitle("Clockwise camera sensor rotation (0°, 90°, 180°, 270°)")
        .model(&rotation_strings)
        .selected(initial_rot_idx)
        .build();
    fx_group.add(&combo_rotation);

    let switch_flip_h = add_switch_row(
        &fx_group,
        "switch-flip-h",
        "Mirror (Flip Horizontal)",
        "Natural webcam orientation",
        initial_cfg.flip_h,
    );
    let switch_invert = add_switch_row(
        &fx_group,
        "switch-invert",
        "Invert Colors (Negative)",
        "Hardware ffmpeg color inversion filter",
        initial_cfg.invert,
    );
    let switch_torch = add_switch_row(
        &fx_group,
        "switch-torch",
        "Camera Torch (Flashlight)",
        "Rear lens studio lighting",
        initial_cfg.torch,
    );
    page.add(&fx_group);

    CameraWidgets {
        btn_camera_rear,
        btn_camera_front,
        combo_camera_lens,
        combo_resolution,
        combo_crop,
        combo_rotation,
        switch_flip_h,
        switch_invert,
        switch_torch,
    }
}

fn add_switch_row(
    group: &adw::PreferencesGroup,
    name: &str,
    title: &str,
    subtitle: &str,
    active: bool,
) -> gtk4::Switch {
    let sw = gtk4::Switch::builder()
        .name(name)
        .active(active)
        .valign(gtk4::Align::Center)
        .build();
    let row = adw::ActionRow::builder()
        .title(title)
        .subtitle(subtitle)
        .activatable_widget(&sw)
        .build();
    row.add_suffix(&sw);
    group.add(&row);
    sw
}

pub fn build_logs_and_build_group(page: &adw::PreferencesPage, info: &BuildInfo) -> adw::ActionRow {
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

    logs_row
}
