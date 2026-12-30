use adw::prelude::*;
use gtk4::glib;
use phonecam::ui::gtk_app::*;

#[tokio::test(flavor = "multi_thread")]
async fn test_gtk_ui_shows_friendly_unsupported_android_11_notice_and_recovers() {
    let orig_home = std::env::var("HOME").ok();
    let orig_xdg_config = std::env::var("XDG_CONFIG_HOME").ok();
    let orig_xdg_state = std::env::var("XDG_STATE_HOME").ok();
    let test_dir =
        std::env::temp_dir().join(format!("phonecam_ui_compat_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&test_dir);
    let _ = std::fs::create_dir_all(&test_dir);
    unsafe {
        std::env::set_var("HOME", &test_dir);
        std::env::set_var("XDG_CONFIG_HOME", test_dir.join(".config"));
        std::env::set_var("XDG_STATE_HOME", test_dir.join(".local/state"));
    }

    if gtk4::init().is_err() || adw::init().is_err() {
        eprintln!("GTK4 / Libadwaita could not initialize display. Skipping UI compat test.");
        if let Some(h) = orig_home {
            unsafe { std::env::set_var("HOME", h) };
        }
        if let Some(x) = orig_xdg_config {
            unsafe { std::env::set_var("XDG_CONFIG_HOME", x) };
        } else {
            unsafe { std::env::remove_var("XDG_CONFIG_HOME") };
        }
        if let Some(s) = orig_xdg_state {
            unsafe { std::env::set_var("XDG_STATE_HOME", s) };
        } else {
            unsafe { std::env::remove_var("XDG_STATE_HOME") };
        }
        let _ = std::fs::remove_dir_all(&test_dir);
        return;
    }

    use axum::http::StatusCode;
    use axum::routing::{get, post};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    let unsupported_active = Arc::new(AtomicBool::new(true));
    let u_status = unsupported_active.clone();
    let u_start = unsupported_active.clone();
    let notice_text = phonecam::adb::format_unsupported_android_message(Some(11));
    let notice_for_status = notice_text.clone();
    let notice_for_start = notice_text.clone();

    let app = axum::Router::new()
        .route(
            "/api/status",
            get(move || {
                let is_unsup = u_status.load(Ordering::SeqCst);
                let msg = notice_for_status.clone();
                async move {
                    if is_unsup {
                        axum::Json(serde_json::json!({
                            "is_streaming": false,
                            "is_standby": false,
                            "stream_state": "unsupported_device",
                            "compatibility_notice": msg,
                            "device": {
                                "status": "Connected",
                                "brand": "motorola",
                                "model": "moto g(8) power",
                                "serial": "MOTOG8P001",
                                "android_version": "11",
                                "battery_percent": 75,
                                "is_charging": false
                            },
                            "cameras": [],
                            "config": {
                                "facing": "back",
                                "resolution": "1920x1080",
                                "fps": 30,
                                "flip_h": false,
                                "flip_v": false,
                                "invert": false,
                                "torch": false,
                                "preview": false
                            }
                        }))
                    } else {
                        axum::Json(serde_json::json!({
                            "is_streaming": false,
                            "is_standby": false,
                            "stream_state": "stopped",
                            "device": {
                                "status": "Connected",
                                "brand": "Google",
                                "model": "Pixel 8",
                                "serial": "PIXEL8001",
                                "android_version": "14",
                                "battery_percent": 92,
                                "is_charging": true
                            },
                            "cameras": [
                                { "id": 0, "facing": "back", "resolution": "1920x1080", "zoom_range": "1.0x" }
                            ],
                            "config": {
                                "facing": "back",
                                "resolution": "1920x1080",
                                "fps": 30,
                                "flip_h": false,
                                "flip_v": false,
                                "invert": false,
                                "torch": false,
                                "preview": false
                            }
                        }))
                    }
                }
            }),
        )
        .route(
            "/api/start",
            post(move || {
                let is_unsup = u_start.load(Ordering::SeqCst);
                let msg = notice_for_start.clone();
                async move {
                    if is_unsup {
                        (
                            StatusCode::UNPROCESSABLE_ENTITY,
                            axum::Json(serde_json::json!({
                                "success": false,
                                "error_code": "unsupported_android_version",
                                "error": msg
                            })),
                        )
                    } else {
                        (
                            StatusCode::OK,
                            axum::Json(serde_json::json!({ "success": true })),
                        )
                    }
                }
            }),
        )
        .route(
            "/api/logs",
            get(|| async {
                axum::Json(vec![
                    "[server] ERROR: Camera mirroring is not supported before Android 12"
                        .to_string(),
                ])
            }),
        );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;

    let window = build_ui_window(None, port);
    let root = window.upcast_ref::<gtk4::Widget>();
    let btn_preview: gtk4::Button =
        find_widget_by_name(root, "btn-preview").expect("btn-preview must exist");
    let btn_refresh: gtk4::Button =
        find_widget_by_name(root, "btn-refresh").expect("btn-refresh must exist");
    let compat_notice: adw::ActionRow = find_widget_by_name(root, "row-compatibility-notice")
        .expect("row-compatibility-notice must exist");
    let stream_status: adw::ActionRow =
        find_widget_by_name(root, "text-stream-status").expect("text-stream-status must exist");
    let logs_row: adw::ActionRow =
        find_widget_by_name(root, "row-logs").expect("row-logs must exist");

    let pump_until = |pred: &dyn Fn() -> bool| {
        let ctx = glib::MainContext::default();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while std::time::Instant::now() < deadline {
            while ctx.iteration(false) {}
            if pred() {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        while ctx.iteration(false) {}
        pred()
    };

    // Clicking Preview on Android 11 shows the friendly notice without launching mpv/ffplay
    btn_preview.emit_clicked();
    assert!(
        pump_until(&|| compat_notice.property::<bool>("visible")),
        "Compatibility notice must become visible for Android 11 (stream_status='{}', logs_sub='{:?}', compat_sub='{:?}')",
        stream_status.title(),
        logs_row.subtitle(),
        compat_notice.subtitle()
    );
    assert_eq!(
        compat_notice.title(),
        "This phone can’t stream its camera with PhoneCam."
    );
    let subtitle = compat_notice.subtitle().unwrap_or_default().to_string();
    assert!(
        subtitle.contains(
            "Camera streaming requires Android 12 or later; this phone is running Android 11."
        ),
        "Unexpected subtitle: {subtitle}"
    );
    assert!(
        subtitle.contains("Your webcam setup on this computer is OK."),
        "Missing PC-side reassurance in subtitle: {subtitle}"
    );
    assert_eq!(stream_status.title(), "PHONE CAMERA NOT SUPPORTED");
    let logs_sub = logs_row.subtitle().unwrap_or_default().to_string();
    assert!(
        !logs_sub.to_ascii_lowercase().contains("mpv")
            && !logs_sub.to_ascii_lowercase().contains("ffplay"),
        "Preview must not surface misleading mpv/ffplay errors: {logs_sub}"
    );

    // Connecting a compatible Android 14 phone clears the notice automatically on refresh
    unsupported_active.store(false, Ordering::SeqCst);
    btn_refresh.emit_clicked();
    assert!(
        pump_until(&|| !compat_notice.property::<bool>("visible")),
        "Compatibility notice must clear when a compatible Android 12+ phone is connected"
    );
    assert_eq!(stream_status.title(), "VIRTUAL CAMERA OFFLINE");

    if let Some(h) = orig_home {
        unsafe { std::env::set_var("HOME", h) };
    }
    if let Some(x) = orig_xdg_config {
        unsafe { std::env::set_var("XDG_CONFIG_HOME", x) };
    } else {
        unsafe { std::env::remove_var("XDG_CONFIG_HOME") };
    }
    if let Some(s) = orig_xdg_state {
        unsafe { std::env::set_var("XDG_STATE_HOME", s) };
    } else {
        unsafe { std::env::remove_var("XDG_STATE_HOME") };
    }
    let _ = std::fs::remove_dir_all(&test_dir);
}
