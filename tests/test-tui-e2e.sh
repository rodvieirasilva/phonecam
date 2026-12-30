#!/usr/bin/env bash
# ==============================================================================
# tests/test-tui-e2e.sh - TUI End-to-End Simulation & Auto-Detachment Test
# ==============================================================================

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$SCRIPT_DIR"
# shellcheck source=tests/lib/e2e_common.sh
source "$SCRIPT_DIR/tests/lib/e2e_common.sh"

echo "=========================================================="
echo "  PhoneCam Terminal Dashboard (TUI) E2E Test"
echo "=========================================================="

if ! ensure_video10_device; then
    echo "[SKIP] /dev/video10 loopback device node is not available in this environment."
    exit 0
fi

PHONECAM_BIN="$(detect_phonecam_bin "$SCRIPT_DIR")"
export PHONECAM_BIN

init_e2e_sandbox "phonecam_tui_test"

# shellcheck disable=SC2329
cleanup() {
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
trap "exit 0" SIGTERM SIGINT
while true; do
    sleep 0.1
done
EOF
chmod +x "$MOCK_BIN_DIR/scrcpy"

export PATH="$MOCK_BIN_DIR:$PATH"

python3 << 'EOF'
import os, pty, re, subprocess, sys, time

bin_path = os.environ.get("PHONECAM_BIN", "target/release/phonecam")
master, slave = pty.openpty()
p = subprocess.Popen([bin_path, "--tui"], stdin=slave, stdout=slave, stderr=slave)
os.close(slave)

time.sleep(1.8)

# Send "q" keypress to trigger auto-detachment on ANY KEY
os.write(master, b"q")

output = b""
for _ in range(25):
    try:
        data = os.read(master, 2048)
        if not data:
            break
        output += data
    except OSError:
        break
    time.sleep(0.1)

os.close(master)
try:
    p.wait(timeout=4)
except subprocess.TimeoutExpired:
    p.kill()
    p.wait()
    print("[FAIL] TUI process did not exit after keypress", file=sys.stderr)
    sys.exit(1)

out_text = output.decode("utf-8", errors="ignore")
print("Process exit code:", p.returncode)

if p.returncode != 0:
    print(f"[FAIL] TUI process exited with non-zero code {p.returncode}", file=sys.stderr)
    print("Output received:\n", out_text, file=sys.stderr)
    sys.exit(1)

if "PHONECAM VIRTUAL WEBCAM" not in out_text:
    print("[FAIL] Missing TUI banner in terminal output", file=sys.stderr)
    print("Output received:\n", out_text, file=sys.stderr)
    sys.exit(1)

with open("Cargo.toml") as f:
    ver_match = re.search(r'^version\s*=\s*"([^"]+)"', f.read(), re.M)
    pkg_ver = ver_match.group(1) if ver_match else ""

if not pkg_ver or f"v{pkg_ver}" not in out_text:
    print(f"[FAIL] Missing version v{pkg_ver} in TUI banner output", file=sys.stderr)
    print("Output received:\n", out_text, file=sys.stderr)
    sys.exit(1)

for forbidden in ["bash: line", "printf:", "invalid format"]:
    if forbidden in out_text:
        print(f"[FAIL] Found unexpected shell error in TUI output: {forbidden}", file=sys.stderr)
        print("Output received:\n", out_text, file=sys.stderr)
        sys.exit(1)

print("  [PASS] TUI dashboard rendered cleanly without shell syntax errors and auto-detached on keypress!")
EOF

echo "=========================================================="
echo "  [PASS] TUI E2E Test Passed Successfully!"
echo "=========================================================="
