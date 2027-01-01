//! What's New: bundled release notes for the installed G-browse version.
//!
//! Notes are compiled into the binary (single source of truth with the release
//! tag message) so the page works offline, makes no network requests, and only
//! ever describes the running version.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::gshield::write_atomic;
use crate::storage::app_data_dir;
use crate::updater::{CURRENT_VERSION, RELEASE_REPO};

/// Version whose bundled notes are compiled into this build.
pub const BUNDLED_NOTES_VERSION: &str = "0.2.2";

/// Markdown shown on What's New for the installed version. Keep this in sync
/// with the annotated release tag body used for the GitHub Release.
pub const BUNDLED_NOTES_BODY: &str = r##"### Search engines
- Choose **Google, Bing, DuckDuckGo, Brave Search, Startpage, Ecosia, or Yahoo**, or add a **custom search engine** with a search URL (`%s`) and optional autocomplete URL.
- The chosen engine now powers the address bar, suggestion rows, home page, placeholders, and the context-menu "Search with" action.
- Opt-in search autocomplete follows the selected engine and stays disabled in Incognito.

### Themes, skins & home background
- New **System / Light / Dark** appearance modes with live Windows theme tracking.
- Eight color skins: **Graphite, Ocean, Violet, Rose, Emerald, Amber, Nord, and Onyx**, applied across every toolbar, popup, Settings page, native window color, and website color scheme.
- **Incognito now follows your selected theme and skin** instead of a forced purple window, while keeping a clear incognito badge and private data rules.
- Appearance → **Home background** lets you choose a custom image (PNG, JPG, WebP, GIF, or BMP, up to 30 MB), with preview, reset, and readable pill backgrounds for the subtitle and search footer.

### Privacy & security
- **Fingerprint protection** on by default in **Standard** mode (with **Off** and **Strict** options and per-site exceptions in the site controls menu): canvas/audio/WebGL masking, hardware and screen normalization, media-device label hiding before permission, normalized User-Agent and client hints, and WebRTC public-interface handling.
- **Secure DNS (DNS-over-HTTPS)** with Cloudflare, Cloudflare Family, Quad9, Google, AdGuard, or a custom HTTPS DoH URL, plus optional system fallback and restart-to-apply flow.
- Reduced background network activity and telemetry flags: background networking, component updates, sync, pings, breakpad, metrics reporting, and Privacy Sandbox/tracking APIs disabled.
- **Clear browsing data** dialog (`Ctrl+Shift+Delete` or Settings → Privacy) with Last hour / 24 hours / 7 days / All time ranges and categories for history, cookies/site data, cache, download history, and site permissions (kept by default).

### Browsing & productivity
- **Right-click context menu** with Back/Forward/Reload, Copy/Cut/Paste/Select all, search selected text with your engine, open links in a new tab or window, copy link address, and image actions including Save image as.
- **Tab search** with `Ctrl+Shift+A` or the sidebar search button: fuzzy filtering with highlighted matches, keyboard navigation, and a **Recently closed** section (last 12 tabs, persisted for normal windows, in-memory only in Incognito).
- **Download location settings**: keep **Ask every time** (default) or choose **Save to default folder**, starting with the system Downloads folder and customizable via a native folder picker.
- **Permissions** page now has search, **All / Allowed / Blocked** filter chips, and 20-per-page pagination.
- **What's New** now shows only the installed version's bundled release notes with a product hero and homepage preview.
"##;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReleaseNote {
    pub tag: String,
    pub name: String,
    pub url: String,
    pub published_at: String,
    pub body: String,
    pub source: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
struct SeenFile {
    seen_version: String,
}

fn whats_new_dir() -> PathBuf {
    app_data_dir().join("whats-new")
}

fn seen_path() -> PathBuf {
    whats_new_dir().join("seen.json")
}

fn load_seen_version() -> String {
    fs::read_to_string(seen_path())
        .ok()
        .and_then(|raw| serde_json::from_str::<SeenFile>(&raw).ok())
        .map(|s| s.seen_version)
        .unwrap_or_default()
}

pub fn normalize_version(value: &str) -> String {
    value.trim().trim_start_matches(['v', 'V']).to_string()
}

/// Builds the release note for `version`. Only the bundled version has notes;
/// other versions receive an empty fallback note instead of another release's
/// notes, keeping the page strictly installed-version-only.
pub fn bundled_release_for(version: &str) -> ReleaseNote {
    let normalized = normalize_version(version);
    let matches_bundled = normalized == normalize_version(BUNDLED_NOTES_VERSION);
    let tag = format!("v{normalized}");
    ReleaseNote {
        tag: tag.clone(),
        name: format!("G-browse v{normalized}"),
        url: format!("https://github.com/{RELEASE_REPO}/releases/tag/{tag}"),
        published_at: String::new(),
        body: if matches_bundled {
            BUNDLED_NOTES_BODY.to_string()
        } else {
            String::new()
        },
        source: if matches_bundled {
            "bundled".to_string()
        } else {
            "unavailable".to_string()
        },
    }
}

fn compute_state() -> Value {
    let current = CURRENT_VERSION.to_string();
    let seen = load_seen_version();
    let is_new = seen != current;
    let release = bundled_release_for(&current);
    let has_notes = !release.body.trim().is_empty();
    json!({
        "current_version": current,
        "seen_version": seen,
        "is_new": is_new,
        "has_notes": has_notes,
        "release": release,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_bundled_version_with_optional_v_prefix() {
        let a = bundled_release_for("0.2.2");
        let b = bundled_release_for("v0.2.2");
        let c = bundled_release_for("V0.2.2");
        assert_eq!(a.source, "bundled");
        assert_eq!(a.body, BUNDLED_NOTES_BODY);
        assert_eq!(a.body, b.body);
        assert_eq!(a.body, c.body);
        assert_eq!(a.tag, "v0.2.2");
        assert!(a.url.ends_with("/releases/tag/v0.2.2"));
    }

    #[test]
    fn other_versions_never_show_bundled_notes() {
        let other = bundled_release_for("9.9.9");
        assert_eq!(other.source, "unavailable");
        assert!(other.body.is_empty());
        assert_eq!(other.name, "G-browse v9.9.9");
    }

    #[test]
    fn bundled_notes_are_non_empty_markdown() {
        assert!(BUNDLED_NOTES_BODY.contains("Search engines"));
        assert!(BUNDLED_NOTES_BODY.contains("Fingerprint protection"));
        assert!(BUNDLED_NOTES_BODY.contains("Home background"));
        assert!(BUNDLED_NOTES_BODY.len() > 500);
    }

    #[test]
    fn normalize_version_trims_whitespace_prefix_and_case() {
        assert_eq!(normalize_version(" v0.2.2 "), "0.2.2");
        assert_eq!(normalize_version("V1.2.3"), "1.2.3");
        assert_eq!(normalize_version("0.2.2"), "0.2.2");
    }
}
