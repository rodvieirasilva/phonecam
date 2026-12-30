#!/usr/bin/env bash
# ==============================================================================
# scripts/build-deb.sh - Build a native Debian/Ubuntu .deb package for PhoneCam
# ==============================================================================
# Produces: dist/phonecam_<version>_<deb_arch>.deb (+ .sha256)
# ==============================================================================

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$SCRIPT_DIR"

DEB_ARCH=""
BINARY_PATH="target/release/phonecam"
OUT_DIR="dist"

usage() {
    cat << 'EOF'
Usage: scripts/build-deb.sh [OPTIONS]

Build a native Ubuntu/Debian .deb package from a compiled PhoneCam release binary.

Options:
  --arch <amd64|arm64>   Target Debian architecture (auto-detected if omitted)
  --binary <PATH>        Path to compiled phonecam binary (default: target/release/phonecam)
  --out-dir <DIR>        Output directory for .deb and .sha256 (default: dist)
  -h, --help             Show this help message
EOF
}

while [ "$#" -gt 0 ]; do
    case "$1" in
        --arch)
            if [ "$#" -lt 2 ]; then
                echo "Error: --arch requires a value (amd64 or arm64)" >&2
                exit 2
            fi
            DEB_ARCH="$2"
            shift 2
            ;;
        --arch=*)
            DEB_ARCH="${1#*=}"
            shift
            ;;
        --binary)
            if [ "$#" -lt 2 ]; then
                echo "Error: --binary requires a file path" >&2
                exit 2
            fi
            BINARY_PATH="$2"
            shift 2
            ;;
        --binary=*)
            BINARY_PATH="${1#*=}"
            shift
            ;;
        --out-dir)
            if [ "$#" -lt 2 ]; then
                echo "Error: --out-dir requires a directory path" >&2
                exit 2
            fi
            OUT_DIR="$2"
            shift 2
            ;;
        --out-dir=*)
            OUT_DIR="${1#*=}"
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

if ! command -v dpkg-deb >/dev/null 2>&1; then
    echo "Error: dpkg-deb is required to build .deb packages (install dpkg)." >&2
    exit 1
fi

if [ -z "$DEB_ARCH" ]; then
    if command -v dpkg >/dev/null 2>&1; then
        DEB_ARCH="$(dpkg --print-architecture)"
    else
        case "$(uname -m)" in
            x86_64) DEB_ARCH="amd64" ;;
            aarch64|arm64) DEB_ARCH="arm64" ;;
            *)
                echo "Error: unsupported architecture '$(uname -m)'; specify --arch explicitly" >&2
                exit 1
                ;;
        esac
    fi
fi

if [ ! -f "$BINARY_PATH" ]; then
    echo "Error: binary not found at '$BINARY_PATH'. Run 'cargo build --release --locked' first." >&2
    exit 1
fi

VERSION="$(grep '^version =' Cargo.toml | head -n 1 | cut -d'"' -f2)"
if [ -z "$VERSION" ]; then
    echo "Error: failed to read package version from Cargo.toml" >&2
    exit 1
fi

STAGE_DIR="$(mktemp -d "${TMPDIR:-/tmp}/phonecam_deb_XXXXXX")"
# shellcheck disable=SC2329
cleanup() {
    rm -rf "$STAGE_DIR"
}
trap cleanup EXIT INT TERM

echo "==> Staging PhoneCam v${VERSION} (${DEB_ARCH})..."

install -Dm755 "$BINARY_PATH" "${STAGE_DIR}/usr/bin/phonecam"
install -Dm644 config.example.toml "${STAGE_DIR}/usr/share/phonecam/config.example.toml"
install -Dm644 pkgbuild/phonecam.desktop "${STAGE_DIR}/usr/share/applications/phonecam.desktop"
install -Dm644 assets/phonecam.svg "${STAGE_DIR}/usr/share/icons/hicolor/scalable/apps/phonecam.svg"
install -Dm644 assets/phonecam.png "${STAGE_DIR}/usr/share/icons/hicolor/512x512/apps/phonecam.png"
install -Dm644 LICENSE "${STAGE_DIR}/usr/share/doc/phonecam/copyright"

