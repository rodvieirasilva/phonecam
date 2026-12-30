#!/usr/bin/env bash
# ==============================================================================
# tests/test-browser-e2e.sh - Browser WebRTC & Hardware Virtual Device E2E Test
# ==============================================================================
# Verifies that Chromium / Brave browser interacting with PhoneCam:
# 1. PhoneCam initializes /dev/video10 and starts streaming
# 2. Serves tests/webcam-test.html over local HTTP (scoped to tests/)
# 3. Acquires 'PhoneCam Virtual Camera' in navigator.mediaDevices.getUserMedia()
# 4. Reports a valid PHONECAM_STREAM_RESULT JSON payload with non-zero dimensions
# ==============================================================================

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$SCRIPT_DIR"
# shellcheck source=tests/lib/e2e_common.sh
source "$SCRIPT_DIR/tests/lib/e2e_common.sh"

echo "=========================================================="
echo "  PhoneCam Browser WebRTC Virtual Camera E2E Test"
echo "=========================================================="

PHONECAM_BIN="$(detect_phonecam_bin "$SCRIPT_DIR")"
echo "  PhoneCam binary: $PHONECAM_BIN"

BROWSER_BIN="${BROWSER_OVERRIDE:-}"
if [ -n "$BROWSER_BIN" ] && { command -v "$BROWSER_BIN" >/dev/null 2>&1 || [ -x "$BROWSER_BIN" ]; }; then
    :
else
    BROWSER_BIN=""
    for candidate in brave brave-browser chromium chromium-browser /snap/bin/chromium google-chrome; do
        if command -v "$candidate" >/dev/null 2>&1 || [ -x "$candidate" ]; then
            BROWSER_BIN="$candidate"
            break
        fi
    done
    if [ -z "$BROWSER_BIN" ]; then
        echo "[SKIP] No Chromium-based browser (Brave / Chromium / Chrome) found on this machine."
        exit 0
    fi
fi

echo "  Browser detected: $BROWSER_BIN ($(command -v "$BROWSER_BIN" 2>/dev/null || printf '%s' "$BROWSER_BIN"))"

if ! ensure_video10_device; then
    echo "[SKIP] /dev/video10 loopback device is not available in this environment."
    exit 0
fi

init_e2e_sandbox "phonecam_browser_test"
TMP_PROFILE="$TMP_DIR/profile"
mkdir -p "$TMP_PROFILE"

# shellcheck disable=SC2329
cleanup() {
    stop_process_tree "${BROWSER_PID:-}"
    stop_process_tree "${PHONECAM_PID:-}"
    stop_process_tree "${HTTP_PID:-}"
    rm -rf "$TMP_DIR"
}
trap cleanup EXIT INT TERM

create_mock_adb "$MOCK_BIN_DIR" "BROWSER001"

cat << 'EOF' > "$MOCK_BIN_DIR/scrcpy"
#!/usr/bin/env bash
if [[ "${1:-}" == "--version" ]]; then
    echo "scrcpy 3.1 <https://github.com/Genymobile/scrcpy>"
    exit 0
fi
SINK=""
for arg in "$@"; do
    case "$arg" in
        --v4l2-sink=*) SINK="${arg#*=}" ;;
    esac
done
exec ffmpeg -nostdin -loglevel error -re -f lavfi -i testsrc=size=1280x720:rate=30 -f v4l2 -pix_fmt yuv420p "$SINK"
EOF
chmod +x "$MOCK_BIN_DIR/scrcpy"

export PATH="$MOCK_BIN_DIR:$PATH"

# Serve ONLY tests/ on an OS-assigned ephemeral port
PORT_FILE="$TMP_DIR/http_port"
echo "==> Step 1: Starting scoped test HTTP server..."
python3 - "$SCRIPT_DIR/tests" "$PORT_FILE" >/dev/null 2>&1 << 'EOF' &
import functools, http.server, socketserver, sys

serve_dir, port_file = sys.argv[1], sys.argv[2]
handler = functools.partial(http.server.SimpleHTTPRequestHandler, directory=serve_dir)
class SilentHandler(http.server.SimpleHTTPRequestHandler):
    def log_message(self, format, *args):
        pass
handler = functools.partial(SilentHandler, directory=serve_dir)
with socketserver.TCPServer(("127.0.0.1", 0), handler) as httpd:
    with open(port_file, "w") as f:
        f.write(str(httpd.server_address[1]))
    httpd.serve_forever()
EOF
HTTP_PID=$!

for _ in $(seq 1 25); do
    if [ -s "$PORT_FILE" ]; then
        break
    fi
    sleep 0.1
