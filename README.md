<p align="center">
  <img src="assets/phonecam.svg" width="160" height="160" alt="PhoneCam Logo">
</p>

<h1 align="center">PhoneCam</h1>

<p align="center">
  <a href="https://github.com/rodvieirasilva/phonecam/releases"><img src="https://img.shields.io/badge/version-v0.3.3-blue.svg?style=flat-square" alt="Version v0.3.3"></a>
  <img src="https://img.shields.io/badge/Rust-2024_Edition-orange.svg?style=flat-square" alt="Rust 2024">
  <img src="https://img.shields.io/badge/Platform-Omarchy_Linux-purple.svg?style=flat-square" alt="Omarchy Linux">
  <img src="https://img.shields.io/badge/License-MIT-green.svg?style=flat-square" alt="MIT License">
</p>

<p align="center">
  <strong>High-performance smartphone webcam virtual device manager for Omarchy Linux and Arch Linux.</strong><br>
  Built natively in <strong>Rust</strong> with an <strong>Omarchy-styled GTK4 / Libadwaita UI</strong>, leveraging <code>scrcpy</code> and <code>v4l2loopback</code> for zero-latency, studio-quality camera streaming directly into <code>/dev/video10</code>.
</p>

---

## Screenshots

### Modern GTK4 / Libadwaita Desktop Interface
![PhoneCam Desktop UI](assets/screenshot-gui.png)

### Interactive Terminal Dashboard (TUI)
![PhoneCam Terminal Dashboard (TUI)](assets/screenshot-tui.png)

---

## Overview & Architecture

**PhoneCam** transforms your Android smartphone (Samsung Galaxy, Google Pixel, OnePlus, etc.) into a studio-grade virtual webcam for Linux. Any desktop application—including **OBS Studio, Discord, Google Meet, Chromium, Firefox, Zoom, and Teams**—recognizes your phone as a standard UVC webcam (`/dev/video10`).

```mermaid
graph LR
    Phone[Android Smartphone\ne.g. Samsung Galaxy] -- USB-C / ADB --> SCRCPY[scrcpy Camera Engine]
    SCRCPY -- Raw Frame Sink --> V4L2[v4l2loopback\n/dev/video10]
    V4L2 --> Apps[OBS, Discord, Meet,\nFirefox, Zoom]
    
    Rust[PhoneCam Rust Core] -. Control & Lifecycle .-> SCRCPY
    Rust -. Module Load / Detach .-> V4L2
    Rust -. ADB Diagnostics .-> Phone
    
    GUI[Native GTK4 / Libadwaita UI] <== Local REST IPC ==> Rust
    TUI[Terminal Dashboard\n'Any Key Detach'] <== Crossterm ==> Rust
```

---

## Key Features

- **Single-Instance Exclusion**:
  - Linux kernel `flock`-backed mutual exclusion (`$XDG_RUNTIME_DIR/phonecam.lock`) prevents multiple instances from corrupting the virtual video device or colliding on IPC ports.
  - Secondary invocations automatically bring the running window into focus on Hyprland and exit cleanly with code 1.
- **Rigorous Clean Hardware Teardown**:
  - Guaranteed clean hardware release across all termination paths (`SIGINT`, `SIGTERM`, `SIGHUP`, window close, TUI exit).
  - Detaches `/dev/video10`, terminates streaming subprocesses (`scrcpy`, `ffmpeg`, `mpv`), and eliminates duplicate virtual devices upon relaunch.
- **Lean Memory & CPU Footprint**:
  - Tested continuously in CI: RSS memory < 25 MB (under 50 MB threshold), 0 KB memory drift, CPU utilization < 2% (under 35% threshold).
- **Wireless ADB over Wi-Fi & Fault-Tolerant Reconnection**:
  - Connect wirelessly to smartphones on your local network (`IP:PORT` or `IP:5555`).
  - One-click **Enable USB TCP/IP** button switches a USB-connected phone to port 5555 before unplugging the cable.
  - Fault tolerance standby: if the phone disconnects or Wi-Fi drops, background standby frames feed `/dev/video10` to prevent client apps (OBS, Discord, Zoom) from crashing, and automatically re-attaches upon reconnection.
- **Smart Phone & ADB Detection**:
  - Automatically identifies phone brand, model, Android version, and live battery level.
  - Clear user guidance if the phone is disconnected, offline, or awaiting USB debugging authorization.
