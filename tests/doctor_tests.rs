use phonecam::doctor::{
    CheckStatus, DoctorCheck, DoctorReport, parse_os_release_pretty_name, run_doctor,
};

#[test]
fn test_parse_os_release_pretty_name() {
    let ubuntu = r#"
NAME="Ubuntu"
VERSION_ID="24.04"
PRETTY_NAME="Ubuntu 24.04.5 LTS"
"#;
    assert_eq!(
        parse_os_release_pretty_name(ubuntu),
        Some("Ubuntu 24.04.5 LTS".to_string())
    );
    assert_eq!(parse_os_release_pretty_name("NAME=Arch"), None);
}

#[test]
fn test_doctor_report_ok_and_json_serialization() {
    let pass_report = DoctorReport::from_checks(
        "Ubuntu 24.04.5 LTS".to_string(),
        "/dev/video10".to_string(),
        vec![
            DoctorCheck {
                name: "adb".to_string(),
                required: true,
                status: CheckStatus::Pass,
                detail: "/usr/bin/adb".to_string(),
                hint: None,
            },
            DoctorCheck {
                name: "wpctl".to_string(),
                required: false,
                status: CheckStatus::Warn,
                detail: "wpctl not found".to_string(),
                hint: Some("optional".to_string()),
            },
        ],
    );
    assert!(pass_report.ok);
    let json = serde_json::to_string_pretty(&pass_report).unwrap();
    let parsed: DoctorReport = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed, pass_report);
    assert!(pass_report.render_human().contains("Result: OK"));
    assert!(pass_report.render_human().contains("PC-side checks passed"));
    assert!(pass_report.render_human().contains("Android 12 or later"));

    let fail_report = DoctorReport::from_checks(
        "Ubuntu 24.04.5 LTS".to_string(),
        "/dev/video10".to_string(),
        vec![DoctorCheck {
            name: "scrcpy".to_string(),
            required: true,
            status: CheckStatus::Fail,
            detail: "v1.25.0 is below required >= 3.0".to_string(),
            hint: Some("Run ./scripts/install-ubuntu-deps.sh".to_string()),
        }],
    );
    assert!(!fail_report.ok);
    assert!(fail_report.render_human().contains("Result: FAILED"));
}

#[test]
fn test_run_doctor_produces_valid_json_report() {
    let report = run_doctor(10);
    assert_eq!(report.video_device, "/dev/video10");
    assert!(!report.os.is_empty());
    assert!(report.checks.iter().any(|c| c.name == "adb"));
    assert!(report.checks.iter().any(|c| c.name == "scrcpy"));
    assert!(report.checks.iter().any(|c| c.name == "ffmpeg"));
    assert!(report.checks.iter().any(|c| c.name == "v4l2loopback"));
    assert!(report.checks.iter().any(|c| c.name == "secure_boot"));
    assert!(report.checks.iter().any(|c| c.name == "phone"));

    let serialized = serde_json::to_string(&report).unwrap();
    let val: serde_json::Value = serde_json::from_str(&serialized).unwrap();
    assert!(val.get("ok").and_then(|v| v.as_bool()).is_some());
    assert!(val.get("checks").and_then(|v| v.as_array()).is_some());
}
