//! GitHub Release checker, SemVer comparator, and in-place self-updater for G-browse.
//!
//! Mirrors `g-code`'s lightweight pattern without pulling in `reqwest`/`tokio`:
//! uses Windows' built-in `curl.exe` on a background thread and reports back via `EventLoopProxy`.

use std::cmp::Ordering;
use std::fs;
use std::path::Path;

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
    /// Parses tags like `"v0.1.0"`, `"0.1.0"`, or `"v0.2.0-rc.1"`.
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
    Available(ReleaseInfo),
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

fn curl_get(url: &str, timeout_secs: &str) -> Result<(u16, Vec<u8>), String> {
    let curl_bin = if cfg!(windows) {
        let sys_curl = r"C:\Windows\System32\curl.exe";
        if Path::new(sys_curl).is_file() {
            sys_curl
        } else {
            "curl.exe"
        }
    } else {
        "curl"
    };
    let mut cmd = std::process::Command::new(curl_bin);
    cmd.stdin(std::process::Stdio::null());
    cmd.args([
        "-sL",
        "--connect-timeout",
        "5",
        "--max-time",
        timeout_secs,
        "-H",
        "Accept: application/vnd.github+json",
        "-H",
        &format!("User-Agent: g-browse/{CURRENT_VERSION}"),
        "-w",
        "\n%{http_code}",
        url,
    ]);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let out = cmd.output().map_err(|e| format!("curl failed: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return if err.is_empty() {
            Err(format!("network error ({})", out.status))
        } else {
            Err(err)
        };
    }

    let raw = out.stdout;
    if let Some(pos) = raw.iter().rposition(|&b| b == b'\n') {
        let code_str = String::from_utf8_lossy(&raw[pos + 1..]).trim().to_string();
        let status_code = code_str.parse::<u16>().unwrap_or(0);
        return Ok((status_code, raw[..pos].to_vec()));
    }
    Ok((0, raw))
}

fn curl_bytes(url: &str, timeout_secs: &str) -> Result<Vec<u8>, String> {
    let (status, body) = curl_get(url, timeout_secs)?;
    if !(200..300).contains(&status) {
        return Err(format!("HTTP {status}"));
    }
    Ok(body)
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

    let expected_asset = "g-browse.exe";
    let expected_sha = "g-browse.exe.sha256";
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
            if name.eq_ignore_ascii_case(expected_asset) && !dl.is_empty() {
                asset_url = Some(dl.to_string());
            } else if name.eq_ignore_ascii_case(expected_sha) && !dl.is_empty() {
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

/// Checks GitHub Releases asynchronously on a background thread.
pub fn check_for_updates_async(proxy: EventLoopProxy<UserEvent>) {
    std::thread::spawn(move || {
        let url = format!("https://api.github.com/repos/{RELEASE_REPO}/releases/latest");
        let status = match curl_get(&url, "8") {
            // 404 simply means no GitHub Release has been published yet.
            Ok((404, _)) => UpdateStatus::UpToDate,
            Ok((code, bytes)) if (200..300).contains(&code) => match parse_release_json(&bytes) {
                Ok(Some(info)) => UpdateStatus::Available(info),
                Ok(None) => UpdateStatus::UpToDate,
                Err(err) => UpdateStatus::Error(err),
            },
            Ok((code, _)) => UpdateStatus::Error(format!("GitHub API returned HTTP {code}")),
            Err(err) => UpdateStatus::Error(err),
        };
        let _ = proxy.send_event(UserEvent::UpdateCheckResult(status));
    });
}

fn sha256_of_file(path: &Path) -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let out = std::process::Command::new("certutil")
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

/// Downloads the new release binary, verifies `.sha256` if available, swaps `g-browse.exe`,
/// and notifies the main loop to restart cleanly.
pub fn install_update_async(info: ReleaseInfo, proxy: EventLoopProxy<UserEvent>) {
    std::thread::spawn(move || {
        let result: Result<(), String> = (|| {
            let exe = std::env::current_exe().map_err(|e| format!("current_exe failed: {e}"))?;
            let new_path = exe.with_extension("exe.new");
            let old_path = exe.with_extension("exe.old");

            let bytes = curl_bytes(&info.asset_url, "120")?;
            fs::write(&new_path, &bytes).map_err(|e| format!("write failed: {e}"))?;

            if let Some(sha_url) = &info.sha256_url
                && let Ok(sha_bytes) = curl_bytes(sha_url, "15")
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
                            return Err(format!("SHA-256 mismatch (expected {expected}, got {actual})"));
                        }
                        None => {}
                    }
                }
            }

            if old_path.exists() {
                let _ = fs::remove_file(&old_path);
            }
            fs::rename(&exe, &old_path).map_err(|e| format!("rename old exe failed: {e}"))?;
            if let Err(e) = fs::rename(&new_path, &exe) {
                let _ = fs::rename(&old_path, &exe);
                return Err(format!("swap new exe failed: {e}"));
            }

            let notes_path = crate::storage::app_data_dir().join("last_release_notes.json");
            let notes = serde_json::json!({
                "tag": info.tag_name,
                "url": info.html_url,
                "body": info.body,
            });
            let _ = fs::write(notes_path, serde_json::to_string_pretty(&notes).unwrap_or_default());

            let _ = std::process::Command::new(&exe).spawn();
            Ok(())
        })();

        match result {
            Ok(()) => {
                let _ = proxy.send_event(UserEvent::UpdateInstalled);
            }
            Err(err) => {
                let _ = proxy.send_event(UserEvent::UpdateCheckResult(UpdateStatus::Error(err)));
            }
        }
    });
}
