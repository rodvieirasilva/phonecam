#!/usr/bin/env bash
# ==============================================================================
# tests/test-android-emulator.sh - Live Android Emulator / Hardware E2E Test
# ==============================================================================

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$SCRIPT_DIR"
# shellcheck source=tests/lib/e2e_common.sh
source "$SCRIPT_DIR/tests/lib/e2e_common.sh"

echo "=========================================================="
echo "  PhoneCam Live Android Device & Emulator Test Suite"
echo "=========================================================="

# 1. Check ADB daemon
if ! command -v adb >/dev/null 2>&1; then
    echo "[ERROR] 'adb' is not installed."
    exit 1
fi

# 2. Check for running devices or emulators
DEVICES=$(adb devices | grep -v "List of devices" | grep "device$" || true)

if [[ -z "$DEVICES" ]]; then
    echo "[INFO] No active Android emulator or phone detected in 'adb devices'."
    echo ""
    echo "To run an Android emulator for testing:"
    echo "  1. If Android SDK is installed:"
    echo "     emulator -avd <AVD_NAME> -no-window -gpu swiftshader_indirect &"
    echo "     adb wait-for-device"
    echo "  2. Or connect an Android smartphone via USB-C with USB Debugging enabled."
    echo ""
    echo "Skipping live hardware streaming test (using mock E2E test suite instead)..."
    cargo test --test fake_phone_e2e
    exit 0
fi

SERIAL=$(echo "$DEVICES" | head -n 1 | awk '{print $1}')
MODEL=$(adb -s "$SERIAL" shell getprop ro.product.model 2>/dev/null || echo "Generic Device")
BRAND=$(adb -s "$SERIAL" shell getprop ro.product.brand 2>/dev/null || echo "Android")

echo "[OK] Detected Android Target:"
echo "   Serial: $SERIAL"
echo "   Model:  $BRAND $MODEL"

PHONECAM_BIN="$(detect_phonecam_bin "$SCRIPT_DIR")"

# 3. Test phonecam CLI status detection on live device
echo "==> Step 1: Testing PhoneCam status inspection..."
"$PHONECAM_BIN" --status

# 4. Test camera enumeration on live device
echo "==> Step 2: Testing camera listing via scrcpy..."
"$PHONECAM_BIN" --list-cameras || true

# 5. Test live virtual device streaming for 3 seconds
echo "==> Step 3: Testing 3-second live streaming into /dev/video10..."
if [[ -c /dev/video10 ]]; then
    EMU_LOG="$(mktemp "${TMPDIR:-/tmp}/phonecam_emu_XXXXXX.log")"
    STREAM_PID=""
    # shellcheck disable=SC2329
    cleanup() {
        stop_process_tree "${STREAM_PID:-}"
        rm -f "${EMU_LOG:-}"
    }
    trap cleanup EXIT INT TERM

    "$PHONECAM_BIN" --start --res 1280x720 > "$EMU_LOG" 2>&1 &
    STREAM_PID=$!

    sleep 3

    if ! kill -0 "$STREAM_PID" 2>/dev/null; then
        echo "[FAIL] PhoneCam stream process exited prematurely!"
        cat "$EMU_LOG"
        exit 1
    fi

    kill -SIGINT "$STREAM_PID" 2>/dev/null || true
    wait "$STREAM_PID" 2>/dev/null || true
    STREAM_PID=""
    "$PHONECAM_BIN" --detach >/dev/null 2>&1 || true

    echo "[OK] Live streaming verified without errors!"
else
    echo "[INFO] /dev/video10 not initialized yet. Skipping live frame sink."
fi

echo "=========================================================="
echo "  Android Live Target Tests Completed Successfully!"
echo "=========================================================="
