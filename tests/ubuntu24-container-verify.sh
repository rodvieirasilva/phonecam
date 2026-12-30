#!/usr/bin/env bash
# ==============================================================================
# tests/ubuntu24-container-verify.sh - In-container Ubuntu 24.04 Runtime E2E
# ==============================================================================
# Executed inside a clean Ubuntu 24.04 runtime container (no Rust, no -dev pkgs)
# after installing the built phonecam .deb package via apt-get.
# ==============================================================================

set -euo pipefail

echo "=========================================================="
echo "  PhoneCam Ubuntu 24.04 Clean Runtime E2E Verification"
echo "=========================================================="

TMP_WORK="$(mktemp -d "${TMPDIR:-/tmp}/phonecam_u24_verify_XXXXXX")"
# shellcheck disable=SC2329
cleanup() {
    rm -rf "$TMP_WORK"
}
trap cleanup EXIT INT TERM

# 1. Verify authentic Ubuntu 24.04 OS
echo "==> Step 1: Verifying Ubuntu 24.04 environment..."
# shellcheck disable=SC1091
source /etc/os-release
echo "  OS: ${PRETTY_NAME:-unknown}"
if [[ "${ID:-}" != "ubuntu" || "${VERSION_ID:-}" != "24.04" ]]; then
    echo "  [FAIL] Expected Ubuntu 24.04, got ID='${ID:-}' VERSION_ID='${VERSION_ID:-}'" >&2
    exit 1
fi
echo "  [PASS] Confirmed Ubuntu 24.04 LTS container"

# 2. Verify binary, dynamic linking (glibc 2.39 + GTK4 + Libadwaita), and version metadata
echo "==> Step 2: Verifying installed binary, shared libraries & version metadata..."
if [ ! -x /usr/bin/phonecam ]; then
    echo "  [FAIL] /usr/bin/phonecam missing or not executable" >&2
    exit 1
fi
LDD_OUT="$(ldd /usr/bin/phonecam)"
if grep -q "not found" <<< "$LDD_OUT"; then
    echo "  [FAIL] Unresolved shared libraries in /usr/bin/phonecam:" >&2
    echo "$LDD_OUT" >&2
    exit 1
fi
echo "  [PASS] All shared libraries resolved cleanly on Ubuntu 24.04"

EXPECTED_VER="$(grep '^version =' /opt/phonecam-e2e/Cargo.toml | head -n 1 | cut -d'"' -f2)"
VER_OUT="$(phonecam --version)"
if [[ "$VER_OUT" != *"phonecam ${EXPECTED_VER}"* ]]; then
    echo "  [FAIL] Expected 'phonecam ${EXPECTED_VER}', got '$VER_OUT'" >&2
    exit 1
fi
VER_JSON="$(phonecam version --json)"
python3 - "$VER_JSON" "$EXPECTED_VER" << 'EOF'
import json, sys
data = json.loads(sys.argv[1])
assert data["version"] == sys.argv[2], f"version mismatch: {data}"
assert data.get("git_sha"), "missing git_sha"
assert data.get("build_timestamp"), "missing build_timestamp"
assert data.get("release_url", "").endswith(f"v{sys.argv[2]}"), f"bad release_url: {data}"
EOF
echo "  [PASS] phonecam --version and version --json report v${EXPECTED_VER}"

# 3. Verify all .deb packaged files, permissions & desktop entry
echo "==> Step 3: Verifying .deb installed files, permissions & desktop entry..."
for f in \
    /usr/local/libexec/phonecam-v4l2-ctl \
    /usr/share/phonecam/config.example.toml \
    /usr/share/applications/phonecam.desktop \
    /usr/share/icons/hicolor/scalable/apps/phonecam.svg \
    /usr/share/icons/hicolor/512x512/apps/phonecam.png \
    /etc/modules-load.d/v4l2loopback.conf \
    /etc/modprobe.d/v4l2loopback.conf \
    /etc/udev/rules.d/99-v4l2loopback.rules \
    /etc/sudoers.d/phonecam-v4l2loopback; do
    if [ ! -f "$f" ]; then
        echo "  [FAIL] Missing packaged file: $f" >&2
        exit 1
    fi
