#!/usr/bin/env bash
# ==============================================================================
# tests/test-package-e2e.sh - Package Lifecycle & E2E Validation
# ==============================================================================

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$SCRIPT_DIR"

echo "==> Running Full Test Suite (Unit & Integration)..."
cargo test --all-targets

echo "==> Running Fake Phone E2E Test Suite..."
cargo test --test fake_phone_e2e

echo "==> Running Native GTK4 UI Test Suite..."
./tests/test-ui.sh

echo "==> Running Terminal TUI E2E Test Suite..."
./tests/test-tui-e2e.sh

echo "==> Running Video Stream Hardware OCR E2E Verification..."
./tests/test-ocr-e2e.sh

echo "==> Running Performance, Memory, CPU & Teardown E2E..."
./tests/test-perf-e2e.sh

echo "==> Running Browser WebRTC Virtual Camera E2E Suite..."
./tests/test-browser-e2e.sh

echo "==> Running Cable Disconnect & Auto-Reconnect Fault Tolerance E2E..."
./tests/test-reconnect-e2e.sh

echo "==> Running CLI, Assets & Structure E2E Tests..."
PHONECAM_E2E_SKIP_SUBSUITES=1 ./tests/test-e2e.sh

echo "==> Verifying Arch PKGBUILD syntax..."
bash -n pkgbuild/PKGBUILD
if command -v makepkg >/dev/null 2>&1; then
    (cd pkgbuild && makepkg --verifysource)
fi

echo "[PASS] All E2E & Package Tests Succeeded Cleanly!"
