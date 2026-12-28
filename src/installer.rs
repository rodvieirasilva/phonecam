use anyhow::{Context, Result, bail};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::util::{create_secure_temp_dir, is_valid_unix_username, write_file_atomic};

pub const DESKTOP_TEMPLATE: &str = include_str!("../pkgbuild/phonecam.desktop");
pub const ICON_SVG: &str = include_str!("../assets/phonecam.svg");
pub const ICON_PNG: &[u8] = include_bytes!("../assets/phonecam.png");
pub const CONFIG_TEMPLATE: &str = include_str!("../config.example.toml");

pub struct Installer;

fn shell_single_quote(input: &str) -> String {
    format!("'{}'", input.replace('\'', "'\\''"))
}

fn resolve_target_username() -> Result<String> {
    let raw = std::env::var("SUDO_USER")
        .ok()
        .filter(|u| !u.is_empty() && u != "root")
        .or_else(|| std::env::var("USER").ok().filter(|u| !u.is_empty()))
        .or_else(|| {
            Command::new("id")
                .arg("-un")
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        })
        .ok_or_else(|| {
            anyhow::anyhow!("Could not determine current username for system install")
        })?;

    if !is_valid_unix_username(&raw) {
        bail!("Refusing system install for invalid username '{}'", raw);
    }
    Ok(raw)
}

impl Installer {
    /// Validates all embedded asset templates to prevent shipping corrupted files.
    pub fn validate_templates() -> Result<()> {
        if !DESKTOP_TEMPLATE.contains("[Desktop Entry]")
            || !DESKTOP_TEMPLATE.contains("Name=PhoneCam")
        {
            bail!("Desktop template missing [Desktop Entry] or Name=PhoneCam");
        }
        if !ICON_SVG.contains("<svg") || !ICON_SVG.contains("</svg>") {
            bail!("Icon SVG appears incomplete or corrupted");
        }
        if ICON_PNG.len() < 8 || &ICON_PNG[1..4] != b"PNG" {
            bail!("Icon PNG is missing PNG magic header");
        }
        if !CONFIG_TEMPLATE.contains("facing =") || !CONFIG_TEMPLATE.contains("resolution =") {
            bail!("Config template missing default configuration fields");
        }
        Ok(())
    }

    /// Returns the current user's home directory.
    pub fn home_dir() -> PathBuf {
        crate::util::home_dir()
    }

    /// Resolves the currently running PhoneCam executable or installed location.
    pub fn resolve_bin_path() -> PathBuf {
        if let Ok(exe) = std::env::current_exe()
            && exe.exists()
        {
            return exe;
        }
        let home = Self::home_dir();
        let local_bin = home.join(".local/bin/phonecam");
        if local_bin.exists() {
            return local_bin;
        }
        let usr_local = PathBuf::from("/usr/local/bin/phonecam");
        if usr_local.exists() {
            return usr_local;
        }
        PathBuf::from("phonecam")
    }

    /// Determines if running in a test or CI environment to prevent unwanted system changes.
    pub fn is_test_or_ci() -> bool {
        std::env::var("PHONECAM_TEST").is_ok() || std::env::var("CI").is_ok()
    }

    /// Executes complete local and optional system installation.
    pub fn install(manage_system: bool) -> Result<()> {
        Self::install_with_options(manage_system, false)
    }

