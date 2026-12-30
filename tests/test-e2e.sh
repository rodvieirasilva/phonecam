#!/usr/bin/env bash
# ==============================================================================
# tests/test-e2e.sh - End-to-End System, CLI & Package Lifecycle Verification
# ==============================================================================

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$SCRIPT_DIR"
# shellcheck source=tests/lib/e2e_common.sh
source "$SCRIPT_DIR/tests/lib/e2e_common.sh"

TMP_SUDOERS=""
# shellcheck disable=SC2329
cleanup() {
    rm -f "${TMP_SUDOERS:-}"
}
trap cleanup EXIT INT TERM

echo "=========================================================="
echo "  PhoneCam End-to-End (E2E) Test Suite"
echo "=========================================================="

FAILED=0

pass() {
    echo "  [PASS] $1"
}

fail() {
    echo "  [FAIL] $1"
    FAILED=$((FAILED + 1))
}

PHONECAM_BIN="$(detect_phonecam_bin "$SCRIPT_DIR")"

# 1. Binary checks
echo "==> Step 1: Testing CLI interface ($PHONECAM_BIN)..."
if "$PHONECAM_BIN" --help >/dev/null 2>&1; then
    pass "CLI --help executed successfully"
else
    fail "CLI --help failed"
fi

if "$PHONECAM_BIN" install --help >/dev/null 2>&1; then
    pass "CLI install --help executed successfully"
else
    fail "CLI install --help failed"
fi

if "$PHONECAM_BIN" uninstall --help >/dev/null 2>&1; then
    pass "CLI uninstall --help executed successfully"
else
    fail "CLI uninstall --help failed"
fi

if "$PHONECAM_BIN" doctor --help >/dev/null 2>&1; then
    pass "CLI doctor --help executed successfully"
else
    fail "CLI doctor --help failed"
fi

if "$PHONECAM_BIN" install --user --dry-run >/dev/null 2>&1; then
    pass "CLI install --user --dry-run executed successfully"
else
    fail "CLI install --user --dry-run failed"
fi

VERSION_OUT=$("$PHONECAM_BIN" --version 2>/dev/null || true)
EXPECTED_VER=$(grep '^version =' Cargo.toml | head -n1 | cut -d'"' -f2)
if grep -q "phonecam $EXPECTED_VER" <<< "$VERSION_OUT"; then
    pass "CLI --version reports 'phonecam $EXPECTED_VER'"
else
    fail "CLI --version mismatch: $VERSION_OUT (expected 'phonecam $EXPECTED_VER')"
fi

VERSION_JSON=$("$PHONECAM_BIN" version --json 2>/dev/null || true)
if grep -q "\"version\": \"$EXPECTED_VER\"" <<< "$VERSION_JSON" && grep -q '"git_sha"' <<< "$VERSION_JSON"; then
    pass "CLI version --json emits structured build metadata"
else
    fail "CLI version --json invalid: $VERSION_JSON"
fi

STATUS_OUT=$("$PHONECAM_BIN" --status 2>/dev/null || true)
if grep -q "Checking device connection" <<< "$STATUS_OUT"; then
    pass "CLI --status checked device connection cleanly"
else
    fail "CLI --status check failed: $STATUS_OUT"
fi

# 2. Desktop file validation
echo "==> Step 2: Testing Desktop Entry..."
if command -v desktop-file-validate >/dev/null 2>&1; then
    if desktop-file-validate pkgbuild/phonecam.desktop >/dev/null 2>&1; then
        pass "pkgbuild/phonecam.desktop passes desktop-file-validate"
    else
        fail "pkgbuild/phonecam.desktop failed validation"
    fi
else
    pass "desktop-file-validate not available (skipped)"
fi

# 3. Icon Asset validation
echo "==> Step 3: Testing Logo & Icon Assets..."
for asset in assets/phonecam.svg assets/phonecam.png assets/icon.png assets/screenshot-gui.png; do
    if [[ -f "$asset" && -s "$asset" ]]; then
        pass "$asset exists and is non-empty"
    else
        fail "$asset missing"
    fi
done

if [[ -f "assets/screenshot-tui.png" && -s "assets/screenshot-tui.png" ]]; then
    pass "assets/screenshot-tui.png exists and is non-empty"
    if command -v tesseract >/dev/null 2>&1; then
        OCR_TEXT=$(tesseract assets/screenshot-tui.png stdout 2>/dev/null || true)
        if grep -qiE "bash:|printf:|invalid format" <<< "$OCR_TEXT"; then
            fail "assets/screenshot-tui.png contains shell syntax error artifacts"
        else
            pass "assets/screenshot-tui.png verified clean of shell errors via OCR"
        fi
    fi
else
    fail "assets/screenshot-tui.png missing"
fi

# 4. Optional nested sub-suites (skipped in CI when already run as dedicated steps)
if [[ "${PHONECAM_E2E_SKIP_SUBSUITES:-0}" != "1" ]]; then
    echo "==> Step 4a: Testing Native GTK4 UI Button Clicks & TestIDs..."
    if ./tests/test-ui.sh; then
        pass "UI button click simulation & testIDs passed"
    else
        fail "UI button click simulation failed"
    fi

    echo "==> Step 4b: Testing Terminal TUI Dashboard E2E..."
    if ./tests/test-tui-e2e.sh; then
        pass "Terminal TUI dashboard auto-detach and display passed"
    else
        fail "Terminal TUI dashboard test failed"
    fi

    echo "==> Step 4c: Testing Performance, Memory, CPU & Teardown E2E..."
    if ./tests/test-perf-e2e.sh; then
        pass "Performance, Memory, CPU, and single-instance teardown passed"
    else
        fail "Performance, Memory, CPU & Teardown test failed"
    fi

    echo "==> Step 4d: Testing Browser WebRTC Virtual Camera E2E..."
    if ./tests/test-browser-e2e.sh; then
        pass "Browser WebRTC camera enumeration and attachment passed"
    else
        fail "Browser WebRTC test failed"
    fi

    echo "==> Step 4e: Testing Cable Disconnect & Auto-Reconnect Fault Tolerance..."
    if RECONNECT_CYCLES="${RECONNECT_CYCLES:-2}" RECONNECT_STANDBY_SEC="${RECONNECT_STANDBY_SEC:-3}" RECONNECT_STREAM_SEC="${RECONNECT_STREAM_SEC:-3}" ./tests/test-reconnect-e2e.sh; then
        pass "Cable disconnect standby and auto-reconnection passed"
    else
        fail "Cable disconnect & auto-reconnect test failed"
    fi