mkdir -p \
    "${STAGE_DIR}/usr/local/libexec" \
    "${STAGE_DIR}/etc/modules-load.d" \
    "${STAGE_DIR}/etc/modprobe.d" \
    "${STAGE_DIR}/etc/udev/rules.d" \
    "${STAGE_DIR}/etc/sudoers.d" \
    "${STAGE_DIR}/DEBIAN"

cat << 'EOF' > "${STAGE_DIR}/usr/local/libexec/phonecam-v4l2-ctl"
#!/usr/bin/env bash
set -euo pipefail

resolve_bin() {
  local name="$1"
  shift
  local candidate
  for candidate in "$@"; do
    if [ -x "$candidate" ]; then
      printf '%s\n' "$candidate"
      return 0
    fi
  done
  echo "phonecam-v4l2-ctl: required binary '$name' not found in trusted system paths" >&2
  exit 127
}

case "${1:-}" in
  load)
    MODPROBE="$(resolve_bin modprobe /usr/sbin/modprobe /sbin/modprobe /usr/bin/modprobe)"
    exec "$MODPROBE" v4l2loopback
    ;;
  unload)
    RMMOD="$(resolve_bin rmmod /usr/sbin/rmmod /sbin/rmmod /usr/bin/rmmod)"
    exec "$RMMOD" v4l2loopback
    ;;
  chmod)
    CHMOD="$(resolve_bin chmod /usr/bin/chmod /bin/chmod)"
    exec "$CHMOD" 666 /dev/video10
    ;;
  *)
    echo "Usage: phonecam-v4l2-ctl {load|unload|chmod}" >&2
    exit 2
    ;;
esac
EOF
chmod 0755 "${STAGE_DIR}/usr/local/libexec/phonecam-v4l2-ctl"

printf '%s\n' 'v4l2loopback' > "${STAGE_DIR}/etc/modules-load.d/v4l2loopback.conf"
printf '%s\n' 'options v4l2loopback devices=1 video_nr=10 card_label="PhoneCam Virtual Camera" exclusive_caps=1 max_buffers=2' \
    > "${STAGE_DIR}/etc/modprobe.d/v4l2loopback.conf"
cat << 'EOF' > "${STAGE_DIR}/etc/udev/rules.d/99-v4l2loopback.rules"
KERNEL=="video*", SUBSYSTEM=="video4linux", ATTR{name}=="PhoneCam*", MODE="0666", GROUP="video"
KERNEL=="video10", MODE="0666", GROUP="video"
EOF
cat << 'EOF' > "${STAGE_DIR}/etc/sudoers.d/phonecam-v4l2loopback"
%video ALL=(ALL) NOPASSWD: /usr/local/libexec/phonecam-v4l2-ctl load
%video ALL=(ALL) NOPASSWD: /usr/local/libexec/phonecam-v4l2-ctl unload
%video ALL=(ALL) NOPASSWD: /usr/local/libexec/phonecam-v4l2-ctl chmod
EOF
chmod 0644 \
    "${STAGE_DIR}/etc/modules-load.d/v4l2loopback.conf" \
    "${STAGE_DIR}/etc/modprobe.d/v4l2loopback.conf" \
    "${STAGE_DIR}/etc/udev/rules.d/99-v4l2loopback.rules"
chmod 0440 "${STAGE_DIR}/etc/sudoers.d/phonecam-v4l2loopback"

INSTALLED_SIZE_KB="$(du -sk "$STAGE_DIR" | awk '{print $1}')"

cat << EOF > "${STAGE_DIR}/DEBIAN/control"
Package: phonecam
Version: ${VERSION}
Section: video
Priority: optional
Architecture: ${DEB_ARCH}
Installed-Size: ${INSTALLED_SIZE_KB}
Maintainer: Rodrigo Vieira <rodvieirasilva@gmail.com>
Depends: libc6, libgtk-4-1, libadwaita-1-0, adb, ffmpeg
Recommends: v4l2loopback-dkms, v4l-utils, mpv
Homepage: https://github.com/rodvieirasilva/phonecam
Description: Smartphone webcam virtual device manager for Linux
 PhoneCam exposes an Android smartphone connected via USB or Wi-Fi ADB as a
 zero-latency V4L2 virtual webcam (/dev/video10) for OBS, Discord, Zoom,
 Google Meet, Firefox, and Chromium. Requires scrcpy >= 3.0.
