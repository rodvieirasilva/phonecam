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

resolve_sys_bin() {
    local name="$1"
    local candidate
    if command -v "$name" >/dev/null 2>&1; then
        command -v "$name"
        return 0
    fi
    for candidate in "/usr/sbin/${name}" "/sbin/${name}" "/usr/bin/${name}" "/bin/${name}"; do
        if [ -x "$candidate" ]; then
            printf '%s\n' "$candidate"
            return 0
        fi
    done
    return 1
}

ensure_video10_device() {
    if [ ! -c /dev/video10 ]; then
        echo "==> Setting up /dev/video10 loopback device..." >&2
        if [ -x /usr/local/libexec/phonecam-v4l2-ctl ]; then
            sudo -n /usr/local/libexec/phonecam-v4l2-ctl load 2>/dev/null || true
            sudo -n /usr/local/libexec/phonecam-v4l2-ctl chmod 2>/dev/null || true
        fi
        if [ ! -c /dev/video10 ]; then
            local modprobe_bin chmod_bin
            modprobe_bin="$(resolve_sys_bin modprobe || printf '%s\n' modprobe)"
            chmod_bin="$(resolve_sys_bin chmod || printf '%s\n' chmod)"
            sudo -n "$modprobe_bin" v4l2loopback video_nr=10 card_label="PhoneCam Virtual Camera" exclusive_caps=1 max_buffers=2 2>/dev/null || true
            sudo -n "$chmod_bin" 666 /dev/video10 2>/dev/null || true
        fi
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
        "/usr/share/fonts/TTF/DejaVuSans.ttf" \
        "/usr/share/fonts/liberation/LiberationSans-Bold.ttf" \
        "/usr/share/fonts/liberation/LiberationSans-Regular.ttf"; do
        if [ -f "$f" ]; then
            printf '%s\n' "$f"
            return 0
        fi
    done
    if command -v fc-match >/dev/null 2>&1; then
        f="$(fc-match sans-serif -f '%{file}\n' 2>/dev/null || true)"
        if [ -n "$f" ] && [ -f "$f" ]; then
            printf '%s\n' "$f"
            return 0
        fi
    fi
    return 1
}

# Initialize an isolated temporary sandbox so E2E runs never read or mutate the user's real $HOME.
# Sets TMP_DIR, MOCK_BIN_DIR and exports HOME, XDG_CONFIG_HOME, XDG_STATE_HOME, XDG_RUNTIME_DIR, PHONECAM_LOG_FILE.
init_e2e_sandbox() {
    local prefix="$1"
    local base_tmp="${TMPDIR:-/tmp}"
    TMP_DIR="$(mktemp -d "${base_tmp}/${prefix}_XXXXXX")"
    MOCK_BIN_DIR="$TMP_DIR/bin"
    mkdir -p "$MOCK_BIN_DIR" "$TMP_DIR/home" "$TMP_DIR/config" "$TMP_DIR/state" "$TMP_DIR/runtime"
    export HOME="$TMP_DIR/home"
    export XDG_CONFIG_HOME="$TMP_DIR/config"
    export XDG_STATE_HOME="$TMP_DIR/state"
    export XDG_RUNTIME_DIR="$TMP_DIR/runtime"
    export PHONECAM_LOG_FILE="$TMP_DIR/phonecam.log"
}

create_mock_adb() {
    local bin_dir="$1"
    local serial="${2:-FAKESAM001}"
    cat << EOF > "$bin_dir/adb"
#!/usr/bin/env bash
if [[ "\$*" == *"devices -l"* ]]; then
    echo "List of devices attached"
    echo "${serial}            device usb:1-1 product:dm3q model:Galaxy_S24_Ultra device:dm3q"
    exit 0
elif [[ "\$*" == *"getprop ro.product.model"* ]]; then
    echo "Galaxy S24 Ultra"
    exit 0
elif [[ "\$*" == *"getprop ro.product.brand"* ]]; then
    echo "Samsung"
    exit 0
elif [[ "\$*" == *"getprop ro.build.version.release"* ]]; then
    echo "15"
    exit 0
elif [[ "\$*" == *"dumpsys battery"* ]]; then
    echo "status: 2"
    echo "level: 95"
    exit 0
fi
exit 0
EOF
    chmod +x "$bin_dir/adb"
}

stop_process_tree() {
    local pid="$1"
    if [ -z "$pid" ]; then
        return 0
    fi
    pkill -TERM -P "$pid" 2>/dev/null || true
    kill -TERM "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
}
