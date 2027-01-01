use std::cmp::Reverse;
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::permissions::{
    PermissionDecision, PermissionMap, host_from_origin, info_for_kind, load_permissions,
    permissions_to_json,
};

pub const HOME_SENTINEL: &str = "g-browse://home";
pub const SETTINGS_SENTINEL: &str = "g-browse://settings";
const MAX_HISTORY_ITEMS: usize = 500;

/// Ensures the embedded custom home page is written locally and returns its `file://` URL.
pub fn home_page_url() -> String {
    write_embedded_page("home.html", include_str!("../ui/dist/home.html"))
}

/// Ensures the embedded Settings/History/Bookmarks page is written locally and returns its `file://` URL.
pub fn settings_page_url() -> String {
    write_embedded_page("settings.html", include_str!("../ui/dist/settings.html"))
}

fn write_embedded_page(filename: &str, html: &str) -> String {
    let dir = app_data_dir();
    let _ = fs::create_dir_all(&dir);
    let path = dir.join(filename);
    let _ = fs::write(&path, html);

    let normalized = path
        .to_string_lossy()
        .replace('\\', "/")
        .replace(' ', "%20");
    if normalized.starts_with('/') {
        format!("file://{normalized}")
    } else {
        format!("file:///{normalized}")
    }
}

pub fn is_home_url(url: &str, home_file_url: &str) -> bool {
    fn strip_q(s: &str) -> &str {
        s.split('?').next().unwrap_or(s)
    }
    let normalized = strip_q(url)
        .replace("%20", " ")
        .replace('\\', "/")
        .to_lowercase();
    let expected = strip_q(home_file_url)
        .replace("%20", " ")
        .replace('\\', "/")
        .to_lowercase();
    // The path-suffix match must only ever apply to local file:// URLs —
    // a remote page ending in /g-browse/home.html is not our home page.
    let is_file = normalized.starts_with("file:///");
    url == HOME_SENTINEL
        || normalized == expected
        || (is_file && normalized.ends_with("/g-browse/home.html"))
}

pub fn is_settings_url(url: &str, settings_file_url: &str) -> bool {
    let normalized = url.replace("%20", " ").replace('\\', "/").to_lowercase();
    let expected = settings_file_url
        .replace("%20", " ")
        .replace('\\', "/")
        .to_lowercase();
    // The path-suffix match must only ever apply to local file:// URLs —
    // a remote page ending in /g-browse/settings.html must never be
    // treated as the settings page (data-exfiltration vector).
    let is_file = normalized.starts_with("file:///");
    url == SETTINGS_SENTINEL
        || normalized == expected
        || (is_file && normalized.ends_with("/g-browse/settings.html"))
}

#[derive(Clone, Debug)]
pub struct SavedTab {
    pub url: String,
    pub title: String,
}

#[derive(Clone, Debug)]
pub struct SessionData {
    pub tabs: Vec<SavedTab>,
    pub active_index: usize,
}

#[derive(Clone, Debug)]
pub struct HistoryEntry {
    pub url: String,
    pub title: String,
    pub visits: u64,
    pub last_visited: u64,
}

#[derive(Clone, Debug)]
pub struct Bookmark {
    pub url: String,
    pub title: String,
    pub created_at: u64,
}

#[derive(Clone, Debug)]
pub struct Suggestion {
    pub url: String,
    pub title: String,
    pub kind: &'static str, // "bookmark" or "history"
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn app_data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));

    base.join("g-browse")
}

pub fn profile_dir() -> PathBuf {
    app_data_dir().join("profiles").join("default")
}

pub fn downloads_dir() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .map(|p| p.join("Downloads"))
        .unwrap_or_else(app_data_dir)
}

pub struct Storage {
    dir: PathBuf,
    pub history: Vec<HistoryEntry>,
    pub bookmarks: Vec<Bookmark>,
    permissions: Arc<Mutex<PermissionMap>>,
    persist_permissions: bool,
    writer_tx: Option<Sender<(PathBuf, Value)>>,
    writer_handle: Option<JoinHandle<()>>,
}