- **Bidirectional Camera Selection**:
  - Click **Rear (Back)** or **Selfie (Front)** and the lens dropdown updates automatically to the primary sensor.
  - Select any specific camera lens (Wide, Ultrawide, Telephoto) and the front/back toggles automatically synchronize.
  - Automatically avoids the `Cannot specify both --camera-id and --camera-facing` conflict.
- **Cut & Aspect Ratio Crop**:
  - **Full Sensor**: Native uncropped camera sensor frame.
  - **16:9 Widescreen Crop**: High-speed native aspect ratio cropping (`--camera-ar=16:9`).
  - **4:3 Standard Crop**: Traditional video call framing (`--camera-ar=4:3`).
  - **1:1 Square (Avatar)**: Square crop for social media and avatar streams (`--camera-ar=1:1`).
  - **Custom Center Cut**: Pixel-perfect centering (`--crop=1920:1080:0:0`).
- **Omarchy Theme Synchronization**:
  - Automatically synchronizes with your Omarchy dark theme and live accent color from `~/.local/state/omarchy/current/theme/colors.toml`.
- **Live Desktop Preview**:
  - Click the **Preview** button or toggle to view a real-time on-screen monitor window while streaming to `/dev/video10`.
- **One-Time Root Setup (Zero Root Runtime)**:
  - Configures kernel autoloading at boot (`/etc/modules-load.d/v4l2loopback.conf`), module options (`/etc/modprobe.d/v4l2loopback.conf`), and non-root device permissions (`/etc/udev/rules.d/99-v4l2loopback.rules`).
  - **Root is required only once during installation.** Runtime execution runs 100% as an unprivileged user without password prompts.
- **Flip, Mirror & Invert Transformations**:
  - **Horizontal Mirror**: Natural webcam selfie orientation.
  - **Vertical Flip (180°)**: Correct upside-down tripod mountings.
  - **Color Invert (Negative)**: Real-time hardware ffmpeg negative filter.
- **Mathematically Aligned TUI Dashboard**:
  - Crossterm-powered terminal interface formatted with dynamic width padding to ensure consistent 68-character borders, live connection parameters, battery readout, and instantaneous any-key auto-detachment.

---

## Requirements & Dependencies

### 1. Dependency Overview

| Component | Package / Tool | Purpose |
|---|---|---|
| **Smartphone** | **Android 12 or later** | Required by `scrcpy` for `--video-source=camera` camera mirroring (Android 11 and earlier cannot stream camera video; `phonecam doctor` verifies PC setup plus any currently connected phone) |
| **Runtime** | `scrcpy` (>= 3.0) | Android camera video capture engine (Ubuntu 24.04 `apt` ships 1.25 — install 3.x) |
| **Runtime** | `android-tools` (`adb`) | Android Debug Bridge device communication & Wi-Fi TCP/IP |
| **Runtime** | `v4l2loopback-dkms` | Linux kernel virtual video loopback module (`/dev/video10`) |
| **Runtime** | `linux-headers` | Kernel header files required to build/load the v4l2loopback module |
| **Runtime / GUI** | `gtk4` & `libadwaita` | Native Omarchy desktop interface and Adwaita design system |
| **Runtime / Pipeline** | `ffmpeg` | Video transformations (invert/negative, standby slate loops) |
| **Build from Source** | `rust` & `cargo` | Rust compiler (2024 edition) and package manager |
| **Build from Source** | `pkg-config` | Build-time native library discovery |
| **Testing & OCR** | `tesseract` & language data | Optical Character Recognition engine for stream verification (`mise run test:ocr`, `mise run test:reconnect`) |
| **Testing & OCR** | `imagemagick` | High-contrast test pattern rendering for video OCR test suites |
| **Testing & Browser** | `brave` or `chromium` | Headless WebRTC device capture E2E test (`mise run test:browser`) |

---

### 2. How to Install Dependencies Locally

Choose the package manager command corresponding to your Linux distribution:

#### Arch Linux / Omarchy (Recommended)
```bash
# Core runtime + build tools
sudo pacman -S --needed rust cargo scrcpy android-tools v4l2loopback-dkms linux-headers gtk4 libadwaita ffmpeg

# Testing & E2E verification dependencies (OCR & Browser)
sudo pacman -S --needed tesseract tesseract-data-eng imagemagick brave
```

#### Ubuntu 24.04.5 LTS (Noble Numbat) & Debian

> [!IMPORTANT]
> Ubuntu 24.04 `apt` ships **`scrcpy 1.25`** (too old — PhoneCam requires **`scrcpy >= 3.0`** for camera streaming) and **`rustc 1.75`** (too old for Rust 2024 — source builds require Rust `>= 1.85` via `rustup`).
> Ubuntu 24.04.5 also ships an HWE kernel, so `linux-headers-$(uname -r)` is required for `v4l2loopback-dkms`.

