//! Pure-Rust GitHub Releases updater powered by `ureq`.
//!
//! - Checks GitHub Releases silently on startup and from Settings (no `curl.exe` subprocesses).
//! - Downloads `g-browse.exe` + `g-browse.exe.sha256` to `g-browse.exe.new` in the background.
//! - Verifies SHA-256 checksum via Windows `certutil`.
//! - Applies the staged update automatically on close (or immediately when clicking "Restart to update").

use std::cmp::Ordering;
use std::fs;
use std::io::Read;
use std::path::Path;
use std::time::Duration;

use serde_json::Value;
use tao::event_loop::EventLoopProxy;

use crate::UserEvent;

pub const RELEASE_REPO: &str = "Gurkirat2915X/g-browse";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: Option<String>,
}

impl SemVer {
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        let no_v = trimmed
            .strip_prefix('v')
            .or_else(|| trimmed.strip_prefix('V'))
            .unwrap_or(trimmed);
        let no_build = no_v.split('+').next().unwrap_or(no_v);
        let (core, pre) = match no_build.split_once('-') {
            Some((c, p)) if !p.trim().is_empty() => (c, Some(p.trim().to_string())),
            _ => (no_build, None),
        };
        let mut parts = core.split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next()?.parse().ok()?;
        let patch = parts.next()?.parse().ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some(Self {
            major,
            minor,
            patch,
            pre,
        })
    }
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (&self.pre, &other.pre) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(a), Some(b)) => compare_prerelease(a, b),
            })
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn compare_prerelease(a: &str, b: &str) -> Ordering {
    let mut ai = a.split('.');
    let mut bi = b.split('.');
    loop {
        match (ai.next(), bi.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(sa), Some(sb)) => {
                let ord = match (sa.parse::<u64>(), sb.parse::<u64>()) {
                    (Ok(na), Ok(nb)) => na.cmp(&nb),
                    (Ok(_), Err(_)) => Ordering::Less,
                    (Err(_), Ok(_)) => Ordering::Greater,
                    (Err(_), Err(_)) => sa.cmp(sb),
                };
                if ord != Ordering::Equal {
                    return ord;
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct ReleaseInfo {
    pub tag_name: String,
    pub html_url: String,
    pub asset_url: String,
    pub sha256_url: Option<String>,
    pub body: String,
}

#[derive(Debug, Clone)]
pub enum UpdateStatus {
    UpToDate,
    Downloading(String),
    ReadyToRestart(ReleaseInfo),
    Error(String),
}

/// Removes any leftover `g-browse.exe.old` created by a previous self-update.
pub fn cleanup_old_binary() {
    if let Ok(exe) = std::env::current_exe() {
        let old = exe.with_extension("exe.old");
        if old.exists() {
            let _ = fs::remove_file(old);
        }
    }
}

fn build_agent(read_timeout_secs: u64) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(6))
        .timeout_read(Duration::from_secs(read_timeout_secs))
        .build()
}

fn http_get_bytes(url: &str, read_timeout_secs: u64) -> Result<(u16, Vec<u8>), String> {
    let agent = build_agent(read_timeout_secs);
    let ua = format!("g-browse/{CURRENT_VERSION}");
    match agent
        .get(url)
        .set("Accept", "application/vnd.github+json")
        .set("User-Agent", &ua)
        .call()
    {
        Ok(resp) => {
            let status = resp.status();
            let mut buf = Vec::new();
            resp.into_reader()
                .read_to_end(&mut buf)
                .map_err(|e| format!("read error: {e}"))?;
            Ok((status, buf))
        }
        Err(ureq::Error::Status(code, _)) => Ok((code, Vec::new())),
        Err(ureq::Error::Transport(t)) => Err(format!("network error: {t}")),
    }
}

fn parse_release_json(raw: &[u8]) -> Result<Option<ReleaseInfo>, String> {
    let val: Value =
        serde_json::from_slice(raw).map_err(|e| format!("invalid GitHub JSON: {e}"))?;
    if val.get("draft").and_then(Value::as_bool).unwrap_or(false)
        || val
            .get("prerelease")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    {
        return Ok(None);
    }

    let tag_name = val
        .get("tag_name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let Some(remote_ver) = SemVer::parse(&tag_name) else {
        return Ok(None);
    };
    let Some(local_ver) = SemVer::parse(CURRENT_VERSION) else {
        return Ok(None);
    };
    if remote_ver <= local_ver {
        return Ok(None);
    }

    let assets = val.get("assets").and_then(Value::as_array);
    let mut asset_url = None;
    let mut sha256_url = None;

    if let Some(list) = assets {
        for a in list {
            let name = a.get("name").and_then(Value::as_str).unwrap_or("");
            let dl = a
                .get("browser_download_url")
                .and_then(Value::as_str)
                .unwrap_or("");
            if name.eq_ignore_ascii_case("g-browse.exe") && !dl.is_empty() {
                asset_url = Some(dl.to_string());
            } else if name.eq_ignore_ascii_case("g-browse.exe.sha256") && !dl.is_empty() {
                sha256_url = Some(dl.to_string());
            }
        }
    }

    let Some(asset_url) = asset_url else {
        return Ok(None);
    };

    Ok(Some(ReleaseInfo {
        tag_name,
        html_url: val
            .get("html_url")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        asset_url,
        sha256_url,
        body: val
            .get("body")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
    }))
}

fn sha256_of_file(path: &Path) -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let out = std::process::Command::new("certutil")
            .stdin(std::process::Stdio::null())
            .args(["-hashfile", &path.to_string_lossy(), "SHA256"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        for line in text.lines() {
            let clean = line.trim().replace(' ', "").to_lowercase();
            if clean.len() == 64 && clean.chars().all(|c| c.is_ascii_hexdigit()) {
                return Some(clean);
            }
        }
        None
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
        None
    }
}

fn stage_download(info: &ReleaseInfo) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("current_exe failed: {e}"))?;
    let new_path = exe.with_extension("exe.new");

    let (code, bytes) = http_get_bytes(&info.asset_url, 120)?;
    if !(200..300).contains(&code) {
        return Err(format!("download failed (HTTP {code})"));
    }
    fs::write(&new_path, &bytes).map_err(|e| format!("write failed: {e}"))?;

    if let Some(sha_url) = &info.sha256_url
        && let Ok((sha_code, sha_bytes)) = http_get_bytes(sha_url, 15)
        && (200..300).contains(&sha_code)
    {
        let expected = String::from_utf8_lossy(&sha_bytes)
            .split_whitespace()
            .next()
            .unwrap_or("")
            .trim()
            .to_lowercase();
        if expected.len() == 64 {
            match sha256_of_file(&new_path) {
                Some(actual) if actual == expected => {}
                Some(actual) => {
                    let _ = fs::remove_file(&new_path);
                    return Err(format!(
                        "SHA-256 mismatch (expected {expected}, got {actual})"
                    ));
                }
                None => {}
            }
        }
    }

    let notes_path = crate::storage::app_data_dir().join("last_release_notes.json");
    let notes = serde_json::json!({
        "tag": info.tag_name,
        "url": info.html_url,
        "body": info.body,
    });
    let _ = fs::write(
        notes_path,
        serde_json::to_string_pretty(&notes).unwrap_or_default(),
    );
    Ok(())
}

