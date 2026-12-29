use phonecam::ui::gtk_app::*;

#[test]
fn test_build_theme_css_dark() {
    let palette = ThemePalette::default();
    let css = build_theme_css(&palette);
    assert!(css.contains("@define-color window_bg_color"));
    assert!(css.contains(&palette.background));
    assert!(css.contains(&palette.bright_foreground));
    assert!(css.contains(&palette.accent));
}

#[test]
fn test_build_theme_css_light() {
    let palette = ThemePalette {
        mode: "light".to_string(),
        accent: "#10b981".to_string(),
        ..Default::default()
    };
    let css = build_theme_css(&palette);
    assert!(css.contains("@define-color accent_fg_color #ffffff;"));
    assert!(css.contains("#10b981"));
}

#[test]
fn test_theme_palette_load_current() {
    let palette = ThemePalette::load_current();
    assert!(!palette.accent.is_empty());
    assert!(!palette.background.is_empty());
}

#[test]
fn test_http_get_offline() {
    let res = http_get(59997, "/api/status");
    assert!(res.is_err());
}

#[test]
fn test_http_post_offline() {
    let res = http_post(59997, "/api/stop", None);
    assert!(res.is_err());
}

#[test]
fn test_parse_http_response_status_and_errors() {
    let ok = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n{\"success\":true}";
    assert_eq!(parse_http_response(ok).unwrap()["success"], true);

    let err_json = "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\n\r\n{\"success\":false,\"error\":\"bad payload\"}";
    let err = parse_http_response(err_json).unwrap_err();
    assert!(err.contains("HTTP 400"));
    assert!(err.contains("bad payload"));

    let err_500 = "HTTP/1.1 500 Internal Server Error\r\n\r\ncrashed";
    let err = parse_http_response(err_500).unwrap_err();
    assert!(err.contains("HTTP 500"));

    let chunked = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n10\r\n{\"success\":true}\r\n0\r\n\r\n";
    assert_eq!(parse_http_response(chunked).unwrap()["success"], true);
}

#[test]
fn test_parse_http_response_bytes_multibyte_utf8_across_chunks() {
    // Split the 3-byte UTF-8 bullet '●' (E2 97 8F) across two chunk boundaries
    let body_bytes = "{\"msg\":\"● ok\"}".as_bytes();
    let split = 9; // lands inside the 3-byte sequence of '●'
    let chunk1 = &body_bytes[..split];
    let chunk2 = &body_bytes[split..];
    let mut raw = Vec::new();
    raw.extend_from_slice(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n");
    raw.extend_from_slice(format!("{:x}\r\n", chunk1.len()).as_bytes());
    raw.extend_from_slice(chunk1);
    raw.extend_from_slice(b"\r\n");
    raw.extend_from_slice(format!("{:x}\r\n", chunk2.len()).as_bytes());
    raw.extend_from_slice(chunk2);
    raw.extend_from_slice(b"\r\n0\r\n\r\n");

    let parsed = phonecam::ui::client::parse_http_response_bytes(&raw).unwrap();
    assert_eq!(parsed["msg"], "● ok");
}
