use phonecam::adb::{
    AndroidCameraSupport, DeviceStatus, evaluate_android_camera_support,
    format_unsupported_android_message, parse_adb_devices, parse_android_major_version,
    parse_battery_info, parse_scrcpy_cameras, parse_scrcpy_unsupported_android,
    parse_scrcpy_version,
};

#[test]
fn test_parse_adb_devices_connected() {
    let output = r#"
* daemon not running; starting now at tcp:5037
* daemon started successfully
List of devices attached
RFC12345678	device usb:1-1 product:e1sxxx model:SM_S711B device:e1s transport_id:1
"#;
    let (serial, status) = parse_adb_devices(output);
    assert_eq!(serial, Some("RFC12345678".to_string()));
    assert_eq!(status, DeviceStatus::Connected);
}

#[test]
fn test_parse_adb_devices_unauthorized() {
    let output = r#"
List of devices attached
RFCW1234567	unauthorized usb:1-2 transport_id:2
"#;
    let (serial, status) = parse_adb_devices(output);
    assert_eq!(serial, Some("RFCW1234567".to_string()));
    assert_eq!(status, DeviceStatus::Unauthorized);
}

#[test]
fn test_parse_adb_devices_offline() {
    let output = r#"
List of devices attached
EMULATOR5554	offline transport_id:3
"#;
    let (serial, status) = parse_adb_devices(output);
    assert_eq!(serial, Some("EMULATOR5554".to_string()));
    assert_eq!(status, DeviceStatus::Offline);
}

#[test]
fn test_parse_adb_devices_empty() {
    let output = r#"
List of devices attached

"#;
    let (serial, status) = parse_adb_devices(output);
    assert_eq!(serial, None);
    assert_eq!(status, DeviceStatus::NotFound);
}

#[test]
fn test_parse_battery_info_charging() {
    let output = r#"
Current Battery Service state:
  AC powered: false
  USB powered: true
  Wireless powered: false
  Max charging current: 1500000
  Max charging voltage: 5000000
  Charge counter: 3500000
  status: 2
  health: 2
  present: true
  level: 84
  scale: 100
  voltage: 4150
  temperature: 285
  technology: Li-ion
"#;
    let (level, is_charging) = parse_battery_info(output);
    assert_eq!(level, Some(84));
    assert_eq!(is_charging, Some(true));
}

#[test]
fn test_parse_battery_info_full() {
    let output = r#"
Current Battery Service state:
  status: 5
  level: 100
"#;
    let (level, is_charging) = parse_battery_info(output);
    assert_eq!(level, Some(100));
    assert_eq!(is_charging, Some(true));
}

#[test]
fn test_parse_battery_info_discharging() {
    let output = r#"
Current Battery Service state:
  status: 3
  level: 42
"#;
    let (level, is_charging) = parse_battery_info(output);
    assert_eq!(level, Some(42));
    assert_eq!(is_charging, Some(false));
}

#[test]
fn test_parse_scrcpy_cameras() {
    let output = r#"
[server] INFO: Device: [samsung] samsung SM-S711B (Android 16)
[server] INFO: List of cameras:
    --camera-id=0    (back, 4080x3060, fps={15, 20, 24, 30}, zoom-range=[0.55, 8])
    --camera-id=1    (front, 3648x2736, fps={15, 20, 24, 30}, zoom-range=[1, 4])
    --camera-id=2    (back, 4000x3000, fps={15, 20, 24, 30}, zoom-range=[1, 8])
    --camera-id=3    (front, 3280x2268, fps={15, 20, 24, 30}, zoom-range=[1, 4])
"#;
    let cameras = parse_scrcpy_cameras(output);
    assert_eq!(cameras.len(), 4);

    assert_eq!(cameras[0].id, 0);
    assert_eq!(cameras[0].facing, "back");
    assert_eq!(cameras[0].resolution, "4080x3060");
    assert_eq!(cameras[0].fps_list, vec![15, 20, 24, 30]);
    assert_eq!(cameras[0].zoom_range, "0.55, 8");

    assert_eq!(cameras[1].id, 1);
    assert_eq!(cameras[1].facing, "front");
    assert_eq!(cameras[1].resolution, "3648x2736");
    assert_eq!(cameras[1].zoom_range, "1, 4");
}

#[test]
fn test_parse_adb_devices_prioritizes_connected_over_offline() {
    let output = r#"
List of devices attached
192.168.1.50:5555      offline transport_id:1
USBDEVICE01            device usb:1-1 model:Pixel_8 transport_id:2
"#;
    let (serial, status) = parse_adb_devices(output);
    assert_eq!(serial, Some("USBDEVICE01".to_string()));
    assert_eq!(status, DeviceStatus::Connected);

    // Unknown states like recovery must not produce a fake serial with NotFound
    let unknown = "List of devices attached\nRECSERIAL recovery\n";
    let (s2, st2) = parse_adb_devices(unknown);
    assert_eq!(s2, None);
    assert_eq!(st2, DeviceStatus::NotFound);
}

