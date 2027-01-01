# AGENTS.md — Contributor & AI Agent Guidelines for PhoneCam

Welcome! This document provides architectural invariants, engineering standards, and developer instructions for AI agents and human contributors working on the **PhoneCam** repository.

---

## 1. Project Overview & Mission

**PhoneCam** is a high-performance smartphone webcam virtual device manager built specifically for **Omarchy Linux** (Arch Linux / Wayland).

- **Core Goal**: Expose any Android smartphone connected via USB as a zero-latency, studio-quality UVC webcam (`/dev/video10`) for all Linux applications (OBS, Discord, Zoom, Meet, Firefox, Chromium).
- **Core Technology**: Rust 2024 edition, `scrcpy 5.x`, `v4l2loopback`, and `GTK4 / Libadwaita`.
- **Interface**: Dual-mode UI:
  1. Modern native **GTK4 / Libadwaita** desktop window with Omarchy dark theme and live accent color (same pattern as SoundThis and Lan-Mouse).
  2. Interactive **Terminal TUI** dashboard with auto-detachment on **ANY KEY** press.
- **Transformations**: Live switching between Front/Back cameras, Cut (Crop presets: 16:9, 4:3, 1:1, full), Resize (1080p, 720p, 4K), Invert (color negative filter), and Flip (horizontal mirror & vertical).

---

## 2. Architectural Invariants

Agents modifying or extending PhoneCam must adhere to the following core invariants:

1. **Clean Hardware Teardown**:
   - The virtual device `/dev/video10` must NEVER be left orphaned or in an unreadable state.
   - Any exit path (closing GUI window, pressing Escape/q in TUI, `SIGINT`, `SIGTERM`, panic) must invoke `StreamManager::stop()` and `detach_loopback_device()`.
2. **Device State Resilience**:
   - The phone might be unplugged, unauthorized, screen-locked, or in charging-only mode at any point.
   - The application must never panic on missing ADB devices; it must display clear, actionable guidance to the user.
3. **Privilege Boundary Separation**:
   - The application itself runs as an unprivileged desktop user.
   - Kernel module loading (`load`/`unload`) and `/dev/video10` permission updates (`chmod`) are handled via a root-owned fixed-subcommand helper `/usr/local/libexec/phonecam-v4l2-ctl` authorized in `/etc/sudoers.d/phonecam-v4l2loopback` (validated via `visudo -cf`) or opt-in `~/.credentials` fallback.
   - Never run the GUI or scrcpy as root.
4. **Theme & Desktop Conformance**:
   - Always follow the Omarchy design guidelines: dark backgrounds (`#18181B`, `#27272A`), rounded corners (12px), and dynamic accent colors from `~/.local/state/omarchy/current/theme/colors.toml`.
5. **Single-Instance Exclusion**:
   - Only one PhoneCam process (`phonecam`, `--tui`, `--start`) may hold the hardware lock (`$XDG_RUNTIME_DIR/phonecam.lock`) at a time.
   - Secondary attempts must fail cleanly with exit code 1 and activate the existing window.
6. **Live Version Indicators**:
   - Both GTK4 window title bar and TUI header dashboard must dynamically source their version string from `env!("CARGO_PKG_VERSION")`.

---

## 3. Repository Layout & Component Responsibilities

