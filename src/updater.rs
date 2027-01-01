//! Pure-Rust GitHub Releases updater powered by `ureq` + `sha2` (all verification happens
//! in-process; no `curl.exe`/`certutil` subprocesses).
//!
//! - Checks GitHub Releases silently on startup (throttled to once every 24 hours by
//!   `update-check.json`) and on demand from Settings (manual checks always bypass the
//!   throttle). Incognito never reads or writes the throttle state.
//! - Streams `g-browse.exe` into a `g-browse.exe.new.part` staging file under a hard
//!   200 MB size cap, then verifies its SHA-256 against the published
//!   `g-browse.exe.sha256` asset. Verification is fail-closed: a missing checksum
//!   asset, a failed/malformed checksum fetch, a hashing error, or a size-cap
//!   violation all abort staging and discard the partial download.
//! - Only a positively verified binary is promoted to `g-browse.exe.new`, alongside a
//!   `g-browse.exe.sha256` sidecar recording the verified expected hash.
//! - Applies the staged update automatically on close (or immediately when clicking
//!   "Restart to update"), re-verifying the staged binary against the sidecar before
//!   the swap.

use std::cmp::Ordering;
use std::fs;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tao::event_loop::EventLoopProxy;

use crate::UserEvent;

pub const RELEASE_REPO: &str = "Gurkirat2915X/g-browse";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Minimum interval between automatic (startup) GitHub update checks.
pub const UPDATE_CHECK_INTERVAL_SECS: u64 = 24 * 60 * 60;

/// Hard cap for the downloaded update binary: 200 MB.
const MAX_EXE_BYTES: u64 = 200 * 1024 * 1024;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct UpdateCheckState {
    checked_at: Option<u64>,
}

fn update_check_path() -> std::path::PathBuf {
    crate::storage::app_data_dir().join("update-check.json")
}

pub(crate) fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn load_check_state(path: &Path) -> UpdateCheckState {
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn save_check_state(path: &Path, state: &UpdateCheckState) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(state) {
        let _ = crate::gshield::write_atomic(path, json.as_bytes());
    }
}

/// True when a startup check is due: never checked, older than the 24-hour
/// interval, or the wall clock moved backwards (treated as stale so checks
/// resume instead of being suppressed indefinitely).
fn check_due(state: &UpdateCheckState, now: u64) -> bool {
    match state.checked_at {
        None => true,
        Some(last) => now < last || now.saturating_sub(last) >= UPDATE_CHECK_INTERVAL_SECS,
    }
}

/// Records the attempt timestamp before hitting the network so failed attempts
/// (rate limits, offline) still throttle the next startup.
fn record_check_attempt(path: &Path) {
    save_check_state(
        path,
        &UpdateCheckState {
            checked_at: Some(now_secs()),
        },
    );
}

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

/// Removes any leftover `g-browse.exe.old` from a previous self-update, any interrupted
/// `g-browse.exe.new.part` partial download, and a stale `g-browse.exe.sha256` sidecar —
/// but only when no `g-browse.exe.new` is staged (the sidecar pairs with the staged binary
/// and must survive so `apply_staged_update` can re-verify it).
pub fn cleanup_old_binary() {
    if let Ok(exe) = std::env::current_exe() {
        let old = exe.with_extension("exe.old");
        if old.exists() {
            let _ = fs::remove_file(old);
        }
        let part = exe.with_extension("exe.new.part");
        if part.exists() {
            let _ = fs::remove_file(part);
        }
        let sidecar = exe.with_extension("exe.sha256");
        let staged = exe.with_extension("exe.new");
        if sidecar.exists() && !staged.exists() {
            let _ = fs::remove_file(sidecar);
        }
    }
}

fn build_agent(read_timeout_secs: u64) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(6))
        .timeout_read(Duration::from_secs(read_timeout_secs))
        .build()
}