    /// Executes installation with optional `--dry-run`.
    pub fn install_with_options(manage_system: bool, dry_run: bool) -> Result<()> {
        let home = Self::home_dir();
        let bin_path = Self::resolve_bin_path();
        let manage = manage_system && !Self::is_test_or_ci();

        if dry_run {
            Self::validate_templates()?;
            println!("[dry-run] Would install PhoneCam:");
            println!(
                "  binary:   {} -> {}",
                bin_path.display(),
                home.join(".local/bin/phonecam").display()
            );
            println!(
                "  config:   {}",
                home.join(".config/phonecam/config.toml").display()
            );
            println!(
                "  icons:    {}",
                home.join(".local/share/icons/hicolor/").display()
            );
            println!(
                "  desktop:  {}",
                home.join(".local/share/applications/phonecam.desktop")
                    .display()
            );
            if manage {
                println!(
                    "  system:   /usr/local/bin/phonecam, /usr/share/applications/phonecam.desktop, /etc/modules-load.d/v4l2loopback.conf, /etc/modprobe.d/v4l2loopback.conf, /etc/udev/rules.d/99-v4l2loopback.rules, /etc/sudoers.d/phonecam-v4l2loopback (validated via visudo -cf)"
                );
            }
            return Ok(());
        }

        Self::install_to(&home, &bin_path, manage)?;

        println!("\n✅ PhoneCam successfully installed!");
        println!("   Desktop: Launch from application menu or run `phonecam`");
        println!("   TUI:     Run `phonecam --tui`");
        println!("   Device:  Virtual camera available at /dev/video10\n");

        Ok(())
    }

    /// Installs PhoneCam to the specified home directory and optional system targets.
    pub fn install_to(home: &Path, bin_path: &Path, manage_system: bool) -> Result<()> {
        Self::validate_templates()?;
        tracing::info!("Installing PhoneCam using binary: {}", bin_path.display());

        // 1. Install user binary
        let user_bin_dir = home.join(".local/bin");
        fs::create_dir_all(&user_bin_dir)
            .with_context(|| format!("Failed to create {}", user_bin_dir.display()))?;
        let user_bin = user_bin_dir.join("phonecam");

        if bin_path.exists() && bin_path != user_bin {
            fs::copy(bin_path, &user_bin)
                .with_context(|| format!("Failed to copy binary to {}", user_bin.display()))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(&user_bin, fs::Permissions::from_mode(0o755));
            }
            tracing::info!("Installed user binary: {}", user_bin.display());
        }

        // 2. Install configuration template (atomic writes)
        let config_dir = home.join(".config/phonecam");
        fs::create_dir_all(&config_dir)
            .with_context(|| format!("Failed to create {}", config_dir.display()))?;
        let example_config = config_dir.join("config.example.toml");
        write_file_atomic(&example_config, CONFIG_TEMPLATE.as_bytes())?;
        let user_config = config_dir.join("config.toml");
        if !user_config.exists() {
            write_file_atomic(&user_config, CONFIG_TEMPLATE.as_bytes())?;
        }

        // 3. Install user icons
        let icons_svg_dir = home.join(".local/share/icons/hicolor/scalable/apps");
        let icons_png_dir = home.join(".local/share/icons/hicolor/512x512/apps");
        fs::create_dir_all(&icons_svg_dir)?;
        fs::create_dir_all(&icons_png_dir)?;
        let user_svg = icons_svg_dir.join("phonecam.svg");
        let user_png = icons_png_dir.join("phonecam.png");
        write_file_atomic(&user_svg, ICON_SVG.as_bytes())?;
        write_file_atomic(&user_png, ICON_PNG)?;

        // 4. Install user desktop entry (fallback or default)
        let apps_dir = home.join(".local/share/applications");
        fs::create_dir_all(&apps_dir)?;
        let user_desktop = apps_dir.join("phonecam.desktop");
        write_file_atomic(&user_desktop, DESKTOP_TEMPLATE.as_bytes())?;

        let _ = Command::new("update-desktop-database")
            .arg(&apps_dir)
            .status();

