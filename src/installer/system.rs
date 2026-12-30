use anyhow::{Context, Result, bail};
use std::fs;
use std::path::Path;
use std::process::Command;

use super::{DESKTOP_TEMPLATE, ICON_PNG, ICON_SVG};
use crate::util::{create_secure_temp_dir, is_valid_unix_username};

pub const V4L2_HELPER_PATH: &str = "/usr/local/libexec/phonecam-v4l2-ctl";

const V4L2_HELPER_SCRIPT: &str = r#"#!/usr/bin/env bash
set -euo pipefail

resolve_bin() {
  local name="$1"
  shift
  local candidate
  for candidate in "$@"; do
    if [ -x "$candidate" ]; then
      printf '%s\n' "$candidate"
      return 0
    fi
  done
  echo "phonecam-v4l2-ctl: required binary '$name' not found in trusted system paths" >&2
  exit 127
}

case "${1:-}" in
  load)
    MODPROBE="$(resolve_bin modprobe /usr/sbin/modprobe /sbin/modprobe /usr/bin/modprobe)"
    exec "$MODPROBE" v4l2loopback
    ;;
  unload)
    RMMOD="$(resolve_bin rmmod /usr/sbin/rmmod /sbin/rmmod /usr/bin/rmmod)"
    exec "$RMMOD" v4l2loopback
    ;;
  chmod)
    CHMOD="$(resolve_bin chmod /usr/bin/chmod /bin/chmod)"
    exec "$CHMOD" 666 /dev/video10
    ;;
  *)
    echo "Usage: phonecam-v4l2-ctl {load|unload|chmod}" >&2
    exit 2
    ;;
esac
"#;

fn shell_single_quote(input: &str) -> String {
    format!("'{}'", input.replace('\'', "'\\''"))
}

fn resolve_target_username() -> Result<String> {
    let is_root = unsafe { libc::geteuid() } == 0;
    let raw = if is_root {
        std::env::var("SUDO_USER")
            .ok()
            .filter(|u| !u.is_empty() && u != "root")
            .ok_or_else(|| {
                anyhow::anyhow!("Refusing system install as root without a non-root SUDO_USER")
            })?
    } else {
        Command::new("id")
            .arg("-un")
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|u| !u.is_empty())
            .or_else(|| std::env::var("USER").ok().filter(|u| !u.is_empty()))
            .ok_or_else(|| {
                anyhow::anyhow!("Could not determine current username for system install")
            })?
    };

    if raw == "root" || !is_valid_unix_username(&raw) {
        bail!("Refusing system install for invalid username '{}'", raw);
    }
    Ok(raw)
}

pub(crate) fn grant_portal_permissions() {
    for app_id in [
        "org.gnome.Snapshot",
        "snapshot",
        "brave",
        "brave-browser",
        "chromium",
        "chromium_chromium",
        "firefox",
        "google-chrome",
        "com.obsproject.Studio",
    ] {
        let mut bus_cmd = Command::new("busctl");
        if let Ok(sudo_user) = std::env::var("SUDO_USER")
            && !sudo_user.is_empty()
            && sudo_user != "root"
            && is_valid_unix_username(&sudo_user)
        {
            bus_cmd.arg(format!("--machine={}@.host", sudo_user));
        }
        let _ = bus_cmd
            .args([
                "--user",
                "call",
                "org.freedesktop.impl.portal.PermissionStore",
                "/org/freedesktop/impl/portal/PermissionStore",
                "org.freedesktop.impl.portal.PermissionStore",
                "SetPermission",
                "sbssas",
                "devices",
                "true",
                "camera",
                app_id,
                "1",
                "yes",
            ])
            .status();
    }
}

