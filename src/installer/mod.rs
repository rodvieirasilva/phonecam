mod system;

pub use system::V4L2_HELPER_PATH;

use anyhow::{Context, Result, bail};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::util::{write_file_atomic, write_file_atomic_mode};

pub const DESKTOP_TEMPLATE: &str = include_str!("../../pkgbuild/phonecam.desktop");
pub const ICON_SVG: &str = include_str!("../../assets/phonecam.svg");
pub const ICON_PNG: &[u8] = include_bytes!("../../assets/phonecam.png");
pub const CONFIG_TEMPLATE: &str = include_str!("../../config.example.toml");

/// Render a `.desktop` entry for user-only (`--user`) installations with an absolute `Exec=` path
/// so desktop launchers (e.g. Ubuntu GNOME) work even when `~/.local/bin` is absent from GUI `$PATH`.
pub fn render_user_desktop_entry(bin_path: &Path) -> String {
    let raw = bin_path.to_string_lossy();
    let needs_quote = raw
        .chars()
        .any(|c| c.is_whitespace() || matches!(c, '"' | '\'' | '\\' | '$' | '`' | ';' | '&' | '|'));
    let exec_value = if needs_quote {
        let escaped = raw
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('$', "\\$")
            .replace('`', "\\`");
        format!("\"{}\"", escaped)
    } else {
        raw.into_owned()
    };

    let mut rendered: Vec<String> = DESKTOP_TEMPLATE
        .lines()
        .map(|line| {
            if line == "Exec=phonecam" {
                format!("Exec={}", exec_value)
            } else {
                line.to_string()
            }
        })
        .collect();
    rendered.push(String::new());
    rendered.join("\n")
}

pub struct Installer;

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
        let local_bin = Self::home_dir().join(".local/bin/phonecam");
        if local_bin.exists() {
            return local_bin;
        }
        let usr_local = PathBuf::from("/usr/local/bin/phonecam");
        if usr_local.exists() {
            return usr_local;
        }
        PathBuf::from("phonecam")
    }

    pub fn is_test_or_ci() -> bool {
        std::env::var("PHONECAM_TEST").is_ok() || std::env::var("CI").is_ok()
    }

    pub fn install(manage_system: bool) -> Result<()> {
        Self::install_with_options(manage_system, false)
    }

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
        if !Self::is_test_or_ci() {
            system::grant_portal_permissions();
        }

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

        let user_bin_dir = home.join(".local/bin");
        fs::create_dir_all(&user_bin_dir)
            .with_context(|| format!("Failed to create {}", user_bin_dir.display()))?;
        let user_bin = user_bin_dir.join("phonecam");

        if bin_path.exists() && bin_path != user_bin {
            let bytes = fs::read(bin_path)
                .with_context(|| format!("Failed to read binary {}", bin_path.display()))?;
            write_file_atomic_mode(&user_bin, &bytes, 0o755).with_context(|| {
                format!(
                    "Failed to install binary atomically to {}",
                    user_bin.display()
                )
            })?;
            tracing::info!("Installed user binary: {}", user_bin.display());
        }

        let config_dir = home.join(".config/phonecam");
        fs::create_dir_all(&config_dir)
            .with_context(|| format!("Failed to create {}", config_dir.display()))?;
        write_file_atomic(
            &config_dir.join("config.example.toml"),
            CONFIG_TEMPLATE.as_bytes(),
        )?;
        let user_config = config_dir.join("config.toml");
        if !user_config.exists() {
            write_file_atomic(&user_config, CONFIG_TEMPLATE.as_bytes())?;
        }

        let icons_svg_dir = home.join(".local/share/icons/hicolor/scalable/apps");
        let icons_png_dir = home.join(".local/share/icons/hicolor/512x512/apps");
        fs::create_dir_all(&icons_svg_dir)?;
        fs::create_dir_all(&icons_png_dir)?;
        write_file_atomic(&icons_svg_dir.join("phonecam.svg"), ICON_SVG.as_bytes())?;
        write_file_atomic(&icons_png_dir.join("phonecam.png"), ICON_PNG)?;

        let apps_dir = home.join(".local/share/applications");
        fs::create_dir_all(&apps_dir)?;
        let user_desktop = apps_dir.join("phonecam.desktop");
        let desktop_content = render_user_desktop_entry(&user_bin);
        write_file_atomic(&user_desktop, desktop_content.as_bytes())?;

        let hicolor_dir = home.join(".local/share/icons/hicolor");
        if hicolor_dir.exists() {
            let _ = Command::new("gtk-update-icon-cache")
                .args(["-f", "-t"])
                .arg(&hicolor_dir)
                .output();
        }
        let _ = Command::new("update-desktop-database")
            .arg(&apps_dir)
            .output();

        system::restore_sudo_ownership(home);

        if manage_system {
            system::install_system_files(bin_path, &user_desktop)?;
        }

        Ok(())
    }

    pub fn uninstall(manage_system: bool) -> Result<()> {
        Self::uninstall_with_options(manage_system, false)
    }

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

        for rel in [
            ".local/bin/phonecam",
            ".local/share/icons/hicolor/scalable/apps/phonecam.svg",
            ".local/share/icons/hicolor/512x512/apps/phonecam.png",
        ] {
            let p = home.join(rel);
            if p.exists() {
                let _ = fs::remove_file(p);
            }
        }

        let user_share = home.join(".local/share/phonecam");
        if user_share.exists() {
            let _ = fs::remove_dir_all(&user_share);
        }

        let user_desktop = home.join(".local/share/applications/phonecam.desktop");
        if user_desktop.exists() {
            let _ = fs::remove_file(&user_desktop);
            let _ = Command::new("update-desktop-database")
                .arg(home.join(".local/share/applications"))
                .output();
        }
        let hicolor_dir = home.join(".local/share/icons/hicolor");
        if hicolor_dir.exists() {
            let _ = Command::new("gtk-update-icon-cache")
                .args(["-f", "-t"])
                .arg(&hicolor_dir)
                .output();
        }

        if manage_system {
            system::uninstall_system_files()?;
        }

        Ok(())
    }
}
