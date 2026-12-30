use phonecam::config::AppConfig;
use phonecam::pipeline::StreamManager;
use std::sync::Mutex;

static PATH_ENV_LOCK: Mutex<()> = Mutex::new(());

#[test]
fn test_android_11_unsupported_returns_friendly_message_and_stops_retry_loop() {
    let _guard = PATH_ENV_LOCK.lock().unwrap();
    let tmp = std::env::temp_dir().join(format!("phonecam_android11_test_{}", std::process::id()));
    let bin_dir = tmp.join("bin");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&bin_dir).unwrap();

    let mock_adb = bin_dir.join("adb");
    std::fs::write(
        &mock_adb,
        r#"#!/bin/sh
case "$*" in
  *"devices -l"*)
    echo "List of devices attached"
    echo "MOTOG8P001 device usb:1-1 product:sofiar model:moto_g_8__power device:sofiar"
    ;;
  *"getprop ro.product.model"*)
    echo "moto g(8) power"
    ;;
  *"getprop ro.product.brand"*)
    echo "motorola"
    ;;
  *"getprop ro.build.version.release"*)
    echo "11"
    ;;
  *"dumpsys battery"*)
    echo "status: 2"
    echo "level: 80"
    ;;
esac
exit 0
"#,
    )
    .unwrap();

    let mock_scrcpy = bin_dir.join("scrcpy");
    std::fs::write(
        &mock_scrcpy,
        r#"#!/bin/sh
if [ "$1" = "--version" ]; then
  echo "scrcpy 3.1 <https://github.com/Genymobile/scrcpy>"
  exit 0
fi
echo "[server] INFO: Device: [motorola] motorola moto g(8) power (Android 11)" >&2
echo "[server] ERROR: Camera mirroring is not supported before Android 12" >&2
echo "ERROR: Server connection failed" >&2
exit 1
"#,
    )
    .unwrap();

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&mock_adb, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::set_permissions(&mock_scrcpy, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    let orig_path = std::env::var("PATH").unwrap_or_default();
    unsafe {
        std::env::set_var("PATH", format!("{}:{}", bin_dir.display(), orig_path));
    }

    let cfg = AppConfig {
        video_nr: 95,
        log_file: Some(tmp.join("phonecam.log").to_string_lossy().to_string()),
        ..Default::default()
    };
    let mut mgr = StreamManager::new(cfg.clone());

    // 1. Direct start must fail with the calm, actionable Android 11 message
    let err = mgr
        .start(cfg)
        .expect_err("Android 11 device must not start camera stream");
    let err_msg = err.to_string();
    assert!(
        err_msg.contains(
            "Camera streaming requires Android 12 or later; this phone is running Android 11"
        ),
        "Expected friendly Android 11 message, got: {err_msg}"
    );
    assert!(
        err_msg.contains("Your webcam setup on this computer is OK."),
        "Expected PC-setup reassurance in message, got: {err_msg}"
    );
    assert!(
        !mgr.is_standby(),
        "Unsupported Android device must not enter standby retry mode"
    );

    // 2. If standby was previously entered and Android 11 is connected, check_and_recover must NOT loop in standby
    let _ = mgr.enter_standby();
    assert!(mgr.is_standby());
    assert!(mgr.check_and_recover().is_ok());
    assert!(
        !mgr.is_standby(),
        "check_and_recover must exit standby instead of endlessly retrying an Android 11 device"
    );

    let _ = mgr.stop();
    unsafe {
        std::env::set_var("PATH", orig_path);
    }
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn test_android_12_and_unknown_versions_not_rejected_as_unsupported() {
    let _guard = PATH_ENV_LOCK.lock().unwrap();
    let tmp = std::env::temp_dir().join(format!("phonecam_ver_check_{}", std::process::id()));
    let bin_dir = tmp.join("bin");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&bin_dir).unwrap();
    let mock_adb = bin_dir.join("adb");

    let write_adb = |release: &str| {
        std::fs::write(
            &mock_adb,
            format!(
                "#!/bin/sh\ncase \"$*\" in\n  *\"devices -l\"*) echo 'List of devices attached'; echo 'DEV001 device model:TestPhone' ;;\n  *\"getprop ro.build.version.release\"*) echo '{release}' ;;\n  *\"getprop ro.product.model\"*) echo 'TestPhone' ;;\n  *\"getprop ro.product.brand\"*) echo 'TestBrand' ;;\nesac\nexit 0\n"
            ),
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&mock_adb, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    };

    let orig_path = std::env::var("PATH").unwrap_or_default();
    unsafe {
        std::env::set_var("PATH", format!("{}:{}", bin_dir.display(), orig_path));
    }

    // Android 12 must NOT be rejected
    write_adb("12");
    assert!(phonecam::adb::check_connected_device_camera_support().is_none());

    // Android 15 must NOT be rejected
    write_adb("15");
    assert!(phonecam::adb::check_connected_device_camera_support().is_none());

    // Unknown/empty Android version must NOT be misclassified as unsupported
    write_adb("");
    assert!(phonecam::adb::check_connected_device_camera_support().is_none());

    // Android 11 MUST be detected as unsupported with version 11
    write_adb("11");
    let err = phonecam::adb::check_connected_device_camera_support()
        .expect("Android 11 must be flagged as unsupported");
    assert_eq!(err.detected_version, Some(11));

    unsafe {
        std::env::set_var("PATH", orig_path);
    }
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn test_unknown_adb_version_with_scrcpy_android_rejection_stops_without_standby() {
    let _guard = PATH_ENV_LOCK.lock().unwrap();
    let tmp = std::env::temp_dir().join(format!("phonecam_scrcpy_unsup_{}", std::process::id()));
    let bin_dir = tmp.join("bin");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&bin_dir).unwrap();

    // ADB reports connected device with unknown Android version
    let mock_adb = bin_dir.join("adb");
    std::fs::write(
        &mock_adb,
        r#"#!/bin/sh
case "$*" in
  *"devices -l"*)
    echo "List of devices attached"
    echo "UNKPHONE01 device model:MysteryPhone"
    ;;
  *"getprop ro.build.version.release"*)
    echo ""
    ;;
  *"getprop ro.product.model"*)
    echo "MysteryPhone"
    ;;
  *"getprop ro.product.brand"*)
    echo "Generic"
    ;;
