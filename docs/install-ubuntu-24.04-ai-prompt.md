# AI Installation Prompt — PhoneCam v0.3.3 on Ubuntu 24.04.5 LTS

> **How to use:** Paste this entire file (or give it to your AI coding assistant on your Ubuntu 24.04.5 LTS machine) along with `phonecam_0.3.3_amd64.deb` (optional — the AI can also download it directly from GitHub Releases).
>
> **What's new in v0.3.3:** Detects phones running Android earlier than 12 (unsupported by `scrcpy` camera mirroring), shows a clear inline compatibility notice in the GUI instead of blank Preview or `mpv`/`ffplay` fallback errors, stops standby/restart loops for unsupported phones while preserving normal reconnect recovery, and adds an optional connected-phone check to `phonecam doctor`.
>
> **Fast upgrade from v0.3.1 / v0.3.2:** If `scrcpy 3.x` and `v4l2loopback` are already installed and working (`phonecam doctor` already passed), just install the new `.deb` and ensure your user is in the `video` group:
> ```bash
> sudo apt-get install -y ./phonecam_0.3.3_amd64.deb
> sudo usermod -aG video "$USER"
> phonecam doctor
> ```

---

## Prompt for the AI Assistant on Ubuntu 24.04.5 LTS

Install and verify **PhoneCam v0.3.3** on this **Ubuntu 24.04.5 LTS** machine so I can use my Android smartphone (USB-C or Wi-Fi ADB, **Android 12 or later**) as a virtual UVC webcam (`/dev/video10`) in Chrome, Brave, Firefox, OBS, Discord, Zoom, and Google Meet.

Follow these exact steps and stop to ask me only if a sudo password or UEFI Secure Boot MOK enrollment/reboot is required:

### Critical Ubuntu 24.04.5 Constraints (DO NOT VIOLATE)
1. **Do NOT install `scrcpy` from Ubuntu `apt`** — Ubuntu 24.04 ships `scrcpy 1.25`, which does NOT support `--video-source=camera` or `--v4l2-sink`. PhoneCam requires **`scrcpy >= 3.0`** installed to `/usr/local/bin/scrcpy` via `install-ubuntu-deps.sh`.
2. **Do NOT install `cargo`/`rustc` from `apt`** — Ubuntu 24.04 ships Rust 1.75 (incompatible with Rust 2024). Use the prebuilt `.deb` package below (zero Rust required).
3. **Use matching HWE kernel headers** (`linux-headers-$(uname -r)`) so `v4l2loopback-dkms` compiles cleanly for Ubuntu 24.04.5's HWE kernel.

---

### Step 1 — Obtain the Final Installation Resources (`v0.3.3`)

Check if `phonecam_0.3.3_amd64.deb` (or `phonecam_0.3.3_arm64.deb` on ARM64) and `install-ubuntu-deps.sh` are already in the current directory or `~/Downloads`. If not, download them directly from GitHub Release `v0.3.3`:

```bash
mkdir -p /tmp/phonecam-install && cd /tmp/phonecam-install
ARCH="$(dpkg --print-architecture)" # amd64 or arm64

# 1. Download Ubuntu 24.04 .deb package + SHA-256 checksum
curl -fsSL -O "https://github.com/rodvieirasilva/phonecam/releases/download/v0.3.3/phonecam_0.3.3_${ARCH}.deb"
curl -fsSL -O "https://github.com/rodvieirasilva/phonecam/releases/download/v0.3.3/phonecam_0.3.3_${ARCH}.deb.sha256"
sha256sum -c "phonecam_0.3.3_${ARCH}.deb.sha256"

# 2. Download the Ubuntu 24.04.5 dependency & scrcpy 3.x installer script
curl -fsSL -o install-ubuntu-deps.sh \
  "https://raw.githubusercontent.com/rodvieirasilva/phonecam/v0.3.3/scripts/install-ubuntu-deps.sh"
chmod +x install-ubuntu-deps.sh
```

---

### Step 2 — Install Ubuntu 24.04.5 Dependencies & `scrcpy 3.x`

Run the installer script (it installs `linux-headers-$(uname -r)`, `v4l2loopback-dkms`, `v4l-utils`, `adb`, `ffmpeg`, `libgtk-4-1`, `libadwaita-1-0`, `mpv`, builds/installs `scrcpy 3.1` to `/usr/local/bin/scrcpy`, and checks Secure Boot):

```bash
./install-ubuntu-deps.sh
```

Verify `scrcpy >= 3.0` is now active in `PATH` (if `/usr/bin/scrcpy` 1.25 was previously installed via `apt`, remove it with `sudo apt remove -y scrcpy` so `/usr/local/bin/scrcpy` takes precedence):

```bash
which scrcpy
scrcpy --version | head -n 1
```

---

### Step 3 — Install the PhoneCam `.deb` Package & Configure Zero-Password Runtime

Install the `.deb` package via `apt`:

```bash
ARCH="$(dpkg --print-architecture)"
sudo apt-get update
sudo apt-get install -y "./phonecam_0.3.3_${ARCH}.deb"
```

Configure passwordless `/dev/video10` management (creates `/etc/sudoers.d/phonecam-v4l2loopback` scoped strictly to `/usr/local/libexec/phonecam-v4l2-ctl {load|unload|chmod}`, adds your user to the `video` group, and configures udev/modprobe):

```bash
sudo phonecam install
```

*(Note: After being added to the `video` group for the first time, log out/in or run `newgrp video` if needed; the udev rule also sets `MODE="0666"` on `/dev/video10` so it works immediately.)*

---

### Step 4 — Verify `v4l2loopback` & UEFI Secure Boot

Test loading the virtual webcam kernel module:

```bash
sudo /usr/local/libexec/phonecam-v4l2-ctl load
ls -la /dev/video10
```

- **If `modprobe` fails with `Key was rejected by service` or `Operation not permitted`:**
  Check `mokutil --sb-state`. If UEFI Secure Boot is enabled, instruct me to enroll the Ubuntu DKMS MOK key:
  ```bash
  sudo update-secureboot-policy --enroll-key
  ```
  Then reboot, select **Enroll MOK** in the blue MokManager screen, and re-test `sudo /usr/local/libexec/phonecam-v4l2-ctl load`.
- **If `modprobe` reports module not found:**
  Ensure `linux-headers-$(uname -r)` is installed and rebuild DKMS:
  ```bash
  sudo apt-get install -y "linux-headers-$(uname -r)"
  sudo dpkg-reconfigure v4l2loopback-dkms
  ```

---

### Step 5 — Run Diagnostics & Confirm Ready

Run `phonecam doctor` and confirm all required checks pass:

```bash
phonecam --version
phonecam doctor
```

Expected:
- `adb`: PASS
- `scrcpy`: PASS (`v3.x`)
- `ffmpeg`: PASS
- `v4l2loopback`: PASS (`/dev/video10` present and writable)
- `v4l2_helper`: PASS (`/usr/local/libexec/phonecam-v4l2-ctl` installed)
- `phone` (optional): verifies the connected phone runs **Android 12 or later** (required for `scrcpy` camera mirroring — a PC-side `Result: OK` confirms computer setup only; phones on Android 11 or earlier cannot stream camera video).

Report the exact `phonecam doctor` output and any issues encountered. Once green, I can launch the GUI with `phonecam` (or from the Ubuntu app launcher) or the terminal dashboard with `phonecam --tui`.
