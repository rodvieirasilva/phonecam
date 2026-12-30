#!/usr/bin/env bash
# ==============================================================================
# scripts/install-ubuntu-deps.sh - Install PhoneCam dependencies on Ubuntu 24.04.5 LTS
# ==============================================================================
# Installs:
# - HWE kernel headers (linux-headers-$(uname -r)) + v4l2loopback-dkms
# - Runtime tools: adb, ffmpeg, v4l-utils, desktop-file-utils, psmisc, mpv
# - GTK4 & Libadwaita runtime + development libraries
# - scrcpy >= 3.0 (built from official Genymobile/scrcpy release + prebuilt server JAR
#   because Ubuntu 24.04 apt ships scrcpy 1.25 which lacks camera streaming)
# - Optional Rust >= 1.85 via rustup (--with-rust; never apt cargo/rustc 1.75)
# - Optional E2E test dependencies (--with-test-deps)
# ==============================================================================

set -euo pipefail

DRY_RUN=false
WITH_RUST=false
WITH_TEST_DEPS=false
SCRCPY_VERSION="3.1"

usage() {
    cat << 'EOF'
Usage: scripts/install-ubuntu-deps.sh [OPTIONS]

Install PhoneCam dependencies on Ubuntu 24.04.5 LTS (Noble Numbat).

Options:
  --dry-run                 Print planned actions without installing or modifying anything
  --with-rust               Install or verify Rust >= 1.85 via rustup (required for source builds)
  --with-test-deps          Also install OCR, Xvfb, and shellcheck E2E test dependencies
  --scrcpy-version <VER>    Pin scrcpy 3.x release version to build (default: 3.1)
  -h, --help                Show this help message
EOF
}

while [ "$#" -gt 0 ]; do
    case "$1" in
        --dry-run)
            DRY_RUN=true
            shift
            ;;
        --with-rust)
            WITH_RUST=true
            shift
            ;;
        --with-test-deps)
            WITH_TEST_DEPS=true
            shift
            ;;
        --scrcpy-version)
            if [ "$#" -lt 2 ]; then
                echo "Error: --scrcpy-version requires a value (e.g. 3.1)" >&2
                exit 2
            fi
            SCRCPY_VERSION="$2"
            shift 2
            ;;
        --scrcpy-version=*)
            SCRCPY_VERSION="${1#*=}"
            shift
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "Error: unknown argument '$1'" >&2
            usage >&2
            exit 2
            ;;
    esac
done

if [[ ! "$SCRCPY_VERSION" =~ ^[0-9]+\.[0-9]+(\.[0-9]+)?$ ]]; then
    echo "Error: invalid --scrcpy-version '$SCRCPY_VERSION' (expected e.g. 3.1)" >&2
    exit 2
fi

SCRCPY_MAJOR_REQ="${SCRCPY_VERSION%%.*}"
if [ "$SCRCPY_MAJOR_REQ" -lt 3 ]; then
    echo "Error: PhoneCam requires scrcpy >= 3.0 (requested: $SCRCPY_VERSION)" >&2
    exit 2
fi

run_cmd() {
    if [ "$DRY_RUN" = true ]; then
        printf '[dry-run]'
        printf ' %q' "$@"
        printf '\n'
    else
        "$@"
    fi
}

SUDO=()
if [ "$(id -u)" -ne 0 ]; then
    SUDO=(sudo)
fi

if [ -r /etc/os-release ]; then
    # shellcheck disable=SC1091
    source /etc/os-release
    echo "==> Detected OS: ${PRETTY_NAME:-Unknown}"
    if [[ "${ID:-}" != "ubuntu" && "${ID_LIKE:-}" != *"ubuntu"* && "${ID_LIKE:-}" != *"debian"* ]]; then
        echo "Warning: This script targets Ubuntu 24.04.5 LTS / Debian-based systems." >&2
    fi
fi

