#!/usr/bin/env bash
# ==============================================================================
# tests/test-ocr-e2e.sh - Optical Character Recognition (OCR) Stream Verification
# ==============================================================================
# Tests PhoneCam end-to-end across multiple hardware/software transformations:
# 1. Standard orientation (phonecam --start)
# 2. Horizontal mirror (phonecam --start --mirror)
# 3. 90° clockwise rotation (phonecam --start --rotation 90)
# 4. 180° inverted mount (phonecam --start --rotation 180)
# 5. Inverted colors (phonecam --start --invert)
# ==============================================================================

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$SCRIPT_DIR"
# shellcheck source=tests/lib/e2e_common.sh
source "$SCRIPT_DIR/tests/lib/e2e_common.sh"

echo "=========================================================="
echo "  PhoneCam Hardware OCR Video Stream Verification"
echo "=========================================================="

MAGICK="$(detect_magick_bin)"
if [ -z "$MAGICK" ]; then
    echo "[SKIP] ImageMagick ('magick' or 'convert') is required for OCR test suite."
    exit 0
fi

for cmd in ffmpeg tesseract; do
    if ! command -v "$cmd" >/dev/null 2>&1; then
        echo "[SKIP] '$cmd' is required for OCR test suite."
        exit 0
    fi
done

PHONECAM_BIN="$(detect_phonecam_bin "$SCRIPT_DIR")"

if ! ensure_video10_device; then
    echo "[SKIP] /dev/video10 loopback device node is not available in this environment."
    exit 0
fi

init_e2e_sandbox "phonecam_ocr_test"
ACTIVE_PC_PID=""

# shellcheck disable=SC2329
cleanup() {
    stop_process_tree "${ACTIVE_PC_PID:-}"
    rm -rf "$TMP_DIR"
}
trap cleanup EXIT INT TERM

EXPECTED_TOKEN="7419"
BASE_IMG="$TMP_DIR/base_token.png"
CAPTURED_FRAME="$TMP_DIR/captured_frame.png"
REVERSED_FRAME="$TMP_DIR/reversed_frame.png"

FONT_ARG=()
if FOUND_FONT="$(detect_dejavu_font)"; then
    FONT_ARG=(-font "$FOUND_FONT")
fi

"$MAGICK" -size 640x480 xc:white -fill black "${FONT_ARG[@]}" -pointsize 72 -gravity center -annotate +0+0 "$EXPECTED_TOKEN" "$BASE_IMG"

create_mock_adb "$MOCK_BIN_DIR" "FAKESAM001"

cat << EOF > "$MOCK_BIN_DIR/scrcpy"
#!/usr/bin/env bash
set -e
if [[ "\${1:-}" == "--version" ]]; then
    echo "scrcpy 3.1 <https://github.com/Genymobile/scrcpy>"
    exit 0
fi

ORIENTATION="0"
SINK=""
IS_PIPE=false

for arg in "\$@"; do
    case "\$arg" in
        --capture-orientation=*)
            ORIENTATION="\${arg#*=}"
            ;;
        --v4l2-sink=*)
            SINK="\${arg#*=}"
            ;;
        -r)
            IS_PIPE=true
            ;;
    esac
done

SRC_IMG="$BASE_IMG"
STAGE_IMG="$TMP_DIR/stage_\$ORIENTATION.png"

case "\$ORIENTATION" in
    0)
        cp "\$SRC_IMG" "\$STAGE_IMG"
        ;;
    flip0)
        "$MAGICK" "\$SRC_IMG" -flop "\$STAGE_IMG"
        ;;
    90)
        "$MAGICK" "\$SRC_IMG" -rotate 90 "\$STAGE_IMG"
        ;;
    180)
        "$MAGICK" "\$SRC_IMG" -rotate 180 "\$STAGE_IMG"
        ;;
    270)
        "$MAGICK" "\$SRC_IMG" -rotate 270 "\$STAGE_IMG"
        ;;
    flip90)
        "$MAGICK" "\$SRC_IMG" -flop -rotate 90 "\$STAGE_IMG"
        ;;
    flip180)
        "$MAGICK" "\$SRC_IMG" -flop -rotate 180 "\$STAGE_IMG"
        ;;
    flip270)
        "$MAGICK" "\$SRC_IMG" -flop -rotate 270 "\$STAGE_IMG"
        ;;
    *)
        cp "\$SRC_IMG" "\$STAGE_IMG"
        ;;
