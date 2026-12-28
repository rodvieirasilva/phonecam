#!/usr/bin/env bash
# ==============================================================================
# tests/test-ui.sh - Native GTK4 / Libadwaita UI Test Suite (Click & TestIDs)
# ==============================================================================

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$SCRIPT_DIR"

echo "=========================================================="
echo "  PhoneCam Native GTK4 & Libadwaita UI Tests"
echo "=========================================================="

echo "==> Running cargo test --test ui_test..."
cargo test --test ui_test -- --nocapture

echo "=========================================================="
echo "  [PASS] All UI Tests Passed Successfully!"
echo "=========================================================="
exit 0