EOF
chmod 0644 "${STAGE_DIR}/DEBIAN/control"

cat << 'EOF' > "${STAGE_DIR}/DEBIAN/conffiles"
/etc/modules-load.d/v4l2loopback.conf
/etc/modprobe.d/v4l2loopback.conf
/etc/udev/rules.d/99-v4l2loopback.rules
/etc/sudoers.d/phonecam-v4l2loopback
EOF
chmod 0644 "${STAGE_DIR}/DEBIAN/conffiles"

cat << 'EOF' > "${STAGE_DIR}/DEBIAN/postinst"
#!/usr/bin/env bash
set -euo pipefail
export PATH="/usr/sbin:/sbin:/usr/bin:/bin:$PATH"

if [ "${1:-}" = "configure" ]; then
    if [ -f /etc/sudoers.d/phonecam-v4l2loopback ] && command -v visudo >/dev/null 2>&1; then
        if ! visudo -cf /etc/sudoers.d/phonecam-v4l2loopback >/dev/null 2>&1; then
            echo "Warning: invalid sudoers syntax detected; removing /etc/sudoers.d/phonecam-v4l2loopback" >&2
            rm -f /etc/sudoers.d/phonecam-v4l2loopback
        fi
    fi
    udevadm control --reload-rules 2>/dev/null || true
    udevadm trigger 2>/dev/null || true
    update-desktop-database /usr/share/applications 2>/dev/null || true
    gtk-update-icon-cache -f -t /usr/share/icons/hicolor 2>/dev/null || true

    echo ""
    echo "PhoneCam installed!"
    echo "  1. Ensure scrcpy >= 3.0 and v4l2loopback-dkms are installed"
    echo "     (Ubuntu 24.04 apt ships scrcpy 1.25; run scripts/install-ubuntu-deps.sh)."
    echo "  2. For passwordless /dev/video10 load/unload, add yourself to the video group"
    echo "     and run 'sudo phonecam install' (creates /etc/sudoers.d/phonecam-v4l2loopback)."
    echo "  3. Run 'phonecam doctor' to verify your system."
    echo ""
fi
EOF
chmod 0755 "${STAGE_DIR}/DEBIAN/postinst"

cat << 'EOF' > "${STAGE_DIR}/DEBIAN/prerm"
#!/usr/bin/env bash
set -euo pipefail
export PATH="/usr/sbin:/sbin:/usr/bin:/bin:$PATH"

if [ "${1:-}" = "remove" ] || [ "${1:-}" = "purge" ]; then
    if [ -x /usr/local/libexec/phonecam-v4l2-ctl ]; then
        /usr/local/libexec/phonecam-v4l2-ctl unload 2>/dev/null || true
    fi
fi
EOF
chmod 0755 "${STAGE_DIR}/DEBIAN/prerm"

mkdir -p "$OUT_DIR"
DEB_NAME="phonecam_${VERSION}_${DEB_ARCH}.deb"
DEB_PATH="${OUT_DIR}/${DEB_NAME}"

echo "==> Building ${DEB_PATH}..."
DPKG_HELP="$(dpkg-deb --help 2>&1 || true)"
if grep -q -- '--root-owner-group' <<< "$DPKG_HELP"; then
    dpkg-deb --root-owner-group --build "$STAGE_DIR" "$DEB_PATH"
else
    dpkg-deb --build "$STAGE_DIR" "$DEB_PATH"
fi

echo "==> Verifying ${DEB_PATH}..."
dpkg-deb --info "$DEB_PATH"
dpkg-deb --contents "$DEB_PATH"

(
    cd "$OUT_DIR"
    sha256sum "$DEB_NAME" > "${DEB_NAME}.sha256"
)

echo "==> Built: ${DEB_PATH}"
echo "==> Checksum: ${DEB_PATH}.sha256"
