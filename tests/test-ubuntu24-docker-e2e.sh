#!/usr/bin/env bash
# ==============================================================================
# tests/test-ubuntu24-docker-e2e.sh - Full Ubuntu 24.04 LTS Docker E2E Suite
# ==============================================================================
# Builds PhoneCam, runs all Rust + GTK4 tests, builds the native .deb inside
# ubuntu:24.04, installs the .deb into a clean ubuntu:24.04 runtime image, and
# verifies ABI linking, /usr/sbin helper resolution, real apt scrcpy 1.25
# rejection, user install/uninstall, visudo, and dpkg purge.
# ==============================================================================

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$SCRIPT_DIR"

NO_CACHE_ARGS=()
IMAGE_TAG="${PHONECAM_UBUNTU24_IMAGE:-phonecam-ubuntu24-e2e:local}"

usage() {
    cat << 'EOF'
Usage: tests/test-ubuntu24-docker-e2e.sh [OPTIONS]

Run the full Ubuntu 24.04 LTS Docker E2E build, test, .deb packaging, and clean
runtime verification suite.

Options:
  --no-cache    Pass --no-cache to docker/podman build
  -h, --help    Show this help message
EOF
}

while [ "$#" -gt 0 ]; do
    case "$1" in
        --no-cache)
            NO_CACHE_ARGS+=(--no-cache)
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

echo "=========================================================="
echo "  PhoneCam Ubuntu 24.04 LTS Docker E2E Test Suite"
echo "=========================================================="

ENGINE="${CONTAINER_ENGINE:-}"
if [ -z "$ENGINE" ]; then
    if command -v docker >/dev/null 2>&1 && docker info >/dev/null 2>&1; then
        ENGINE="docker"
    elif command -v podman >/dev/null 2>&1 && podman info >/dev/null 2>&1; then
        ENGINE="podman"
    fi
fi

if [ -z "$ENGINE" ]; then
    if [ "${REQUIRE_DOCKER:-0}" = "1" ]; then
        echo "[FAIL] No working docker or podman daemon available (REQUIRE_DOCKER=1)." >&2
        exit 1
    fi
    echo "[SKIP] No working docker or podman daemon available on this machine."
    exit 0
fi

echo "  Container engine: $ENGINE"
echo "  Dockerfile:       tests/Dockerfile.ubuntu24"
echo "  Image tag:        $IMAGE_TAG"

echo "==> Stage 1 & 2: Building Ubuntu 24.04 builder (cargo build + xvfb cargo test + .deb) & clean runtime image..."
"$ENGINE" build \
    "${NO_CACHE_ARGS[@]}" \
    -f "$SCRIPT_DIR/tests/Dockerfile.ubuntu24" \
    -t "$IMAGE_TAG" \
    "$SCRIPT_DIR"

echo "==> Stage 3: Executing clean Ubuntu 24.04 runtime E2E verification container..."
"$ENGINE" run --rm "$IMAGE_TAG"

echo "=========================================================="
echo "  [PASS] Ubuntu 24.04 LTS Docker E2E Suite Passed!"
echo "=========================================================="