esac
exit 0
"#,
    )
    .unwrap();

    // scrcpy rejects camera mirroring without printing a specific Android version number
    let mock_scrcpy = bin_dir.join("scrcpy");
    std::fs::write(
        &mock_scrcpy,
        r#"#!/bin/sh
if [ "$1" = "--version" ]; then
  echo "scrcpy 3.1 <https://github.com/Genymobile/scrcpy>"
  exit 0
fi
echo "[server] ERROR: Camera mirroring is not supported before Android 12" >&2
echo "ERROR: Server connection failed" >&2
exit 1
"#,
    )
    .unwrap();

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&mock_adb, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::set_permissions(&mock_scrcpy, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    let orig_path = std::env::var("PATH").unwrap_or_default();
    unsafe {
        std::env::set_var("PATH", format!("{}:{}", bin_dir.display(), orig_path));
    }

    let log_path = tmp.join("phonecam.log");
    let cfg = AppConfig {
        video_nr: 94,
        startup_wait_ms: 150,
        log_file: Some(log_path.to_string_lossy().to_string()),
        ..Default::default()
    };
    let mut mgr = StreamManager::new(cfg.clone());

    std::fs::write(
        &log_path,
        "[server] ERROR: Camera mirroring is not supported before Android 12\nERROR: Server connection failed\n",
    )
    .unwrap();
    let logs = mgr.get_recent_logs(20).join("\n");
    assert_eq!(
        phonecam::adb::parse_scrcpy_unsupported_android(&logs),
        Some(None),
        "Should detect unsupported Android without fabricating a specific version"
    );

    let start_res = mgr.start(cfg);
    assert!(start_res.is_err());
    if log_path.exists() {
        let err_str = start_res.unwrap_err().to_string();
        assert!(
            !err_str.contains("running Android 11"),
            "Must never claim Android 11 when version is unknown: {err_str}"
        );
    }

    // Recovery after clearing unsupported state
    mgr.clear_unsupported_device();
    assert!(!mgr.is_unsupported_device());

    let _ = mgr.stop();
    unsafe {
        std::env::set_var("PATH", orig_path);
    }
    let _ = std::fs::remove_dir_all(&tmp);
}
