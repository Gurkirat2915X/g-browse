//! What's New: cached GitHub Release notes for the running version, rendered
//! as Markdown in Settings.

use std::fs;
use std::path::Path;
use std::thread;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tao::event_loop::EventLoopProxy;

use crate::UserEvent;
use crate::gshield::write_atomic;
use crate::storage::app_data_dir;
use crate::updater::{
    CURRENT_VERSION, RELEASE_REPO, UPDATE_CHECK_INTERVAL_SECS, http_get_bytes, now_secs,
};

const MAX_RELEASES: usize = 10;
const MAX_BODY_BYTES: usize = 200_000;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReleaseNote {
    pub tag: String,
    pub name: String,
    pub url: String,
    pub published_at: String,
    pub body: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
struct CacheFile {
    releases: Vec<ReleaseNote>,
    fetched_at: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
struct SeenFile {
    seen_version: String,
}

fn whats_new_dir() -> std::path::PathBuf {
    app_data_dir().join("whats-new")
}

fn cache_path() -> std::path::PathBuf {
    whats_new_dir().join("releases.json")
}

fn seen_path() -> std::path::PathBuf {
    whats_new_dir().join("seen.json")
}

fn current_tag() -> String {
    format!("v{CURRENT_VERSION}")
}

/// True when a cached refresh is still within the 24-hour throttle window.
/// A missing timestamp or a timestamp in the future (clock skew) counts as
/// stale so the cache gets refreshed.
fn cache_fresh(fetched_at: Option<u64>, now: u64) -> bool {
    match fetched_at {
        Some(at) => now >= at && now.saturating_sub(at) < UPDATE_CHECK_INTERVAL_SECS,
        None => false,
    }
}

fn read_cache_file(path: &Path) -> CacheFile {
    let Ok(raw) = fs::read_to_string(path) else {
        return CacheFile::default();
    };
    serde_json::from_str::<CacheFile>(&raw).unwrap_or_default()
}

fn write_cache_file(path: &Path, cache: &CacheFile) {
    if let Some(parent) = path.parent()
        && !parent.exists()
        && fs::create_dir_all(parent).is_err()
    {
        return;
    }
    if let Ok(json) = serde_json::to_string_pretty(cache) {
        let _ = write_atomic(path, json.as_bytes());
    }
}

fn load_cache() -> Vec<ReleaseNote> {
    read_cache_file(&cache_path()).releases
}

fn save_cache(releases: &[ReleaseNote]) {
    write_cache_file(
        &cache_path(),
        &CacheFile {
            releases: releases.to_vec(),
            fetched_at: Some(now_secs()),
        },
    );
}

/// Records a refresh attempt timestamp without discarding any existing cached
/// releases, so failed attempts (rate limits, offline) still throttle startup.
fn record_refresh_attempt_at(path: &Path, now: u64) {
    let mut cache = read_cache_file(path);
    cache.fetched_at = Some(now);
    write_cache_file(path, &cache);
}

fn load_seen_version() -> String {
    fs::read_to_string(seen_path())
        .ok()
        .and_then(|raw| serde_json::from_str::<SeenFile>(&raw).ok())
        .map(|s| s.seen_version)
        .unwrap_or_default()
}

/// Parses the GitHub `/releases` JSON array into release notes (drafts and
/// prereleases dropped, bodies capped).
fn parse_releases_json(raw: &[u8]) -> Vec<ReleaseNote> {
    let Ok(Value::Array(items)) = serde_json::from_slice::<Value>(raw) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        if item.get("draft").and_then(Value::as_bool).unwrap_or(false)
            || item
                .get("prerelease")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        {
            continue;
        }
        let tag = item
            .get("tag_name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if tag.is_empty() {
            continue;
        }
        let mut body = item
            .get("body")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if body.len() > MAX_BODY_BYTES {
            let mut cut = MAX_BODY_BYTES;
            while !body.is_char_boundary(cut) {
                cut -= 1;
            }
            body.truncate(cut);
            body.push_str("\n\n…");
        }
        out.push(ReleaseNote {
            tag,
            name: item
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            url: item
                .get("html_url")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            published_at: item
                .get("published_at")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            body,
        });
        if out.len() >= MAX_RELEASES {
            break;
        }
    }
    out
}

/// Merges the updater's staged notes (`last_release_notes.json`, written when
/// an update is downloaded) into the cache so the page works offline right
/// after restarting into a new version.
fn seed_from_last_notes(mut releases: Vec<ReleaseNote>) -> Vec<ReleaseNote> {
    let notes_path = app_data_dir().join("last_release_notes.json");
    let Ok(raw) = fs::read_to_string(notes_path) else {
        return releases;
    };
    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
        return releases;
    };
    let tag = val.get("tag").and_then(Value::as_str).unwrap_or("");
    if tag != current_tag() {
        return releases;
    }
    if releases.iter().any(|r| r.tag == tag) {
        return releases;
    }
    let body = val
        .get("body")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    releases.insert(
        0,
        ReleaseNote {
            tag: tag.to_string(),
            name: tag.to_string(),
            url: val
                .get("url")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            published_at: String::new(),
            body,
        },
    );
    releases
}

fn compute_state() -> Value {
    let releases = seed_from_last_notes(load_cache());
    let seen = load_seen_version();
    let current = CURRENT_VERSION.to_string();
    let is_new = seen != current;
    let current_in_list = releases.iter().any(|r| r.tag == current_tag());
    json!({
        "current_version": current,
        "seen_version": seen,
        "is_new": is_new,
        "releases": releases,
        "has_current": current_in_list,
    })
}

