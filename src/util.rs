use anyhow::{Context, Result};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Get the user's home directory without hardcoding any personal path.
pub fn home_dir() -> PathBuf {
    dirs_home().unwrap_or_else(std::env::temp_dir)
}

fn dirs_home() -> Option<PathBuf> {
    if let Ok(sudo_user) = std::env::var("SUDO_USER")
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

/// Generate a cryptographically random lowercase hex string of `num_bytes * 2` chars.
pub fn generate_random_hex(num_bytes: usize) -> String {
    let mut buf = vec![0u8; num_bytes];
    if let Ok(mut f) = fs::File::open("/dev/urandom")
        && f.read_exact(&mut buf).is_ok()
    {
        return buf.iter().map(|b| format!("{b:02x}")).collect();
    }

    // Fallback using timestamp + pid if /dev/urandom is unavailable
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

    fs::write(&tmp_path, content)
        .with_context(|| format!("Failed to write temp file {}", tmp_path.display()))?;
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

/// Executes a command with elevated privileges using:
/// 1. Direct execution if already root (euid == 0)
/// 2. Passwordless sudo (`sudo -n`) - fastest, zero prompts when installed via sudoers
/// 3. Native Omarchy desktop polkit prompt (`pkexec`)
/// 4. Optional ~/.credentials fallback (if enabled by config)
/// 5. Fallback to `run0` or interactive `sudo`
pub fn run_elevated(cmd: &str, args: &[&str]) -> Result<String> {
    // 1. If we are already root
    if unsafe { libc::geteuid() } == 0 {
        let output = Command::new(cmd)
            .args(args)
            .output()
            .with_context(|| format!("Failed to run root command: {} {:?}", cmd, args))?;
        if output.status.success() {
            return Ok(String::from_utf8_lossy(&output.stdout).to_string());
        } else {
            let err = String::from_utf8_lossy(&output.stderr).to_string();
            anyhow::bail!("Command failed ({}): {}", output.status, err);
        }
    }

    // 2. Try passwordless sudo directly for this exact command
    let nopasswd_sudo = Command::new("sudo").arg("-n").arg(cmd).args(args).output();

    if let Ok(res) = nopasswd_sudo
        && res.status.success()
    {
        return Ok(String::from_utf8_lossy(&res.stdout).to_string());
    }

    // 3. Try native Omarchy graphical authentication window via pkexec if available
    if which::which("pkexec").is_ok()
        && (std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var_os("DISPLAY").is_some())
        && let Ok(output) = Command::new("pkexec").arg(cmd).args(args).output()
        && output.status.success()
    {
        return Ok(String::from_utf8_lossy(&output.stdout).to_string());
    }

    // 4. Try sudo with credentials password ONLY IF explicitly enabled
    if let Some(pass) = get_sudo_password() {
        use std::io::Write;
        let mut child = Command::new("sudo")
            .args(["-S", cmd])
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("Failed to spawn sudo -S {} {:?}", cmd, args))?;

        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(pass.as_bytes());
            let _ = stdin.write_all(b"\n");
        }

        let output = child
            .wait_with_output()
            .with_context(|| format!("Failed waiting for sudo -S {} {:?}", cmd, args))?;

        if output.status.success() {
            return Ok(String::from_utf8_lossy(&output.stdout).to_string());
        } else {
            let err = String::from_utf8_lossy(&output.stderr).to_string();
            anyhow::bail!("Sudo execution failed: {}", err);
        }
    }

    // 5. Fallback to run0 if available
    if which::which("run0").is_ok() {
        let output = Command::new("run0")
            .arg(cmd)
            .args(args)
            .output()
            .with_context(|| format!("Failed to run run0 {} {:?}", cmd, args))?;
        if output.status.success() {
            return Ok(String::from_utf8_lossy(&output.stdout).to_string());
        }
    }

    // 6. Interactive sudo (terminal fallback only when stdin is a TTY)
    if unsafe { libc::isatty(libc::STDIN_FILENO) } == 1
        && let Ok(status) = Command::new("sudo").arg(cmd).args(args).status()
        && status.success()
    {
        return Ok(String::new());
    }

    anyhow::bail!(
        "No privilege escalation mechanism succeeded for: {} {:?}",
        cmd,
        args
    );
}

/// Helper to read Omarchy theme accent color from disk, falling back to configured default.
pub fn get_omarchy_accent() -> String {
    let colors_path = home_dir().join(".local/state/omarchy/current/theme/colors.toml");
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
