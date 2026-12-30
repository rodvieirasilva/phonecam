use std::fs;
use std::os::unix::io::AsRawFd;
use std::path::Path;
use std::time::{Duration, Instant};

// Linux V4L2 VIDIOC_QUERYCAP ioctl (_IOR('V', 0, struct v4l2_capability) = 104 bytes)
const VIDIOC_QUERYCAP: libc::c_ulong = 0x8068_5600;
const V4L2_CAP_VIDEO_CAPTURE: u32 = 0x0000_0001;
const V4L2_CAP_DEVICE_CAPS: u32 = 0x8000_0000;

/// Check via V4L2 `VIDIOC_QUERYCAP` whether `dev_path` currently exposes `V4L2_CAP_VIDEO_CAPTURE`.
/// With `v4l2loopback` (`exclusive_caps=1`), this is `false` until a producer writes its first frame.
pub fn is_capture_ready(dev_path: &str) -> bool {
    let Ok(file) = fs::OpenOptions::new().read(true).write(true).open(dev_path) else {
        return false;
    };
    let mut buf = [0u8; 104];
    #[allow(clippy::useless_conversion)]
    let ret = unsafe { libc::ioctl(file.as_raw_fd(), VIDIOC_QUERYCAP as _, buf.as_mut_ptr()) };
    if ret != 0 {
        return false;
    }
    let caps = u32::from_ne_bytes([buf[84], buf[85], buf[86], buf[87]]);
    let dev_caps = u32::from_ne_bytes([buf[88], buf[89], buf[90], buf[91]]);
    let effective = if (caps & V4L2_CAP_DEVICE_CAPS) != 0 {
        dev_caps
    } else {
        caps
    };
    (effective & V4L2_CAP_VIDEO_CAPTURE) != 0
}

/// Poll `is_capture_ready(dev_path)` until the virtual webcam starts advertising capture frames
/// or `timeout` elapses.
pub fn wait_for_capture_ready(dev_path: &str, timeout: Duration) -> bool {
    let start = Instant::now();
    loop {
        if is_capture_ready(dev_path) {
            return true;
        }
        if start.elapsed() >= timeout {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Resolve a privileged system binary from trusted candidate paths, falling back to `fallback`.
pub fn resolve_system_tool(candidates: &[&str], fallback: &str) -> String {
    for candidate in candidates {
        if Path::new(candidate).is_file() {
            return (*candidate).to_string();
        }
    }
    fallback.to_string()
}

/// Append actionable distro-aware guidance for `modprobe v4l2loopback` failures.
pub fn format_modprobe_error_hint(err: &str) -> String {
    let trimmed = err.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("key was rejected by service")
        || lower.contains("required key not available")
        || lower.contains("operation not permitted")
    {
        format!(
            "{} — UEFI Secure Boot may be blocking the unsigned v4l2loopback DKMS module. \
             Check `mokutil --sb-state`, enroll a MOK key (`sudo update-secureboot-policy --enroll-key`), \
             or disable Secure Boot in firmware.",
            trimmed
        )
    } else {
        format!(
            "{} — Ensure `v4l2loopback-dkms` and matching kernel headers (`linux-headers-$(uname -r)`) are installed.",
            trimmed
        )
    }
}

/// Check if v4l2loopback module is currently loaded in the kernel
pub fn is_module_loaded() -> bool {
    if let Ok(content) = fs::read_to_string("/proc/modules") {
        for line in content.lines() {
            if line.starts_with("v4l2loopback ") {
                return true;
            }
        }
    }
    false
}

/// Check if the target video device exists (e.g., /dev/video10)
pub fn is_device_present(video_nr: u32) -> bool {
    let path = format!("/dev/video{}", video_nr);
    Path::new(&path).exists()
}