pub fn state_json() -> Value {
    compute_state()
}

/// True when the running version's notes have not been marked seen yet.
pub fn is_new() -> bool {
    load_seen_version() != CURRENT_VERSION
}

/// Marks the running version's What's New page as seen and returns fresh state.
pub fn mark_seen() -> Value {
    let dir = whats_new_dir();
    let _ = fs::create_dir_all(&dir);
    let seen = SeenFile {
        seen_version: CURRENT_VERSION.to_string(),
    };
    if let Ok(json) = serde_json::to_string_pretty(&seen) {
        let _ = write_atomic(&seen_path(), json.as_bytes());
    }
    compute_state()
}

/// Refreshes the cached release notes from GitHub in the background.
///
/// - Skipped entirely when `persist` is false (Incognito): private sessions
///   never touch disk or the network.
/// - Throttled to once every 24 hours via `CacheFile.fetched_at`.
/// - The attempt timestamp is recorded before the request, preserving existing
///   cached releases if the request fails.
pub fn refresh_async(proxy: EventLoopProxy<UserEvent>, persist: bool) {
    if !persist {
        return;
    }
    let cache = read_cache_file(&cache_path());
    if cache_fresh(cache.fetched_at, now_secs()) {
        return;
    }
    thread::spawn(move || {
        record_refresh_attempt_at(&cache_path(), now_secs());
        let url =
            format!("https://api.github.com/repos/{RELEASE_REPO}/releases?per_page={MAX_RELEASES}");
        let Ok((code, bytes)) = http_get_bytes(&url, 10) else {
            return;
        };
        if !(200..300).contains(&code) {
            return;
        }
        let notes = parse_releases_json(&bytes);
        if notes.is_empty() {
            return;
        }
        let merged = seed_from_last_notes(notes);
        save_cache(&merged);
        let _ = proxy.send_event(UserEvent::WhatsNewUpdated);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_releases_and_skips_drafts() {
        let raw = br##"[
            {"tag_name":"v0.2.0","name":"v0.2.0","html_url":"https://example.com/r","published_at":"2027-01-01T00:00:00Z","body":"# Big release\n- stuff","draft":false,"prerelease":false},
            {"tag_name":"v0.3.0-rc","name":"rc","html_url":"","published_at":"","body":"pre","draft":false,"prerelease":true},
            {"tag_name":"v0.4.0","name":"draft","html_url":"","published_at":"","body":"x","draft":true,"prerelease":false}
        ]"##;
        let notes = parse_releases_json(raw);
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].tag, "v0.2.0");
        assert!(notes[0].body.contains("Big release"));
        assert_eq!(parse_releases_json(b"not json").len(), 0);
    }

    #[test]
    fn caps_body_size() {
        let big = "a".repeat(MAX_BODY_BYTES + 5000);
        let raw = serde_json::json!([{
            "tag_name": "v1.0.0",
            "name": "v1.0.0",
            "html_url": "https://example.com",
            "published_at": "",
            "body": big,
            "draft": false,
            "prerelease": false
        }])
        .to_string();
        let notes = parse_releases_json(raw.as_bytes());
        assert_eq!(notes.len(), 1);
        assert!(notes[0].body.len() <= MAX_BODY_BYTES + 8);

        // Respects UTF-8 boundaries when truncating.
        let utf8 = "é".repeat(MAX_BODY_BYTES);
        let raw = serde_json::json!([{
            "tag_name": "v1.0.0",
            "name": "v1.0.0",
            "html_url": "",
            "published_at": "",
            "body": utf8,
            "draft": false,
            "prerelease": false
        }])
        .to_string();
        let notes = parse_releases_json(raw.as_bytes());
        assert_eq!(notes.len(), 1);
        assert!(notes[0].body.is_char_boundary(notes[0].body.len()));
    }

    #[test]
    fn cache_freshness_respects_24_hour_window() {
        let now = 1_800_000_000u64;
        assert!(!cache_fresh(None, now));
        assert!(cache_fresh(Some(now), now));
        assert!(cache_fresh(Some(now - 23 * 3600), now));
        assert!(!cache_fresh(Some(now - 24 * 3600), now));
        assert!(!cache_fresh(Some(now + 100), now));
    }

    #[test]
    fn legacy_cache_without_fetched_at_loads_and_refreshes() {
        let dir =
            std::env::temp_dir().join(format!("g-browse-whats-new-legacy-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("releases.json");
        fs::write(
            &path,
            r#"{"releases":[{"tag":"v0.1.0","name":"Old","url":"","published_at":"","body":"notes"}]}"#,
        )
        .unwrap();
        let cache = read_cache_file(&path);
        assert_eq!(cache.releases.len(), 1);
        assert_eq!(cache.fetched_at, None);
        assert!(!cache_fresh(cache.fetched_at, 1_800_000_000));

        // Recording an attempt while throttled keeps existing releases.
        record_refresh_attempt_at(&path, 1_800_000_000);
        let cache = read_cache_file(&path);
        assert_eq!(cache.releases.len(), 1);
        assert_eq!(cache.releases[0].tag, "v0.1.0");
        assert_eq!(cache.fetched_at, Some(1_800_000_000));
        assert!(cache_fresh(cache.fetched_at, 1_800_000_000 + 60));
        assert!(!cache_fresh(
            cache.fetched_at,
            1_800_000_000 + UPDATE_CHECK_INTERVAL_SECS
        ));

        let _ = fs::remove_dir_all(&dir);
    }
}
