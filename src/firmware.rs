//! AirPods firmware: the installed version (from `system_profiler`), the
//! latest version Apple publishes, and helpers for the update assistant.
//!
//! macOS installs AirPods firmware by itself (UARP, a private service), and
//! there is no public way to force it. PodBoost compares versions, sets up the
//! conditions Apple asks for and watches for the version to change. Linux and
//! Windows can't update AirPods at all; they still show Apple's latest version.

use std::cmp::Ordering;
use std::collections::HashMap;

/// Apple's "About firmware updates for AirPods" page.
pub const APPLE_FIRMWARE_URL: &str = "https://support.apple.com/en-us/106340";

/// Model name as Apple's firmware page writes it, by Bluetooth product ID.
pub fn model_name(product_id: u32) -> Option<&'static str> {
    Some(match product_id {
        0x2002 => "AirPods 1",
        0x200F => "AirPods 2",
        0x2013 => "AirPods 3",
        0x2019 => "AirPods 4",
        0x201B => "AirPods 4 with Active Noise Cancellation",
        0x200E => "AirPods Pro 1",
        0x2014 => "AirPods Pro 2 with MagSafe Charging Case (Lightning)",
        0x2024 => "AirPods Pro 2 with MagSafe Charging Case (USB-C)",
        0x2027 => "AirPods Pro 3",
        0x200A => "AirPods Max 1 (Lightning)",
        0x201F => "AirPods Max 1 (USB-C)",
        _ => return None,
    })
}

/// Downloads Apple's page and returns `model name → latest version`.
/// Blocks for up to ~15 s: call it off the UI thread.
pub fn fetch_latest() -> Result<HashMap<String, String>, String> {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(15)))
        .user_agent(concat!("Mozilla/5.0 PodBoost/", env!("CARGO_PKG_VERSION")))
        .build()
        .new_agent();
    let html = agent
        .get(APPLE_FIRMWARE_URL)
        .call()
        .and_then(|mut r| r.body_mut().read_to_string())
        .map_err(|_| "Couldn't reach Apple's firmware page. Check your internet connection.".to_owned())?;
    let map = parse_latest(&html);
    if map.is_empty() {
        return Err("Apple's firmware page changed and couldn't be read.".into());
    }
    Ok(map)
}

/// Picks lines such as `AirPods Pro 3: 9B47` out of the page's text.
fn parse_latest(html: &str) -> HashMap<String, String> {
    let mut text = String::with_capacity(html.len());
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => {
                in_tag = false;
                text.push('\n');
            }
            _ if !in_tag => text.push(c),
            _ => {}
        }
    }
    let text = text.replace("&nbsp;", " ").replace('\u{a0}', " ").replace("&amp;", "&");
    let mut map = HashMap::new();
    for line in text.lines().map(str::trim) {
        let Some((model, version)) = line.rsplit_once(": ") else { continue };
        let looks_like_version = (2..=10).contains(&version.len())
            && version.starts_with(|c: char| c.is_ascii_digit())
            && version.chars().all(|c| c.is_ascii_alphanumeric() || c == '.');
        if model.starts_with("AirPods") && model.len() < 90 && looks_like_version {
            map.entry(model.to_owned()).or_insert_with(|| version.to_owned());
        }
    }
    map
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    UpToDate,
    UpdateAvailable,
    /// Installed is newer than Apple's public list (beta firmware).
    Newer,
    Unknown,
}

/// Splits an Apple build string such as `9B47` into (9, "B", 47).
fn build_key(v: &str) -> Option<(u32, String, u32)> {
    let digits: String = v.chars().take_while(char::is_ascii_digit).collect();
    let rest = &v[digits.len()..];
    let letters: String = rest.chars().take_while(char::is_ascii_alphabetic).collect();
    let tail = &rest[letters.len()..];
    if digits.is_empty() || letters.is_empty() || tail.is_empty() || !tail.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some((digits.parse().ok()?, letters.to_ascii_uppercase(), tail.parse().ok()?))
}

pub fn compare(installed: &str, latest: &str) -> Status {
    if installed.eq_ignore_ascii_case(latest) {
        return Status::UpToDate;
    }
    let ordering = match (build_key(installed), build_key(latest)) {
        (Some(a), Some(b)) => a.cmp(&b),
        // Old dotted versions ("6.8.8").
        _ => {
            let nums = |v: &str| v.split('.').map(|p| p.parse::<u32>().ok()).collect::<Option<Vec<_>>>();
            match (nums(installed), nums(latest)) {
                (Some(a), Some(b)) => a.cmp(&b),
                _ => return Status::Unknown,
            }
        }
    };
    match ordering {
        Ordering::Less => Status::UpdateAvailable,
        Ordering::Equal => Status::UpToDate,
        Ordering::Greater => Status::Newer,
    }
}

/// Keeps the Mac from idle-sleeping (the update needs it awake and nearby).
/// The process is stopped when this value is dropped.
#[cfg(target_os = "macos")]
pub struct KeepAwake(std::process::Child);

#[cfg(target_os = "macos")]
impl KeepAwake {
    pub fn start() -> Option<Self> {
        use std::process::{Command, Stdio};
        Command::new("/usr/bin/caffeinate")
            .args(["-i", "-t", "7200"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()
            .map(KeepAwake)
    }
}

#[cfg(target_os = "macos")]
impl Drop for KeepAwake {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_builds() {
        assert_eq!(compare("9B47", "9B47"), Status::UpToDate);
        assert_eq!(compare("8A356", "9B47"), Status::UpdateAvailable);
        assert_eq!(compare("9A350", "9B47"), Status::UpdateAvailable);
        assert_eq!(compare("9B47", "9B40"), Status::Newer);
        assert_eq!(compare("6.8.8", "6.8.9"), Status::UpdateAvailable);
        assert_eq!(compare("abc", "9B47"), Status::Unknown);
    }

    #[test]
    fn parses_page_lines() {
        let html = "<li>AirPods Pro 3: 9B47</li><li><p>AirPods Pro 2 with MagSafe Charging Case (USB-C):&nbsp;9B47</p></li>\
                    <p>Firmware update 9A350 adds support for the new AirPods 5: and more text here</p>";
        let m = parse_latest(html);
        assert_eq!(m.get("AirPods Pro 3").map(String::as_str), Some("9B47"));
        assert_eq!(m.get("AirPods Pro 2 with MagSafe Charging Case (USB-C)").map(String::as_str), Some("9B47"));
        assert_eq!(m.len(), 2);
    }
}