impl Storage {
    pub fn load(incognito: bool) -> Self {
        let dir = app_data_dir();
        let _ = fs::create_dir_all(&dir);

        let history = load_history(&dir.join("history.json"));
        let bookmarks = load_bookmarks(&dir.join("bookmarks.json"));
        // Incognito windows never read or write remembered permissions.
        let stored_permissions = if incognito {
            PermissionMap::new()
        } else {
            load_permissions(&dir.join("permissions.json"))
        };

        let (tx, rx) = mpsc::channel::<(PathBuf, Value)>();
        let writer_handle = thread::Builder::new()
            .name("gbrowse-storage".to_string())
            .spawn(move || {
                while let Ok((path, value)) = rx.recv() {
                    let _ = write_json(&path, &value);
                }
            })
            .ok();

        Self {
            dir,
            history,
            bookmarks,
            permissions: Arc::new(Mutex::new(stored_permissions)),
            persist_permissions: !incognito,
            writer_tx: Some(tx),
            writer_handle,
        }
    }

    pub fn permission_handle(&self) -> Arc<Mutex<PermissionMap>> {
        Arc::clone(&self.permissions)
    }

    #[cfg(test)]
    pub fn permission_decision(&self, origin: &str, kind: &str) -> Option<PermissionDecision> {
        self.permissions
            .lock()
            .ok()
            .and_then(|map| crate::permissions::lookup_decision(&map, origin, kind))
    }

    pub fn set_permission(
        &self,
        origin: &str,
        kind: &str,
        decision: PermissionDecision,
        persist: bool,
    ) {
        if origin.is_empty() || kind.is_empty() {
            return;
        }
        let mut payload = None;
        if let Ok(mut map) = self.permissions.lock() {
            map.entry(origin.to_string())
                .or_default()
                .insert(kind.to_string(), decision.as_str().to_string());
            if persist && self.persist_permissions {
                payload = Some(permissions_to_json(&map));
            }
        }
        if let Some(payload) = payload {
            self.write_async("permissions.json", payload);
        }
    }

    pub fn has_permission(&self, origin: &str, kind: &str) -> bool {
        self.permissions
            .lock()
            .ok()
            .and_then(|map| map.get(origin)?.get(kind).cloned())
            .is_some()
    }

    /// Removes every remembered permission for one exact origin so the site
    /// asks again next time. Persists once when anything changed.
    pub fn remove_origin_permissions(&self, origin: &str, persist: bool) -> bool {
        if origin.is_empty() {
            return false;
        }
        let mut changed = false;
        let mut payload = None;
        if let Ok(mut map) = self.permissions.lock()
            && map.remove(origin).is_some()
        {
            changed = true;
            if persist && self.persist_permissions {
                payload = Some(permissions_to_json(&map));
            }
        }
        if let Some(payload) = payload {
            self.write_async("permissions.json", payload);
        }
        changed
    }

    /// Remembered permissions for exactly one origin, sorted by display label.
    pub fn origin_permissions_json(&self, origin: &str) -> Value {
        let mut rows: Vec<(String, String, String)> = Vec::new();
        if let Ok(map) = self.permissions.lock()
            && let Some(kinds) = map.get(origin)
        {
            for (kind, decision) in kinds {
                let info = info_for_kind(kind);
                rows.push((info.label.to_string(), kind.clone(), decision.clone()));
            }
        }
        rows.sort_by(|a, b| {
            a.0.to_ascii_lowercase()
                .cmp(&b.0.to_ascii_lowercase())
                .then_with(|| a.1.cmp(&b.1))
        });
        Value::Array(
            rows.into_iter()
                .map(|(label, kind, decision)| {
                    json!({
                        "kind": kind,
                        "label": label,
                        "decision": decision,
                    })
                })
                .collect(),
        )
    }

    pub fn remove_permission(&self, origin: &str, kind: &str, persist: bool) -> bool {
        let mut changed = false;
        let mut payload = None;
        if let Ok(mut map) = self.permissions.lock() {
            if let Some(kinds) = map.get_mut(origin)
                && kinds.remove(kind).is_some()
            {
                changed = true;
                if kinds.is_empty() {
                    map.remove(origin);
                }
            }
            if changed && persist && self.persist_permissions {
                payload = Some(permissions_to_json(&map));
            }
        }
        if let Some(payload) = payload {
            self.write_async("permissions.json", payload);
        }
        changed
    }

