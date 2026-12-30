pub mod exec;

use anyhow::{Context, Result};
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

pub use exec::{
    is_sudo_auth_refusal, run_command_with_timeout, run_elevated, run_elevated_non_interactive,
};

/// Get the user's home directory without hardcoding any personal path.
pub fn home_dir() -> PathBuf {
    dirs_home().unwrap_or_else(std::env::temp_dir)
}

fn dirs_home() -> Option<PathBuf> {
    if unsafe { libc::geteuid() } == 0
        && let Ok(sudo_user) = std::env::var("SUDO_USER")
        && !sudo_user.is_empty()
        && sudo_user != "root"
        && is_valid_unix_username(&sudo_user)
    {
        let user_home = PathBuf::from(format!("/home/{}", sudo_user));
        if user_home.exists() {
            return Some(user_home);
        }
    }
    std::env::var_os("HOME").map(PathBuf::from)
}

/// Resolve the XDG configuration directory for PhoneCam (`${XDG_CONFIG_HOME:-$HOME/.config}/phonecam`).
pub fn config_dir() -> PathBuf {
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME")
        && !xdg.is_empty()
    {
        return PathBuf::from(xdg).join("phonecam");
    }
    home_dir().join(".config").join("phonecam")
}

/// Resolve the XDG state directory for PhoneCam (`${XDG_STATE_HOME:-$HOME/.local/state}/phonecam`).
pub fn state_dir() -> PathBuf {
    if let Some(xdg) = std::env::var_os("XDG_STATE_HOME")
        && !xdg.is_empty()
    {
        return PathBuf::from(xdg).join("phonecam");
    }
    home_dir().join(".local").join("state").join("phonecam")
}

/// Resolve the default PhoneCam log file path inside XDG state dir (not tmpfs `/tmp`).
pub fn default_log_file() -> PathBuf {
    if let Ok(custom) = std::env::var("PHONECAM_LOG_FILE") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    state_dir().join("phonecam.log")
}

/// Format a host and port as a valid socket/HTTP Host address, bracketing IPv6 literals.
pub fn format_socket_addr(host: &str, port: u16) -> String {
    let trimmed = host.trim();
    if trimmed.contains(':') && !trimmed.starts_with('[') {
        format!("[{trimmed}]:{port}")
    } else {
        format!("{trimmed}:{port}")
    }
}

/// Validate a POSIX/Linux username to prevent shell or sudoers injection.
pub fn is_valid_unix_username(name: &str) -> bool {
    if name.is_empty() || name.len() > 32 {
        return false;
    }
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_lowercase() || first == '_') {
        return false;
    }
    chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

/// Fill `buf` from the kernel CSPRNG via `getrandom(2)` (FD-free on Linux).
fn fill_os_random(buf: &mut [u8]) -> bool {
    let mut offset = 0;
    while offset < buf.len() {
        let ret = unsafe {
            libc::getrandom(
                buf[offset..].as_mut_ptr().cast::<libc::c_void>(),
                buf.len() - offset,
                0,
            )
        };
        if ret > 0 {
            offset += ret as usize;
        } else if ret < 0 {
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() == Some(libc::EINTR) {
                continue;
            }
            return false;
        } else {
            return false;
        }
    }
    true
}

/// Generate a cryptographically random lowercase hex string of `num_bytes * 2` chars.
pub fn generate_random_hex(num_bytes: usize) -> String {
    let mut buf = vec![0u8; num_bytes];
    if fill_os_random(&mut buf) {
        return buf.iter().map(|b| format!("{b:02x}")).collect();
    }
    if let Ok(mut f) = fs::File::open("/dev/urandom")
        && f.read_exact(&mut buf).is_ok()
    {
        return buf.iter().map(|b| format!("{b:02x}")).collect();
    }

    // Last-resort fallback only if both getrandom(2) and /dev/urandom fail
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{:016x}{:08x}", nanos, std::process::id())
}

