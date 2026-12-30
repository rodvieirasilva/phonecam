use clap::Parser;
use phonecam::cli::Cli;

#[test]
fn test_cli_defaults() {
    let cli = Cli::try_parse_from(["phonecam"]).unwrap();
    assert!(!cli.gui);
    assert!(!cli.tui);
    assert!(!cli.start);
    assert!(!cli.detach);
    assert!(!cli.status);
    assert!(!cli.list_cameras);
    assert_eq!(cli.facing, None);
    assert_eq!(cli.camera_id, None);
    assert_eq!(cli.res, None);
    assert_eq!(cli.fps, None);
    assert_eq!(cli.camera_ar, None);
    assert_eq!(cli.crop, None);
    assert!(!cli.mirror);
    assert!(!cli.flip_v);
    assert!(!cli.invert);
    assert!(!cli.preview);
    assert!(!cli.torch);
    assert!(!cli.auto_start);
    assert_eq!(cli.video_nr, None);
    assert_eq!(cli.port, None);

    // Verify config.toml takes effect when CLI flags are omitted, and CLI overrides config.toml
    let user_cfg = phonecam::config::UserStateConfig {
        facing: "front".to_string(),
        resolution: "1280x720".to_string(),
        video_nr: 14,
        port: 42000,
        rotation: 90,
        ..Default::default()
    };
    let resolved = phonecam::config::build_runtime_config(&cli, &user_cfg);
    assert_eq!(resolved.facing, "front");
    assert_eq!(resolved.resolution, "1280x720");
    assert_eq!(resolved.video_nr, 14);
    assert_eq!(resolved.port, 42000);
    assert_eq!(resolved.rotation, 90);

    let cli_override =
        Cli::try_parse_from(["phonecam", "--facing", "back", "--port", "43000"]).unwrap();
    let overridden = phonecam::config::build_runtime_config(&cli_override, &user_cfg);
    assert_eq!(overridden.facing, "back");
    assert_eq!(overridden.port, 43000);
    assert_eq!(overridden.video_nr, 14);
}

#[test]
fn test_cli_flags() {
    let args = [
        "phonecam",
        "--tui",
        "--auto-start",
        "-f",
        "front",
        "--camera-id",
        "1",
        "-r",
        "1280x720",
        "--fps",
        "60",
        "--camera-ar",
        "16:9",
        "--crop",
        "1280:720:0:0",
        "-m",
        "--flip-v",
        "-i",
        "-p",
        "--torch",
        "--video-nr",
        "12",
        "--port",
        "45000",
    ];

    let cli = Cli::try_parse_from(args).unwrap();
    assert!(cli.tui);
    assert!(cli.auto_start);
    assert_eq!(cli.facing.as_deref(), Some("front"));
    assert_eq!(cli.camera_id, Some(1));
    assert_eq!(cli.res.as_deref(), Some("1280x720"));
    assert_eq!(cli.fps, Some(60));
    assert_eq!(cli.camera_ar, Some("16:9".to_string()));
    assert_eq!(cli.crop, Some("1280:720:0:0".to_string()));
    assert!(cli.mirror);
    assert!(cli.flip_v);
    assert!(cli.invert);
    assert!(cli.preview);
    assert!(cli.torch);
    assert_eq!(cli.video_nr, Some(12));
    assert_eq!(cli.port, Some(45000));
}

#[test]
fn test_cli_action_flags() {
    let cli_detach = Cli::try_parse_from(["phonecam", "-d"]).unwrap();
    assert!(cli_detach.detach);

    let cli_status = Cli::try_parse_from(["phonecam", "-s"]).unwrap();
    assert!(cli_status.status);

    let cli_list = Cli::try_parse_from(["phonecam", "--list-cameras"]).unwrap();
    assert!(cli_list.list_cameras);

    let cli_start = Cli::try_parse_from(["phonecam", "--start"]).unwrap();
    assert!(cli_start.start);

    let cli_wifi = Cli::try_parse_from(["phonecam", "--wifi", "192.168.1.100:5555"]).unwrap();
    assert_eq!(cli_wifi.wifi, Some("192.168.1.100:5555".to_string()));

    let cli_tcpip = Cli::try_parse_from(["phonecam", "--tcpip"]).unwrap();
    assert_eq!(cli_tcpip.tcpip, Some(None));
}

#[test]
fn test_cli_subcommands() {
    use phonecam::cli::Commands;

    let cli_install = Cli::try_parse_from(["phonecam", "install"]).unwrap();
    assert_eq!(
        cli_install.command,
        Some(Commands::Install {
            user: false,
            dry_run: false
        })
    );

    let cli_install_user =
        Cli::try_parse_from(["phonecam", "install", "--user", "--dry-run"]).unwrap();
    assert_eq!(
        cli_install_user.command,
        Some(Commands::Install {
            user: true,
            dry_run: true
        })
    );

    let cli_uninstall = Cli::try_parse_from(["phonecam", "uninstall"]).unwrap();
    assert_eq!(
        cli_uninstall.command,
        Some(Commands::Uninstall {
            user: false,
            dry_run: false
        })
    );

    let cli_uninstall_user =
        Cli::try_parse_from(["phonecam", "uninstall", "--user", "--dry-run"]).unwrap();
    assert_eq!(
        cli_uninstall_user.command,
        Some(Commands::Uninstall {
            user: true,
            dry_run: true
        })
    );

    let cli_version = Cli::try_parse_from(["phonecam", "version", "--json"]).unwrap();
    assert_eq!(cli_version.command, Some(Commands::Version { json: true }));

    let cli_doctor = Cli::try_parse_from(["phonecam", "doctor"]).unwrap();
    assert_eq!(cli_doctor.command, Some(Commands::Doctor { json: false }));

    let cli_doctor_json = Cli::try_parse_from(["phonecam", "doctor", "--json"]).unwrap();
    assert_eq!(
        cli_doctor_json.command,
        Some(Commands::Doctor { json: true })
    );
}

#[test]
fn test_cli_configurable_constants_and_cors() {
    let cli = Cli::try_parse_from([
        "phonecam",
        "--bind-host",
        "127.0.0.1",
        "--card-label",
        "Studio Cam",
        "--cors-origin",
        "http://localhost:3000",
        "--cors-origin",
        "https://meet.example.com",
        "--adb-tcpip-port",
        "5566",
        "--v4l2-max-buffers",
        "4",
        "--health-interval-ms",
        "750",
        "--poll-interval-ms",
        "2000",
        "--http-timeout-ms",
        "2500",
        "--log-level",
        "debug",
        "--api-token",
        "fixed-secret-42",
        "--auth-header",
        "X-PhoneCam-Key",
        "--json",
    ])
    .unwrap();

    assert_eq!(cli.bind_host.as_deref(), Some("127.0.0.1"));
    assert_eq!(cli.card_label.as_deref(), Some("Studio Cam"));
    assert_eq!(
        cli.cors_origins,
        vec![
            "http://localhost:3000".to_string(),
            "https://meet.example.com".to_string()
        ]
    );
    assert_eq!(cli.adb_tcpip_port, Some(5566));
    assert_eq!(cli.v4l2_max_buffers, Some(4));
    assert_eq!(cli.health_interval_ms, Some(750));
    assert_eq!(cli.poll_interval_ms, Some(2000));
    assert_eq!(cli.http_timeout_ms, Some(2500));
    assert_eq!(cli.log_level.as_deref(), Some("debug"));
    assert_eq!(cli.api_token.as_deref(), Some("fixed-secret-42"));
    assert_eq!(cli.auth_header.as_deref(), Some("X-PhoneCam-Key"));
    assert!(cli.json);
}