pub(crate) fn restore_sudo_ownership(home: &Path) {
    if let Ok(sudo_user) = std::env::var("SUDO_USER")
        && !sudo_user.is_empty()
        && sudo_user != "root"
        && is_valid_unix_username(&sudo_user)
    {
        let primary_group = Command::new("id")
            .args(["-gn", &sudo_user])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|g| !g.is_empty() && is_valid_unix_username(g))
            .unwrap_or_else(|| sudo_user.clone());
        let user_group = format!("{}:{}", sudo_user, primary_group);
        let _ = Command::new("chown")
            .args(["-R", &user_group])
            .arg(home.join(".config/phonecam"))
            .status();
        for rel in [
            ".local/bin/phonecam",
            ".local/share/applications/phonecam.desktop",
            ".local/share/icons/hicolor/scalable/apps/phonecam.svg",
            ".local/share/icons/hicolor/512x512/apps/phonecam.png",
        ] {
            let _ = Command::new("chown")
                .arg(&user_group)
                .arg(home.join(rel))
                .status();
        }
    }
}

pub(crate) fn install_system_files(bin_path: &Path, user_desktop: &Path) -> Result<()> {
    tracing::info!("Configuring system-level files and permissions (single elevation batch)...");

    let current_user = resolve_target_username()?;
    let tmp_dir = create_secure_temp_dir("phonecam_sysinstall")?;
    let result = (|| -> Result<()> {
        let tmp_desktop = tmp_dir.join("phonecam.desktop");
        let tmp_svg = tmp_dir.join("phonecam.svg");
        let tmp_png = tmp_dir.join("phonecam.png");
        let tmp_helper = tmp_dir.join("phonecam-v4l2-ctl");
        let tmp_sudoers = tmp_dir.join("phonecam-v4l2loopback.sudoers");
        let script_path = tmp_dir.join("sysinstall.sh");

        fs::write(&tmp_desktop, DESKTOP_TEMPLATE)?;
        fs::write(&tmp_svg, ICON_SVG)?;
        fs::write(&tmp_png, ICON_PNG)?;
        fs::write(&tmp_helper, V4L2_HELPER_SCRIPT)?;

        // Wildcard-free sudoers rules referencing only the root-owned fixed-subcommand helper.
        // Authorize both the installing user and the `video` group so managed/multi-user
        // workstations (e.g. admin account installing for a desktop user) never prompt on Stop.
        let sudoers_content = format!(
            "{user} ALL=(ALL) NOPASSWD: {helper} load\n\
             {user} ALL=(ALL) NOPASSWD: {helper} unload\n\
             {user} ALL=(ALL) NOPASSWD: {helper} chmod\n\
             %video ALL=(ALL) NOPASSWD: {helper} load\n\
             %video ALL=(ALL) NOPASSWD: {helper} unload\n\
             %video ALL=(ALL) NOPASSWD: {helper} chmod\n",
            user = current_user,
            helper = V4L2_HELPER_PATH
        );
        fs::write(&tmp_sudoers, sudoers_content)?;

        let sys_script = format!(
            r#"#!/usr/bin/env bash
set -euo pipefail
export PATH="/usr/sbin:/sbin:/usr/bin:/bin:$PATH"
BIN_PATH={bin_path}
TMP_DESKTOP={tmp_desktop}
TMP_SVG={tmp_svg}
TMP_PNG={tmp_png}
TMP_HELPER={tmp_helper}
TMP_SUDOERS={tmp_sudoers}
TARGET_USER={target_user}

if [ -f "$BIN_PATH" ]; then
    install -Dm755 "$BIN_PATH" /usr/local/bin/phonecam
fi
install -Dm755 -o root -g root "$TMP_HELPER" {helper_path}
install -Dm644 "$TMP_DESKTOP" /usr/share/applications/phonecam.desktop
install -Dm644 "$TMP_SVG" /usr/share/icons/hicolor/scalable/apps/phonecam.svg
install -Dm644 "$TMP_PNG" /usr/share/icons/hicolor/512x512/apps/phonecam.png
gtk-update-icon-cache -f -t /usr/share/icons/hicolor 2>/dev/null || true
update-desktop-database /usr/share/applications 2>/dev/null || true

mkdir -p /etc/modules-load.d /etc/modprobe.d /etc/udev/rules.d /etc/sudoers.d
printf '%s\n' 'v4l2loopback' > /etc/modules-load.d/v4l2loopback.conf
printf '%s\n' 'options v4l2loopback devices=1 video_nr=10 card_label="PhoneCam Virtual Camera" exclusive_caps=1 max_buffers=2' > /etc/modprobe.d/v4l2loopback.conf
cat << 'EOF' > /etc/udev/rules.d/99-v4l2loopback.rules
KERNEL=="video*", SUBSYSTEM=="video4linux", ATTR{{name}}=="PhoneCam*", MODE="0666", GROUP="video"
KERNEL=="video10", MODE="0666", GROUP="video"
EOF
udevadm control --reload-rules 2>/dev/null || true
udevadm trigger 2>/dev/null || true
usermod -aG video "$TARGET_USER" 2>/dev/null || true

if command -v visudo >/dev/null 2>&1; then
    visudo -cf "$TMP_SUDOERS"
fi
install -Dm440 -o root -g root "$TMP_SUDOERS" /etc/sudoers.d/phonecam-v4l2loopback
"#,
            bin_path = shell_single_quote(&bin_path.to_string_lossy()),
            tmp_desktop = shell_single_quote(&tmp_desktop.to_string_lossy()),
            tmp_svg = shell_single_quote(&tmp_svg.to_string_lossy()),
            tmp_png = shell_single_quote(&tmp_png.to_string_lossy()),
            tmp_helper = shell_single_quote(&tmp_helper.to_string_lossy()),
            tmp_sudoers = shell_single_quote(&tmp_sudoers.to_string_lossy()),
            target_user = shell_single_quote(&current_user),
            helper_path = shell_single_quote(V4L2_HELPER_PATH),
        );

        fs::write(&script_path, sys_script)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&script_path, fs::Permissions::from_mode(0o700))?;
        }
        crate::util::run_elevated("bash", &[&script_path.to_string_lossy()])
            .context("System installation elevation failed")?;
        if fs::remove_file(user_desktop).is_ok()
            && let Some(apps_dir) = user_desktop.parent()
        {
            let _ = Command::new("update-desktop-database")
                .arg(apps_dir)
                .status();
        }
        Ok(())
    })();

    let _ = fs::remove_dir_all(&tmp_dir);
    result
}