done
if [ ! -x /usr/local/libexec/phonecam-v4l2-ctl ]; then
    echo "  [FAIL] /usr/local/libexec/phonecam-v4l2-ctl is not executable" >&2
    exit 1
fi
desktop-file-validate /usr/share/applications/phonecam.desktop
grep -q "exclusive_caps=1 max_buffers=2" /etc/modprobe.d/v4l2loopback.conf
/usr/sbin/visudo -cf /etc/sudoers.d/phonecam-v4l2loopback >/dev/null
echo "  [PASS] All .deb files, permissions, udev/modprobe/sudoers configs & desktop entry valid"

# 4. Verify Ubuntu /usr/sbin layout & cross-distro helper resolution
echo "==> Step 4: Verifying /usr/sbin/modprobe & phonecam-v4l2-ctl path resolution..."
if [ ! -x /usr/sbin/modprobe ] || [ ! -x /usr/sbin/rmmod ]; then
    echo "  [FAIL] Expected /usr/sbin/modprobe and /usr/sbin/rmmod on Ubuntu 24.04" >&2
    exit 1
fi
if [ -e /usr/bin/modprobe ]; then
    echo "  [FAIL] Unexpected /usr/bin/modprobe on Ubuntu 24.04" >&2
    exit 1
fi

set +e
HELPER_BAD_OUT="$(/usr/local/libexec/phonecam-v4l2-ctl bogus 2>&1)"
HELPER_BAD_RC=$?
HELPER_LOAD_OUT="$(/usr/local/libexec/phonecam-v4l2-ctl load 2>&1)"
HELPER_LOAD_RC=$?
set -e
if [ "$HELPER_BAD_RC" -ne 2 ] || [[ "$HELPER_BAD_OUT" != *"Usage:"* ]]; then
    echo "  [FAIL] phonecam-v4l2-ctl invalid arg expected exit 2 + usage, got rc=$HELPER_BAD_RC out=$HELPER_BAD_OUT" >&2
    exit 1
fi
if [[ "$HELPER_LOAD_OUT" == *"/usr/bin/modprobe"* ]] || [[ "$HELPER_LOAD_OUT" == *"not found in trusted system paths"* ]]; then
    echo "  [FAIL] phonecam-v4l2-ctl failed to resolve /usr/sbin/modprobe: $HELPER_LOAD_OUT (rc=$HELPER_LOAD_RC)" >&2
    exit 1
fi
echo "  [PASS] phonecam-v4l2-ctl resolved /usr/sbin/modprobe cleanly on Ubuntu 24.04"

# 5. Verify REAL Ubuntu 24.04 apt scrcpy 1.25 rejection & scrcpy 3.1 acceptance
echo "==> Step 5: Verifying real Ubuntu 24.04 apt scrcpy (1.25) rejection & scrcpy 3.x pass..."
APT_SCRCPY_VER="$(/usr/bin/scrcpy --version 2>&1 | head -n 1 || true)"
echo "  Ubuntu apt scrcpy: ${APT_SCRCPY_VER}"
if [[ "$APT_SCRCPY_VER" != *"scrcpy 1."* ]]; then
    echo "  [FAIL] Expected Ubuntu 24.04 apt scrcpy 1.x, got: $APT_SCRCPY_VER" >&2
    exit 1
fi

set +e
DOCTOR_OLD_JSON="$(phonecam doctor --json)"
DOCTOR_OLD_RC=$?
set -e
if [ "$DOCTOR_OLD_RC" -eq 0 ]; then
    echo "  [FAIL] phonecam doctor must exit non-zero when Ubuntu apt scrcpy 1.25 is active" >&2
    exit 1