KERNEL_REL="$(uname -r)"
HEADER_PKG="linux-headers-${KERNEL_REL}"
if [ "$DRY_RUN" = false ] && command -v apt-cache >/dev/null 2>&1; then
    if ! apt-cache show "$HEADER_PKG" >/dev/null 2>&1; then
        echo "Note: Exact package '$HEADER_PKG' not found in apt cache; falling back to linux-headers-generic."
        HEADER_PKG="linux-headers-generic"
    fi
fi

APT_PACKAGES=(
    "$HEADER_PKG"
    v4l2loopback-dkms
    v4l-utils
    adb
    ffmpeg
    libgtk-4-1
    libadwaita-1-0
    libgtk-4-dev
    libadwaita-1-dev
    pkg-config
    desktop-file-utils
    psmisc
    mpv
    curl
    ca-certificates
)

if [ "$WITH_TEST_DEPS" = true ]; then
    APT_PACKAGES+=(
        libv4l-dev
        tesseract-ocr
        tesseract-ocr-eng
        imagemagick
        fonts-dejavu-core
        xvfb
        shellcheck
        python3
    )
fi

echo "==> Step 1: Installing Ubuntu runtime and build packages..."
run_cmd "${SUDO[@]}" apt-get update
run_cmd "${SUDO[@]}" env DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends "${APT_PACKAGES[@]}"

detect_scrcpy_major() {
    if ! command -v scrcpy >/dev/null 2>&1; then
        return 1
    fi
    local ver_line
    ver_line="$(scrcpy --version 2>&1 | head -n 1 || true)"
    if [[ "$ver_line" =~ ^scrcpy[[:space:]]+v?([0-9]+)\. ]]; then
        printf '%s\n' "${BASH_REMATCH[1]}"
        return 0
    fi
    return 1
}

NEED_SCRCPY_BUILD=true
if CURRENT_SCRCPY_MAJOR="$(detect_scrcpy_major)"; then
    if [ "$CURRENT_SCRCPY_MAJOR" -ge 3 ]; then
        echo "==> Step 2: Existing scrcpy meets >= 3.0 requirement ($(scrcpy --version 2>&1 | head -n 1)); skipping build."
        NEED_SCRCPY_BUILD=false
    else
        echo "==> Step 2: Installed scrcpy is too old ($(scrcpy --version 2>&1 | head -n 1)); installing scrcpy ${SCRCPY_VERSION} to /usr/local/bin/scrcpy..."
    fi
else
    echo "==> Step 2: scrcpy >= 3.0 not found; installing scrcpy ${SCRCPY_VERSION} to /usr/local/bin/scrcpy..."
fi

BUILD_TMP=""
# shellcheck disable=SC2329
cleanup() {
    if [ -n "${BUILD_TMP:-}" ] && [ -d "$BUILD_TMP" ]; then
        rm -rf "$BUILD_TMP"
    fi
}
trap cleanup EXIT INT TERM

if [ "$NEED_SCRCPY_BUILD" = true ]; then
    SCRCPY_BUILD_DEPS=(
        gcc
        git
        meson
        ninja-build
        libsdl2-2.0-0
        libsdl2-dev
        libavcodec-dev
        libavdevice-dev
        libavformat-dev
        libavutil-dev
        libswresample-dev
        libusb-1.0-0
        libusb-1.0-0-dev
    )
    run_cmd "${SUDO[@]}" env DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends "${SCRCPY_BUILD_DEPS[@]}"

    SRC_URL="https://github.com/Genymobile/scrcpy/archive/refs/tags/v${SCRCPY_VERSION}.tar.gz"
    SERVER_URL="https://github.com/Genymobile/scrcpy/releases/download/v${SCRCPY_VERSION}/scrcpy-server-v${SCRCPY_VERSION}"

    if [ "$DRY_RUN" = true ]; then
        echo "[dry-run] Download ${SRC_URL}"
        echo "[dry-run] Download ${SERVER_URL}"
        echo "[dry-run] meson setup build --buildtype=release --strip -Db_lto=true -Dprebuilt_server=... --prefix=/usr/local"
        echo "[dry-run] ninja -C build && sudo ninja -C build install"
    else
        BUILD_TMP="$(mktemp -d "${TMPDIR:-/tmp}/phonecam_scrcpy_XXXXXX")"
        SRC_TAR="${BUILD_TMP}/scrcpy-${SCRCPY_VERSION}.tar.gz"
        SERVER_BIN="${BUILD_TMP}/scrcpy-server-v${SCRCPY_VERSION}"

        curl -fsSL --retry 3 "$SRC_URL" -o "$SRC_TAR"
        curl -fsSL --retry 3 "$SERVER_URL" -o "$SERVER_BIN"
        tar -xzf "$SRC_TAR" -C "$BUILD_TMP"

        SRC_DIR="${BUILD_TMP}/scrcpy-${SCRCPY_VERSION}"
        meson setup "${SRC_DIR}/build" "$SRC_DIR" \
            --buildtype=release \
            --strip \
            -Db_lto=true \
            "-Dprebuilt_server=${SERVER_BIN}" \
            --prefix=/usr/local
        ninja -C "${SRC_DIR}/build"
        "${SUDO[@]}" ninja -C "${SRC_DIR}/build" install

        echo "Installed: $(/usr/local/bin/scrcpy --version 2>&1 | head -n 1)"
    fi