/// Create an exclusive `0700` temporary directory resistant to symlink/TOCTOU attacks.
pub fn create_secure_temp_dir(prefix: &str) -> Result<PathBuf> {
    #[cfg(unix)]
    use std::os::unix::fs::DirBuilderExt;

    let base = std::env::temp_dir();
    for _ in 0..16 {
        let candidate = base.join(format!("{prefix}_{}", generate_random_hex(12)));
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        builder.mode(0o700);
        match builder.create(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                return Err(e).with_context(|| {
                    format!("Failed to create secure temp dir {}", candidate.display())
                });
            }
        }
    }
    anyhow::bail!("Exhausted attempts creating secure temporary directory")
}

/// Atomically write bytes to a file by writing to a sibling temp file and renaming.
pub fn write_file_atomic(path: &Path, content: &[u8]) -> Result<()> {
    write_file_atomic_inner(path, content, None)
}

/// Atomically write bytes to a file with explicit POSIX file permissions (e.g., `0o600` or `0o755`).
pub fn write_file_atomic_mode(path: &Path, content: &[u8], mode: u32) -> Result<()> {
    write_file_atomic_inner(path, content, Some(mode))
}

fn write_file_atomic_inner(path: &Path, content: &[u8], mode: Option<u32>) -> Result<()> {
    #[cfg(unix)]
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

    let parent = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("Invalid target path without parent: {}", path.display()))?;
    fs::create_dir_all(parent)
        .with_context(|| format!("Failed to create parent directory {}", parent.display()))?;

    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("phonecam");
    let tmp_path = parent.join(format!(".{file_name}.tmp.{}", generate_random_hex(8)));

    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    if let Some(m) = mode {
        opts.mode(m);
    }

    let write_res = (|| -> Result<()> {
        let mut file = opts
            .open(&tmp_path)
            .with_context(|| format!("Failed to create temp file {}", tmp_path.display()))?;
        file.write_all(content)
            .with_context(|| format!("Failed to write temp file {}", tmp_path.display()))?;
        file.sync_all().ok();
        #[cfg(unix)]
        if let Some(m) = mode {
            fs::set_permissions(&tmp_path, fs::Permissions::from_mode(m))?;
        }
        Ok(())
    })();

    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }

    if let Err(e) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(e).with_context(|| {
            format!(
                "Failed to atomically move {} to {}",
                tmp_path.display(),
                path.display()
            )
        });
    }
    Ok(())
}

/// Reads the user's LINUX_PASSWORD from ~/.credentials if it exists and is enabled in config.
pub fn get_sudo_password() -> Option<String> {
    let cfg = crate::config::UserStateConfig::load();
    if !cfg.use_credentials_file {
        return None;
    }

    let cred_path = home_dir().join(".credentials");
    if let Ok(content) = fs::read_to_string(&cred_path) {
        for line in content.lines() {
            let line = line.trim();
            let clean_line = line.strip_prefix("export ").unwrap_or(line);
            if clean_line.starts_with("LINUX_PASSWORD=") {
                let pass = clean_line
                    .trim_start_matches("LINUX_PASSWORD=")
                    .trim_matches('"')
                    .trim_matches('\'');
                if !pass.is_empty() {
                    return Some(pass.to_string());
                }
            }
        }
    }
    None
}

/// Helper to read Omarchy theme accent color from disk, falling back to configured default.
pub fn get_omarchy_accent() -> String {
    let omarchy_state = std::env::var_os("XDG_STATE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".local/state"));
    let colors_path = omarchy_state.join("omarchy/current/theme/colors.toml");
    if let Ok(content) = fs::read_to_string(&colors_path) {
        for line in content.lines() {
            let line = line.trim();
            if line.starts_with("accent =") || line.starts_with("accent=") {
                let val = line
                    .split('=')
                    .nth(1)
                    .unwrap_or("")
                    .trim()
                    .trim_matches('"')
                    .trim_matches('\'');
                if !val.is_empty() {
                    return val.to_string();
                }
            }
        }
    }
    if let Ok(env_accent) = std::env::var("PHONECAM_DEFAULT_ACCENT") {
        let trimmed = env_accent.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    crate::config::UserStateConfig::load().default_accent
}