**Recommended: install runtime dependencies + `scrcpy 3.x` with the helper script, then install the prebuilt `.deb` package (no Rust toolchain needed):**

```bash
# 1. Install HWE kernel headers, v4l2loopback-dkms, GTK4/Libadwaita, adb, ffmpeg, and scrcpy 3.x
./scripts/install-ubuntu-deps.sh

# 2. Install the prebuilt .deb release package (amd64 or arm64)
sudo apt install ./phonecam_0.3.2_amd64.deb

# 3. Configure passwordless /dev/video10 helper & sudoers once
sudo phonecam install

# 4. Verify environment readiness
phonecam doctor
```

If you prefer building from source on Ubuntu 24.04.5, pass `--with-rust` (installs Rust `>= 1.85` via `rustup`, never `apt install cargo rustc`):
```bash
./scripts/install-ubuntu-deps.sh --with-rust
cargo build --release --locked
./scripts/build-deb.sh   # optional: build dist/phonecam_<version>_<arch>.deb
```

> [!WARNING]
> **UEFI Secure Boot on Ubuntu 24.04.5**: If `modprobe v4l2loopback` fails with `Key was rejected by service`, check `mokutil --sb-state`, enroll the DKMS MOK key (`sudo update-secureboot-policy --enroll-key` and reboot to enroll), or disable Secure Boot in firmware.

#### Fedora
```bash
sudo dnf install -y cargo rust pkg-config scrcpy android-tools v4l2loopback kernel-devel \
    gtk4-devel libadwaita-devel ffmpeg tesseract tesseract-langpack-eng ImageMagick chromium
```

---

## Installation & System Packaging

### Why `sudo` is recommended during installation
Running `sudo phonecam install` (or running `./phonecam install` and accepting the one-time desktop Polkit prompt) configures your system once so that daily streaming requires zero passwords:
1. **Zero-Password Runtime Operation**: Installs a root-owned helper `/usr/local/libexec/phonecam-v4l2-ctl` with fixed, wildcard-free subcommands (`load`, `unload`, `chmod` strictly on `/dev/video10`) and creates `/etc/sudoers.d/phonecam-v4l2loopback` (validated via `visudo -cf`) granting passwordless execution exclusively to those three commands. Because of this, **PhoneCam NEVER prompts you for a sudo password when starting or stopping the webcam!**
2. **Kernel Module Auto-Loading**: Writes `/etc/modprobe.d/v4l2loopback.conf` (`exclusive_caps=1`) and `/etc/modules-load.d/v4l2loopback.conf` so `/dev/video10` automatically loads at boot and is recognized as a genuine capture device by Chromium, Brave, Zoom, Meet, and OBS.
3. **Udev & Group Permissions**: Installs `/etc/udev/rules.d/99-v4l2loopback.rules` (`MODE="0666"`, `GROUP="video"`) and adds your user to the `video` group, guaranteeing unrestricted non-root access to `/dev/video10`.
4. **Desktop Launcher & Icons**: Installs the binary to `/usr/local/bin/phonecam`, installs the application launcher to `/usr/share/applications/phonecam.desktop`, and updates the system icon cache.
5. **Preserved User Ownership**: When run as `sudo phonecam install`, PhoneCam automatically detects `$SUDO_USER` and sets correct user ownership on `~/.config/phonecam` and `~/.local/bin/phonecam`, ensuring your home directory remains owned by your user account.

> [!NOTE]
> If you prefer a user-space only setup without system modification, run `phonecam install --user` (installs solely to `~/.local/bin` and `~/.local/share`).

### Option 1: Install from Prebuilt `.deb` (Ubuntu / Debian) or Tarball (Recommended)
You can install PhoneCam directly without requiring Rust or Cargo:

```bash
# Ubuntu 24.04.5 LTS (.deb package, amd64 or arm64):
curl -LO https://github.com/rodvieirasilva/phonecam/releases/download/v0.3.2/phonecam_0.3.2_amd64.deb
sudo apt install ./phonecam_0.3.2_amd64.deb
sudo phonecam install

# Or download the generic Linux tarball (x86_64 or aarch64 / arm64):
curl -LO https://github.com/rodvieirasilva/phonecam/releases/download/v0.3.2/phonecam-v0.3.2-x86_64-linux.tar.gz

# Extract archive
tar -xzf phonecam-v0.3.2-x86_64-linux.tar.gz
cd phonecam-v0.3.2-x86_64-linux

# Run native installer with sudo (one-time setup for zero runtime password prompts)
sudo ./phonecam install
```

