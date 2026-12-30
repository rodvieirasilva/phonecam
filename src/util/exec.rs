use anyhow::{Context, Result};
use std::io::Read;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use super::get_sudo_password;

/// Return true if `sudo -n` stderr indicates an authentication/policy refusal
/// rather than a failure of the authorized target command itself.
pub fn is_sudo_auth_refusal(stderr: &str) -> bool {
    let lower = stderr.to_ascii_lowercase();
    lower.contains("a password is required")
        || lower.contains("a terminal is required")
        || lower.contains("not allowed to execute")
        || lower.contains("may not run sudo")
        || lower.contains("no tty present")
        || lower.contains("authentication failure")
        || lower.contains("sorry, try again")
}

/// Execute a subprocess with a hard timeout, reading stdout/stderr concurrently to avoid pipe deadlocks.
pub fn run_command_with_timeout(cmd: &mut Command, timeout: Duration) -> Result<Output> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("Failed to spawn subprocess")?;

    let mut stdout_pipe = child.stdout.take();
    let mut stderr_pipe = child.stderr.take();

    let stdout_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut r) = stdout_pipe {
            let _ = r.read_to_end(&mut buf);
        }
        buf
    });
    let stderr_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut r) = stderr_pipe {
            let _ = r.read_to_end(&mut buf);
        }
        buf
    });

    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = stdout_thread.join();
                    let _ = stderr_thread.join();
                    anyhow::bail!("Command timed out after {}ms", timeout.as_millis());
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_thread.join();
                let _ = stderr_thread.join();
                return Err(e).context("Failed waiting on subprocess");
            }
        }
    };

    let stdout = stdout_thread.join().unwrap_or_default();
    let stderr = stderr_thread.join().unwrap_or_default();
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

/// Execute a privileged command strictly non-interactively (direct root or passwordless `sudo -n`).
/// Never triggers graphical Polkit (`pkexec`), `run0`, or interactive password prompts — safe for
/// teardown paths (`Stop`, window close, TUI exit, signals, panic hooks).
pub fn run_elevated_non_interactive(cmd: &str, args: &[&str]) -> Result<String> {
    if unsafe { libc::geteuid() } == 0 {
        let output = Command::new(cmd)
            .args(args)
            .output()
            .with_context(|| format!("Failed to run root command: {} {:?}", cmd, args))?;
        if output.status.success() {
            return Ok(String::from_utf8_lossy(&output.stdout).to_string());
        }
        let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
        anyhow::bail!("Command failed ({}): {}", output.status, err);
    }

    let res = Command::new("sudo")
        .arg("-n")
        .arg(cmd)
        .args(args)
        .output()
        .with_context(|| format!("Failed to invoke sudo -n {} {:?}", cmd, args))?;
    if res.status.success() {
        return Ok(String::from_utf8_lossy(&res.stdout).to_string());
    }
    let stderr = String::from_utf8_lossy(&res.stderr).trim().to_string();
    anyhow::bail!("Non-interactive sudo failed ({}): {}", res.status, stderr);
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
        }
        let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
        anyhow::bail!("Command failed ({}): {}", output.status, err);
    }

    // 2. Try passwordless sudo directly for this exact command
    if let Ok(res) = Command::new("sudo").arg("-n").arg(cmd).args(args).output() {
        if res.status.success() {
            return Ok(String::from_utf8_lossy(&res.stdout).to_string());
        }
        let stderr = String::from_utf8_lossy(&res.stderr);
        if !is_sudo_auth_refusal(&stderr) {
            anyhow::bail!("Command failed ({}): {}", res.status, stderr.trim());
        }
    }

    // 3. Try native Omarchy graphical authentication window via pkexec if available
    if which::which("pkexec").is_ok()
        && (std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var_os("DISPLAY").is_some())
        && let Ok(output) = Command::new("pkexec").arg(cmd).args(args).output()
    {
        if output.status.success() {
            return Ok(String::from_utf8_lossy(&output.stdout).to_string());
        }
        if !matches!(output.status.code(), Some(126) | Some(127)) {
            let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
            anyhow::bail!("Command failed ({}): {}", output.status, err);
        }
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
        }
        let err = String::from_utf8_lossy(&output.stderr).to_string();
        anyhow::bail!("Sudo execution failed: {}", err);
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