fi
python3 - "$DOCTOR_OLD_JSON" << 'EOF'
import json, sys
rep = json.loads(sys.argv[1])
assert "Ubuntu 24.04" in rep["os"], f"unexpected os: {rep['os']}"
assert rep["ok"] is False, f"expected ok=False, got {rep}"
checks = {c["name"]: c for c in rep["checks"]}
assert checks["scrcpy"]["status"] == "fail", f"expected scrcpy fail: {checks['scrcpy']}"
assert "1.25" in checks["scrcpy"]["detail"], f"expected 1.25 in detail: {checks['scrcpy']}"
assert "install-ubuntu-deps.sh" in (checks["scrcpy"].get("hint") or ""), f"missing Ubuntu hint: {checks['scrcpy']}"
assert checks["adb"]["status"] == "pass", f"expected adb pass: {checks['adb']}"
assert checks["ffmpeg"]["status"] == "pass", f"expected ffmpeg pass: {checks['ffmpeg']}"
assert checks["v4l2_helper"]["status"] == "pass", f"expected v4l2_helper pass: {checks['v4l2_helper']}"
EOF
echo "  [PASS] phonecam doctor --json accurately flagged Ubuntu 24.04 apt scrcpy 1.25 with upgrade hint"

# Verify StreamManager::start() rejects scrcpy 1.25 immediately with clear error
MOCK_BIN="$TMP_WORK/mock_bin"
mkdir -p "$MOCK_BIN"
cat << 'EOF' > "$MOCK_BIN/adb"
#!/usr/bin/env bash
echo "List of devices attached"
echo "UBUNTU24MOCK device model:Pixel_8"
EOF
chmod +x "$MOCK_BIN/adb"

set +e
START_OLD_OUT="$(PATH="$MOCK_BIN:$PATH" XDG_RUNTIME_DIR="$TMP_WORK/rt" phonecam --start 2>&1)"
START_OLD_RC=$?
set -e
if [ "$START_OLD_RC" -eq 0 ] || [[ "$START_OLD_OUT" != *"scrcpy >= 3.0"* ]]; then
    echo "  [FAIL] phonecam --start should fail fast with scrcpy >= 3.0 error, got rc=$START_OLD_RC out=$START_OLD_OUT" >&2
    exit 1
fi
echo "  [PASS] phonecam --start failed fast on apt scrcpy 1.25 with actionable upgrade error"

# Now place a mock scrcpy 3.1 ahead in PATH and verify doctor marks scrcpy as pass
cat << 'EOF' > "$MOCK_BIN/scrcpy"
#!/usr/bin/env bash
if [[ "${1:-}" == "--version" ]]; then
    echo "scrcpy 3.1 <https://github.com/Genymobile/scrcpy>"
    exit 0
fi
exit 0
EOF
chmod +x "$MOCK_BIN/scrcpy"

set +e
DOCTOR_NEW_JSON="$(PATH="$MOCK_BIN:$PATH" phonecam doctor --json)"
set -e
python3 - "$DOCTOR_NEW_JSON" << 'EOF'
import json, sys
rep = json.loads(sys.argv[1])
checks = {c["name"]: c for c in rep["checks"]}
assert checks["scrcpy"]["status"] == "pass", f"expected scrcpy pass with 3.1: {checks['scrcpy']}"
assert "v3.1.0" in checks["scrcpy"]["detail"], f"expected v3.1.0 in detail: {checks['scrcpy']}"
EOF
echo "  [PASS] phonecam doctor --json reports scrcpy PASS when scrcpy 3.1 is installed"