esac

if [ "\$IS_PIPE" = true ]; then
    exec ffmpeg -nostdin -loglevel error -re -loop 1 -i "\$STAGE_IMG" -c:v libx264 -preset ultrafast -tune zerolatency -pix_fmt yuv420p -t 10 -f matroska -
else
    exec ffmpeg -nostdin -loglevel error -re -loop 1 -i "\$STAGE_IMG" -t 10 -f v4l2 -pix_fmt yuv420p "\$SINK"
fi
EOF
chmod +x "$MOCK_BIN_DIR/scrcpy"

export PATH="$MOCK_BIN_DIR:$PATH"

verify_phonecam_stream() {
    local test_name="$1"
    local post_process_filter="$2"
    shift 2
    local phonecam_args=("$@")

    echo "==> Testing: $test_name..."
    echo "    Command: $PHONECAM_BIN ${phonecam_args[*]}"

    ensure_video10_device >/dev/null || true

    local log_file="$TMP_DIR/phonecam_${test_name// /_}.log"
    "$PHONECAM_BIN" "${phonecam_args[@]}" > "$log_file" 2>&1 &
    ACTIVE_PC_PID=$!

    sleep 2.0

    local captured=false
    for _ in {1..20}; do
        rm -f "$CAPTURED_FRAME" "$REVERSED_FRAME"
        if ffmpeg -nostdin -loglevel error -y -f v4l2 -i /dev/video10 -frames:v 1 -update 1 "$CAPTURED_FRAME" >/dev/null 2>&1; then
            if [ -f "$CAPTURED_FRAME" ] && [ -s "$CAPTURED_FRAME" ]; then
                captured=true
                break
            fi
        fi
        sleep 0.3
    done

    stop_process_tree "$ACTIVE_PC_PID"
    ACTIVE_PC_PID=""
    sleep 0.3

    if [ "$captured" != true ] || [ ! -f "$CAPTURED_FRAME" ] || [ ! -s "$CAPTURED_FRAME" ]; then
        echo "  [FAIL] Frame capture from /dev/video10 failed (empty or missing frame)"
        echo "--- PhoneCam Log ---"
        cat "$log_file" 2>/dev/null || true
        return 1
    fi

    if [ -n "$post_process_filter" ]; then
        local -a filter_args=()
        read -r -a filter_args <<< "$post_process_filter"
        "$MAGICK" "$CAPTURED_FRAME" "${filter_args[@]}" "$REVERSED_FRAME"
    else
        cp "$CAPTURED_FRAME" "$REVERSED_FRAME"
    fi

    local ocr_result
    ocr_result=$( (tesseract "$REVERSED_FRAME" stdout --psm 7 -l eng 2>/dev/null || true) | tr -d '[:space:]' )

    if [[ "$ocr_result" == *"$EXPECTED_TOKEN"* ]]; then
        echo "  [PASS] OCR verified token '$EXPECTED_TOKEN' (detected '$ocr_result')"
    else
        echo "  [FAIL] Expected token '$EXPECTED_TOKEN' but OCR read '$ocr_result'"
        return 1
    fi
}

verify_phonecam_stream "Standard Video Stream" "" --start
verify_phonecam_stream "Horizontal Mirror (Flip-H)" "-flop" --start --mirror
verify_phonecam_stream "90° Clockwise Rotation" "-rotate -90" --start --rotation 90
verify_phonecam_stream "180° Inverted Mount" "-rotate 180" --start --rotation 180
verify_phonecam_stream "Invert Colors (Negative Filter)" "-negate" --start --invert

echo "=========================================================="
echo "  [PASS] All PhoneCam OCR Video Stream Tests Passed!"
echo "=========================================================="