        // 5. Grant desktop camera portal permissions to camera preview apps & browsers
        for app_id in [
            "org.gnome.Snapshot",
            "snapshot",
            "brave",
            "brave-browser",
            "chromium",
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

        // 6. If invoked via `sudo phonecam install`, restore user ownership of files in home
        if let Ok(sudo_user) = std::env::var("SUDO_USER")
            && !sudo_user.is_empty()
            && sudo_user != "root"
            && is_valid_unix_username(&sudo_user)
        {
            let user_group = format!("{}:{}", sudo_user, sudo_user);
            let _ = Command::new("chown")
                .args(["-R", &user_group])
                .arg(home.join(".config/phonecam"))
                .status();
            let _ = Command::new("chown")
                .arg(&user_group)
                .arg(home.join(".local/bin/phonecam"))
                .status();
            let _ = Command::new("chown")
                .arg(&user_group)
                .arg(home.join(".local/share/applications/phonecam.desktop"))
                .status();
            let _ = Command::new("chown")
                .arg(&user_group)
                .arg(home.join(".local/share/icons/hicolor/scalable/apps/phonecam.svg"))
                .status();
            let _ = Command::new("chown")
                .arg(&user_group)
                .arg(home.join(".local/share/icons/hicolor/512x512/apps/phonecam.png"))
                .status();
        }

        // 7. System-level setup in a secure 0700 temporary directory with visudo validation
        if manage_system {
            tracing::info!(
                "Configuring system-level files and permissions (single elevation batch)..."
            );

            let current_user = resolve_target_username()?;
            let tmp_dir = create_secure_temp_dir("phonecam_sysinstall")?;
            let result = (|| -> Result<()> {
                let tmp_desktop = tmp_dir.join("phonecam.desktop");
                let tmp_svg = tmp_dir.join("phonecam.svg");
                let tmp_png = tmp_dir.join("phonecam.png");
                let tmp_sudoers = tmp_dir.join("phonecam-v4l2loopback.sudoers");
                let script_path = tmp_dir.join("sysinstall.sh");

                fs::write(&tmp_desktop, DESKTOP_TEMPLATE)?;
                fs::write(&tmp_svg, ICON_SVG)?;
                fs::write(&tmp_png, ICON_PNG)?;

                let sudoers_content = format!(
                    "{user} ALL=(ALL) NOPASSWD: /usr/bin/modprobe v4l2loopback\n\
                     {user} ALL=(ALL) NOPASSWD: /usr/bin/modprobe v4l2loopback *\n\
                     {user} ALL=(ALL) NOPASSWD: /usr/bin/modprobe -r v4l2loopback\n\
                     {user} ALL=(ALL) NOPASSWD: /usr/bin/rmmod v4l2loopback\n\
                     {user} ALL=(ALL) NOPASSWD: /usr/bin/chmod 666 /dev/video*\n",
                    user = current_user
                );
                fs::write(&tmp_sudoers, sudoers_content)?;

                let sys_script = format!(
                    r#"#!/usr/bin/env bash
set -euo pipefail
BIN_PATH={bin_path}
TMP_DESKTOP={tmp_desktop}
TMP_SVG={tmp_svg}
TMP_PNG={tmp_png}
TMP_SUDOERS={tmp_sudoers}
TARGET_USER={target_user}

if [ -f "$BIN_PATH" ]; then
    install -Dm755 "$BIN_PATH" /usr/local/bin/phonecam
fi
if [ -f "$TMP_DESKTOP" ]; then
    install -Dm644 "$TMP_DESKTOP" /usr/share/applications/phonecam.desktop
fi
if [ -f "$TMP_SVG" ]; then
    install -Dm644 "$TMP_SVG" /usr/share/icons/hicolor/scalable/apps/phonecam.svg
fi
if [ -f "$TMP_PNG" ]; then
    install -Dm644 "$TMP_PNG" /usr/share/icons/hicolor/512x512/apps/phonecam.png
fi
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
install -Dm440 "$TMP_SUDOERS" /etc/sudoers.d/phonecam-v4l2loopback
"#,
                    bin_path = shell_single_quote(&bin_path.to_string_lossy()),
                    tmp_desktop = shell_single_quote(&tmp_desktop.to_string_lossy()),
                    tmp_svg = shell_single_quote(&tmp_svg.to_string_lossy()),
                    tmp_png = shell_single_quote(&tmp_png.to_string_lossy()),
                    tmp_sudoers = shell_single_quote(&tmp_sudoers.to_string_lossy()),
                    target_user = shell_single_quote(&current_user),
                );

                fs::write(&script_path, sys_script)?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    fs::set_permissions(&script_path, fs::Permissions::from_mode(0o700))?;
                }
                if crate::util::run_elevated("bash", &[&script_path.to_string_lossy()]).is_ok() {
                    // Remove user desktop entry to prevent duplicate entries in app launchers
                    let _ = fs::remove_file(&user_desktop);
                }
                Ok(())
            })();

            let _ = fs::remove_dir_all(&tmp_dir);
            result?;
        }