pub(crate) fn uninstall_system_files() -> Result<()> {
    let tmp_dir = create_secure_temp_dir("phonecam_sysuninstall")?;
    let result = (|| -> Result<()> {
        let script_path = tmp_dir.join("sysuninstall.sh");
        let sys_script = format!(
            r#"#!/usr/bin/env bash
set -euo pipefail
export PATH="/usr/sbin:/sbin:/usr/bin:/bin:$PATH"
rm -f /usr/local/bin/phonecam {helper}
rm -rf /usr/local/share/phonecam /usr/share/phonecam
rm -f /usr/share/applications/phonecam.desktop
rm -f /usr/share/icons/hicolor/scalable/apps/phonecam.svg
rm -f /usr/share/icons/hicolor/512x512/apps/phonecam.png
rm -f /etc/sudoers.d/phonecam-v4l2loopback
rm -f /etc/modules-load.d/v4l2loopback.conf
rm -f /etc/modprobe.d/v4l2loopback.conf
rm -f /etc/udev/rules.d/99-v4l2loopback.rules
udevadm control --reload-rules 2>/dev/null || true
update-desktop-database /usr/share/applications 2>/dev/null || true
gtk-update-icon-cache -f -t /usr/share/icons/hicolor 2>/dev/null || true
"#,
            helper = shell_single_quote(V4L2_HELPER_PATH)
        );
        fs::write(&script_path, sys_script)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&script_path, fs::Permissions::from_mode(0o700))?;
        }
        crate::util::run_elevated("bash", &[&script_path.to_string_lossy()])
            .context("System uninstallation elevation failed")?;
        Ok(())
    })();
    let _ = fs::remove_dir_all(&tmp_dir);
    result
}