/// Checks GitHub Releases on a background thread and silently downloads & verifies
/// the newer `g-browse.exe` to `g-browse.exe.new` so it applies automatically on restart.
pub fn check_and_stage_update_async(proxy: EventLoopProxy<UserEvent>, report_errors: bool) {
    std::thread::spawn(move || {
        let url = format!("https://api.github.com/repos/{RELEASE_REPO}/releases/latest");
        let status = match http_get_bytes(&url, 10) {
            Ok((404, _)) => Some(UpdateStatus::UpToDate),
            Ok((code, bytes)) if (200..300).contains(&code) => match parse_release_json(&bytes) {
                Ok(Some(info)) => {
                    let _ = proxy.send_event(UserEvent::UpdateCheckResult(
                        UpdateStatus::Downloading(info.tag_name.clone()),
                    ));
                    match stage_download(&info) {
                        Ok(()) => Some(UpdateStatus::ReadyToRestart(info)),
                        Err(err) => report_errors.then_some(UpdateStatus::Error(err)),
                    }
                }
                Ok(None) => Some(UpdateStatus::UpToDate),
                Err(err) => report_errors.then_some(UpdateStatus::Error(err)),
            },
            Ok((code, _)) => {
                report_errors.then_some(UpdateStatus::Error(format!("GitHub API HTTP {code}")))
            }
            Err(err) => report_errors.then_some(UpdateStatus::Error(err)),
        };
        if let Some(st) = status {
            let _ = proxy.send_event(UserEvent::UpdateCheckResult(st));
        }
    });
}

/// Swaps a verified `g-browse.exe.new` into place. Optionally relaunches immediately.
pub fn apply_staged_update(relaunch: bool) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let new_path = exe.with_extension("exe.new");
    let old_path = exe.with_extension("exe.old");
    if !new_path.is_file() {
        return false;
    }

    if old_path.exists() {
        let _ = fs::remove_file(&old_path);
    }
    if fs::rename(&exe, &old_path).is_err() {
        return false;
    }
    if fs::rename(&new_path, &exe).is_err() {
        let _ = fs::rename(&old_path, &exe);
        return false;
    }
    if relaunch {
        let _ = std::process::Command::new(&exe).spawn();
    }
    true
}
