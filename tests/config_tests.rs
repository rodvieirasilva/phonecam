use phonecam::config::AppConfig;

#[test]
fn test_default_config() {
    let cfg = AppConfig::default();
    assert_eq!(cfg.video_nr, 10);
    assert_eq!(cfg.video_device_path(), "/dev/video10");
    assert_eq!(cfg.facing, "back");
    assert_eq!(cfg.resolution, "1920x1080");
    assert_eq!(cfg.fps, 30);
    assert!(!cfg.flip_h);
    assert!(!cfg.flip_v);
    assert!(!cfg.invert);
    assert!(!cfg.preview);
    assert!(!cfg.torch);
    assert_eq!(cfg.port, 41789);
}

#[test]
fn test_custom_device_path() {
    let cfg = AppConfig {
        video_nr: 42,
        ..Default::default()
    };
    assert_eq!(cfg.video_device_path(), "/dev/video42");
}

#[test]
fn test_orientation_flags() {
    let mut cfg = AppConfig::default();

    // Default
    assert_eq!(cfg.orientation_flag(), "0");

    // Mirror (Flip Horizontal)
    cfg.flip_h = true;
    cfg.flip_v = false;
    assert_eq!(cfg.orientation_flag(), "flip0");

    // Flip Vertical
    cfg.flip_h = false;
    cfg.flip_v = true;
    assert_eq!(cfg.orientation_flag(), "180");

    // Both
    cfg.flip_h = true;
    cfg.flip_v = true;
    assert_eq!(cfg.orientation_flag(), "flip180");
}

#[test]
fn test_config_json_serialization() {
    let cfg = AppConfig {
        video_nr: 20,
        card_label: "Custom Cam".to_string(),
        facing: "front".to_string(),
        camera_id: Some(1),
        resolution: "1280x720".to_string(),
        camera_ar: Some("16:9".to_string()),
        crop: Some("1280:720:0:0".to_string()),
        fps: 60,
        flip_h: true,
        flip_v: false,
        rotation: 0,
        invert: true,
        preview: true,
        torch: false,
        port: 41800,
        ..Default::default()
    };

    let serialized = serde_json::to_string(&cfg).expect("Serialization failed");
    let deserialized: AppConfig =
        serde_json::from_str(&serialized).expect("Deserialization failed");

    assert_eq!(deserialized.video_nr, 20);
    assert_eq!(deserialized.card_label, "Custom Cam");
    assert_eq!(deserialized.facing, "front");
    assert_eq!(deserialized.camera_id, Some(1));
    assert_eq!(deserialized.resolution, "1280x720");
    assert_eq!(deserialized.camera_ar, Some("16:9".to_string()));
    assert_eq!(deserialized.crop, Some("1280:720:0:0".to_string()));
    assert_eq!(deserialized.fps, 60);
    assert!(deserialized.flip_h);
    assert!(!deserialized.flip_v);
    assert!(deserialized.invert);
    assert!(deserialized.preview);
    assert_eq!(deserialized.port, 41800);
}

#[test]
fn test_user_state_config_defaults() {
    let cfg = phonecam::config::UserStateConfig::default();
    assert_eq!(cfg.last_ip, "");
    assert!(cfg.saved_ips.is_empty());
    assert_eq!(cfg.facing, "back");
    assert_eq!(cfg.resolution, "1920x1080");
    assert!(!cfg.auto_start);
    assert!(!cfg.flip_h);
}

#[test]
fn test_user_state_config_remember_ip() {
    let mut cfg = phonecam::config::UserStateConfig::default();
    cfg.remember_ip("192.168.1.100:5555");
    assert_eq!(cfg.last_ip, "192.168.1.100:5555");
    assert!(cfg.saved_ips.contains(&"192.168.1.100:5555".to_string()));

    // Idempotent: adding again doesn't duplicate
    let count_before = cfg.saved_ips.len();
    cfg.remember_ip("192.168.1.100:5555");
    assert_eq!(cfg.saved_ips.len(), count_before);
}

#[test]
fn test_user_state_config_toml_save_load() {
    let cfg = phonecam::config::UserStateConfig {
        facing: "front".to_string(),
        resolution: "1280x720".to_string(),
        auto_start: true,
        flip_h: true,
        rotation: 90,
        ..Default::default()
    };

    let toml_str = toml::to_string_pretty(&cfg).expect("TOML serialization failed");
    assert!(toml_str.contains("facing = \"front\""));
    assert!(toml_str.contains("auto_start = true"));
    assert!(toml_str.contains("rotation = 90"));

    let loaded: phonecam::config::UserStateConfig =
        toml::from_str(&toml_str).expect("TOML deserialization failed");
    assert_eq!(loaded.facing, "front");
    assert_eq!(loaded.resolution, "1280x720");
    assert!(loaded.auto_start);
    assert!(loaded.flip_h);
    assert_eq!(loaded.rotation, 90);
}