```text
phonecam/
├── Cargo.toml                # Rust crate dependencies and build profiles
├── Cargo.lock                # Committed lockfile for reproducible & --locked builds
├── build.rs                  # Compile-time Git SHA & UTC build timestamp injector
├── mise.toml                 # Pinned linters, builds & test automation tasks
├── config.example.toml       # Template configuration file with all supported options
├── RELEASE.md                # Release, pre-flight gates & rollback runbook
├── docs/
│   └── release-process.md    # Detailed version bump & release checklist
├── assets/
│   ├── icon.png              # Standard repo icon copy (512x512)
│   ├── phonecam.svg          # Primary vector logo
│   ├── phonecam.png          # 512x512 rendered raster icon
│   ├── screenshot-gui.png    # Live GTK4 desktop screenshot
│   └── screenshot-tui.png    # Live terminal dashboard screenshot
├── pkgbuild/
│   ├── PKGBUILD              # Arch Linux package specification for Omarchy
│   └── phonecam.desktop      # XDG Desktop application launcher
├── scripts/
│   ├── capture-screenshot.sh # Pixel-perfect Wayland screenshot utility
│   ├── install-ubuntu-deps.sh # Ubuntu 24.04.5 LTS dependency & scrcpy 3.x installer
│   └── build-deb.sh          # Native Debian/Ubuntu .deb packager (amd64/arm64)
├── src/
│   ├── lib.rs                # Library crate root exporting domain modules
│   ├── main.rs               # Entry point, mode dispatcher
│   ├── commands.rs           # One-shot CLI handlers & logging setup
│   ├── cli.rs                # CLI argument parser (Clap with Option overrides)
│   ├── doctor/               # System dependency, scrcpy >= 3.0, v4l2, Secure Boot & phone checks
│   ├── config/               # Config models, validation, runtime precedence, user state
│   ├── installer/            # Native user & system installer with root helper & visudo check
│   ├── instance.rs           # Single-instance mutual exclusion lock (flock)
│   ├── observability/        # Structured JSON/text logs, redaction, build/env config & optional OTLP/HTTP exporter
│   ├── adb/                  # ADB device detection, parsing, Android 12+ compat, Wi-Fi & cameras
│   ├── v4l2/                 # Kernel module setup, VIDIOC_QUERYCAP probe, WirePlumber & teardown
│   ├── pipeline/             # scrcpy/ffmpeg stream lifecycle, args, logs & standby recovery
│   ├── server/               # Local Axum HTTP REST IPC, DTOs, status/control handlers & Auth
│   ├── tui/                  # Crossterm terminal UI with any-key auto-detach & resize guard
│   ├── ui/                   # Native GTK4 / Libadwaita desktop UI modules
│   │   ├── mod.rs            # Desktop UI entry points
│   │   ├── theme.rs          # Omarchy palette loading, CSS rendering & inotify watcher
│   │   ├── client.rs         # Local REST IPC client with custom auth header & async POST
│   │   ├── widgets.rs        # Primary GTK4 / Libadwaita window, stream & device groups
│   │   ├── widgets_camera.rs # Camera, geometry, transform & build-info widget groups
│   │   ├── state.rs          # Dynamic UI state updates, compatibility notice & async polling
│   │   ├── preview.rs        # Async V4L2 readiness check & mpv/ffplay preview orchestration
│   │   ├── actions.rs        # Settings, camera lens & facing signal wiring
│   │   ├── actions_stream.rs # Start/stop stream & preview button signal wiring
│   │   ├── actions_wifi.rs   # Non-blocking wireless ADB pairing signal wiring
│   │   ├── gtk_app.rs        # Application lifecycle, shortcuts & widget lookup
│   │   └── theme.css         # GTK4 / Libadwaita Omarchy theme template
│   └── util/                 # XDG paths, atomic writes, CSPRNG, timeouts & elevation
├── tests/
│   ├── lib/e2e_common.sh     # Shared E2E sandbox, binary & mock-ADB helpers
│   ├── adb_tests.rs          # ADB device & camera parsing tests
│   ├── cli_tests.rs          # CLI flag & parser tests
│   ├── config_tests.rs       # Config defaults & serialization tests
│   ├── fake_phone_e2e.rs     # Mock phone end-to-end integration tests
│   ├── installer_tests.rs    # Native installer lifecycle tests
│   ├── instance_tests.rs     # Single-instance lock unit & lifecycle tests
│   ├── pipeline_tests.rs     # Stream argument & lifecycle tests
│   ├── server_tests.rs       # Axum REST API endpoint tests
│   ├── server_security_tests.rs # Auth, CORS & DTO security tests
│   ├── ui_client_tests.rs    # Local HTTP client & chunked response tests
│   ├── ui_test.rs            # GTK4 / Libadwaita UI & widget click simulation tests
│   ├── util_tests.rs         # Theme & environment utility tests
│   ├── v4l2_tests.rs         # Device node & module tests
│   ├── test-ui.sh            # Native GTK4 UI test runner
│   ├── test-tui-e2e.sh       # Terminal TUI dashboard PTY & keypress E2E test
│   ├── test-ocr-e2e.sh       # Synthetic camera stream transformations OCR E2E verification
│   ├── test-perf-e2e.sh      # Memory usage (RSS), CPU benchmarks, and teardown E2E tests
│   ├── test-browser-e2e.sh   # Headless Brave/Chromium WebRTC video capture E2E test
│   ├── test-reconnect-e2e.sh # Cable disconnect & auto-reconnect fault-tolerance E2E test with OCR verification
│   ├── Dockerfile.ubuntu24   # Two-stage Ubuntu 24.04 LTS build, .deb packaging & clean runtime E2E image
│   ├── ubuntu24-container-verify.sh # Clean Ubuntu 24.04 runtime E2E verification script
│   ├── test-ubuntu24-docker-e2e.sh  # Host runner for Ubuntu 24.04 Docker E2E test suite
│   ├── webcam-test.html      # Interactive WebRTC device verification test page
│   ├── reconnect_tests.rs    # Fault tolerance & reconnection unit tests
│   ├── test-e2e.sh           # CLI, desktop & asset E2E script
│   ├── test-package-e2e.sh   # Full package lifecycle test runner
│   └── test-android-emulator.sh # Android emulator / live hardware test script
├── README.md                 # User-facing documentation
├── AGENTS.md                 # Contributor & Agent instructions (this file)
└── LICENSE                   # MIT License
```

---

## 4. Engineering Standards

### 4.1 Rust Guidelines
- **Edition**: Rust 2024.
- **Error Handling**: Use `anyhow::Result` for application-level logic with descriptive `.context(...)`. Use `thiserror` for typed errors when programmatic branching is required.
- **Async Runtime**: `tokio` for background tasks, HTTP server, and IPC.
- **Terminal Handling**: `crossterm` in raw mode with `event::poll` and `event::read` for non-blocking key detection.
- **Process Management**: Store `std::process::Child` handles and log subprocess output to `${XDG_STATE_HOME:-~/.local/state}/phonecam/phonecam.log` (overridable via `--log-file` / `PHONECAM_LOG_FILE`).