/// Small-payload HTTP GET (GitHub API metadata, checksum file). Buffers the whole body in
/// RAM, so it must never be used for the update exe itself — use [`http_stream_to_file`].
pub(crate) fn http_get_bytes(url: &str, read_timeout_secs: u64) -> Result<(u16, Vec<u8>), String> {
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

/// Streams a (potentially large) HTTP body directly to `dest` under a hard size cap.
/// The cap is enforced twice: via the `Content-Length` header when present, and via a
/// running byte count while streaming (authoritative even with chunked encoding or a
/// lying/absent header). The caller is responsible for removing `dest` on failure.
fn http_stream_to_file(url: &str, dest: &Path, read_timeout_secs: u64) -> Result<(), String> {
    let agent = build_agent(read_timeout_secs);
    let ua = format!("g-browse/{CURRENT_VERSION}");
    let resp = match agent
        .get(url)
        .set("Accept", "application/vnd.github+json")
        .set("User-Agent", &ua)
        .call()
    {
        Ok(resp) => resp,
        Err(ureq::Error::Status(code, _)) => {
            return Err(format!("download failed (HTTP {code})"));
        }
        Err(ureq::Error::Transport(t)) => return Err(format!("network error: {t}")),
    };

    if let Some(len) = resp.header("Content-Length") {
        match len.trim().parse::<u64>() {
            Ok(len) if len > MAX_EXE_BYTES => {
                return Err(format!(
                    "download too large: Content-Length {len} exceeds the {MAX_EXE_BYTES}-byte cap"
                ));
            }
            Ok(_) => {}
            Err(e) => return Err(format!("invalid Content-Length header: {e}")),
        }
    }

    let file = fs::File::create(dest).map_err(|e| format!("create staged file failed: {e}"))?;
    let mut writer = BufWriter::new(file);
    let mut reader = resp.into_reader();
    let mut buf = [0u8; 64 * 1024];
    let mut total: u64 = 0;
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("download stream failed: {e}"))?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > MAX_EXE_BYTES {
            return Err(format!(
                "download too large: streamed {total} bytes exceeds the {MAX_EXE_BYTES}-byte cap"
            ));
        }
        writer
            .write_all(&buf[..n])
            .map_err(|e| format!("write staged file failed: {e}"))?;
    }
    writer
        .flush()
        .map_err(|e| format!("flush staged file failed: {e}"))?;
    Ok(())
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

/// Parses a `sha256sum`-style checksum line (`"<64 hex digits>  <file name>"`): takes the
/// first whitespace-separated token, requires exactly 64 ASCII hex characters, and returns
/// it lowercased. Anything else (empty, short, long, or non-hex) is malformed → `None`.
fn parse_checksum(raw: &str) -> Option<String> {
    let token = raw.split_whitespace().next()?;
    if token.len() == 64 && token.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(token.to_ascii_lowercase())
    } else {
        None
    }
}

