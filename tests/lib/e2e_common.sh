#!/usr/bin/env bash
# Shared helpers for PhoneCam hardware/video E2E scripts.

detect_phonecam_bin() {
    local root_dir="$1"
    if [ -f "${root_dir}/target/release/phonecam" ]; then
        printf '%s\n' "${root_dir}/target/release/phonecam"
    elif [ -f "${root_dir}/target/debug/phonecam" ]; then
        printf '%s\n' "${root_dir}/target/debug/phonecam"
    else
        echo "==> Compiling PhoneCam release binary..." >&2
        cargo build --release >&2
        printf '%s\n' "${root_dir}/target/release/phonecam"
    fi
}

detect_magick_bin() {
    if command -v magick >/dev/null 2>&1; then
        printf '%s\n' "magick"
    elif command -v convert >/dev/null 2>&1; then
        printf '%s\n' "convert"
    else
        printf '%s\n' ""
    fi
}

ensure_video10_device() {
    if [ ! -c /dev/video10 ]; then
        echo "==> Setting up /dev/video10 loopback device..."
        sudo -n modprobe v4l2loopback video_nr=10 card_label="PhoneCam Virtual Camera" exclusive_caps=1 max_buffers=2 2>/dev/null || true
        sudo -n chmod 666 /dev/video10 2>/dev/null || true
    fi
    [ -c /dev/video10 ]
}

detect_dejavu_font() {
    local f
    for f in \
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf" \
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf" \
        "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans-Bold.ttf" \
        "/usr/share/fonts/dejavu/DejaVuSans.ttf" \
        "/usr/share/fonts/TTF/DejaVuSans.ttf"; do
        if [ -f "$f" ]; then
            printf '%s\n' "$f"
            return 0
        fi
    done
    return 1
}