### Option 2: Build & Install with mise (Tool Manager)
If you use [mise](https://mise.jdx.dev):

```bash
cd ~/dev/phonecam
mise run install   # or: sudo $(which phonecam) install
```

### Option 3: Build & Install from Source (Cargo)
```bash
cd ~/dev/phonecam
cargo run --release -- install
```

### Option 4: Arch Linux Package (PKGBUILD)
```bash
cd ~/dev/phonecam/pkgbuild
makepkg -si
```

The native installer:
1. Installs the optimized binary into `/usr/local/bin/phonecam` and `~/.local/bin/phonecam`.
2. Registers the desktop launcher (`phonecam.desktop`) and scalable application icons.
3. Configures one-time non-root device permissions (`/etc/sudoers.d/phonecam-v4l2loopback`).
4. Registers the shortcut in the **Omarchy Menu** (`Super + Space` -> search `PhoneCam` or `webcam`).

To cleanly uninstall at any time:
```bash
sudo phonecam uninstall   # or: phonecam uninstall
```

---

## Usage & Controls

### Launch GUI
```bash
phonecam
```
Or summon from the Omarchy Menu: `Super + Space` -> search **PhoneCam**.

### Interactive Terminal Dashboard (TUI)
```bash
phonecam --tui
```
*Press ANY key (or 'q' / Ctrl+C) to stop and auto-detach the virtual device.*

### CLI Commands
```bash
# Start streaming in headless mode
phonecam --start

# Start front camera mirrored in 720p with 16:9 crop
phonecam --start --facing front --mirror --res 1280x720 --camera-ar 16:9

# Inspect connected cameras
phonecam --list-cameras

# Inspect status
phonecam --status

# Diagnose system dependencies, scrcpy >= 3.0, v4l2loopback, and Secure Boot
phonecam doctor
phonecam doctor --json

# Enable TCP/IP on USB-connected phone
phonecam --tcpip 5555

# Connect over Wi-Fi
phonecam --wifi 192.168.1.50:5555

# Detach virtual camera manually
phonecam --detach
```

---

## Configuration (`config.toml`)

PhoneCam persists all preferences (selected camera, resolution, rotation, flip, auto-start, and Wi-Fi addresses) automatically in `~/.config/phonecam/config.toml`.

An annotated template is provided in [`config.example.toml`](config.example.toml):

```toml
# Default IP address and port for ADB over Wi-Fi (empty by default so USB-only users skip LAN probing)
last_ip = ""

# List of remembered IP addresses
saved_ips = []

# Camera facing: "back" or "front"
facing = "back"

# Target capture resolution: "1920x1080", "1280x720", "3840x2160"
resolution = "1920x1080"

# Mirror stream horizontally (natural webcam preview)
flip_h = false

# Stream rotation: 0 (Normal), 90 (Clockwise), 180 (Inverted), 270 (Counter-Clockwise)
rotation = 0

# Invert stream colors (color negative effect)
invert = false

# Enable torch / flashlight (back camera only)
torch = false

# Automatically start streaming webcam when PhoneCam launches
auto_start = false
```

---

## Observability & Structured Logging

PhoneCam emits structured logs to `stderr` (or to a log file for the TUI, so the raw-mode
screen is never corrupted) and can optionally ship them directly to OpenObserve over
OTLP/HTTP JSON. Configuration comes from the environment, a gitignored project `.env`
(see [`.env.example`](.env.example)), CLI flags and `config.toml` (CLI > env > `.env` >
`config.toml` > defaults). `.env` is loaded from `PHONECAM_ENV_FILE`, then `./.env`, then
`${XDG_CONFIG_HOME:-~/.config}/phonecam/.env`.

### Environment variables

| Variable | Meaning | Default |
| :--- | :--- | :--- |
| `OBSERVABILITY_ENABLED` | Master switch for direct OTLP/HTTP export; `false` disables all network calls | `false` |
| `OBSERVABILITY_SERVICE` | Service identity (`service.name`, `service`, `process`) | `phonecam` |
| `OBSERVABILITY_ENV` | Environment (`homelab`, `prd`, `stg`, `dev`) | `homelab` |
| `OBSERVABILITY_HOST` | Machine identity (`host.name`, `host`) | OS hostname |
| `OBSERVABILITY_VERSION` | App SemVer override | `CARGO_PKG_VERSION` (build value) |
| `OBSERVABILITY_GIT_SHA` | Git SHA override | build.rs `PHONECAM_GIT_SHA` |
| `OBSERVABILITY_RELEASE_DATETIME` | UTC release/build time override | build.rs `PHONECAM_BUILD_TIMESTAMP` |
| `OBSERVABILITY_OTLP_ENDPOINT` | Direct OTLP/HTTP logs endpoint (`http://`; no TLS in the built-in exporter) | `http://observe.home.arpa/api/default/v1/logs` |
| `OBSERVABILITY_STREAM` | OpenObserve `stream-name` header | `homelab_logs` |
| `OPENOBSERVE_USER` / `OPENOBSERVE_PASSWORD` | HTTP Basic auth for OpenObserve | none (read from env / `.env`) |
| `OBSERVABILITY_LOG_LEVEL` / `LOG_LEVEL` / `RUST_LOG` / `--log-level` | Log level or `EnvFilter` directive (`silent` = `off`) | config.toml `log_level` = `info` |
| `OBSERVABILITY_LOG_FORMAT` / `LOG_FORMAT` / `--log-format` | Output format: `json` or `text` | config.toml `log_format` = `json` |
| `OBSERVABILITY_QUEUE_CAPACITY` | Bounded non-blocking OTLP queue capacity | `1024` |
| `OBSERVABILITY_FLUSH_INTERVAL_MS` | Exporter batch flush interval | `500` |
| `OBSERVABILITY_HTTP_TIMEOUT_MS` | Exporter connect/read/write timeout | `5000` |
| `PHONECAM_ENV_FILE` | Explicit `.env` path | `./.env` (or XDG config fallback) |
| `PHONECAM_LOG_FILE` | TUI/tracing log file path | `${XDG_STATE_HOME:-~/.local/state}/phonecam/phonecam.log` |

The exporter is a bounded, non-blocking queue served by a dedicated `phonecam-otlp`
thread: if the backend is slow or unreachable the UI never blocks or crashes, log lines
still reach the local sink, and the queue drops records with a rate-limited local
warning. `OBSERVABILITY_ENABLED=false` starts no thread and makes no network calls.

### Log record schema

Each JSON line contains `timestamp`, `observed_timestamp`, `level`, `severity_text`,
`severity_number`, `service`, `env`, `host`, `version`, `git_sha`, `release_datetime`,
`logger`, `message`. Request-scoped logs add `request_id`, `endpoint`, `http_method`,
`http_status`, `duration_ms` (and keep the existing `method`/`path` span fields). Errors
are one record with `event_name = "exception"` and a nested `exception` object
(`type`, `message`, `stacktrace`). All records are redacted centrally (passwords, tokens,
secrets, `Authorization`, cookies, URL userinfo, sensitive query parameters and private
key blocks), CR/LF and control characters are escaped, and fields are length-capped.

Alias mapping: `service`/`process` -> `service.name`, `env` -> `deployment.environment.name`,
`host` -> `host.name`, `version` -> `service.version`, `git_sha` -> `vcs.revision`,
`release_datetime` -> release/build timestamp, `http_method` -> `http.request.method`,
`http_status` -> `http.response.status_code`, `endpoint` -> route/URI template.

Tests: `cargo test --test observability_tests` (config, redaction, payload serialization,
non-blocking bounded queue). The live OpenObserve round-trip is an ignored test:
`set -a; source ~/.credentials; set +a; cargo test --test observability_live -- --ignored --nocapture`.

---

## Testing & Verification

PhoneCam features an extensive automated test suite covering unit tests, integration tests, GTK4 widget interactions, TUI PTY sessions, live video stream OCR verification, and ARM64 cross-compilation:

```bash
# Run formatting and strict clippy checks
mise run check        # or: cargo fmt --check && cargo clippy --all-targets -- -D warnings

# Run all unit and integration tests
mise run test         # or: cargo test --all-targets

# Cross-compile optimized ARM64 (aarch64) release binary
mise run build:arm64

# Run Fake Phone E2E test suite (mocked ADB & hardware)
cargo test --test fake_phone_e2e

# Run Native GTK4 / Libadwaita UI test suite (click simulation & widget tree)
cargo test --test ui_test

# Run Terminal TUI dashboard PTY & keypress E2E test
mise run test:tui     # or: ./tests/test-tui-e2e.sh

# Run Video Stream Hardware OCR transformation verification
mise run test:ocr     # or: ./tests/test-ocr-e2e.sh

# Run Memory usage, CPU benchmarks, and clean teardown verification
mise run test:perf    # or: ./tests/test-perf-e2e.sh

# Run complete UI test suite
mise run test:ui      # or: ./tests/test-ui.sh

# Run headless browser (Brave / Chromium) WebRTC camera capture E2E test
mise run test:browser # or: ./tests/test-browser-e2e.sh

# Run cable disconnect & auto-reconnect fault-tolerance E2E test
mise run test:reconnect # or: ./tests/test-reconnect-e2e.sh

# Run complete package lifecycle verification
mise run test:e2e     # or: ./tests/test-package-e2e.sh

# Run full Ubuntu 24.04 LTS Docker E2E suite (build, GTK4 tests, .deb install & clean runtime verify)
mise run test:ubuntu24 # or: ./tests/test-ubuntu24-docker-e2e.sh
```

### Connection Fault Tolerance & Auto-Reconnection
PhoneCam implements hardware-level fault tolerance to survive sudden USB cable disconnects and Wi-Fi latency drops:
- **Zero-Drop Standby Slate**: If the phone is abruptly unplugged or Wi-Fi drops, PhoneCam immediately transitions `/dev/video10` to an internal standby loop. Client applications (OBS, Discord, Zoom, Google Meet, Brave) remain connected without encountering device errors or EOF.
- **Autonomous Recovery**: A continuous background health task polls ADB and attempts saved Wi-Fi reconnection. As soon as the smartphone reconnects, PhoneCam cleanly exits standby and resumes the studio stream seamlessly.
- **Automated Verification**: Run `mise run test:reconnect` to run a 5-cycle disconnect/reconnect stress test (>= 5s standby each) and verify via Optical Character Recognition (OCR) that the consumer survives uninterrupted and displays the exact reconnected number on screen.

### Browser Compatibility Testing
PhoneCam includes an interactive WebRTC test page (`tests/webcam-test.html`) designed specifically to verify virtual webcam device capture in Chromium, Brave, and Firefox:
- **Interactive Test**: Open `tests/webcam-test.html` in your browser to inspect camera device enumeration, video metadata, and live stream frame rates.
- **Automated Headless Test**: Run `mise run test:browser` to automatically launch an isolated browser instance and verify that WebRTC actively binds to `/dev/video10`.

### UI TestIDs (`widget_name`) Reference
For end-to-end automation and testing, all interactive elements in `src/ui/widgets.rs` and `src/ui/widgets_camera.rs` expose deterministic GTK4 `widget_name` test IDs:

| TestID (`widget_name`) | Control Type | Description |
| :--- | :--- | :--- |
| `btn-camera-rear` | `gtk4::Button` | Toggles rear camera (`facing: "back"`) |
| `btn-camera-front` | `gtk4::Button` | Toggles selfie camera (`facing: "front"`) |
| `combo-camera-lens` | `adw::ComboRow` | Selects specific phone lens sensor |
| `combo-resolution` | `adw::ComboRow` | Selects resolution (1080p, 720p, 4K, 2K) |
| `combo-crop` | `adw::ComboRow` | Selects crop preset (16:9, 4:3, 1:1, custom) |
| `combo-rotation` | `adw::ComboRow` | Selects rotation (0°, 90°, 180°, 270°) |
| `switch-flip-h` | `gtk4::Switch` | Horizontal flip / mirror |
| `switch-invert` | `gtk4::Switch` | Hardware color inversion filter |
| `switch-torch` | `gtk4::Switch` | Flashlight / studio torch |
| `switch-auto-start` | `gtk4::Switch` | Auto-starts stream on launch |
| `btn-preview` | `gtk4::Button` | Opens live preview window for `/dev/video10` |
| `btn-stream-action` | `gtk4::Button` | Starts / stops `/dev/video10` stream |
| `btn-refresh` | `gtk4::Button` | Manually polls ADB device status & logs |
| `input-wifi-address` | `gtk4::Entry` | Enters phone IP:Port for wireless ADB |
| `btn-wifi-connect` | `gtk4::Button` | Connects to phone wirelessly via ADB |
| `btn-wifi-tcpip` | `gtk4::Button` | Enables TCP/IP port on USB phone |
| `link-adb-docs` | `gtk4::LinkButton` | Opens Android debugging setup guide |
| `text-wifi-status` | `adw::ActionRow` | Displays live status and wireless guidance |

---

## License

MIT License © 2026 Rodrigo Vieira.
