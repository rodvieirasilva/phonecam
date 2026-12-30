use phonecam::v4l2::{
    format_modprobe_error_hint, is_capture_ready, is_device_present, is_module_loaded,
    parse_wpctl_video_source_id, resolve_system_tool, wait_for_capture_ready,
};
use std::time::Duration;

#[test]
fn test_is_device_present_nonexistent() {
    assert!(!is_device_present(99999));
    assert!(!is_capture_ready("/dev/video99999"));
    assert!(!wait_for_capture_ready(
        "/dev/video99999",
        Duration::from_millis(50)
    ));
}

#[test]
fn test_is_module_loaded() {
    // Should return a boolean without panicking
    let _ = is_module_loaded();
}

#[test]
fn test_parse_wpctl_video_source_id_skips_audio_section() {
    let wpctl_out = r#"PipeWire 'pipewire-0' [1.2.0]
Audio
 ├─ Devices:
 ├─ Sinks:
 │  *   45. Built-in Audio Analog Stereo
 ├─ Sources:
 │      48. Built-in Mic
 ├─ Filters:
 └─ Streams:

Video
 ├─ Devices:
 ├─ Sinks:
 ├─ Sources:
 │      71. Integrated Webcam (V4L2)
 │      84. PhoneCam Virtual Camera (V4L2)
 └─ Streams:
"#;
    assert_eq!(
        parse_wpctl_video_source_id(wpctl_out, "PhoneCam Virtual Camera"),
        Some(84)
    );
    assert_eq!(
        parse_wpctl_video_source_id(wpctl_out, "NonExistent"),
        Some(84)
    );
}

#[test]
fn test_resolve_system_tool_prefers_existing_and_falls_back() {
    let tmp = std::env::temp_dir().join(format!("phonecam_tool_resolve_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let existing = tmp.join("fake-modprobe");
    std::fs::write(&existing, b"#!/bin/sh\n").unwrap();
    let existing_str = existing.to_string_lossy().to_string();

    let resolved = resolve_system_tool(&["/nonexistent/path/modprobe", &existing_str], "modprobe");
    assert_eq!(resolved, existing_str);

    let fallback = resolve_system_tool(
        &["/nonexistent/a/modprobe", "/nonexistent/b/modprobe"],
        "modprobe",
    );
    assert_eq!(fallback, "modprobe");

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn test_format_modprobe_error_hint_secure_boot_and_dkms() {
    let sb1 = format_modprobe_error_hint(
        "modprobe: ERROR: could not insert 'v4l2loopback': Key was rejected by service",
    );
    assert!(sb1.contains("mokutil --sb-state"));
    assert!(sb1.contains("update-secureboot-policy --enroll-key"));

    let sb2 = format_modprobe_error_hint("modprobe: ERROR: Required key not available");
    assert!(sb2.contains("Secure Boot"));

    let sb3 = format_modprobe_error_hint("Operation not permitted");
    assert!(sb3.contains("Secure Boot"));

    let missing = format_modprobe_error_hint("modprobe: FATAL: Module v4l2loopback not found");
    assert!(missing.contains("v4l2loopback-dkms"));
    assert!(missing.contains("linux-headers-$(uname -r)"));
}
