use phonecam::util::{
    create_secure_temp_dir, format_socket_addr, generate_random_hex, get_omarchy_accent,
    get_sudo_password, home_dir, is_sudo_auth_refusal, is_valid_unix_username, write_file_atomic,
    write_file_atomic_mode,
};

#[test]
fn test_home_dir() {
    let home = home_dir();
    assert!(home.exists());
}

#[test]
fn test_omarchy_accent() {
    let accent = get_omarchy_accent();
    assert!(accent.starts_with('#'));
    assert_eq!(accent.len(), 7);
}

#[test]
fn test_sudo_password() {
    let _ = get_sudo_password();
}

#[test]
fn test_is_valid_unix_username() {
    assert!(is_valid_unix_username("alice"));
    assert!(is_valid_unix_username("_svc-01"));
    assert!(!is_valid_unix_username(""));
    assert!(!is_valid_unix_username("Root"));
    assert!(!is_valid_unix_username("alice;rm -rf /"));
    assert!(!is_valid_unix_username("../etc"));
}

#[test]
fn test_generate_random_hex_and_secure_temp_dir_and_atomic_write() {
    let h1 = generate_random_hex(16);
    let h2 = generate_random_hex(16);
    assert_eq!(h1.len(), 32);
    assert_ne!(h1, h2);

    let dir = create_secure_temp_dir("phonecam_util_test").unwrap();
    assert!(dir.exists());

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700);
    }

    let file = dir.join("nested/config.toml");
    write_file_atomic(&file, b"facing = \"front\"\n").unwrap();
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "facing = \"front\"\n"
    );

    let secret_file = dir.join("secret.toml");
    write_file_atomic_mode(&secret_file, b"api_token = \"abc\"\n", 0o600).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&secret_file)
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_format_socket_addr_and_sudo_refusal_classifier() {
    assert_eq!(format_socket_addr("127.0.0.1", 41789), "127.0.0.1:41789");
    assert_eq!(format_socket_addr("::1", 41789), "[::1]:41789");
    assert_eq!(format_socket_addr("[::1]", 41789), "[::1]:41789");

    assert!(is_sudo_auth_refusal("sudo: a password is required"));
    assert!(is_sudo_auth_refusal(
        "Sorry, user bob is not allowed to execute '/usr/bin/rmmod'"
    ));
    assert!(!is_sudo_auth_refusal(
        "rmmod: ERROR: Module v4l2loopback is in use"
    ));
}
