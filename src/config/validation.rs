use anyhow::{Result, bail};

use super::AppConfig;

impl AppConfig {
    /// Strictly validate every runtime configuration field before invoking subprocesses.
    pub fn validate(&self) -> Result<()> {
        if self.video_nr > 128 {
            bail!(
                "Invalid video_nr '{}': must be between 0 and 128",
                self.video_nr
            );
        }
        validate_card_label(&self.card_label)?;
        validate_facing(&self.facing)?;
        validate_resolution(&self.resolution)?;
        validate_rotation(self.rotation)?;
        if self.fps == 0 || self.fps > 240 {
            bail!("Invalid fps '{}': must be between 1 and 240", self.fps);
        }
        if let Some(ref ar) = self.camera_ar {
            validate_camera_ar(ar)?;
        }
        if let Some(ref crop) = self.crop {
            validate_crop(crop)?;
        }
        if self.v4l2_max_buffers == 0 || self.v4l2_max_buffers > 32 {
            bail!(
                "Invalid v4l2_max_buffers '{}': must be between 1 and 32",
                self.v4l2_max_buffers
            );
        }
        validate_bind_host(&self.bind_host)?;
        if self.port == 0 {
            bail!("Invalid port '0': must be between 1 and 65535");
        }
        if self.adb_tcpip_port == 0 {
            bail!("Invalid adb_tcpip_port '0': must be between 1 and 65535");
        }
        validate_auth_header(&self.auth_header)?;
        validate_api_token(&self.api_token)?;
        Ok(())
    }
}

pub fn validate_api_token(token: &str) -> Result<()> {
    if token.contains('\r') || token.contains('\n') {
        bail!("Invalid api_token: must not contain CR or LF characters");
    }
    Ok(())
}

/// Resolve a configured token spec (`"random"`, `""`/`"none"`/`"disabled"`, or fixed token).
pub fn resolve_api_token_value(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("none")
        || trimmed.eq_ignore_ascii_case("disabled")
    {
        None
    } else if trimmed.eq_ignore_ascii_case("random") {
        Some(crate::util::generate_random_hex(16))
    } else {
        Some(trimmed.to_string())
    }
}

pub fn validate_auth_header(header_name: &str) -> Result<()> {
    let trimmed = header_name.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        bail!("Invalid auth_header: must be 1..64 ASCII HTTP token characters");
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    {
        bail!(
            "Invalid auth_header '{}': only ASCII letters, digits, '-' and '_' are allowed",
            header_name
        );
    }
    Ok(())
}

pub fn validate_facing(facing: &str) -> Result<()> {
    match facing {
        "back" | "front" | "external" => Ok(()),
        _ => bail!(
            "Invalid camera facing '{}': expected 'back', 'front', or 'external'",
            facing
        ),
    }
}

pub fn validate_rotation(rotation: u32) -> Result<()> {
    match rotation {
        0 | 90 | 180 | 270 => Ok(()),
        _ => bail!(
            "Invalid rotation '{}': expected one of 0, 90, 180, 270",
            rotation
        ),
    }
}

pub fn validate_resolution(res: &str) -> Result<()> {
    let Some((w_str, h_str)) = res.split_once('x') else {
        bail!(
            "Invalid resolution '{}': expected WIDTHxHEIGHT (e.g. 1920x1080)",
            res
        );
    };
    let w: u32 = w_str
        .parse()
        .map_err(|_| anyhow::anyhow!("Invalid resolution width in '{}'", res))?;
    let h: u32 = h_str
        .parse()
        .map_err(|_| anyhow::anyhow!("Invalid resolution height in '{}'", res))?;
    if !(64..=7680).contains(&w) || !(64..=4320).contains(&h) {
        bail!(
            "Resolution '{}' out of supported bounds (64x64..7680x4320)",
            res
        );
    }
    Ok(())
}

pub fn validate_camera_ar(ar: &str) -> Result<()> {
    if ar == "sensor" {
        return Ok(());
    }
    if let Some((a, b)) = ar.split_once(':')
        && a.parse::<u32>().is_ok_and(|v| v > 0)
        && b.parse::<u32>().is_ok_and(|v| v > 0)
    {
        return Ok(());
    }
    if ar.parse::<f32>().is_ok_and(|v| v > 0.0 && v.is_finite()) {
        return Ok(());
    }
    bail!(
        "Invalid camera_ar '{}': expected 'sensor', W:H (e.g. 16:9), or positive float",
        ar
    );
}

pub fn validate_crop(crop: &str) -> Result<()> {
    let parts: Vec<&str> = crop.split(':').collect();
    if parts.len() != 4 {
        bail!(
            "Invalid crop '{}': expected width:height:x:y integers",
            crop
        );
    }
    let parsed: Result<Vec<u32>, _> = parts.iter().map(|p| p.parse::<u32>()).collect();
    let Ok(nums) = parsed else {
        bail!(
            "Invalid crop '{}': expected width:height:x:y integers",
            crop
        );
    };
    if nums[0] == 0 || nums[1] == 0 {
        bail!("Invalid crop '{}': width and height must be > 0", crop);
    }
    Ok(())
}

pub fn validate_card_label(label: &str) -> Result<()> {
    if label.contains('\r') || label.contains('\n') {
        bail!("Invalid card_label: must not contain CR or LF characters");
    }
    let trimmed = label.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        bail!("Invalid card_label: must be 1..64 characters");
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.' | '(' | ')'))
    {
        bail!(
            "Invalid card_label '{}': contains unsupported characters",
            label
        );
    }
    Ok(())
}

pub fn validate_wifi_address(addr: &str) -> Result<String> {
    let trimmed = addr.trim();
    if trimmed.is_empty() || trimmed.len() > 253 {
        bail!("Target IP or HOST:PORT is empty or too long");
    }
    if trimmed.starts_with('-') {
        bail!("Target address '{}' must not start with '-'", trimmed);
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | ':' | '-' | '[' | ']'))
    {
        bail!("Target address '{}' contains invalid characters", trimmed);
    }
    Ok(trimmed.to_string())
}

pub fn validate_bind_host(host: &str) -> Result<()> {
    let trimmed = host.trim();
    if trimmed.is_empty() {
        bail!("bind_host cannot be empty");
    }
    if trimmed.parse::<std::net::IpAddr>().is_ok() || trimmed == "localhost" {
        return Ok(());
    }
    bail!(
        "Invalid bind_host '{}': expected an IP address (e.g. 127.0.0.1) or 'localhost'",
        host
    );
}

/// Parse comma-separated CORS origins (e.g. `PHONECAM_CORS_ORIGINS`).
pub fn parse_cors_origins_csv(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}