/// Hashes `path` with SHA-256 in-process, streaming the file through a fixed 64 KiB
/// `BufReader` buffer so the file is never fully loaded into RAM. Returns the lowercase
/// hex digest, or `Err` on any IO failure (the caller must treat that as fatal).
fn sha256_of_file(path: &Path) -> Result<String, String> {
    let file = fs::File::open(path).map_err(|e| format!("open {} failed: {e}", path.display()))?;
    let mut reader = BufReader::new(file);
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("hashing read failed: {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

/// Downloads the exe from `exe_url` into the staging file `part_path` and positively
/// verifies it against the checksum published at `sha_url`. On ANY failure the partial
/// download is deleted (fail-closed) and `Err` is returned; on success the verified
/// expected hash is returned so the caller can persist it as the sidecar used for the
/// apply-time re-verification.
fn download_and_verify(exe_url: &str, sha_url: &str, part_path: &Path) -> Result<String, String> {
    let outcome = stage_and_verify(exe_url, sha_url, part_path);
    if outcome.is_err() {
        let _ = fs::remove_file(part_path);
    }
    outcome
}

fn stage_and_verify(exe_url: &str, sha_url: &str, part_path: &Path) -> Result<String, String> {
    // Stream the exe to disk under the hard size cap (never buffered in RAM).
    http_stream_to_file(exe_url, part_path, 120)?;

    // Fetch the published checksum; non-2xx or network failure blocks the update.
    let (code, bytes) = http_get_bytes(sha_url, 15)?;
    if !(200..300).contains(&code) {
        return Err(format!("checksum download failed (HTTP {code})"));
    }

    // Strictly parse & validate the checksum line.
    let Some(expected) = parse_checksum(&String::from_utf8_lossy(&bytes)) else {
        return Err("malformed SHA-256 checksum".to_string());
    };

    // Hash the staged file in-process and require a positive match.
    let actual = sha256_of_file(part_path)?;
    if actual != expected {
        return Err(format!(
            "SHA-256 mismatch (expected {expected}, got {actual})"
        ));
    }
    Ok(expected)
}

/// Stages a verified update: downloads to `g-browse.exe.new.part`, verifies its SHA-256
/// fail-closed (see [`download_and_verify`]), then promotes it to `g-browse.exe.new` and
/// records the verified hash in a `g-browse.exe.sha256` sidecar for the apply-time
/// re-verification. Release notes are only written after successful staging.
fn stage_download(info: &ReleaseInfo) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("current_exe failed: {e}"))?;
    let part_path = exe.with_extension("exe.new.part");
    let new_path = exe.with_extension("exe.new");
    let sidecar_path = exe.with_extension("exe.sha256");

    // Fail-closed: a release without a published checksum asset cannot be verified,
    // so it must not be staged at all.
    let Some(sha_url) = &info.sha256_url else {
        return Err("release is missing g-browse.exe.sha256 asset".to_string());
    };

    let expected = download_and_verify(&info.asset_url, sha_url, &part_path)?;

    // Positively verified: promote the staging file and persist the expected hash.
    if let Err(e) = fs::rename(&part_path, &new_path) {
        let _ = fs::remove_file(&part_path);
        return Err(format!("failed to promote staged binary: {e}"));
    }
    if let Err(e) = fs::write(&sidecar_path, format!("{expected}\n")) {
        let _ = fs::remove_file(&new_path);
        let _ = fs::remove_file(&sidecar_path);
        return Err(format!("failed to write checksum sidecar: {e}"));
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
///
/// - `report_errors = true` forces a manual check (bypasses the 24-hour throttle)
///   and reports every outcome to Settings.
/// - `persist_state` controls whether `update-check.json` is read/written; Incognito
///   passes `false` so it never touches disk.
pub fn check_and_stage_update_async(
    proxy: EventLoopProxy<UserEvent>,
    report_errors: bool,
    persist_state: bool,
) {
    let force = report_errors;
    if !force && persist_state {
        let path = update_check_path();
        if !check_due(&load_check_state(&path), now_secs()) {
            return;
        }
    }
    std::thread::spawn(move || {
        let path = update_check_path();
        if !force && persist_state && !check_due(&load_check_state(&path), now_secs()) {
            return;
        }
        if persist_state {
            record_check_attempt(&path);
        }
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
///
/// Fail-closed: before swapping, the staged binary is re-verified against the expected
/// hash recorded in the `g-browse.exe.sha256` sidecar at staging time. If the sidecar is
/// missing or unreadable, or the fresh in-process hash does not positively match, the
/// staged binary and the sidecar are deleted and `false` is returned — an unverifiable
/// binary is never installed.
pub fn apply_staged_update(relaunch: bool) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let new_path = exe.with_extension("exe.new");
    let old_path = exe.with_extension("exe.old");
    let sidecar_path = exe.with_extension("exe.sha256");
    if !new_path.is_file() {
        return false;
    }

    // Re-verify before the swap. Any failure (sidecar missing/unreadable/malformed,
    // hashing error, or mismatch) discards the staged files and refuses to install.
    let expected = fs::read_to_string(&sidecar_path)
        .ok()
        .and_then(|raw| parse_checksum(&raw));
    let verified = match expected {
        Some(expected) => match sha256_of_file(&new_path) {
            Ok(actual) => actual == expected,
            Err(_) => false,
        },
        None => false,
    };
    if !verified {
        let _ = fs::remove_file(&new_path);
        let _ = fs::remove_file(&sidecar_path);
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
    let _ = fs::remove_file(&sidecar_path);
    if relaunch {
        let _ = std::process::Command::new(&exe).spawn();
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELLO_SHA: &str = "5891b5b522d5df086d0ff0b110fbd9d21bb4fc7163af34d08286a2e846f6be03";

    // ---- SemVer parsing & ordering ----

    #[test]
    fn semver_parse_strips_v_prefix_and_build_metadata() {
        assert_eq!(SemVer::parse("v1.2.3"), SemVer::parse("1.2.3"));
        assert_eq!(SemVer::parse("V1.2.3"), SemVer::parse("1.2.3"));
        assert_eq!(SemVer::parse("1.2.3+build.42"), SemVer::parse("1.2.3"));
        assert_eq!(
            SemVer::parse("1.2.3-rc.1+build.7"),
            SemVer::parse("1.2.3-rc.1")
        );
        assert_eq!(SemVer::parse("  1.2.3  "), SemVer::parse("1.2.3"));
    }

    #[test]
    fn semver_ordering_newer_beats_older() {
        assert!(SemVer::parse("v0.2.0").unwrap() > SemVer::parse("0.1.1").unwrap());
    }

    #[test]
    fn semver_prerelease_sorts_before_release() {
        let rc = SemVer::parse("0.2.0-rc.1").unwrap();
        let release = SemVer::parse("0.2.0").unwrap();
        assert!(rc < release);
        assert!(SemVer::parse("0.2.0-rc.1").unwrap() < SemVer::parse("0.2.0-rc.2").unwrap());
    }

    #[test]
    fn semver_invalid_inputs() {
        assert!(SemVer::parse("").is_none());
        assert!(SemVer::parse("1.2").is_none());
        assert!(SemVer::parse("1.2.3.4").is_none());
        assert!(SemVer::parse("x.y.z").is_none());
    }

    // ---- parse_release_json ----

    // Builds a synthetic GitHub release payload. Positive cases use a tag guaranteed to be
    // newer than CURRENT_VERSION.
    fn release_json(
        tag: &str,
        draft: bool,
        prerelease: bool,
        with_exe: bool,
        with_sha: bool,
    ) -> String {
        let mut assets: Vec<&str> = Vec::new();
        if with_exe {
            assets.push(
                r#"{"name":"g-browse.exe","browser_download_url":"https://example.com/dl/g-browse.exe"}"#,
            );
        }
        if with_sha {
            assets.push(
                r#"{"name":"g-browse.exe.sha256","browser_download_url":"https://example.com/dl/g-browse.exe.sha256"}"#,
            );
        }
        let assets = assets.join(",");
        format!(
            r#"{{"tag_name":"{tag}","html_url":"https://example.com/releases","body":"release notes","draft":{draft},"prerelease":{prerelease},"assets":[{assets}]}}"#
        )
    }

    #[test]
    fn parse_release_json_newer_release_with_both_assets() {
        let raw = release_json("v9.9.9", false, false, true, true);
        let info = parse_release_json(raw.as_bytes()).unwrap().unwrap();
        assert_eq!(info.tag_name, "v9.9.9");
        assert_eq!(info.asset_url, "https://example.com/dl/g-browse.exe");
        assert_eq!(
            info.sha256_url.as_deref(),
            Some("https://example.com/dl/g-browse.exe.sha256")
        );
    }

    #[test]
    fn parse_release_json_without_checksum_asset_still_parses() {
        // Parsing succeeds, but stage_download refuses to stage without a verifiable
        // checksum asset ("release is missing g-browse.exe.sha256 asset").
        let raw = release_json("v9.9.9", false, false, true, false);
        let info = parse_release_json(raw.as_bytes()).unwrap().unwrap();
        assert_eq!(info.sha256_url, None);
    }

    #[test]
    fn parse_release_json_draft_is_ignored() {
        let raw = release_json("v9.9.9", true, false, true, true);
        assert!(parse_release_json(raw.as_bytes()).unwrap().is_none());
    }

    #[test]
    fn parse_release_json_prerelease_is_ignored() {
        let raw = release_json("v9.9.9", false, true, true, true);
        assert!(parse_release_json(raw.as_bytes()).unwrap().is_none());
    }

    #[test]
    fn parse_release_json_equal_or_older_version_is_ignored() {
        let equal = format!("v{CURRENT_VERSION}");
        assert!(
            parse_release_json(release_json(&equal, false, false, true, true).as_bytes())
                .unwrap()
                .is_none()
        );
        assert!(
            parse_release_json(release_json("v0.0.1", false, false, true, true).as_bytes())
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn parse_release_json_missing_exe_asset_is_ignored() {
        let raw = release_json("v9.9.9", false, false, false, true);
        assert!(parse_release_json(raw.as_bytes()).unwrap().is_none());
    }

    // ---- parse_checksum ----

    #[test]
    fn parse_checksum_accepts_sha256sum_line() {
        let raw = format!("{HELLO_SHA}  g-browse.exe");
        assert_eq!(parse_checksum(&raw), Some(HELLO_SHA.to_string()));
    }

    #[test]
    fn parse_checksum_lowercases_uppercase_hex() {
        let raw = format!("{} g-browse.exe", HELLO_SHA.to_uppercase());
        assert_eq!(parse_checksum(&raw), Some(HELLO_SHA.to_string()));
    }

    #[test]
    fn parse_checksum_rejects_malformed() {
        assert_eq!(parse_checksum(""), None);
        assert_eq!(parse_checksum("   "), None);
        assert_eq!(parse_checksum("deadbeef"), None); // too short
        assert_eq!(parse_checksum(&format!("{HELLO_SHA}0")), None); // 65 chars
        assert_eq!(parse_checksum(&"z".repeat(64)), None); // 64 chars, not hex
        let mut non_hex = HELLO_SHA.to_string();
        non_hex.pop();
        non_hex.push('g');
        assert_eq!(parse_checksum(&non_hex), None);
    }

    // ---- sha256_of_file (in-process) ----

    #[test]
    fn sha256_of_file_hashes_hello_newline() {
        let mut path = std::env::temp_dir();
        path.push(format!("g-browse-updater-test-{}.tmp", std::process::id()));
        fs::write(&path, b"hello\n").unwrap();
        assert_eq!(sha256_of_file(&path).unwrap(), HELLO_SHA);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn sha256_of_file_streams_multi_buffer_files() {
        // 1,000,000 'a's — spans many 64 KiB hashing buffers. Known SHA-256 test vector.
        let mut path = std::env::temp_dir();
        path.push(format!(
            "g-browse-updater-test-big-{}.tmp",
            std::process::id()
        ));
        fs::write(&path, vec![b'a'; 1_000_000]).unwrap();
        assert_eq!(
            sha256_of_file(&path).unwrap(),
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn sha256_of_file_missing_file_is_err() {
        let mut path = std::env::temp_dir();
        path.push("g-browse-updater-test-nonexistent-7f3a1c.tmp");
        let _ = fs::remove_file(&path);
        assert!(sha256_of_file(&path).is_err());
    }

    // ---- timestamp-based check throttle ----

    #[test]
    fn check_due_respects_24_hour_window() {
        assert_eq!(UPDATE_CHECK_INTERVAL_SECS, 86_400);
        let now = 1_800_000_000u64;
        assert!(check_due(&UpdateCheckState::default(), now));
        assert!(!check_due(
            &UpdateCheckState {
                checked_at: Some(now)
            },
            now
        ));
        assert!(!check_due(
            &UpdateCheckState {
                checked_at: Some(now - 23 * 3600)
            },
            now
        ));
        assert!(!check_due(
            &UpdateCheckState {
                checked_at: Some(now - UPDATE_CHECK_INTERVAL_SECS + 1)
            },
            now
        ));
        assert!(check_due(
            &UpdateCheckState {
                checked_at: Some(now - UPDATE_CHECK_INTERVAL_SECS)
            },
            now
        ));
        // Clock moved backwards: treat as stale so checks resume.
        assert!(check_due(
            &UpdateCheckState {
                checked_at: Some(now + 500)
            },
            now
        ));
    }

    #[test]
    fn update_check_state_persists_and_recovers() {
        let mut dir = std::env::temp_dir();
        dir.push(format!("g-browse-update-check-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("update-check.json");

        // Missing file => due.
        assert!(check_due(&load_check_state(&path), 100));

        // Round-trip persists checked_at.
        save_check_state(
            &path,
            &UpdateCheckState {
                checked_at: Some(12_345),
            },
        );
        let loaded = load_check_state(&path);
        assert_eq!(loaded.checked_at, Some(12_345));
        assert!(!check_due(&loaded, 12_345 + 60));
        assert!(check_due(&loaded, 12_345 + UPDATE_CHECK_INTERVAL_SECS));

        // Corrupt file falls back to default => due.
        fs::write(&path, b"not json").unwrap();
        assert!(check_due(&load_check_state(&path), 100));

        // Recording an attempt writes a fresh timestamp.
        record_check_attempt(&path);
        let fresh = load_check_state(&path);
        assert!(fresh.checked_at.is_some_and(|at| at > 0));
        assert!(!check_due(&fresh, now_secs()));

        let _ = fs::remove_dir_all(&dir);
    }
}