    pub fn clear_permissions(&self, persist: bool) -> bool {
        let mut changed = false;
        let mut payload = None;
        if let Ok(mut map) = self.permissions.lock()
            && !map.is_empty()
        {
            map.clear();
            changed = true;
            if persist && self.persist_permissions {
                payload = Some(permissions_to_json(&map));
            }
        }
        if let Some(payload) = payload {
            self.write_async("permissions.json", payload);
        }
        changed
    }

    pub fn permissions_json(&self) -> Value {
        let entries = if let Ok(map) = self.permissions.lock() {
            let mut out = Vec::new();
            for (origin, kinds) in map.iter() {
                let host = host_from_origin(origin);
                for (kind, decision) in kinds {
                    let info = info_for_kind(kind);
                    out.push(json!({
                        "origin": origin,
                        "host": host,
                        "kind": kind,
                        "label": info.label,
                        "decision": decision,
                    }));
                }
            }
            out
        } else {
            Vec::new()
        };
        Value::Array(entries)
    }

    fn write_async(&self, filename: &str, value: Value) {
        let path = self.dir.join(filename);
        if let Some(tx) = &self.writer_tx {
            let _ = tx.send((path, value));
        } else {
            let _ = write_json(&path, &value);
        }
    }

    pub fn load_session(&self) -> SessionData {
        let path = self.dir.join("session.json");
        let Ok(raw) = fs::read_to_string(path) else {
            return default_session();
        };
        let Ok(val) = serde_json::from_str::<Value>(&raw) else {
            return default_session();
        };

        let mut tabs = Vec::new();
        if let Some(arr) = val.get("tabs").and_then(Value::as_array) {
            for item in arr {
                let Some(url) = item.get("url").and_then(Value::as_str) else {
                    continue;
                };
                if url.trim().is_empty() {
                    continue;
                }
                let title = item
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("New Tab")
                    .to_string();
                tabs.push(SavedTab {
                    url: url.to_string(),
                    title,
                });
            }
        }

        if tabs.is_empty() {
            return default_session();
        }

        let active_index = val
            .get("active_index")
            .and_then(Value::as_u64)
            .map(|i| (i as usize).min(tabs.len().saturating_sub(1)))
            .unwrap_or(0);

        SessionData { tabs, active_index }
    }

    pub fn save_session(&self, tabs: &[SavedTab], active_index: usize) {
        let arr: Vec<Value> = tabs
            .iter()
            .map(|t| json!({ "url": t.url, "title": t.title }))
            .collect();
        let payload = json!({
            "active_index": active_index,
            "tabs": arr,
        });
        self.write_async("session.json", payload);
    }

    pub fn record_visit(&mut self, url: &str, title: &str) {
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return;
        }
        let ts = now_secs();
        let clean_title = if title.trim().is_empty() {
            url
        } else {
            title.trim()
        };

        if let Some(entry) = self.history.iter_mut().find(|e| e.url == url) {
            entry.visits += 1;
            entry.last_visited = ts;
            if !title.trim().is_empty() {
                entry.title = clean_title.to_string();
            }
        } else {
            self.history.push(HistoryEntry {
                url: url.to_string(),
                title: clean_title.to_string(),
                visits: 1,
                last_visited: ts,
            });
        }