### 4.2 Native GTK4 / Libadwaita Guidelines
- Built with `gtk4` and `libadwaita` (`adw`).
- Communicates with the internal REST API on `127.0.0.1:41789`.
- Dynamic theme synchronizes with Omarchy colors via inotify monitoring of `~/.local/state/omarchy/current/theme/colors.toml`.
- Keyboard shortcuts (`Escape`, `q`, `Space`) are active application-wide.
- Automatic polling periodically (1500ms) detects phone plug/unplug events dynamically.
- **UI Testability & TestIDs**:
  - Assign deterministic `widget_name` test IDs to every interactive control:
    - `"btn-camera-rear"`, `"btn-camera-front"`: Camera facing buttons
    - `"combo-camera-lens"`: Sensor lens dropdown
    - `"combo-resolution"`: Capture resolution dropdown
    - `"combo-crop"`: Crop/framing preset dropdown
    - `"combo-rotation"`: Rotation dropdown (0°, 90°, 180°, 270°)
    - `"switch-flip-h"`, `"switch-invert"`, `"switch-torch"`, `"switch-auto-start"`: Feature switches
    - `"btn-preview"`, `"btn-stream-action"`: Primary action buttons
    - `"row-compatibility-notice"`: Inline unsupported-Android compatibility notice row
    - `"btn-refresh"`: Status & logs refresh button
    - `"input-wifi-address"`: IP:port input for ADB over Wi-Fi
    - `"btn-wifi-connect"`: Connect Wi-Fi ADB button
    - `"btn-wifi-tcpip"`: Enable USB TCP/IP button
    - `"text-wifi-status"`: Status message text for wireless ADB
    - `"link-adb-docs"`: Setup guide link button
  - All UI tests run via `cargo test --test ui_test` and `./tests/test-ui.sh`.

---

## 5. Development & Verification Commands

PhoneCam supports both [mise](https://mise.jdx.dev) tasks and direct Cargo commands.

### Build & Check
```bash
# Verify formatting, strict linter, shellcheck, actionlint & secret scan
mise run check        # runs rustfmt, clippy -D warnings, lint:sh, lint:ci & secrets

# Compile debug build
mise run build        # or: cargo build

# Compile optimized release binary
mise run build:release # or: cargo build --release

# Cross-compile optimized ARM64 (aarch64) release binary
mise run build:arm64
```

### Run Automated Tests
```bash
# Run all unit and integration tests
mise run test         # or: cargo test --all-targets

# Run mock phone end-to-end suite
cargo test --test fake_phone_e2e

# Run camera video stream transformation OCR suite
mise run test:ocr     # or: ./tests/test-ocr-e2e.sh

# Run memory RSS, CPU, and clean teardown performance suite
mise run test:perf    # or: ./tests/test-perf-e2e.sh

# Run terminal TUI dashboard PTY & keypress E2E suite
mise run test:tui     # or: ./tests/test-tui-e2e.sh

# Run native GTK4 UI click simulation & testID suite (under xvfb-run when headless)
mise run test:ui      # or: ./tests/test-ui.sh

# Run headless browser (Brave / Chromium) WebRTC camera capture E2E suite
mise run test:browser # or: ./tests/test-browser-e2e.sh

# Run cable disconnect & auto-reconnect fault-tolerance E2E suite (5 cycles, >= 5s, OCR verified)
mise run test:reconnect # or: ./tests/test-reconnect-e2e.sh

# Run complete system E2E validation
mise run test:e2e     # or: ./tests/test-package-e2e.sh
```

### Run Locally
```bash
# Run GUI mode
mise run gui          # or: cargo run

# Run Terminal TUI dashboard
mise run tui          # or: cargo run -- --tui

# Inspect phone cameras
phonecam --list-cameras

# Inspect status
phonecam --status
```

### System Installation & Packaging
```bash
# Run native installer via mise or direct binary (same pattern as SoundThis)
mise run install      # or: phonecam install (or: cargo run -- install)

# Run uninstaller
mise run uninstall    # or: phonecam uninstall

# Verify Arch PKGBUILD
cd pkgbuild && makepkg -fsi
```

---

## 6. Omarchy Menu & ASUS Provisioning Integration

PhoneCam is integrated into the official Omarchy setup:
- **Menu Shortcut**: Defined in `~/.config/omarchy/extensions/omarchy-menu.jsonc` under IDs `"phonecam"` and `"phonecam-tui"`.
- **System Provisioning**: Registered in the host provisioning script (`setup-asus.sh`) so full machine re-provisioning automatically builds and installs PhoneCam.

---

## Secret Scanning (Pre-Commit Gate)

Before committing or pushing, always run:

```bash
mise run secrets
```

Ensure zero leaked credentials or secrets (`gitleaks`) are present in the workspace or git history.
