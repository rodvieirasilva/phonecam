#!/usr/bin/env bash
# ==============================================================================
# PhoneCam Performance, Memory, CPU, Teardown & Single-Instance E2E Test Suite
# ==============================================================================
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
cd "$PROJECT_ROOT"
# shellcheck source=tests/lib/e2e_common.sh
source "$PROJECT_ROOT/tests/lib/e2e_common.sh"

PHONECAM_BIN="$(detect_phonecam_bin "$PROJECT_ROOT")"

echo "=========================================================="
echo "  PhoneCam Performance, Memory, CPU & Teardown E2E"
echo "  Binary: $PHONECAM_BIN"
echo "=========================================================="

if ! ensure_video10_device; then
    echo "[SKIP] /dev/video10 loopback device node is not available in this environment."
    exit 0
fi

init_e2e_sandbox "phonecam_perf"
PC_PID=""
NEW_PC_PID=""

# shellcheck disable=SC2329
cleanup() {
    stop_process_tree "${PC_PID:-}"
    stop_process_tree "${NEW_PC_PID:-}"
    rm -rf "$TMP_DIR"
}
trap cleanup EXIT INT TERM

create_mock_adb "$MOCK_BIN_DIR" "FAKESAM001"

cat << 'EOF' > "$MOCK_BIN_DIR/scrcpy"
#!/usr/bin/env bash
if [[ "${1:-}" == "--version" ]]; then
    echo "scrcpy 3.1 <https://github.com/Genymobile/scrcpy>"
    exit 0
fi
trap 'exit 0' SIGTERM SIGINT SIGHUP
while true; do
    sleep 0.1
done
EOF
chmod +x "$MOCK_BIN_DIR/scrcpy"

export PATH="$MOCK_BIN_DIR:$PATH"
LOCK_FILE="$XDG_RUNTIME_DIR/phonecam.lock"

# ------------------------------------------------------------------------------
# Test 1: Single-Instance Enforcement
# ------------------------------------------------------------------------------
echo "==> Step 1: Testing Single-Instance Mutual Exclusion..."

"$PHONECAM_BIN" --start > "$TMP_DIR/pc_instance1.log" 2>&1 &
PC_PID=$!

sleep 1.2
if ! kill -0 "$PC_PID" 2>/dev/null; then
    echo "  [FAIL] Primary instance failed to start. Log:"
    cat "$TMP_DIR/pc_instance1.log"
    exit 1
fi
echo "  [PASS] Primary instance 1 running (PID: $PC_PID)"

if [ ! -f "$LOCK_FILE" ]; then
    echo "  [FAIL] Lockfile $LOCK_FILE was not created"
    exit 1
fi
LOCKED_PID=$(tr -d ' \n\r' < "$LOCK_FILE")
if [ "$LOCKED_PID" != "$PC_PID" ]; then
    echo "  [FAIL] Lockfile PID ($LOCKED_PID) does not match primary instance PID ($PC_PID)"
    exit 1
fi
echo "  [PASS] Lockfile verified with correct PID ($LOCKED_PID)"

set +e
"$PHONECAM_BIN" --start > "$TMP_DIR/pc_instance2.log" 2>&1
INST2_EXIT=$?
set -e

if [ "$INST2_EXIT" -eq 0 ]; then
    echo "  [FAIL] Secondary instance succeeded when it should have been blocked!"
    cat "$TMP_DIR/pc_instance2.log"
    exit 1
fi

INST2_LOG=$(cat "$TMP_DIR/pc_instance2.log")
if [[ "$INST2_LOG" != *"already running"* ]]; then
    echo "  [FAIL] Secondary instance error message did not mention 'already running': $INST2_LOG"
    exit 1
fi
echo "  [PASS] Secondary instance correctly blocked with exit code $INST2_EXIT and message: '$INST2_LOG'"

if ! kill -0 "$PC_PID" 2>/dev/null; then
    echo "  [FAIL] Primary instance crashed when secondary instance attempted to launch!"
    exit 1
fi
echo "  [PASS] Primary instance 1 unaffected and still running cleanly"

# ------------------------------------------------------------------------------
# Test 2: Memory Usage & Leak Verification
# ------------------------------------------------------------------------------
echo "==> Step 2: Testing Memory Usage (RSS) & Stability..."

VM_RSS_KB=$(grep -i "VmRSS" "/proc/$PC_PID/status" | awk '{print $2}')
VM_HWM_KB=$(grep -i "VmHWM" "/proc/$PC_PID/status" | awk '{print $2}')
RSS_MB=$(LC_ALL=C awk "BEGIN {printf \"%.2f\", $VM_RSS_KB / 1024}")
HWM_MB=$(LC_ALL=C awk "BEGIN {printf \"%.2f\", $VM_HWM_KB / 1024}")