        self.history.sort_by_key(|e| Reverse(e.last_visited));
        self.history.truncate(MAX_HISTORY_ITEMS);
        self.save_history();
    }

    pub fn update_history_title(&mut self, url: &str, title: &str) {
        let trimmed = title.trim();
        if trimmed.is_empty() {
            return;
        }
        if let Some(entry) = self.history.iter_mut().find(|e| e.url == url)
            && entry.title != trimmed
        {
            entry.title = trimmed.to_string();
            self.save_history();
        }
    }

    pub fn clear_history(&mut self) {
        self.history.clear();
        self.save_history();
    }

    pub fn remove_history_entry(&mut self, url: &str) {
        if let Some(pos) = self.history.iter().position(|h| h.url == url) {
            self.history.remove(pos);
            self.save_history();
        }
    }

    pub fn remove_bookmark(&mut self, url: &str) {
        let before = self.bookmarks.len();
        self.bookmarks.retain(|b| b.url != url);
        if self.bookmarks.len() != before {
            self.save_bookmarks();
        }
    }

    pub fn history_json(&self) -> Value {
        let arr: Vec<Value> = self
            .history
            .iter()
            .map(|h| {
                json!({
                    "url": h.url,
                    "title": h.title,
                    "visits": h.visits,
                    "last_visited": h.last_visited,
                })
            })
            .collect();
        Value::Array(arr)
    }

    pub fn bookmarks_json(&self) -> Value {
        let arr: Vec<Value> = self
            .bookmarks
            .iter()
            .map(|b| {
                json!({
                    "url": b.url,
                    "title": b.title,
                    "created_at": b.created_at,
                })
            })
            .collect();
        Value::Array(arr)
    }

    pub fn is_bookmarked(&self, url: &str) -> bool {
        self.bookmarks.iter().any(|b| b.url == url)
    }

    pub fn toggle_bookmark(&mut self, url: &str, title: &str) -> bool {
        if url.trim().is_empty() {
            return false;
        }
        if let Some(pos) = self.bookmarks.iter().position(|b| b.url == url) {
            self.bookmarks.remove(pos);
            self.save_bookmarks();
            false
        } else {
            let clean_title = if title.trim().is_empty() {
                url.to_string()
            } else {
                title.trim().to_string()
            };
            self.bookmarks.push(Bookmark {
                url: url.to_string(),
                title: clean_title,
                created_at: now_secs(),
            });
            self.save_bookmarks();
            true
        }
    }

    pub fn suggest(&self, query: &str, limit: usize) -> Vec<Suggestion> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return Vec::new();
        }

        let mut results = Vec::new();
        let mut seen = Vec::new();

        for bm in &self.bookmarks {
            if bm.url.to_lowercase().contains(&q) || bm.title.to_lowercase().contains(&q) {
                seen.push(bm.url.clone());
                results.push(Suggestion {
                    url: bm.url.clone(),
                    title: bm.title.clone(),
                    kind: "bookmark",
                });
                if results.len() >= limit {
                    return results;
                }
            }
        }

        for entry in &self.history {
            if seen.iter().any(|u| u == &entry.url) {
                continue;
            }
            if entry.url.to_lowercase().contains(&q) || entry.title.to_lowercase().contains(&q) {
                results.push(Suggestion {
                    url: entry.url.clone(),
                    title: entry.title.clone(),
                    kind: "history",
                });
                if results.len() >= limit {
                    return results;
                }
            }
        }

        results
    }

    fn save_history(&self) {
        let arr: Vec<Value> = self
            .history
            .iter()
            .map(|h| {
                json!({
                    "url": h.url,
                    "title": h.title,
                    "visits": h.visits,
                    "last_visited": h.last_visited,
                })
            })
            .collect();
        self.write_async("history.json", Value::Array(arr));
    }

    fn save_bookmarks(&self) {
        let arr: Vec<Value> = self
            .bookmarks
            .iter()
            .map(|b| {
                json!({
                    "url": b.url,
                    "title": b.title,
                    "created_at": b.created_at,
                })
            })
            .collect();
        self.write_async("bookmarks.json", Value::Array(arr));
    }
}

impl Drop for Storage {
    fn drop(&mut self) {
        drop(self.writer_tx.take());
        if let Some(handle) = self.writer_handle.take() {
            let _ = handle.join();
        }
    }
}

fn default_session() -> SessionData {
    SessionData {
        tabs: vec![SavedTab {
            url: HOME_SENTINEL.to_string(),
            title: "G-browse".to_string(),
        }],
        active_index: 0,
    }
}

