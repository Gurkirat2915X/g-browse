//! Filter-list subscriptions: storage layout, atomic writes, validation and
//! conditional HTTPS downloads.

use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{Subscription, write_atomic};

/// Hard cap per downloaded list (8 MB). Larger responses are rejected and the
/// previous copy is kept.
pub const MAX_LIST_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ListMeta {
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub updated_at: Option<u64>,
    pub sha256: Option<String>,
    pub bytes: u64,
    pub rules: usize,
    pub error: Option<String>,
}

pub type ListMetaMap = HashMap<String, ListMeta>;

pub fn lists_dir(dir: &Path) -> PathBuf {
    dir.join("lists")
}

pub fn meta_path(dir: &Path) -> PathBuf {
    lists_dir(dir).join("meta.json")
}

pub fn list_file(dir: &Path, id: &str) -> PathBuf {
    lists_dir(dir).join(format!("{id}.txt"))
}

/// Loads `lists/meta.json`; a missing or corrupt file yields an empty map.
pub fn load_meta(dir: &Path) -> ListMetaMap {
    let Ok(raw) = fs::read_to_string(meta_path(dir)) else {
        return ListMetaMap::new();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

pub fn save_meta(dir: &Path, meta: &ListMetaMap) -> Result<(), String> {
    let lists = lists_dir(dir);
    fs::create_dir_all(&lists).map_err(|e| format!("create lists dir failed: {e}"))?;
    let json = serde_json::to_string_pretty(meta).map_err(|e| format!("serialize meta: {e}"))?;
    write_atomic(&meta_path(dir), json.as_bytes()).map_err(|e| format!("write meta: {e}"))
}

/// True when `id` is safe to use as a file stem (`[a-z0-9-_]`, 1..=64 chars).
pub fn is_safe_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// Turns a title/url into a safe list id, unique against `existing`.
pub fn make_id(raw: &str, existing: &[Subscription]) -> String {
    let mut base: String = raw
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    while base.contains("--") {
        base = base.replace("--", "-");
    }
    let base = base.trim_matches('-').chars().take(40).collect::<String>();
    let base = if base.is_empty() {
        "list".to_string()
    } else {
        base
    };
    if !existing.iter().any(|s| s.id == base) {
        return base;
    }
    for n in 2..1000 {
        let candidate = format!("{base}-{n}");
        if !existing.iter().any(|s| s.id == candidate) {
            return candidate;
        }
    }
    format!("{base}-{}", now_secs())
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Validates a subscription URL: HTTPS required, except plain HTTP on
/// loopback (localhost / 127.0.0.1) for local development and testing.
pub fn validate_subscription_url(raw: &str) -> Result<String, String> {
    let url = raw.trim();
    if url.is_empty() {
        return Err("URL is empty".to_string());
    }
    if url.len() > 600 {
        return Err("URL is too long".to_string());
    }
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("URL contains whitespace or control characters".to_string());
    }
    let Some((scheme, rest)) = url.split_once("://") else {
        return Err("URL must start with https://".to_string());
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() {
        return Err("URL is missing a host".to_string());
    }
    if authority.contains('@') {
        return Err("URL must not contain credentials".to_string());
    }
    let host = authority
        .split(':')
        .next()
        .unwrap_or("")
        .trim_matches(['[', ']'])
        .to_ascii_lowercase();
    let loopback = host == "localhost" || host == "127.0.0.1" || host == "::1";
    match scheme.to_ascii_lowercase().as_str() {
        "https" => Ok(url.to_string()),
        "http" if loopback => Ok(url.to_string()),
        "http" => Err("Only HTTPS URLs are allowed (HTTP only on localhost)".to_string()),
        _ => Err("URL scheme must be https://".to_string()),
    }
}

fn list_looks_valid(text: &str) -> bool {
    let trimmed = text.trim_start();
    if trimmed.is_empty() {
        return false;
    }
    let head: String = trimmed
        .chars()
        .take(512)
        .collect::<String>()
        .to_ascii_lowercase();
    if head.starts_with("<!doctype") || head.starts_with("<html") || head.starts_with("<?xml") {
        return false;
    }
    // Require at least one non-comment line so an error page or empty shell
    // never replaces a working list.
    text.lines().any(|l| {
        let l = l.trim();
        !l.is_empty() && !l.starts_with('!') && !l.starts_with('[') && !l.starts_with('#')
    })
}

fn build_agent(read_timeout_secs: u64) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(read_timeout_secs))
        .build()
}

/// Rewrites legacy built-in subscription URLs to their current homes.
/// The old uBlock filter files moved from `gorhill/uBlock` to
/// `uBlockOrigin/uAssets`; the old paths now return HTTP 404.
pub fn migrate_legacy_filter_url(url: &str) -> String {
    const LEGACY_UBLOCK: &str = "https://raw.githubusercontent.com/gorhill/uBlock/master/filters/";
    const CURRENT_UBLOCK: &str =
        "https://raw.githubusercontent.com/uBlockOrigin/uAssets/master/filters/";
    if let Some(rest) = url.strip_prefix(LEGACY_UBLOCK) {
        format!("{CURRENT_UBLOCK}{rest}")
    } else {
        url.to_string()
    }
}

fn note_not_modified(meta: &mut ListMeta, resp: &ureq::Response) {
    if let Some(etag) = resp.header("ETag") {
        let etag = etag.trim();
        if !etag.is_empty() {
            meta.etag = Some(etag.to_string());
        }
    }
    if let Some(modified) = resp.header("Last-Modified") {
        let modified = modified.trim();
        if !modified.is_empty() {
            meta.last_modified = Some(modified.to_string());
        }
    }
    meta.updated_at = Some(now_secs());
    meta.error = None;
}

/// Downloads one subscription if changed. Returns `Ok(true)` when a new list
/// was stored, `Ok(false)` when unchanged (304 / same hash), `Err` on failure.
/// Callers keep the previous list and record the error in `ListMeta::error`.
pub fn download_list(
    dir: &Path,
    sub: &Subscription,
    meta: &mut ListMeta,
    user_agent: &str,
) -> Result<bool, String> {
    let lists = lists_dir(dir);
    fs::create_dir_all(&lists).map_err(|e| format!("create lists dir failed: {e}"))?;

    let mut req = build_agent(30)
        .get(&sub.url)
        .set("User-Agent", user_agent)
        .set("Accept", "text/plain,*/*");
    if let Some(etag) = &meta.etag {
        req = req.set("If-None-Match", etag);
    }
    if let Some(modified) = &meta.last_modified {
        req = req.set("If-Modified-Since", modified);
    }

    let resp = match req.call() {
        Ok(resp) => resp,
        Err(ureq::Error::Status(304, resp)) => {
            note_not_modified(meta, &resp);
            return Ok(false);
        }
        Err(ureq::Error::Status(code, _)) => {
            return Err(format!("HTTP {code}"));
        }
        Err(ureq::Error::Transport(t)) => return Err(format!("network error: {t}")),
    };

    let status = resp.status();
    // ureq 2 returns 3xx responses (including conditional 304 Not Modified)
    // as Ok(Response), so handle 304 before the 2xx check.
    if status == 304 {
        note_not_modified(meta, &resp);
        return Ok(false);
    }
    if !(200..300).contains(&status) {
        return Err(format!("unexpected HTTP {status}"));
    }
    // Never allow a redirect chain to downgrade away from HTTPS (loopback
    // HTTP is permitted for local development).
    let final_url = resp.get_url();
    if validate_subscription_url(final_url).is_err() {
        return Err(format!("redirected to disallowed URL: {final_url}"));
    }

    if let Some(len) = resp.header("Content-Length")
        && let Ok(len) = len.trim().parse::<u64>()
        && len > MAX_LIST_BYTES as u64
    {
        return Err(format!(
            "list too large: Content-Length {len} exceeds {MAX_LIST_BYTES}"
        ));
    }

    let etag = resp.header("ETag").map(|s| s.trim().to_string());
    let last_modified = resp.header("Last-Modified").map(|s| s.trim().to_string());

    let mut buf = Vec::new();
    let mut reader = resp.into_reader().take((MAX_LIST_BYTES as u64) + 1);
    reader
        .read_to_end(&mut buf)
        .map_err(|e| format!("read error: {e}"))?;
    if buf.len() > MAX_LIST_BYTES {
        return Err(format!("list too large: exceeds {MAX_LIST_BYTES} bytes"));
    }

    let sha = format!("{:x}", Sha256::digest(&buf));
    if meta.sha256.as_deref() == Some(sha.as_str()) {
        // Server sent 200 but content is unchanged.
        meta.etag = etag;
        meta.last_modified = last_modified;
        meta.updated_at = Some(now_secs());
        meta.error = None;
        return Ok(false);
    }

    let text = String::from_utf8_lossy(&buf).into_owned();
    if !list_looks_valid(&text) {
        return Err("downloaded content does not look like a filter list".to_string());
    }

    let dest = list_file(dir, &sub.id);
    write_atomic(&dest, &buf).map_err(|e| format!("write list failed: {e}"))?;

    meta.etag = etag;
    meta.last_modified = last_modified;
    meta.updated_at = Some(now_secs());
    meta.sha256 = Some(sha);
    meta.bytes = buf.len() as u64;
    meta.error = None;
    Ok(true)
}

/// True when the list should be refreshed: never downloaded, older than the
/// configured interval, or carrying a previous error.
pub fn is_stale(meta: &ListMeta, interval_hours: u64) -> bool {
    let Some(updated) = meta.updated_at else {
        return true;
    };
    let interval = Duration::from_secs(interval_hours.max(1).saturating_mul(3600));
    let now = now_secs();
    if meta.error.is_some() {
        // Retry errors at most once per hour so flaky networks don't spin.
        return now.saturating_sub(updated) >= 3600;
    }
    now.saturating_sub(updated) >= interval.as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_validation() {
        assert!(validate_subscription_url("https://easylist.to/easylist/easylist.txt").is_ok());
        assert!(validate_subscription_url("http://127.0.0.1:8080/list.txt").is_ok());
        assert!(validate_subscription_url("http://localhost/list.txt").is_ok());
        assert!(validate_subscription_url("http://example.com/list.txt").is_err());
        assert!(validate_subscription_url("ftp://example.com/list.txt").is_err());
        assert!(validate_subscription_url("https://user:pass@example.com/x").is_err());
        assert!(validate_subscription_url("not a url").is_err());
        assert!(validate_subscription_url("https://example.com/a b").is_err());
        assert!(validate_subscription_url("").is_err());
    }

    #[test]
    fn ids_are_safe_and_unique() {
        let existing = vec![Subscription {
            id: "easylist".to_string(),
            title: "EasyList".to_string(),
            url: "https://example.com/a".to_string(),
            enabled: true,
        }];
        assert_eq!(make_id("EasyList", &existing), "easylist-2");
        assert_eq!(make_id("../../etc/passwd", &existing), "etc-passwd");
        assert!(is_safe_id(&make_id("My List!!", &existing)));
        assert!(!is_safe_id("Bad/Id"));
        assert!(!is_safe_id(""));
        assert!(!is_safe_id("../x"));
    }

    #[test]
    fn looks_valid_rejects_html_and_empty() {
        assert!(!list_looks_valid(""));
        assert!(!list_looks_valid("   \n! only comments\n"));
        assert!(!list_looks_valid("<!DOCTYPE html><html></html>"));
        assert!(list_looks_valid(
            "[Adblock Plus 2.0]\n! Title: Test\n||ads.example.com^\n"
        ));
    }

    #[test]
    fn migrates_legacy_ublock_urls() {
        assert_eq!(
            migrate_legacy_filter_url(
                "https://raw.githubusercontent.com/gorhill/uBlock/master/filters/filters.txt"
            ),
            "https://raw.githubusercontent.com/uBlockOrigin/uAssets/master/filters/filters.txt"
        );
        assert_eq!(
            migrate_legacy_filter_url(
                "https://raw.githubusercontent.com/gorhill/uBlock/master/filters/badware.txt"
            ),
            "https://raw.githubusercontent.com/uBlockOrigin/uAssets/master/filters/badware.txt"
        );
        let custom = "https://example.com/my-list.txt";
        assert_eq!(migrate_legacy_filter_url(custom), custom);
    }

    #[test]
    fn http_304_is_unchanged_not_an_error() {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::thread;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 1024];
            let _ = stream.read(&mut buf);
            let _ = stream.write_all(
                b"HTTP/1.1 304 Not Modified\r\nETag: \"fresh\"\r\nLast-Modified: Fri, 01 Jan 2027 11:00:00 GMT\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
        });

        let dir = std::env::temp_dir().join("g-browse-list-304-test");
        let _ = fs::create_dir_all(&dir);
        let sub = Subscription {
            id: "test-list".to_string(),
            title: "Test".to_string(),
            url: format!("http://127.0.0.1:{port}/list.txt"),
            enabled: true,
        };
        let mut meta = ListMeta {
            etag: Some("\"old\"".to_string()),
            updated_at: Some(1),
            error: Some("unexpected HTTP 304".to_string()),
            ..ListMeta::default()
        };
        let result = download_list(&dir, &sub, &mut meta, "g-browse-test");
        let _ = server.join();
        let _ = fs::remove_dir_all(&dir);

        assert_eq!(result, Ok(false));
        assert_eq!(meta.error, None);
        assert_eq!(meta.etag.as_deref(), Some("\"fresh\""));
        assert!(
            meta.last_modified
                .as_deref()
                .is_some_and(|m| m.contains("01 Jan 2027"))
        );
        assert!(meta.updated_at.is_some_and(|u| u > 1));
    }

    #[test]
    fn stale_rules() {
        let mut meta = ListMeta::default();
        assert!(is_stale(&meta, 24));
        meta.updated_at = Some(now_secs());
        assert!(!is_stale(&meta, 24));
        meta.updated_at = Some(now_secs() - 25 * 3600);
        assert!(is_stale(&meta, 24));
        // error retried after 1h, not sooner
        meta.updated_at = Some(now_secs() - 60);
        meta.error = Some("boom".to_string());
        assert!(!is_stale(&meta, 24));
        meta.updated_at = Some(now_secs() - 2 * 3600);
        assert!(is_stale(&meta, 24));
    }
}