        Ok(())
    }

    /// Uninstalls PhoneCam from local user and optional system directories.
    pub fn uninstall(manage_system: bool) -> Result<()> {
        Self::uninstall_with_options(manage_system, false)
    }

    /// Uninstalls PhoneCam with optional `--dry-run`.
    pub fn uninstall_with_options(manage_system: bool, dry_run: bool) -> Result<()> {
        let home = Self::home_dir();
        let manage = manage_system && !Self::is_test_or_ci();

        if dry_run {
            println!("[dry-run] Would uninstall PhoneCam:");
            println!("  binary:   {}", home.join(".local/bin/phonecam").display());
            println!(
                "  share:    {}",
                home.join(".local/share/phonecam").display()
            );
            println!(
                "  desktop:  {}",
                home.join(".local/share/applications/phonecam.desktop")
                    .display()
            );
            println!("  icons:    phonecam.svg, phonecam.png in ~/.local/share/icons/hicolor/");
            if manage {
                println!(
                    "  system:   /usr/local/bin/phonecam, /usr/share/applications/phonecam.desktop, /etc/sudoers.d/phonecam-v4l2loopback"
                );
            }
            return Ok(());
        }

        Self::uninstall_from(&home, manage)?;
        println!("\n🗑️ PhoneCam successfully uninstalled!\n");
        Ok(())
    }

    /// Removes PhoneCam files from the specified home directory and optional system locations.
    pub fn uninstall_from(home: &Path, manage_system: bool) -> Result<()> {
        tracing::info!("Uninstalling PhoneCam files...");

        // 1. Remove user binary
        let user_bin = home.join(".local/bin/phonecam");
        if user_bin.exists() {
            let _ = fs::remove_file(&user_bin);
        }

        // 2. Remove legacy user share directory if present
        let user_share = home.join(".local/share/phonecam");
        if user_share.exists() {
            let _ = fs::remove_dir_all(&user_share);
        }

        // 3. Remove user desktop launcher
        let user_desktop = home.join(".local/share/applications/phonecam.desktop");
        if user_desktop.exists() {
            let _ = fs::remove_file(&user_desktop);
            let _ = Command::new("update-desktop-database")
                .arg(home.join(".local/share/applications"))
                .status();
        }

        // 4. Remove user icons
        let user_svg = home.join(".local/share/icons/hicolor/scalable/apps/phonecam.svg");
        if user_svg.exists() {
            let _ = fs::remove_file(&user_svg);
        }
        let user_png = home.join(".local/share/icons/hicolor/512x512/apps/phonecam.png");
        if user_png.exists() {
            let _ = fs::remove_file(&user_png);
        }

        // 5. System removals using a secure 0700 temporary directory
        if manage_system {
            let tmp_dir = create_secure_temp_dir("phonecam_sysuninstall")?;
            let script_path = tmp_dir.join("sysuninstall.sh");
            let sys_script = r#"#!/usr/bin/env bash
set -euo pipefail
rm -f /usr/local/bin/phonecam /usr/bin/phonecam
rm -rf /usr/local/share/phonecam /usr/share/phonecam
rm -f /usr/share/applications/phonecam.desktop
rm -f /usr/share/icons/hicolor/scalable/apps/phonecam.svg
rm -f /usr/share/icons/hicolor/512x512/apps/phonecam.png
rm -f /etc/sudoers.d/phonecam-v4l2loopback
update-desktop-database /usr/share/applications 2>/dev/null || true
gtk-update-icon-cache -f -t /usr/share/icons/hicolor 2>/dev/null || true
"#;
            if fs::write(&script_path, sys_script).is_ok() {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = fs::set_permissions(&script_path, fs::Permissions::from_mode(0o700));
                }
                let _ = crate::util::run_elevated("bash", &[&script_path.to_string_lossy()]);
            }
            let _ = fs::remove_dir_all(&tmp_dir);
        }

        Ok(())
    }
}