fn load_history(path: &PathBuf) -> Vec<HistoryEntry> {
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(&raw) else {
        return Vec::new();
    };
    arr.into_iter()
        .filter_map(|item| {
            let url = item.get("url")?.as_str()?.to_string();
            let title = item
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or(&url)
                .to_string();
            let visits = item.get("visits").and_then(Value::as_u64).unwrap_or(1);
            let last_visited = item
                .get("last_visited")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            Some(HistoryEntry {
                url,
                title,
                visits,
                last_visited,
            })
        })
        .collect()
}

fn load_bookmarks(path: &PathBuf) -> Vec<Bookmark> {
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(&raw) else {
        return Vec::new();
    };
    arr.into_iter()
        .filter_map(|item| {
            let url = item.get("url")?.as_str()?.to_string();
            let title = item
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or(&url)
                .to_string();
            let created_at = item.get("created_at").and_then(Value::as_u64).unwrap_or(0);
            Some(Bookmark {
                url,
                title,
                created_at,
            })
        })
        .collect()
}

fn write_json(path: &PathBuf, value: &Value) -> std::io::Result<()> {
    let data = serde_json::to_string_pretty(value)?;
    // Write to a sibling temp file, then rename over the target so a crash
    // mid-write can never leave a truncated/corrupt JSON behind.
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, data)?;
    fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn storage_with(history: Vec<HistoryEntry>, bookmarks: Vec<Bookmark>) -> Storage {
        let dir = std::env::temp_dir().join("g-browse-tests");
        let _ = fs::create_dir_all(&dir);
        Storage {
            dir,
            history,
            bookmarks,
            permissions: Arc::new(Mutex::new(PermissionMap::new())),
            persist_permissions: false,
            writer_tx: None,
            writer_handle: None,
        }
    }

    fn entry(url: &str, title: &str, visits: u64, last: u64) -> HistoryEntry {
        HistoryEntry {
            url: url.to_string(),
            title: title.to_string(),
            visits,
            last_visited: last,
        }
    }

    fn bookmark(url: &str, title: &str) -> Bookmark {
        Bookmark {
            url: url.to_string(),
            title: title.to_string(),
            created_at: 1,
        }
    }

    #[test]
    fn suggest_prefers_bookmarks_and_dedupes() {
        let s = storage_with(
            vec![entry("https://rust-lang.org/", "Rust", 1, 10)],
            vec![bookmark("https://rust-lang.org/learn", "Learn Rust")],
        );
        let out = s.suggest("rust", 6);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].kind, "bookmark");
        assert_eq!(out[0].url, "https://rust-lang.org/learn");
        assert_eq!(out[1].kind, "history");
    }

    #[test]
    fn suggest_is_case_insensitive_and_limited() {
        let s = storage_with(
            vec![
                entry("https://a.example/x", "Alpha", 1, 1),
                entry("https://b.example/y", "Beta", 1, 2),
            ],
            vec![],
        );
        let out = s.suggest("EXAMPLE", 1);
        assert_eq!(out.len(), 1);
    }

    #[test]
    fn internal_urls_require_local_file_scheme() {
        // A remote URL ending with the settings/home path must NOT be
        // treated as an internal page.
        let file_url = "file:///C:/Users/test/AppData/Local/g-browse/settings.html";
        assert!(is_settings_url(file_url, file_url));
        assert!(is_settings_url(SETTINGS_SENTINEL, file_url));
        assert!(!is_settings_url(
            "https://evil.com/g-browse/settings.html",
            file_url
        ));

        let home_url = "file:///C:/Users/test/AppData/Local/g-browse/home.html";
        assert!(is_home_url(home_url, home_url));
        assert!(is_home_url(HOME_SENTINEL, home_url));
        assert!(!is_home_url(
            "https://evil.com/g-browse/home.html",
            home_url
        ));
    }

    #[test]
    fn record_visit_ignores_non_http_urls() {
        let mut s = storage_with(vec![], vec![]);
        s.record_visit("file:///C:/x.html", "local");
        s.record_visit("g-browse://home", "home");
        assert!(s.history.is_empty());
    }

    #[test]
    fn record_visit_caps_history_at_limit() {
        let mut s = storage_with(vec![], vec![]);
        for i in 0..(MAX_HISTORY_ITEMS + 2) {
            s.record_visit(&format!("https://example.com/{i}"), "t");
        }
        assert_eq!(s.history.len(), MAX_HISTORY_ITEMS);
    }

    #[test]
    fn permissions_remember_remove_and_clear_in_memory() {
        let s = storage_with(vec![], vec![]);
        assert_eq!(
            s.permission_decision("https://example.com", "notifications"),
            None
        );
        s.set_permission(
            "https://example.com",
            "notifications",
            PermissionDecision::Allow,
            true,
        );
        s.set_permission(
            "https://example.com",
            "camera",
            PermissionDecision::Block,
            true,
        );
        assert_eq!(
            s.permission_decision("https://example.com", "notifications"),
            Some(PermissionDecision::Allow)
        );
        assert_eq!(
            s.permission_decision("https://example.com", "camera"),
            Some(PermissionDecision::Block)
        );
        let json = s.permissions_json();
        assert_eq!(json.as_array().map(|a| a.len()), Some(2));
        assert!(s.remove_permission("https://example.com", "camera", true));
        assert!(!s.remove_permission("https://example.com", "camera", true));
        assert_eq!(s.permission_decision("https://example.com", "camera"), None);
        assert!(s.clear_permissions(true));
        assert_eq!(s.permissions_json().as_array().map(|a| a.len()), Some(0));
        // persist_permissions=false must never touch disk even if asked to.
        let dir = std::env::temp_dir().join("g-browse-storage-incognito-test");
        let _ = fs::create_dir_all(&dir);
        let s2 = Storage {
            dir: dir.clone(),
            history: vec![],
            bookmarks: vec![],
            permissions: Arc::new(Mutex::new(PermissionMap::new())),
            persist_permissions: false,
            writer_tx: None,
            writer_handle: None,
        };
        s2.set_permission(
            "https://example.com",
            "microphone",
            PermissionDecision::Allow,
            true,
        );
        assert!(!dir.join("permissions.json").exists());
        assert_eq!(
            s2.permission_decision("https://example.com", "microphone"),
            Some(PermissionDecision::Allow)
        );
    }

    #[test]
    fn origin_permissions_are_sorted_scoped_and_resettable() {
        let s = storage_with(vec![], vec![]);
        s.set_permission(
            "https://example.com",
            "notifications",
            PermissionDecision::Allow,
            true,
        );
        s.set_permission(
            "https://example.com",
            "camera",
            PermissionDecision::Block,
            true,
        );
        s.set_permission(
            "https://example.com:8443",
            "camera",
            PermissionDecision::Allow,
            true,
        );
        let rows = s.origin_permissions_json("https://example.com");
        let rows = rows.as_array().unwrap();
        assert_eq!(rows.len(), 2);
        // Sorted by label: Camera before Notifications.
        assert_eq!(rows[0]["kind"], "camera");
        assert_eq!(rows[0]["label"], "Camera");
        assert_eq!(rows[0]["decision"], "block");
        assert_eq!(rows[1]["kind"], "notifications");
        assert_eq!(rows[1]["decision"], "allow");
        assert!(s.has_permission("https://example.com", "camera"));
        assert!(!s.has_permission("https://example.com", "microphone"));
        // Other origins (including other ports) are untouched by a reset.
        assert!(
            s.origin_permissions_json("https://example.com:8443")
                .as_array()
                .is_some_and(|a| a.len() == 1)
        );
        assert!(s.remove_origin_permissions("https://example.com", true));
        assert!(!s.remove_origin_permissions("https://example.com", true));
        assert_eq!(
            s.origin_permissions_json("https://example.com")
                .as_array()
                .map(|a| a.len()),
            Some(0)
        );
        assert_eq!(
            s.origin_permissions_json("https://example.com:8443")
                .as_array()
                .map(|a| a.len()),
            Some(1)
        );
        assert_eq!(s.permissions_json().as_array().map(|a| a.len()), Some(1));
    }
}
