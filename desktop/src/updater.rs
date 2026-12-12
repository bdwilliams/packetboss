//! Check GitHub Releases for a newer PacketBoss build and open the installer or release page.

use std::process::Command;

const RELEASES_API: &str = "https://api.github.com/repos/bdwilliams/packetboss/releases/latest";
const RELEASES_PAGE: &str = "https://github.com/bdwilliams/packetboss/releases/latest";

#[derive(Clone, Debug)]
pub struct UpdateCheck {
    pub current: String,
    pub latest: String,
    pub newer: bool,
    pub installer_url: Option<String>,
    pub html_url: String,
    pub summary: String,
}

impl UpdateCheck {
    pub fn label(&self) -> String {
        format!("{} → {}", self.current, self.latest)
    }
}

pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

pub fn check_latest() -> Result<UpdateCheck, String> {
    let body = http_get(RELEASES_API)?;
    let json: serde_json::Value =
        serde_json::from_str(&body).map_err(|error| format!("Could not parse release JSON: {error}"))?;
    if json.get("message").and_then(|value| value.as_str()) == Some("Not Found") {
        return Err("No published GitHub release found yet.".into());
    }
    let tag = json
        .get("tag_name")
        .and_then(|value| value.as_str())
        .ok_or_else(|| "Release is missing tag_name.".to_owned())?;
    let latest = tag
        .strip_prefix("desktop-v")
        .unwrap_or(tag)
        .trim()
        .to_string();
    let html_url = json
        .get("html_url")
        .and_then(|value| value.as_str())
        .unwrap_or(RELEASES_PAGE)
        .to_string();
    let installer_url = json
        .get("assets")
        .and_then(|value| value.as_array())
        .into_iter()
        .flatten()
        .filter_map(|asset| {
            let name = asset.get("name")?.as_str()?;
            let url = asset.get("browser_download_url")?.as_str()?;
            if name.contains("windows-x64-setup") && name.ends_with(".exe") {
                Some(url.to_string())
            } else {
                None
            }
        })
        .next();
    let current = current_version().to_string();
    let newer = is_newer(&latest, &current);
    let summary = if newer {
        match &installer_url {
            Some(_) => format!("Update available: {latest} (you have {current}). Opening installer download…"),
            None => format!("Update available: {latest} (you have {current}). Opening the release page…"),
        }
    } else {
        format!("PacketBoss is up to date ({current}).")
    };
    Ok(UpdateCheck {
        current,
        latest,
        newer,
        installer_url,
        html_url,
        summary,
    })
}

pub fn open_update(check: &UpdateCheck) -> Result<(), String> {
    let url = check
        .installer_url
        .as_deref()
        .unwrap_or(check.html_url.as_str());
    open_url(url)
}

pub fn open_url(url: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn()
            .map_err(|error| format!("Could not open browser: {error}"))?;
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(url)
            .spawn()
            .map_err(|error| format!("Could not open browser: {error}"))?;
        return Ok(());
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map_err(|error| format!("Could not open browser: {error}"))?;
        return Ok(());
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = url;
        Err("Opening links is not supported on this platform.".into())
    }
}

fn http_get(url: &str) -> Result<String, String> {
    let output = Command::new("curl")
        .args([
            "-fsSL",
            "-H",
            "Accept: application/vnd.github+json",
            "-H",
            "User-Agent: PacketBoss-Updater",
            url,
        ])
        .output()
        .map_err(|error| format!("curl failed to start: {error}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "Could not reach GitHub Releases ({}).",
            stderr.trim().chars().take(160).collect::<String>()
        ));
    }
    String::from_utf8(output.stdout).map_err(|error| format!("Invalid UTF-8 from curl: {error}"))
}

/// Compare dotted versions with optional `-alpha.N` (or similar) prerelease suffix.
fn is_newer(latest: &str, current: &str) -> bool {
    if latest == current {
        return false;
    }
    match (parse_version(latest), parse_version(current)) {
        (Some(left), Some(right)) => left > right,
        _ => latest != current,
    }
}

fn parse_version(raw: &str) -> Option<(u64, u64, u64, i64)> {
    let (core, pre) = match raw.split_once('-') {
        Some((core, rest)) => (core, Some(rest)),
        None => (raw, None),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    let pre_rank = match pre {
        None => i64::MAX,
        Some(label) => {
            let digits: String = label
                .chars()
                .rev()
                .take_while(|ch| ch.is_ascii_digit())
                .collect::<String>()
                .chars()
                .rev()
                .collect();
            digits.parse::<i64>().unwrap_or(0)
        }
    };
    Some((major, minor, patch, pre_rank))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alpha_ordering() {
        assert!(is_newer("3.0.0-alpha.86", "3.0.0-alpha.85"));
        assert!(!is_newer("3.0.0-alpha.85", "3.0.0-alpha.85"));
        assert!(!is_newer("3.0.0-alpha.84", "3.0.0-alpha.85"));
        assert!(is_newer("3.0.0", "3.0.0-alpha.85"));
    }
}