fi

if [ "$WITH_RUST" = true ]; then
    echo "==> Step 3: Verifying Rust >= 1.85 toolchain (via rustup, never apt rustc 1.75)..."
    NEED_RUSTUP=true
    if command -v rustc >/dev/null 2>&1; then
        RUST_VER_LINE="$(rustc --version 2>&1 || true)"
        if [[ "$RUST_VER_LINE" =~ rustc[[:space:]]+([0-9]+)\.([0-9]+)\. ]]; then
            R_MAJ="${BASH_REMATCH[1]}"
            R_MIN="${BASH_REMATCH[2]}"
            if [ "$R_MAJ" -gt 1 ] || { [ "$R_MAJ" -eq 1 ] && [ "$R_MIN" -ge 85 ]; }; then
                echo "Rust toolchain satisfies >= 1.85: ${RUST_VER_LINE}"
                NEED_RUSTUP=false
            else
                echo "Detected ${RUST_VER_LINE} (< 1.85; Rust 2024 requires >= 1.85)."
            fi
        fi
    fi

    if [ "$NEED_RUSTUP" = true ]; then
        if [ "$DRY_RUN" = true ]; then
            echo "[dry-run] Install stable Rust >= 1.85 via https://sh.rustup.rs"
        else
            if command -v rustup >/dev/null 2>&1; then
                rustup toolchain install stable
                rustup default stable
            else
                curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --default-toolchain stable
                # shellcheck disable=SC1091
                if [ -f "${HOME}/.cargo/env" ]; then
                    source "${HOME}/.cargo/env"
                fi
            fi
            echo "Active Rust toolchain: $(rustc --version)"
        fi
    fi
fi

echo "==> Step 4: Checking UEFI Secure Boot status..."
if command -v mokutil >/dev/null 2>&1; then
    SB_STATE="$(mokutil --sb-state 2>&1 || true)"
    echo "  ${SB_STATE}"
    if grep -qi "SecureBoot enabled" <<< "$SB_STATE"; then
        cat << 'EOF'

[WARNING] UEFI Secure Boot is enabled!
Unsigned v4l2loopback DKMS modules may fail to load with:
  modprobe: ERROR: could not insert 'v4l2loopback': Key was rejected by service

To fix on Ubuntu 24.04:
  1. Enroll the Ubuntu DKMS MOK key:
       sudo update-secureboot-policy --enroll-key
     Then reboot and choose "Enroll MOK" in the blue MokManager prompt.
  2. Or disable Secure Boot in your system UEFI/BIOS firmware settings.
EOF
    fi
else
    echo "  mokutil not installed (skipped Secure Boot check)."
fi

echo ""
echo "Ubuntu 24.04.5 dependencies setup complete!"
echo "Next steps:"
echo "  - Run 'phonecam doctor' to verify your environment"
echo "  - Install PhoneCam from the .deb package or run 'sudo ./phonecam install'"