#[test]
fn test_parse_scrcpy_cameras_malformed_parens_does_not_panic() {
    let malformed = "--camera-id=0 ) strange (back, 1920x1080)";
    let cams = parse_scrcpy_cameras(malformed);
    assert_eq!(cams.len(), 1);
    assert_eq!(cams[0].resolution, "1920x1080");
}

#[test]
fn test_parse_scrcpy_version_variants() {
    assert_eq!(
        parse_scrcpy_version("scrcpy 3.1 <https://github.com/Genymobile/scrcpy>\nDependencies:"),
        Some((3, 1, 0))
    );
    assert_eq!(
        parse_scrcpy_version("scrcpy 3.2.1 <https://github.com/Genymobile/scrcpy>"),
        Some((3, 2, 1))
    );
    assert_eq!(parse_scrcpy_version("scrcpy 1.25"), Some((1, 25, 0)));
    assert_eq!(parse_scrcpy_version("scrcpy v3.0-rc1"), Some((3, 0, 0)));
    assert_eq!(parse_scrcpy_version("mock script with no header"), None);
    assert_eq!(parse_scrcpy_version(""), None);
}

#[test]
fn test_parse_android_major_version_and_camera_support() {
    assert_eq!(parse_android_major_version("11"), Some(11));
    assert_eq!(parse_android_major_version("11.0.1"), Some(11));
    assert_eq!(parse_android_major_version("Android 11"), Some(11));
    assert_eq!(parse_android_major_version("12"), Some(12));
    assert_eq!(parse_android_major_version("12L"), Some(12));
    assert_eq!(parse_android_major_version("15"), Some(15));
    assert_eq!(parse_android_major_version("Unknown"), None);
    assert_eq!(parse_android_major_version(""), None);
    assert_eq!(parse_android_major_version("UpsideDownCake"), None);
    assert_eq!(parse_android_major_version("11abc"), None);

    assert_eq!(
        evaluate_android_camera_support("11"),
        AndroidCameraSupport::Unsupported {
            detected_version: Some(11)
        }
    );
    assert_eq!(
        evaluate_android_camera_support("12"),
        AndroidCameraSupport::Supported {
            detected_version: 12
        }
    );
    assert_eq!(
        evaluate_android_camera_support("15"),
        AndroidCameraSupport::Supported {
            detected_version: 15
        }
    );
    assert_eq!(
        evaluate_android_camera_support("Unknown"),
        AndroidCameraSupport::Unknown
    );

    let msg_11 = format_unsupported_android_message(Some(11));
    assert!(msg_11.contains("This phone can’t stream its camera with PhoneCam."));
    assert!(msg_11.contains(
        "Camera streaming requires Android 12 or later; this phone is running Android 11."
    ));
    assert!(msg_11.contains("Your webcam setup on this computer is OK."));
    assert!(!msg_11.to_ascii_lowercase().contains("secure boot"));
    assert!(!msg_11.to_ascii_lowercase().contains("reinstall"));

    let msg_unknown = format_unsupported_android_message(None);
    assert!(msg_unknown.contains("Camera streaming requires Android 12 or later"));
    assert!(msg_unknown.contains("Your webcam setup on this computer is OK."));
    assert!(
        !msg_unknown.contains("running Android 11"),
        "Unknown version message must not claim a specific Android version"
    );
}

#[test]
fn test_parse_scrcpy_unsupported_android_distinguishes_unrelated_errors() {
    let moto_g8_power = "\
[server] INFO: Device: [motorola] motorola moto g(8) power (Android 11)
[server] ERROR: Camera mirroring is not supported before Android 12
ERROR: Server connection failed
";
    assert_eq!(
        parse_scrcpy_unsupported_android(moto_g8_power),
        Some(Some(11))
    );

    let no_version_header = "\
[server] ERROR: Camera mirroring is not supported before Android 12
ERROR: Server connection failed
";
    assert_eq!(
        parse_scrcpy_unsupported_android(no_version_header),
        Some(None)
    );

    let unrelated_disconnect = "\
[server] INFO: Device: [google] Google Pixel 8 (Android 15)
WARN: Device disconnected
ERROR: Server connection failed
";
    assert_eq!(parse_scrcpy_unsupported_android(unrelated_disconnect), None);

    let unrelated_unauthorized = "ERROR: Device is unauthorized:\n    -->   (usb)  ABC123\n";
    assert_eq!(
        parse_scrcpy_unsupported_android(unrelated_unauthorized),
        None
    );
}
