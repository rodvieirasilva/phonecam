use adw::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::config::{AppConfig, UserStateConfig};
use crate::ui::client::LocalApiClient;
use crate::ui::widgets::UiWidgets;

pub use crate::ui::actions_stream::wire_stream_and_preview_actions;

pub fn wire_settings_and_wifi_actions(
    ui: &UiWidgets,
    runtime_cfg: &AppConfig,
    api_client: &LocalApiClient,
    user_cfg: Rc<RefCell<UserStateConfig>>,
    is_updating: Arc<AtomicBool>,
) {
    let ucfg_as = user_cfg.clone();
    ui.switch_auto_start.connect_active_notify(move |sw| {
        ucfg_as.borrow_mut().auto_start = sw.is_active();
        let _ = ucfg_as.borrow().save();
    });

    let is_up_rot = is_updating.clone();
    let ucfg_rot = user_cfg.clone();
    let client_rot = api_client.clone();
    ui.combo_rotation.connect_selected_notify(move |combo| {
        if is_up_rot.load(Ordering::SeqCst) {
            return;
        }
        let rot = match combo.selected() {
            1 => 90,
            2 => 180,
            3 => 270,
            _ => 0,
        };
        ucfg_rot.borrow_mut().rotation = rot;
        ucfg_rot.borrow_mut().flip_v = rot == 180;
        let _ = ucfg_rot.borrow().save();
        client_rot.post_async(
            "/api/set-rotation",
            Some(serde_json::json!({ "rotation": rot })),
            |_| {},
        );
    });

    let is_up_fliph = is_updating.clone();
    let ucfg_fliph = user_cfg.clone();
    let client_fliph = api_client.clone();
    ui.switch_flip_h.connect_active_notify(move |sw| {
        ucfg_fliph.borrow_mut().flip_h = sw.is_active();
        let _ = ucfg_fliph.borrow().save();
        if !is_up_fliph.load(Ordering::SeqCst) {
            client_fliph.post_async("/api/toggle-flip-h", None, |_| {});
        }
    });

    let is_up_inv = is_updating.clone();
    let ucfg_inv = user_cfg.clone();
    let client_inv = api_client.clone();
    ui.switch_invert.connect_active_notify(move |sw| {
        ucfg_inv.borrow_mut().invert = sw.is_active();
        let _ = ucfg_inv.borrow().save();
        if !is_up_inv.load(Ordering::SeqCst) {
            client_inv.post_async("/api/toggle-invert", None, |_| {});
        }
    });

    let is_up_torch = is_updating.clone();
    let ucfg_torch = user_cfg.clone();
    let client_torch = api_client.clone();
    ui.switch_torch.connect_active_notify(move |sw| {
        ucfg_torch.borrow_mut().torch = sw.is_active();
        let _ = ucfg_torch.borrow().save();
        if !is_up_torch.load(Ordering::SeqCst) {
            client_torch.post_async("/api/toggle-torch", None, |_| {});
        }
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
        ucfg_crop.borrow_mut().crop = crop.map(str::to_string);
        ucfg_crop.borrow_mut().camera_ar = ar.map(str::to_string);
        let _ = ucfg_crop.borrow().save();
    });

    let is_up_lens = is_updating.clone();
    let ucfg_lens = user_cfg.clone();
    let client_lens = api_client.clone();
    let rear_for_lens = ui.btn_camera_rear.downgrade();
    let front_for_lens = ui.btn_camera_front.downgrade();
    ui.combo_camera_lens.connect_selected_notify(move |combo| {
        if is_up_lens.load(Ordering::SeqCst) {
            return;
        }
        let sel = combo.selected();
        if sel == 0 {
            ucfg_lens.borrow_mut().camera_id = None;
            let facing = ucfg_lens.borrow().facing.clone();
            let _ = ucfg_lens.borrow().save();
            client_lens.post_async(
                "/api/set-facing",
                Some(serde_json::json!({ "facing": facing })),
                |_| {},
            );
        } else if let Some(item) = combo
            .model()
            .and_then(|m| m.downcast::<gtk4::StringList>().ok())
            && let Some(str_val) = item.string(sel)
            && let Some(id_str) = str_val
                .strip_prefix("Camera ")
                .and_then(|s| s.split_whitespace().next())
            && let Ok(cam_id) = id_str.parse::<u32>()
        {
            let facing = if str_val.contains("(front") {
                "front"
            } else if str_val.contains("(external") {
                "external"
            } else {
                "back"
            };
            if let (Some(rear), Some(front)) = (rear_for_lens.upgrade(), front_for_lens.upgrade()) {
                if facing == "front" {
                    front.add_css_class("suggested-action");
                    rear.remove_css_class("suggested-action");
                } else {
                    rear.add_css_class("suggested-action");
                    front.remove_css_class("suggested-action");
                }
            }
            ucfg_lens.borrow_mut().camera_id = Some(id_str.to_string());
            ucfg_lens.borrow_mut().facing = facing.to_string();
            let _ = ucfg_lens.borrow().save();
            client_lens.post_async(
                "/api/select-camera",
                Some(serde_json::json!({ "id": cam_id, "facing": facing })),
                |_| {},
            );
        }
    });

    for (btn, facing, other_btn) in [
        (&ui.btn_camera_rear, "back", &ui.btn_camera_front),
        (&ui.btn_camera_front, "front", &ui.btn_camera_rear),
    ] {
        let this_weak = btn.downgrade();
        let other_weak = other_btn.downgrade();
        let combo_lens_weak = ui.combo_camera_lens.downgrade();
        let is_up_btn = is_updating.clone();
        let ucfg = user_cfg.clone();
        let client = api_client.clone();
        let facing_str = facing.to_string();
        btn.connect_clicked(move |_| {
            if let (Some(this), Some(other)) = (this_weak.upgrade(), other_weak.upgrade()) {
                this.add_css_class("suggested-action");
                other.remove_css_class("suggested-action");
                {
                    let mut cfg = ucfg.borrow_mut();
                    cfg.facing = facing_str.clone();
                    cfg.camera_id = None;
                }
                if let Some(combo) = combo_lens_weak.upgrade() {
                    is_up_btn.store(true, Ordering::SeqCst);
                    combo.set_selected(0);
                    is_up_btn.store(false, Ordering::SeqCst);
                }
                let _ = ucfg.borrow().save();
                client.post_async(
                    "/api/set-facing",
                    Some(serde_json::json!({ "facing": facing_str })),
                    |_| {},
                );
            }
        });
    }

    crate::ui::actions_wifi::wire_wifi_actions(ui, runtime_cfg, api_client, user_cfg);
}
