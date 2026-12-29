use adw::prelude::*;
use gtk4::glib;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tracing::info;

use crate::config::{AppConfig, UserStateConfig};
use crate::ui::actions::{wire_settings_and_wifi_actions, wire_stream_and_preview_actions};
use crate::ui::state::{make_async_poller, make_dynamic_ui_updater};
use crate::ui::widgets::build_widgets;

pub use crate::ui::client::{LocalApiClient, http_get, http_post, parse_http_response};
pub use crate::ui::theme::{ThemePalette, apply_theme, build_theme_css, setup_theme_monitor};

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

    let update_ui = make_dynamic_ui_updater(&ui);
    update_ui(false, "NotFound", "");

    let trigger_poll = make_async_poller(
        &ui,
        api_client.clone(),
        user_cfg.clone(),
        is_streaming_state.clone(),
        is_updating.clone(),
        update_ui.clone(),
    );

    let preview_child = wire_stream_and_preview_actions(
        &ui,
        &runtime_cfg,
        &api_client,
        user_cfg.clone(),
        is_streaming_state,
        trigger_poll.clone(),
    );
    wire_settings_and_wifi_actions(&ui, &runtime_cfg, &api_client, user_cfg, is_updating);

    let poll_for_refresh = trigger_poll.clone();
    ui.refresh_btn
        .connect_clicked(move |_| poll_for_refresh(true));

    let poll_for_timer = trigger_poll;
    let dev_row_alive = ui.device_row.downgrade();
    let poll_interval = runtime_cfg.poll_interval_ms.max(250);
    glib::timeout_add_local(std::time::Duration::from_millis(poll_interval), move || {
        if dev_row_alive.upgrade().is_none() {
            return glib::ControlFlow::Break;
        }
        poll_for_timer(false);
        glib::ControlFlow::Continue
    });

    let key_controller = gtk4::EventControllerKey::new();
    let win_weak_key = ui.window.downgrade();
    let btn_action_key = ui.btn_stream_action.downgrade();
    key_controller.connect_key_pressed(move |_controller, key, _keycode, modifier| {
        let has_accel = modifier.intersects(
            gtk4::gdk::ModifierType::CONTROL_MASK
                | gtk4::gdk::ModifierType::ALT_MASK
                | gtk4::gdk::ModifierType::SUPER_MASK,
        );
        let focus_is_editable = win_weak_key
            .upgrade()
            .and_then(|w| gtk4::prelude::GtkWindowExt::focus(&w))
            .is_some_and(|w| w.is::<gtk4::Editable>());

        match key {
            gtk4::gdk::Key::Escape => {
                if let Some(win) = win_weak_key.upgrade() {
                    if focus_is_editable {
                        gtk4::prelude::GtkWindowExt::set_focus(&win, gtk4::Widget::NONE);
                    } else {
                        win.close();
                    }
                }
                glib::Propagation::Stop
            }
            gtk4::gdk::Key::q if !has_accel && !focus_is_editable => {
                if let Some(win) = win_weak_key.upgrade() {
                    win.close();
                }
                glib::Propagation::Stop
            }
            gtk4::gdk::Key::space if !has_accel && !focus_is_editable => {
                if let Some(btn) = btn_action_key.upgrade() {
                    btn.emit_clicked();
                }
                glib::Propagation::Stop
            }
            _ => glib::Propagation::Proceed,
        }
    });
    ui.window.add_controller(key_controller);

    if initial_cfg.auto_start || runtime_cfg.auto_start {
        let btn_auto = ui.btn_stream_action.clone();
        glib::timeout_add_local_once(std::time::Duration::from_millis(500), move || {
            btn_auto.emit_clicked();
        });
    }

    ui.window.connect_close_request(move |_| {
        let _ = &theme_monitors;
        if let Some(mut child) = preview_child.borrow_mut().take() {
            let _ = child.kill();
            let _ = child.wait();
        }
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