else
    pass "Nested sub-suites skipped (PHONECAM_E2E_SKIP_SUBSUITES=1)"
fi

# 5. Package structure verification
echo "==> Step 5: Testing Repository & Documentation Structure..."
REQUIRED_FILES=(
    "Cargo.toml"
    "Cargo.lock"
    "build.rs"
    "LICENSE"
    "README.md"
    "AGENTS.md"
    "RELEASE.md"
    "config.example.toml"
    "mise.toml"
    "docs/release-process.md"
    "pkgbuild/PKGBUILD"
    "pkgbuild/phonecam.desktop"
    "scripts/capture-screenshot.sh"
    "scripts/install-ubuntu-deps.sh"
    "scripts/build-deb.sh"
    "assets/icon.png"
    "src/lib.rs"
    "src/main.rs"
    "src/commands.rs"
    "src/doctor/mod.rs"
    "src/doctor/checks.rs"
    "src/doctor/phone.rs"
    "src/adb/mod.rs"
    "src/adb/compat.rs"
    "src/adb/parse.rs"
    "src/config/mod.rs"
    "src/installer/mod.rs"
    "src/instance.rs"
    "src/pipeline/mod.rs"
    "src/pipeline/logs.rs"
    "src/server/mod.rs"
    "src/server/dto.rs"
    "src/server/status_handlers.rs"
    "src/tui/mod.rs"
    "src/ui/mod.rs"
    "src/ui/theme.rs"
    "src/ui/client.rs"
    "src/ui/widgets.rs"
    "src/ui/widgets_camera.rs"
    "src/ui/state.rs"
    "src/ui/actions.rs"
    "src/ui/actions_stream.rs"
    "src/ui/actions_wifi.rs"
    "src/ui/preview.rs"
    "src/ui/gtk_app.rs"
    "src/ui/theme.css"
    "src/util/mod.rs"
    "src/util/exec.rs"
    "src/v4l2/mod.rs"
    "src/v4l2/probe.rs"
    "src/v4l2/wireplumber.rs"
    "tests/android_compat_tests.rs"
    "tests/installer_tests.rs"
    "tests/instance_tests.rs"
    "tests/server_security_tests.rs"
    "tests/ui_client_tests.rs"
    "tests/ui_compat_test.rs"
    "tests/ui_test.rs"
    "tests/reconnect_tests.rs"
    "tests/lib/e2e_common.sh"
    "tests/test-tui-e2e.sh"
    "tests/test-ocr-e2e.sh"
    "tests/test-perf-e2e.sh"
    "tests/test-browser-e2e.sh"
    "tests/test-reconnect-e2e.sh"
    "tests/Dockerfile.ubuntu24"
    "tests/ubuntu24-container-verify.sh"
    "tests/test-ubuntu24-docker-e2e.sh"
    "tests/webcam-test.html"
    "tests/test-ui.sh"
)

for file in "${REQUIRED_FILES[@]}"; do
    if [[ -f "$file" ]]; then
        pass "Found $file"
    else
        fail "Missing required file: $file"
    fi
done

# 6. Sudoers rule syntax verification
echo "==> Step 6: Testing Sudoers syntax..."
TMP_SUDOERS=$(mktemp "${TMPDIR:-/tmp}/phonecam_sudoers_XXXXXX")
printf 'ALL ALL=(ALL) NOPASSWD: /usr/local/libexec/phonecam-v4l2-ctl load\nALL ALL=(ALL) NOPASSWD: /usr/local/libexec/phonecam-v4l2-ctl unload\nALL ALL=(ALL) NOPASSWD: /usr/local/libexec/phonecam-v4l2-ctl chmod\n' > "$TMP_SUDOERS"
chmod 0440 "$TMP_SUDOERS" || true
if VISUDO_BIN="$(resolve_sys_bin visudo)"; then
    if "$VISUDO_BIN" -c -f "$TMP_SUDOERS" >/dev/null 2>&1 || sudo -n "$VISUDO_BIN" -c -f "$TMP_SUDOERS" >/dev/null 2>&1; then
        pass "Sudoers syntax is valid"
    else
        VISUDO_ERR="$("$VISUDO_BIN" -c -f "$TMP_SUDOERS" 2>&1 || true)"
        if grep -qiE "permission denied|unable to open" <<< "$VISUDO_ERR"; then
            pass "Sudoers syntax skipped (unprivileged visudo cannot read temp file)"
        else
            fail "Sudoers syntax check failed: $VISUDO_ERR"
        fi
    fi
else
    pass "visudo not installed (skipped)"
fi

echo "=========================================================="
if [[ $FAILED -eq 0 ]]; then
    echo "  [PASS] All E2E Tests Passed Successfully!"
    echo "=========================================================="
    exit 0
else
    echo "  [FAIL] $FAILED test(s) failed."
    echo "=========================================================="
    exit 1
fi