echo "  Measured VmRSS: ${RSS_MB} MB (${VM_RSS_KB} KB)"
echo "  Measured VmHWM: ${HWM_MB} MB (${VM_HWM_KB} KB)"

MAX_ALLOWED_RSS_KB=51200 # 50 MB
if [ "$VM_RSS_KB" -gt "$MAX_ALLOWED_RSS_KB" ]; then
    echo "  [FAIL] Memory RSS (${RSS_MB} MB) exceeded allowed threshold of 50 MB!"
    exit 1
fi
echo "  [PASS] Memory RSS (${RSS_MB} MB) is well within performance limits (< 50 MB)"

SAMPLES=()
for _ in {1..5}; do
    SAMPLES+=("$(grep -i "VmRSS" "/proc/$PC_PID/status" | awk '{print $2}')")
    sleep 0.2
done
INITIAL_SAMPLE=${SAMPLES[0]}
FINAL_SAMPLE=${SAMPLES[4]}
DELTA_KB=$(( FINAL_SAMPLE - INITIAL_SAMPLE ))
if [ "$DELTA_KB" -lt 0 ]; then DELTA_KB=$(( -DELTA_KB )); fi

echo "  Memory drift over 1s: ${DELTA_KB} KB"
if [ "$DELTA_KB" -gt 5120 ]; then # 5 MB threshold
    echo "  [FAIL] Detected potential memory leak: ${DELTA_KB} KB growth"
    exit 1
fi
echo "  [PASS] Memory is stable over time (drift: ${DELTA_KB} KB < 5 MB)"

# ------------------------------------------------------------------------------
# Test 3: CPU Usage Verification
# ------------------------------------------------------------------------------
echo "==> Step 3: Testing CPU Utilization..."

CPU_PCT=$(LC_ALL=C ps -o %cpu= -p "$PC_PID" | tr -d ' ')
echo "  Measured CPU usage: ${CPU_PCT}%"

CPU_INT=$(LC_ALL=C printf "%.0f" "$CPU_PCT" 2>/dev/null || echo "0")
if [ "$CPU_INT" -gt 35 ]; then
    echo "  [FAIL] CPU usage (${CPU_PCT}%) exceeded 35% threshold!"
    exit 1
fi
echo "  [PASS] CPU usage (${CPU_PCT}%) is within efficiency limits (< 35%)"

# ------------------------------------------------------------------------------
# Test 4: Clean Teardown & Lock Release Verification
# ------------------------------------------------------------------------------
echo "==> Step 4: Testing Clean Teardown & Device Lifecycle..."

OLD_PC_PID="$PC_PID"
kill -TERM "$PC_PID"
wait "$PC_PID" 2>/dev/null || true
PC_PID=""

sleep 0.5
if kill -0 "$OLD_PC_PID" 2>/dev/null; then
    echo "  [FAIL] Primary PhoneCam process ($OLD_PC_PID) is still lingering after SIGTERM!"
    exit 1
fi
echo "  [PASS] Primary PhoneCam process exited cleanly"

if pgrep -P "$OLD_PC_PID" >/dev/null 2>&1; then
    echo "  [FAIL] Orphan child processes of $OLD_PC_PID remain running!"
    exit 1
fi
echo "  [PASS] No orphan scrcpy or stream engine child processes remain"

if [ -f "$LOCK_FILE" ]; then
    set +e
    python3 - "$LOCK_FILE" 2>/dev/null << 'EOF'
import fcntl, sys
with open(sys.argv[1], "r+") as f:
    fcntl.flock(f, fcntl.LOCK_EX | fcntl.LOCK_NB)
EOF
    LOCK_TEST_EXIT=$?
    set -e
    if [ "$LOCK_TEST_EXIT" -ne 0 ]; then
        echo "  [FAIL] Lockfile was not unlocked after process exit!"
        exit 1
    fi
fi
echo "  [PASS] Single-instance lock cleanly released"

set +e
"$PHONECAM_BIN" --start > "$TMP_DIR/pc_instance3.log" 2>&1 &
NEW_PC_PID=$!
sleep 1.2
if kill -0 "$NEW_PC_PID" 2>/dev/null; then
    echo "  [PASS] New instance successfully started after teardown (PID: $NEW_PC_PID)"
    stop_process_tree "$NEW_PC_PID"
    NEW_PC_PID=""
else
    echo "  [FAIL] New instance failed to start after teardown. Log:"
    cat "$TMP_DIR/pc_instance3.log"
    exit 1
fi
set -e

echo "=========================================================="
echo "  [PASS] All Performance, Memory, CPU & Teardown Tests Passed!"
echo "=========================================================="