#[test]
fn test_config_template_parsing() {
    let template = phonecam::config::UserStateConfig::template_str();
    let loaded: phonecam::config::UserStateConfig =
        toml::from_str(template).expect("Failed to parse config.example.toml template");
    assert_eq!(loaded.last_ip, "");
    assert_eq!(loaded.facing, "back");
    assert_eq!(loaded.resolution, "1920x1080");
    assert_eq!(loaded.rotation, 0);
    assert!(!loaded.auto_start);
    assert!(loaded.cors_allowed_origins.is_empty());
    assert_eq!(loaded.adb_tcpip_port, 5555);
}

#[test]
fn test_config_validation_and_build_info() {
    use phonecam::config::*;

    assert!(AppConfig::default().validate().is_ok());

    // Reject shell / modprobe injection in card_label
    assert!(validate_card_label("PhoneCam; rm -rf /").is_err());
    assert!(validate_card_label("PhoneCam\nEvil").is_err());
    assert!(validate_card_label("").is_err());
    assert!(validate_card_label("PhoneCam Virtual Camera").is_ok());

    // Reject zero ports and zero-dimension crops
    let bad_port = AppConfig {
        port: 0,
        ..Default::default()
    };
    assert!(bad_port.validate().is_err());
    let bad_tcpip = AppConfig {
        adb_tcpip_port: 0,
        ..Default::default()
    };
    assert!(bad_tcpip.validate().is_err());

    // Facing / rotation / resolution / crop / ar
    assert!(validate_facing("back").is_ok());
    assert!(validate_facing("sideways").is_err());
    assert!(validate_rotation(90).is_ok());
    assert!(validate_rotation(45).is_err());
    assert!(validate_resolution("1920x1080").is_ok());
    assert!(validate_resolution("notares").is_err());
    assert!(validate_crop("1920:1080:0:0").is_ok());
    assert!(validate_crop("0:1080:0:0").is_err());
    assert!(validate_crop("bad:crop").is_err());
    assert!(validate_camera_ar("16:9").is_ok());
    assert!(validate_camera_ar("sensor").is_ok());
    assert!(validate_camera_ar("invalid").is_err());

    // Wi-Fi address & bind host
    assert!(validate_wifi_address("192.168.1.50:5555").is_ok());
    assert!(validate_wifi_address("-s evil").is_err());
    assert!(validate_wifi_address("192.168.1.50;id").is_err());
    assert!(validate_bind_host("127.0.0.1").is_ok());
    assert!(validate_bind_host("not a host").is_err());

    // CORS CSV parsing
    assert_eq!(
        parse_cors_origins_csv("http://localhost:3000, https://example.com , "),
        vec!["http://localhost:3000", "https://example.com"]
    );

    // Build metadata
    let info = build_info();
    assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
    assert!(!info.git_sha.is_empty());
    assert!(!info.build_timestamp.is_empty());
    assert!(info.release_url.contains("rodvieirasilva/phonecam"));

    // API auth token modes: random, empty/none (disabled), and fixed secret
    let rand1 = resolve_api_token_value("random").unwrap();
    let rand2 = resolve_api_token_value("random").unwrap();
    assert_eq!(rand1.len(), 32);
    assert_ne!(rand1, rand2);
    assert_eq!(resolve_api_token_value(""), None);
    assert_eq!(resolve_api_token_value("none"), None);
    assert_eq!(resolve_api_token_value("disabled"), None);
    assert_eq!(
        resolve_api_token_value("my-fixed-code"),
        Some("my-fixed-code".to_string())
    );

    // Auth header & token validation (reject CRLF injection & skip_serializing)
    assert!(validate_auth_header("authorization").is_ok());
    assert!(validate_auth_header("X-API-Key").is_ok());
    assert!(validate_auth_header("").is_err());
    assert!(validate_auth_header("Bad Header\r\n").is_err());
    assert!(validate_api_token("good-token").is_ok());
    assert!(validate_api_token("bad\r\ntoken").is_err());

    let secret_cfg = AppConfig {
        api_token: "top-secret-token-xyz".to_string(),
        ..Default::default()
    };
    let serialized = serde_json::to_string(&secret_cfg).unwrap();
    assert!(!serialized.contains("top-secret-token-xyz"));
}