# 6. Verify scripts/install-ubuntu-deps.sh --help & --dry-run on Ubuntu 24.04
echo "==> Step 6: Verifying scripts/install-ubuntu-deps.sh on Ubuntu 24.04..."
/opt/phonecam-e2e/scripts/install-ubuntu-deps.sh --help >/dev/null
DRY_OUT="$(/opt/phonecam-e2e/scripts/install-ubuntu-deps.sh --dry-run --with-rust --with-test-deps)"
for expected in "Ubuntu 24.04" "linux-headers-" "v4l2loopback-dkms" "scrcpy-server-v3.1" "rustup"; do
    if ! grep -q "$expected" <<< "$DRY_OUT"; then
        echo "  [FAIL] install-ubuntu-deps.sh --dry-run missing expected token '$expected'" >&2
        echo "$DRY_OUT" >&2
        exit 1
    fi
done
echo "  [PASS] scripts/install-ubuntu-deps.sh --dry-run verified cleanly on Ubuntu 24.04"

# 7. Verify non-root Ubuntu user --user install/uninstall & GNOME desktop Exec= path
echo "==> Step 7: Verifying non-root user install/uninstall & GNOME desktop launcher..."
useradd -m -s /bin/bash testuser
su - testuser -c 'PHONECAM_TEST=1 phonecam install --user'

USER_HOME="/home/testuser"
USER_BIN="${USER_HOME}/.local/bin/phonecam"
USER_DESKTOP="${USER_HOME}/.local/share/applications/phonecam.desktop"
USER_CONFIG="${USER_HOME}/.config/phonecam/config.toml"

for f in "$USER_BIN" "$USER_DESKTOP" "$USER_CONFIG"; do
    if [ ! -f "$f" ]; then
        echo "  [FAIL] Missing user-installed file: $f" >&2
        exit 1
    fi
done
if ! grep -q "^Exec=${USER_BIN}$" "$USER_DESKTOP"; then
    echo "  [FAIL] User desktop entry does not use absolute Exec=${USER_BIN}:" >&2
    cat "$USER_DESKTOP" >&2
    exit 1
fi
desktop-file-validate "$USER_DESKTOP"
echo "  [PASS] User desktop launcher has absolute Exec=${USER_BIN} and passes desktop-file-validate"

su - testuser -c 'PHONECAM_TEST=1 phonecam uninstall --user'
if [ -e "$USER_BIN" ] || [ -e "$USER_DESKTOP" ]; then
    echo "  [FAIL] phonecam uninstall --user left files behind" >&2
    exit 1
fi
echo "  [PASS] Non-root user install & uninstall lifecycle passed cleanly"

# 8. Verify visudo in /usr/sbin validates generated sudoers syntax
echo "==> Step 8: Verifying /usr/sbin/visudo syntax check..."
TMP_SUDOERS="$TMP_WORK/phonecam-sudoers"
printf 'testuser ALL=(ALL) NOPASSWD: /usr/local/libexec/phonecam-v4l2-ctl load\ntestuser ALL=(ALL) NOPASSWD: /usr/local/libexec/phonecam-v4l2-ctl unload\ntestuser ALL=(ALL) NOPASSWD: /usr/local/libexec/phonecam-v4l2-ctl chmod\n' > "$TMP_SUDOERS"
chmod 0440 "$TMP_SUDOERS"
/usr/sbin/visudo -c -f "$TMP_SUDOERS" >/dev/null
echo "  [PASS] /usr/sbin/visudo validated wildcard-free sudoers rules"

# 9. Verify clean .deb removal & purge
echo "==> Step 9: Verifying dpkg remove & purge..."
dpkg -r phonecam
dpkg --purge phonecam
for removed in /usr/bin/phonecam /usr/local/libexec/phonecam-v4l2-ctl /etc/modprobe.d/v4l2loopback.conf /etc/sudoers.d/phonecam-v4l2loopback; do
    if [ -e "$removed" ]; then
        echo "  [FAIL] dpkg --purge left behind: $removed" >&2
        exit 1
    fi
done
echo "  [PASS] dpkg remove & purge cleaned up all files cleanly"

echo "=========================================================="
echo "  [PASS] All Ubuntu 24.04 Docker E2E Checks Passed!"
echo "=========================================================="