done
PORT="$(cat "$PORT_FILE" 2>/dev/null || true)"
if [ -z "$PORT" ]; then
    echo "  [FAIL] Failed to start local test HTTP server"
    exit 1
fi
echo "  [PASS] Test HTTP server listening on 127.0.0.1:$PORT"

echo "==> Step 2: Starting PhoneCam ($PHONECAM_BIN --start)..."
"$PHONECAM_BIN" --start > "$TMP_DIR/phonecam_stdout.log" 2>&1 &
PHONECAM_PID=$!
sleep 1.5

if ! kill -0 "$PHONECAM_PID" 2>/dev/null; then
    echo "  [FAIL] PhoneCam failed to start. Log:"
    cat "$TMP_DIR/phonecam_stdout.log"
    exit 1
fi
echo "  [PASS] PhoneCam running cleanly (PID: $PHONECAM_PID)"

echo "==> Step 3: Launching $BROWSER_BIN headless WebRTC instance..."
STDERR_LOG="$TMP_DIR/browser_stderr.log"

"$BROWSER_BIN" \
    --user-data-dir="$TMP_PROFILE" \
    --headless=new \
    --no-sandbox \
    --disable-dev-shm-usage \
    --disable-gpu \
    --log-level=0 \
    --use-fake-ui-for-media-stream \
    --enable-logging=stderr \
    --v=1 \
    "http://127.0.0.1:$PORT/webcam-test.html?autorun=1" >/dev/null 2>"$STDERR_LOG" &
BROWSER_PID=$!

echo "==> Step 4: Verifying WebRTC camera acquisition and live frame dimensions..."
STREAM_VERIFIED=false
ATTACHED_DEVICE=false

is_descendant_of() {
    local pid="$1"
    local ancestor="$2"
    local cur="$pid"
    local hops=0
    while [ -n "$cur" ] && [ "$cur" -gt 1 ] && [ "$hops" -lt 16 ]; do
        if [ "$cur" = "$ancestor" ]; then
            return 0
        fi
        if [ ! -r "/proc/$cur/stat" ]; then
            return 1
        fi
        cur="$(awk '{print $4}' "/proc/$cur/stat" 2>/dev/null || true)"
        hops=$((hops + 1))
    done
    return 1
}

for _ in $(seq 1 50); do
    if [ -f "$STDERR_LOG" ] && grep -q "PHONECAM_STREAM_RESULT:" "$STDERR_LOG"; then
        if python3 - "$STDERR_LOG" << 'EOF'
import json, re, sys
text = open(sys.argv[1], errors="ignore").read()
matches = re.findall(r'PHONECAM_STREAM_RESULT:\s*(\{[^\n]*\})', text)
for raw in reversed(matches):
    try:
        # Chromium stderr may append quote/source metadata after JSON
        obj, _ = json.JSONDecoder().raw_decode(raw)
        if (
            obj.get("success") is True
            and obj.get("isPhoneCam") is True
            and int(obj.get("width", 0)) > 0
            and int(obj.get("height", 0)) > 0
        ):
            print(f"Verified WebRTC stream: label={obj.get('label')!r} {obj.get('width')}x{obj.get('height')}")
            sys.exit(0)
    except Exception:
        continue
sys.exit(1)
EOF
        then
            STREAM_VERIFIED=true
        fi
    fi

    if [ -n "${BROWSER_PID:-}" ] && kill -0 "$BROWSER_PID" 2>/dev/null; then
        ACTIVE_PIDS="$(fuser /dev/video10 2>/dev/null || true)"
        for pid in $ACTIVE_PIDS; do
            if is_descendant_of "$pid" "$BROWSER_PID"; then
                ATTACHED_DEVICE=true
                break
            fi
        done
    fi

    if [ "$STREAM_VERIFIED" = true ]; then
        break
    fi
    sleep 0.2
done

stop_process_tree "${BROWSER_PID:-}"
unset BROWSER_PID

if [ "$STREAM_VERIFIED" != true ]; then
    echo "  [FAIL] $BROWSER_BIN did not report a valid PhoneCam WebRTC stream result (success=true, isPhoneCam=true, width>0, height>0)"
    echo "--- Browser Log (tail) ---"
    tail -n 60 "$STDERR_LOG" 2>/dev/null || true
    exit 1
fi

echo "  [PASS] $BROWSER_BIN verified live WebRTC video capture from 'PhoneCam Virtual Camera'"
if [ "$ATTACHED_DEVICE" = true ]; then
    echo "  [PASS] Confirmed $BROWSER_BIN process tree opened /dev/video10 directly"
fi

echo "=========================================================="
echo "  [PASS] Browser WebRTC E2E Test Succeeded with PhoneCam!"
echo "=========================================================="
exit 0
