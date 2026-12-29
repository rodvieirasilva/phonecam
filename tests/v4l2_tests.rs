use phonecam::v4l2::{is_device_present, is_module_loaded, parse_wpctl_video_source_id};

#[test]
fn test_is_device_present_nonexistent() {
    assert!(!is_device_present(99999));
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
