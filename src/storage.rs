use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value, json};

use crate::appearance::{AppearanceMode, ColorTheme, ThemeState};
use crate::dns::{DnsMode, DnsSettings};
use crate::permissions::{
    PermissionDecision, PermissionMap, host_from_origin, info_for_kind, load_permissions,
    permissions_to_json,
};
use crate::privacy_shield::FingerprintMode;
use crate::search::{
    SearchEngine, custom_from_json, presets as search_presets, resolve as resolve_search,
    to_json as search_engine_json, validate_search_template, validate_suggest_template,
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
    path_to_file_url(&path)
}

pub fn path_to_file_url(path: &std::path::Path) -> String {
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedTab {
    pub url: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClosedTab {
    pub url: String,
    pub title: String,
    pub original_index: usize,
    pub closed_at: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadMode {
    Ask,
    Folder,
}

impl DownloadMode {
    pub fn as_str(self) -> &'static str {
        match self {
            DownloadMode::Ask => "ask",
            DownloadMode::Folder => "folder",
        }
    }

    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "ask" => Some(DownloadMode::Ask),
            "folder" => Some(DownloadMode::Folder),
            _ => None,
        }
    }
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
    /// Precomputed lowercase title for fast suggestion scoring.
    pub title_lower: String,
    /// Precomputed lowercase URL for fast suggestion scoring.
    pub url_lower: String,
}

impl HistoryEntry {
    fn new(url: String, title: String, visits: u64, last_visited: u64) -> Self {
        let title_lower = title.to_lowercase();
        let url_lower = url.to_lowercase();
        Self {
            url,
            title,
            visits,
            last_visited,
            title_lower,
            url_lower,
        }
    }

    fn refresh_search_fields(&mut self) {
        self.title_lower = self.title.to_lowercase();
        self.url_lower = self.url.to_lowercase();
    }
}

#[derive(Clone, Debug)]
pub struct Bookmark {
    pub url: String,
    pub title: String,
    pub created_at: u64,
    /// Precomputed lowercase title for fast suggestion scoring.
    pub title_lower: String,
    /// Precomputed lowercase URL for fast suggestion scoring.
    pub url_lower: String,
}

impl Bookmark {
    fn new(url: String, title: String, created_at: u64) -> Self {
        let title_lower = title.to_lowercase();
        let url_lower = url.to_lowercase();
        Self {
            url,
            title,
            created_at,
            title_lower,
            url_lower,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Suggestion {
    pub url: String,
    pub title: String,
    pub kind: &'static str, // "bookmark" or "history"
    pub visits: u64,
    pub last_visited: u64,
    pub bookmarked: bool,
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Lowercased, scheme/www/trailing-slash normalized URL text used for matching.
fn normalize_for_match(raw: &str) -> String {
    let mut s = raw.trim().to_lowercase();
    if let Some(rest) = s.strip_prefix("https://") {
        s = rest.to_string();
    } else if let Some(rest) = s.strip_prefix("http://") {
        s = rest.to_string();
    }
    if let Some(rest) = s.strip_prefix("www.") {
        s = rest.to_string();
    }
    while s.ends_with('/') {
        s.pop();
    }
    s
}

/// Lowercased host without scheme, userinfo, port, or leading `www.`.
fn url_host_for_match(raw_lower: &str) -> String {
    let rest = raw_lower
        .strip_prefix("https://")
        .or_else(|| raw_lower.strip_prefix("http://"))
        .unwrap_or(raw_lower);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let authority = authority.rsplit('@').next().unwrap_or(authority);
    let host = if let Some(rest) = authority.strip_prefix('[') {
        rest.split_once(']').map(|(h, _)| h).unwrap_or(authority)
    } else {
        authority.split(':').next().unwrap_or(authority)
    };
    host.strip_prefix("www.").unwrap_or(host).to_string()
}

fn has_word_prefix(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return false;
    }
    let mut at_word_start = true;
    for (idx, ch) in haystack.char_indices() {
        if at_word_start && haystack[idx..].starts_with(needle) {
            return true;
        }
        at_word_start = !ch.is_alphanumeric();
    }
    false
}

/// Fuzzy subsequence score (`gh` -> github, `ytb` -> youtube): all query
/// characters must appear in order; denser, earlier matches score higher.
fn fuzzy_subsequence_score(needle: &str, haystack: &str) -> f64 {
    let needle_chars: Vec<char> = needle.chars().collect();
    if needle_chars.len() < 2 {
        return 0.0;
    }
    let mut hay = haystack.chars().enumerate();
    let mut first: Option<usize> = None;
    let mut last = 0usize;
    for nch in &needle_chars {
        let mut found = false;
        for (idx, hch) in hay.by_ref() {
            if hch == *nch {
                if first.is_none() {
                    first = Some(idx);
                }
                last = idx;
                found = true;
                break;
            }
        }
        if !found {
            return 0.0;
        }
    }
    let start = first.unwrap_or(0);
    let span = last.saturating_sub(start) + 1;
    let density = needle_chars.len() as f64 / span as f64;
    let mut score = 24.0 + density * 18.0;
    if start == 0 {
        score += 10.0;
    }
    score
}

fn token_score(token: &str, title_lower: &str, url_norm: &str, host: &str, host_stem: &str) -> f64 {
    if token.is_empty() {
        return 0.0;
    }
    let mut best: f64 = 0.0;

    // Host/domain matches outrank path/title matches.
    if host == token || host_stem == token {
        best = best.max(200.0);
    } else if let Some(rest) = host.strip_prefix(token)
        && rest.starts_with('.')
    {
        best = best.max(175.0);
    }
    if url_norm.starts_with(token) {
        best = best.max(140.0);
    }
    if has_word_prefix(url_norm, token) {
        best = best.max(115.0);
    }
    if url_norm.contains(token) {
        best = best.max(80.0);
    }

    if title_lower == token {
        best = best.max(170.0);
    }
    if title_lower.starts_with(token) {
        best = best.max(150.0);
    }
    if has_word_prefix(title_lower, token) {
        best = best.max(125.0);
    }
    if title_lower.contains(token) {
        best = best.max(90.0);
    }

    if best < 90.0 {
        let fuzzy_title = fuzzy_subsequence_score(token, title_lower);
        let fuzzy_url = fuzzy_subsequence_score(token, url_norm);
        best = best.max(fuzzy_title).max(fuzzy_url * 0.9);
    }
    best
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
    search_suggestions: bool,
    vertical_tabs: bool,
    vertical_tabs_auto_collapse: bool,
    search_engine_id: String,
    custom_search_engine: Option<SearchEngine>,
    appearance_mode: AppearanceMode,
    color_theme: ColorTheme,
    fingerprint_mode: FingerprintMode,
    fingerprint_exceptions: HashSet<String>,
    dns_settings: DnsSettings,
    home_background: Option<String>,
    download_mode: DownloadMode,
    download_dir: Option<String>,
    preferences: Map<String, Value>,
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
        let preferences = fs::read_to_string(dir.join("preferences.json"))
            .ok()
            .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
            .and_then(|val| val.as_object().cloned())
            .unwrap_or_default();
        // Web search autocomplete is opt-in, off by default, and never enabled
        // in Incognito windows.
        let search_suggestions = if incognito {
            false
        } else {
            preferences
                .get("search_suggestions")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        };
        // Vertical tabs are an appearance preference and apply to every window,
        // including Incognito.
        let vertical_tabs = preferences
            .get("vertical_tabs")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let vertical_tabs_auto_collapse = preferences
            .get("vertical_tabs_auto_collapse")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let search_engine_id = preferences
            .get("search_engine")
            .and_then(Value::as_str)
            .map(str::to_string)
            .filter(|id| id == "custom" || search_presets().iter().any(|p| &p.id == id))
            .unwrap_or_else(|| "google".to_string());
        let custom_search_engine = preferences
            .get("custom_search_engine")
            .and_then(custom_from_json);
        let appearance_mode = preferences
            .get("appearance_mode")
            .and_then(Value::as_str)
            .and_then(AppearanceMode::from_str)
            .unwrap_or(AppearanceMode::System);
        let color_theme = preferences
            .get("color_theme")
            .and_then(Value::as_str)
            .and_then(ColorTheme::from_str)
            .unwrap_or(ColorTheme::Graphite);
        // Fingerprint protection defaults to Standard for all users.
        let fingerprint_mode = preferences
            .get("fingerprint_mode")
            .and_then(Value::as_str)
            .and_then(FingerprintMode::from_str)
            .unwrap_or(FingerprintMode::Standard);
        let fingerprint_exceptions: HashSet<String> = if incognito {
            HashSet::new()
        } else {
            preferences
                .get("fingerprint_exceptions")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default()
        };
        let dns_settings = crate::dns::settings_from_prefs(|key| preferences.get(key).cloned());
        let home_background = preferences
            .get("home_background")
            .and_then(Value::as_str)
            .map(str::to_string)
            .filter(|name| {
                !name.contains(['/', '\\', ':'])
                    && name.starts_with("home-background.")
                    && dir.join(name).is_file()
            });
        let download_mode = preferences
            .get("download_mode")
            .and_then(Value::as_str)
            .and_then(DownloadMode::from_str)
            .unwrap_or(DownloadMode::Ask);
        let download_dir = preferences
            .get("download_dir")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|p| !p.is_empty() && std::path::Path::new(p).is_absolute())
            .map(str::to_string);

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
            search_suggestions,
            vertical_tabs,
            vertical_tabs_auto_collapse,
            search_engine_id,
            custom_search_engine,
            appearance_mode,
            color_theme,
            fingerprint_mode,
            fingerprint_exceptions,
            dns_settings,
            home_background,
            download_mode,
            download_dir,
            preferences,
            writer_tx: Some(tx),
            writer_handle,
        }
    }

    pub fn search_suggestions_enabled(&self) -> bool {
        self.search_suggestions
    }

    pub fn vertical_tabs_enabled(&self) -> bool {
        self.vertical_tabs
    }

    pub fn vertical_tabs_auto_collapse(&self) -> bool {
        self.vertical_tabs_auto_collapse
    }

    pub fn search_engine(&self) -> SearchEngine {
        resolve_search(&self.search_engine_id, self.custom_search_engine.as_ref())
    }

    pub fn search_settings_json(&self) -> Value {
        let presets: Vec<Value> = search_presets().iter().map(search_engine_json).collect();
        json!({
            "engine": search_engine_json(&self.search_engine()),
            "presets": presets,
            "custom": self.custom_search_engine.as_ref().map(search_engine_json),
        })
    }

    /// Validates and saves the selected search engine. Custom engine details
    /// are optional unless `id == "custom"`.
    pub fn set_search_engine(
        &mut self,
        id: &str,
        custom: Option<(String, String, String)>,
    ) -> Result<(), String> {
        let custom_engine = if id == "custom" {
            let (name, search_url, suggest_url) =
                custom.ok_or_else(|| "Custom engine details are required".to_string())?;
            let name = name.trim().to_string();
            let search_url = search_url.trim().to_string();
            let suggest_url = suggest_url.trim().to_string();
            if name.is_empty() || name.len() > 40 {
                return Err("Engine name is required (max 40 characters)".into());
            }
            validate_search_template(&search_url)?;
            validate_suggest_template(&suggest_url)?;
            Some(SearchEngine {
                id: "custom".into(),
                name,
                search_url,
                suggest_url: (!suggest_url.is_empty()).then_some(suggest_url),
                custom: true,
            })
        } else {
            if !search_presets().iter().any(|p| p.id == id) {
                return Err("Unknown search engine".into());
            }
            self.custom_search_engine.clone()
        };
        self.search_engine_id = id.to_string();
        self.custom_search_engine = custom_engine;
        self.preferences
            .insert("search_engine".to_string(), json!(id));
        if let Some(engine) = &self.custom_search_engine
            && let Ok(encoded) = serde_json::to_value(search_engine_json(engine))
        {
            self.preferences
                .insert("custom_search_engine".to_string(), encoded);
        }
        self.persist_preferences();
        Ok(())
    }

    pub fn theme_state(&self) -> ThemeState {
        ThemeState {
            mode: self.appearance_mode,
            skin: self.color_theme,
        }
    }

    pub fn appearance_mode(&self) -> AppearanceMode {
        self.appearance_mode
    }

    pub fn set_appearance_mode(&mut self, mode: AppearanceMode) {
        self.appearance_mode = mode;
        self.preferences
            .insert("appearance_mode".to_string(), json!(mode.as_str()));
        self.persist_preferences();
    }

    pub fn set_color_theme(&mut self, skin: ColorTheme) {
        self.color_theme = skin;
        self.preferences
            .insert("color_theme".to_string(), json!(skin.id()));
        self.persist_preferences();
    }

    pub fn fingerprint_mode(&self) -> FingerprintMode {
        self.fingerprint_mode
    }

    pub fn fingerprint_exceptions(&self) -> Vec<String> {
        let mut list: Vec<String> = self.fingerprint_exceptions.iter().cloned().collect();
        list.sort();
        list
    }

    pub fn set_fingerprint_mode(&mut self, mode: FingerprintMode) {
        self.fingerprint_mode = mode;
        self.preferences
            .insert("fingerprint_mode".to_string(), json!(mode.as_str()));
        self.persist_preferences();
    }

    /// `allow` true means fingerprint protection is allowed for this origin;
    /// false adds a per-site exception that disables protections there.
    /// Incognito exceptions stay in memory and never rewrite preferences.
    pub fn set_fingerprint_allowed(&mut self, origin: &str, allow: bool) {
        if origin.is_empty() {
            return;
        }
        let changed = if allow {
            self.fingerprint_exceptions.remove(origin)
        } else {
            self.fingerprint_exceptions.insert(origin.to_string())
        };
        if !changed {
            return;
        }
        if self.persist_permissions {
            let list: Vec<String> = self.fingerprint_exceptions.iter().cloned().collect();
            self.preferences
                .insert("fingerprint_exceptions".to_string(), json!(list));
            self.persist_preferences();
        }
    }

    pub fn fingerprint_allowed_for(&self, origin: &str) -> bool {
        !self.fingerprint_exceptions.contains(origin)
    }

    #[cfg(test)]
    pub fn home_background_filename(&self) -> Option<&str> {
        self.home_background.as_deref()
    }

    pub fn home_background_url(&self) -> Option<String> {
        let name = self.home_background.as_deref()?;
        let path = self.dir.join(name);
        path.is_file().then(|| path_to_file_url(&path))
    }

    /// Data URL used for the Settings thumbnail (the Settings page is hosted
    /// via NavigateToString/about:blank and cannot load local file:// images).
    pub fn home_background_preview_data_url(&self) -> Option<String> {
        use base64::Engine as _;
        let name = self.home_background.as_deref()?;
        let path = self.dir.join(name);
        let bytes = fs::read(&path).ok()?;
        if bytes.len() > 2_500_000 {
            return None;
        }
        let mime = match path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .as_deref()
        {
            Some("png") => "image/png",
            Some("jpg" | "jpeg") => "image/jpeg",
            Some("webp") => "image/webp",
            Some("gif") => "image/gif",
            Some("bmp") => "image/bmp",
            _ => "application/octet-stream",
        };
        Some(format!(
            "data:{mime};base64,{}",
            base64::engine::general_purpose::STANDARD.encode(bytes)
        ))
    }

    /// Copies a user-selected image into app data as the home page background.
    pub fn set_home_background_from_path(
        &mut self,
        source: &std::path::Path,
    ) -> Result<(), String> {
        let ext = source
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        if !matches!(
            ext.as_str(),
            "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp"
        ) {
            return Err("Choose a PNG, JPG, WebP, GIF, or BMP image".into());
        }
        let bytes =
            fs::read(source).map_err(|_| "Could not read the selected image".to_string())?;
        if bytes.is_empty() || bytes.len() > 30 * 1024 * 1024 {
            return Err("Image is empty or larger than 30 MB".into());
        }
        let dest_name = format!("home-background.{ext}");
        let dest = self.dir.join(&dest_name);
        let tmp = self.dir.join(format!("{dest_name}.tmp"));
        fs::write(&tmp, &bytes).map_err(|_| "Could not save the background image".to_string())?;
        fs::rename(&tmp, &dest).map_err(|_| "Could not save the background image".to_string())?;
        // Remove stale copies with other extensions.
        for other in ["png", "jpg", "jpeg", "webp", "gif", "bmp"] {
            let candidate = self.dir.join(format!("home-background.{other}"));
            if candidate != dest {
                let _ = fs::remove_file(candidate);
            }
        }
        self.home_background = Some(dest_name.clone());
        self.preferences
            .insert("home_background".to_string(), json!(dest_name));
        self.persist_preferences();
        Ok(())
    }

    pub fn clear_home_background(&mut self) {
        if let Some(name) = self.home_background.take() {
            let _ = fs::remove_file(self.dir.join(name));
        }
        self.preferences.remove("home_background");
        self.persist_preferences();
    }

    pub fn download_mode(&self) -> DownloadMode {
        self.download_mode
    }

    pub fn download_folder(&self) -> PathBuf {
        self.download_dir
            .as_deref()
            .map(PathBuf::from)
            .unwrap_or_else(downloads_dir)
    }

    pub fn download_folder_custom(&self) -> bool {
        self.download_dir.is_some()
    }

    pub fn downloads_settings_json(&self) -> Value {
        json!({
            "mode": self.download_mode.as_str(),
            "folder": self.download_folder().to_string_lossy(),
            "custom": self.download_folder_custom(),
            "system_default": downloads_dir().to_string_lossy(),
        })
    }

    pub fn set_download_mode(&mut self, mode: DownloadMode) {
        self.download_mode = mode;
        self.preferences
            .insert("download_mode".to_string(), json!(mode.as_str()));
        self.persist_preferences();
    }

    pub fn set_download_folder(&mut self, folder: Option<PathBuf>) {
        self.download_dir = folder
            .map(|p| p.to_string_lossy().to_string())
            .filter(|p| !p.trim().is_empty());
        match &self.download_dir {
            Some(path) => {
                self.preferences
                    .insert("download_dir".to_string(), json!(path));
            }
            None => {
                self.preferences.remove("download_dir");
            }
        }
        self.persist_preferences();
    }

    pub fn dns_settings(&self) -> &DnsSettings {
        &self.dns_settings
    }

    pub fn set_dns_settings(
        &mut self,
        mode: DnsMode,
        provider: &str,
        custom_url: &str,
        fallback: bool,
    ) -> Result<(), String> {
        let custom_url = custom_url.trim().to_string();
        if provider == "custom" {
            crate::dns::normalize_template(&custom_url)?;
        } else if !crate::dns::PROVIDERS.iter().any(|p| p.id == provider) {
            return Err("Unknown DNS provider".into());
        }
        self.dns_settings = DnsSettings {
            mode,
            provider: provider.to_string(),
            custom_url,
            fallback,
        };
        self.preferences
            .insert("dns_mode".to_string(), json!(mode.as_str()));
        self.preferences
            .insert("dns_provider".to_string(), json!(provider));
        self.preferences.insert(
            "dns_custom_url".to_string(),
            json!(self.dns_settings.custom_url),
        );
        self.preferences
            .insert("dns_fallback".to_string(), json!(fallback));
        self.persist_preferences();
        Ok(())
    }

    /// Clears history entries visited at or after `cutoff_secs` (pass 0 for
    /// all time). Returns the number of removed entries.
    pub fn clear_history_since(&mut self, cutoff_secs: u64) -> usize {
        let before = self.history.len();
        self.history.retain(|h| h.last_visited < cutoff_secs);
        let removed = before - self.history.len();
        if removed > 0 {
            self.save_history();
        }
        removed
    }

    pub fn recently_closed(&self) -> Vec<ClosedTab> {
        let path = self.dir.join("recently_closed.json");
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
                    .unwrap_or("New Tab")
                    .to_string();
                let original_index = item
                    .get("original_index")
                    .and_then(Value::as_u64)
                    .unwrap_or(0) as usize;
                let closed_at = item.get("closed_at").and_then(Value::as_u64).unwrap_or(0);
                Some(ClosedTab {
                    url,
                    title,
                    original_index,
                    closed_at,
                })
            })
            .take(12)
            .collect()
    }

    pub fn save_recently_closed(&self, tabs: &[ClosedTab]) {
        if !self.persist_permissions {
            return;
        }
        let arr: Vec<Value> = tabs
            .iter()
            .take(12)
            .map(|t| {
                json!({
                    "url": t.url,
                    "title": t.title,
                    "original_index": t.original_index,
                    "closed_at": t.closed_at,
                })
            })
            .collect();
        self.write_async("recently_closed.json", Value::Array(arr));
    }

    pub fn clear_recently_closed(&self) {
        if self.persist_permissions {
            self.write_async("recently_closed.json", Value::Array(Vec::new()));
        }
    }

    fn persist_preferences(&self) {
        self.write_async("preferences.json", Value::Object(self.preferences.clone()));
    }

    /// Persists the opt-in web autocomplete preference. Incognito windows
    /// ignore the change and always keep it disabled.
    pub fn set_search_suggestions(&mut self, enabled: bool) {
        if !self.persist_permissions {
            self.search_suggestions = false;
            return;
        }
        self.search_suggestions = enabled;
        self.preferences
            .insert("search_suggestions".to_string(), json!(enabled));
        self.persist_preferences();
    }

    /// Appearance preference: applies to Incognito windows as well, and keeps
    /// every other preference key intact when writing.
    pub fn set_vertical_tabs(&mut self, enabled: bool) {
        self.vertical_tabs = enabled;
        self.preferences
            .insert("vertical_tabs".to_string(), json!(enabled));
        self.persist_preferences();
    }

    pub fn set_vertical_tabs_auto_collapse(&mut self, enabled: bool) {
        self.vertical_tabs_auto_collapse = enabled;
        self.preferences
            .insert("vertical_tabs_auto_collapse".to_string(), json!(enabled));
        self.persist_preferences();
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
                entry.refresh_search_fields();
            }
        } else {
            self.history.push(HistoryEntry::new(
                url.to_string(),
                clean_title.to_string(),
                1,
                ts,
            ));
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
            entry.refresh_search_fields();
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
            self.bookmarks
                .push(Bookmark::new(url.to_string(), clean_title, now_secs()));
            self.save_bookmarks();
            true
        }
    }

    /// Ranked local suggestions: bookmarks + history, merged by URL, scored by
    /// host/title/URL relevance, fuzzy fallback, visit count, recency, and
    /// bookmark status. Limits to `limit` best matches.
    pub fn suggest(&self, query: &str, limit: usize) -> Vec<Suggestion> {
        self.suggest_at(query, limit, now_secs())
    }

    fn suggest_at(&self, query: &str, limit: usize, now: u64) -> Vec<Suggestion> {
        if limit == 0 {
            return Vec::new();
        }
        let normalized_query = normalize_for_match(query);
        let tokens: Vec<String> = normalized_query
            .split_whitespace()
            .filter(|t| !t.is_empty())
            .map(str::to_string)
            .collect();
        if tokens.is_empty() {
            return Vec::new();
        }

        struct Candidate<'a> {
            url: &'a str,
            title: &'a str,
            title_lower: &'a str,
            url_lower: &'a str,
            kind: &'static str,
            visits: u64,
            last_visited: u64,
            bookmarked: bool,
        }

        let history_by_url: HashMap<&str, &HistoryEntry> =
            self.history.iter().map(|h| (h.url.as_str(), h)).collect();
        let mut seen_urls: HashSet<&str> = HashSet::new();
        let mut candidates: Vec<Candidate<'_>> = Vec::new();

        for bm in &self.bookmarks {
            if !seen_urls.insert(bm.url.as_str()) {
                continue;
            }
            let hist = history_by_url.get(bm.url.as_str()).copied();
            candidates.push(Candidate {
                url: bm.url.as_str(),
                title: bm.title.as_str(),
                title_lower: bm.title_lower.as_str(),
                url_lower: bm.url_lower.as_str(),
                kind: "bookmark",
                visits: hist.map_or(0, |h| h.visits),
                last_visited: hist.map_or(0, |h| h.last_visited),
                bookmarked: true,
            });
        }
        for entry in &self.history {
            if !seen_urls.insert(entry.url.as_str()) {
                continue;
            }
            candidates.push(Candidate {
                url: entry.url.as_str(),
                title: entry.title.as_str(),
                title_lower: entry.title_lower.as_str(),
                url_lower: entry.url_lower.as_str(),
                kind: "history",
                visits: entry.visits,
                last_visited: entry.last_visited,
                bookmarked: false,
            });
        }

        let mut scored: Vec<(f64, Suggestion)> = Vec::new();
        for cand in candidates {
            let url_norm = normalize_for_match(cand.url_lower);
            let host = url_host_for_match(cand.url_lower);
            let host_stem = host.split('.').next().unwrap_or(&host);

            let mut token_total = 0.0;
            let mut all_matched = true;
            for token in &tokens {
                let score = token_score(token, cand.title_lower, &url_norm, &host, host_stem);
                if score <= 0.0 {
                    all_matched = false;
                    break;
                }
                token_total += score;
            }
            if !all_matched {
                continue;
            }

            let mut relevance = token_total / tokens.len() as f64;
            if tokens.len() > 1 {
                relevance += 12.0;
            }
            if host == normalized_query || host_stem == normalized_query {
                relevance += 80.0;
            } else if url_norm.starts_with(&normalized_query) {
                relevance += 45.0;
            } else if cand.title_lower.starts_with(&normalized_query) {
                relevance += 35.0;
            } else if cand.title_lower.contains(&normalized_query) {
                relevance += 20.0;
            }

            let bookmark_boost = if cand.bookmarked { 45.0 } else { 0.0 };
            let visit_boost = (cand.visits as f64).ln_1p() * 8.0;
            let recency_boost = if cand.last_visited > 0 {
                let age_secs = now.saturating_sub(cand.last_visited) as f64;
                14.0 * (-age_secs / (3.0 * 86_400.0)).exp()
            } else {
                0.0
            };
            let total = relevance + bookmark_boost + visit_boost + recency_boost;
            scored.push((
                total,
                Suggestion {
                    url: cand.url.to_string(),
                    title: cand.title.to_string(),
                    kind: cand.kind,
                    visits: cand.visits,
                    last_visited: cand.last_visited,
                    bookmarked: cand.bookmarked,
                },
            ));
        }

        scored.sort_by(|a, b| {
            b.0.total_cmp(&a.0)
                .then_with(|| b.1.bookmarked.cmp(&a.1.bookmarked))
                .then_with(|| b.1.last_visited.cmp(&a.1.last_visited))
                .then_with(|| a.1.url.cmp(&b.1.url))
        });
        scored
            .into_iter()
            .take(limit)
            .map(|(_, suggestion)| suggestion)
            .collect()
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
            Some(HistoryEntry::new(url, title, visits, last_visited))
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
            Some(Bookmark::new(url, title, created_at))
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
            search_suggestions: false,
            vertical_tabs: false,
            vertical_tabs_auto_collapse: true,
            search_engine_id: "google".to_string(),
            custom_search_engine: None,
            appearance_mode: AppearanceMode::System,
            color_theme: ColorTheme::Graphite,
            fingerprint_mode: FingerprintMode::Standard,
            fingerprint_exceptions: HashSet::new(),
            dns_settings: DnsSettings::default(),
            home_background: None,
            download_mode: DownloadMode::Ask,
            download_dir: None,
            preferences: Map::new(),
            writer_tx: None,
            writer_handle: None,
        }
    }

    fn entry(url: &str, title: &str, visits: u64, last: u64) -> HistoryEntry {
        HistoryEntry::new(url.to_string(), title.to_string(), visits, last)
    }

    fn bookmark(url: &str, title: &str) -> Bookmark {
        Bookmark::new(url.to_string(), title.to_string(), 1)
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
    fn suggest_ranks_host_prefix_fuzzy_multiword_and_normalizes() {
        let now = 1_800_000_000u64;
        let s = storage_with(
            vec![
                entry("https://github.com/features", "GitHub Features", 1, now),
                entry("https://gitlab.com/", "GitLab", 1, now),
                entry("https://www.youtube.com/", "YouTube", 1, now),
                entry("https://example.com/rust-book", "The Rust Book", 1, now),
                entry("https://example.com/book-rust", "Book of Rust", 1, now),
            ],
            vec![],
        );
        // Exact host/domain match ranks highest.
        let out = s.suggest_at("github", 5, now);
        assert_eq!(out[0].url, "https://github.com/features");
        // Fuzzy subsequence fallback.
        let out = s.suggest_at("gh", 5, now);
        assert_eq!(out[0].url, "https://github.com/features");
        let out = s.suggest_at("ytb", 5, now);
        assert_eq!(out[0].url, "https://www.youtube.com/");
        // Multi-word queries match tokens in any order.
        let out = s.suggest_at("rust book", 5, now);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].title, "The Rust Book");
        // www / scheme / trailing slash normalization.
        let out = s.suggest_at("www.youtube.com/", 5, now);
        assert_eq!(out[0].url, "https://www.youtube.com/");
        let out = s.suggest_at("https://www.youtube.com/", 5, now);
        assert_eq!(out[0].url, "https://www.youtube.com/");
    }

    #[test]
    fn suggest_merges_bookmarks_and_uses_history_signals() {
        let now = 1_800_000_000u64;
        let s = storage_with(
            vec![
                entry("https://example.com/alpha/book", "Alpha", 1, now - 60),
                entry("https://example.com/alpha/hot", "Alpha", 12, now - 60),
                entry(
                    "https://example.com/alpha/old",
                    "Alpha",
                    1,
                    now - 30 * 86_400,
                ),
            ],
            vec![bookmark("https://example.com/alpha/book", "Alpha")],
        );
        let out = s.suggest_at("alpha", 5, now);
        assert_eq!(out.len(), 3, "duplicate bookmark+history URL is merged");
        let book = out
            .iter()
            .find(|x| x.url == "https://example.com/alpha/book")
            .unwrap();
        assert_eq!(book.kind, "bookmark");
        assert!(book.bookmarked);
        assert_eq!(book.visits, 1, "merged history stats are kept");
        // Higher visits + recency beat an old low-visit entry.
        let hot = out.iter().position(|x| x.url.ends_with("/hot")).unwrap();
        let old = out.iter().position(|x| x.url.ends_with("/old")).unwrap();
        assert!(hot < old, "recent + visited ranks above stale history");
        assert_eq!(out[hot].visits, 12);
    }

    #[test]
    fn web_suggestions_preference_persists_only_when_allowed() {
        let dir = std::env::temp_dir().join(format!("g-browse-prefs-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        let mut s = Storage {
            dir: dir.clone(),
            history: vec![],
            bookmarks: vec![],
            permissions: Arc::new(Mutex::new(PermissionMap::new())),
            persist_permissions: true,
            search_suggestions: false,
            vertical_tabs: false,
            vertical_tabs_auto_collapse: true,
            search_engine_id: "google".to_string(),
            custom_search_engine: None,
            appearance_mode: AppearanceMode::System,
            color_theme: ColorTheme::Graphite,
            fingerprint_mode: FingerprintMode::Standard,
            fingerprint_exceptions: HashSet::new(),
            dns_settings: DnsSettings::default(),
            home_background: None,
            download_mode: DownloadMode::Ask,
            download_dir: None,
            preferences: Map::new(),
            writer_tx: None,
            writer_handle: None,
        };
        assert!(!s.search_suggestions_enabled());
        s.set_search_suggestions(true);
        assert!(s.search_suggestions_enabled());
        let raw = fs::read_to_string(dir.join("preferences.json")).unwrap();
        assert!(raw.contains("\"search_suggestions\": true"));

        let mut incognito = Storage {
            dir: dir.clone(),
            history: vec![],
            bookmarks: vec![],
            permissions: Arc::new(Mutex::new(PermissionMap::new())),
            persist_permissions: false,
            search_suggestions: false,
            vertical_tabs: false,
            vertical_tabs_auto_collapse: true,
            search_engine_id: "google".to_string(),
            custom_search_engine: None,
            appearance_mode: AppearanceMode::System,
            color_theme: ColorTheme::Graphite,
            fingerprint_mode: FingerprintMode::Standard,
            fingerprint_exceptions: HashSet::new(),
            dns_settings: DnsSettings::default(),
            home_background: None,
            download_mode: DownloadMode::Ask,
            download_dir: None,
            preferences: Map::new(),
            writer_tx: None,
            writer_handle: None,
        };
        incognito.set_search_suggestions(true);
        assert!(!incognito.search_suggestions_enabled());
        let raw_after = fs::read_to_string(dir.join("preferences.json")).unwrap();
        assert_eq!(raw, raw_after, "incognito never rewrites preferences");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn vertical_tabs_preferences_persist_and_apply_in_incognito() {
        let dir =
            std::env::temp_dir().join(format!("g-browse-vtabs-prefs-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        let mut preferences = Map::new();
        preferences.insert("search_suggestions".to_string(), json!(true));
        let mut s = Storage {
            dir: dir.clone(),
            history: vec![],
            bookmarks: vec![],
            permissions: Arc::new(Mutex::new(PermissionMap::new())),
            persist_permissions: false,
            search_suggestions: false,
            vertical_tabs: false,
            vertical_tabs_auto_collapse: true,
            search_engine_id: "google".to_string(),
            custom_search_engine: None,
            appearance_mode: AppearanceMode::System,
            color_theme: ColorTheme::Graphite,
            fingerprint_mode: FingerprintMode::Standard,
            fingerprint_exceptions: HashSet::new(),
            dns_settings: DnsSettings::default(),
            home_background: None,
            download_mode: DownloadMode::Ask,
            download_dir: None,
            preferences,
            writer_tx: None,
            writer_handle: None,
        };
        assert!(!s.vertical_tabs_enabled());
        assert!(s.vertical_tabs_auto_collapse());
        s.set_vertical_tabs(true);
        s.set_vertical_tabs_auto_collapse(false);
        assert!(s.vertical_tabs_enabled());
        assert!(!s.vertical_tabs_auto_collapse());
        let raw = fs::read_to_string(dir.join("preferences.json")).unwrap();
        let val: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(val["vertical_tabs"], json!(true));
        assert_eq!(val["vertical_tabs_auto_collapse"], json!(false));
        assert_eq!(
            val["search_suggestions"],
            json!(true),
            "appearance toggle preserves unrelated preferences"
        );
        let _ = fs::remove_dir_all(&dir);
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
            search_suggestions: false,
            vertical_tabs: false,
            vertical_tabs_auto_collapse: true,
            search_engine_id: "google".to_string(),
            custom_search_engine: None,
            appearance_mode: AppearanceMode::System,
            color_theme: ColorTheme::Graphite,
            fingerprint_mode: FingerprintMode::Standard,
            fingerprint_exceptions: HashSet::new(),
            dns_settings: DnsSettings::default(),
            home_background: None,
            download_mode: DownloadMode::Ask,
            download_dir: None,
            preferences: Map::new(),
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
    fn clear_history_since_respects_cutoff_and_all_time() {
        let mut s = storage_with(
            vec![
                entry("https://old.test/", "Old", 1, 100),
                entry("https://new.test/", "New", 1, 1000),
            ],
            vec![],
        );
        assert_eq!(s.clear_history_since(500), 1);
        assert_eq!(s.history.len(), 1);
        assert_eq!(s.history[0].url, "https://old.test/");
        assert_eq!(s.clear_history_since(0), 1);
        assert!(s.history.is_empty());
    }

    #[test]
    fn search_engine_preferences_validate_and_persist() {
        let dir = std::env::temp_dir().join(format!("g-browse-search-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        let mut s = Storage {
            dir: dir.clone(),
            history: vec![],
            bookmarks: vec![],
            permissions: Arc::new(Mutex::new(PermissionMap::new())),
            persist_permissions: true,
            search_suggestions: false,
            vertical_tabs: false,
            vertical_tabs_auto_collapse: true,
            search_engine_id: "google".into(),
            custom_search_engine: None,
            appearance_mode: AppearanceMode::System,
            color_theme: ColorTheme::Graphite,
            fingerprint_mode: FingerprintMode::Standard,
            fingerprint_exceptions: HashSet::new(),
            dns_settings: DnsSettings::default(),
            home_background: None,
            download_mode: DownloadMode::Ask,
            download_dir: None,
            preferences: Map::new(),
            writer_tx: None,
            writer_handle: None,
        };
        assert_eq!(s.search_engine().id, "google");
        assert_eq!(s.set_search_engine("duckduckgo", None), Ok(()));
        assert_eq!(s.search_engine().name, "DuckDuckGo");
        assert!(s.set_search_engine("custom", None).is_err());
        assert!(
            s.set_search_engine(
                "custom",
                Some((
                    "Local".into(),
                    "http://example.com/search?q=%s".into(),
                    String::new()
                ))
            )
            .is_err(),
            "insecure non-localhost custom search fails"
        );
        assert_eq!(
            s.set_search_engine(
                "custom",
                Some((
                    "Local".into(),
                    "https://example.com/search?q=%s".into(),
                    "https://example.com/suggest?q=%s".into()
                ))
            ),
            Ok(())
        );
        assert!(s.search_engine().suggest_url.is_some());
        let raw: Value =
            serde_json::from_str(&fs::read_to_string(dir.join("preferences.json")).unwrap())
                .unwrap();
        assert_eq!(raw["search_engine"], "custom");
        assert_eq!(raw["custom_search_engine"]["name"], "Local");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn appearance_fingerprint_and_dns_preferences_persist_live() {
        let dir = std::env::temp_dir().join(format!(
            "g-browse-privacy-prefs-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        let mut s = Storage {
            dir: dir.clone(),
            history: vec![],
            bookmarks: vec![],
            permissions: Arc::new(Mutex::new(PermissionMap::new())),
            persist_permissions: true,
            search_suggestions: false,
            vertical_tabs: false,
            vertical_tabs_auto_collapse: true,
            search_engine_id: "google".into(),
            custom_search_engine: None,
            appearance_mode: AppearanceMode::System,
            color_theme: ColorTheme::Graphite,
            fingerprint_mode: FingerprintMode::Standard,
            fingerprint_exceptions: HashSet::new(),
            dns_settings: DnsSettings::default(),
            home_background: None,
            download_mode: DownloadMode::Ask,
            download_dir: None,
            preferences: Map::new(),
            writer_tx: None,
            writer_handle: None,
        };
        // Default fingerprint mode is Standard even for existing users with no pref.
        assert_eq!(s.fingerprint_mode(), FingerprintMode::Standard);
        s.set_appearance_mode(AppearanceMode::Dark);
        s.set_color_theme(ColorTheme::Emerald);
        s.set_fingerprint_mode(FingerprintMode::Strict);
        s.set_fingerprint_allowed("https://allowed.test", false);
        assert!(!s.fingerprint_allowed_for("https://allowed.test"));
        s.set_fingerprint_allowed("https://allowed.test", true);
        assert!(s.fingerprint_allowed_for("https://allowed.test"));
        assert!(
            s.set_dns_settings(DnsMode::Secure, "custom", "http://bad.test/q", false)
                .is_err()
        );
        assert!(
            s.set_dns_settings(
                DnsMode::Secure,
                "custom",
                "https://dns.example/dns-query",
                true
            )
            .is_ok()
        );
        assert!(s.dns_settings().browser_args().contains("automatic"));
        let raw: Value =
            serde_json::from_str(&fs::read_to_string(dir.join("preferences.json")).unwrap())
                .unwrap();
        assert_eq!(raw["appearance_mode"], "dark");
        assert_eq!(raw["color_theme"], "emerald");
        assert_eq!(raw["fingerprint_mode"], "strict");
        assert_eq!(raw["dns_mode"], "secure");
        assert_eq!(raw["dns_fallback"], true);
        assert_eq!(raw["dns_custom_url"], "https://dns.example/dns-query");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn home_background_copies_and_clears_image() {
        let dir = std::env::temp_dir().join(format!("g-browse-homebg-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        let src = dir.join("pick.png");
        fs::write(&src, [137u8, 80, 78, 71]).unwrap();
        let mut s = Storage {
            dir: dir.clone(),
            history: vec![],
            bookmarks: vec![],
            permissions: Arc::new(Mutex::new(PermissionMap::new())),
            persist_permissions: true,
            search_suggestions: false,
            vertical_tabs: false,
            vertical_tabs_auto_collapse: true,
            search_engine_id: "google".into(),
            custom_search_engine: None,
            appearance_mode: AppearanceMode::System,
            color_theme: ColorTheme::Graphite,
            fingerprint_mode: FingerprintMode::Standard,
            fingerprint_exceptions: HashSet::new(),
            dns_settings: DnsSettings::default(),
            home_background: None,
            download_mode: DownloadMode::Ask,
            download_dir: None,
            preferences: Map::new(),
            writer_tx: None,
            writer_handle: None,
        };
        assert!(s.home_background_url().is_none());
        assert!(s.home_background_preview_data_url().is_none());
        let bad = dir.join("pick.txt");
        fs::write(&bad, b"nope").unwrap();
        assert!(s.set_home_background_from_path(&bad).is_err());
        assert!(s.set_home_background_from_path(&src).is_ok());
        assert_eq!(s.home_background_filename(), Some("home-background.png"));
        let url = s.home_background_url().unwrap();
        assert!(url.starts_with("file:///"));
        assert!(url.ends_with("/home-background.png"));
        assert!(dir.join("home-background.png").is_file());
        assert!(
            s.home_background_preview_data_url()
                .is_some_and(|u| u.starts_with("data:image/png;base64,"))
        );
        s.clear_home_background();
        assert!(s.home_background_filename().is_none());
        assert!(!dir.join("home-background.png").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn download_preferences_default_to_ask_and_persist_custom_folder() {
        let dir = std::env::temp_dir().join(format!(
            "g-browse-download-prefs-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        let mut s = Storage {
            dir: dir.clone(),
            history: vec![],
            bookmarks: vec![],
            permissions: Arc::new(Mutex::new(PermissionMap::new())),
            persist_permissions: true,
            search_suggestions: false,
            vertical_tabs: false,
            vertical_tabs_auto_collapse: true,
            search_engine_id: "google".into(),
            custom_search_engine: None,
            appearance_mode: AppearanceMode::System,
            color_theme: ColorTheme::Graphite,
            fingerprint_mode: FingerprintMode::Standard,
            fingerprint_exceptions: HashSet::new(),
            dns_settings: DnsSettings::default(),
            home_background: None,
            download_mode: DownloadMode::Ask,
            download_dir: None,
            preferences: Map::new(),
            writer_tx: None,
            writer_handle: None,
        };
        assert_eq!(s.download_mode(), DownloadMode::Ask);
        assert_eq!(s.download_folder(), downloads_dir());
        assert!(!s.download_folder_custom());

        let custom = dir.join("custom downloads");
        s.set_download_mode(DownloadMode::Folder);
        s.set_download_folder(Some(custom.clone()));
        assert_eq!(s.download_mode(), DownloadMode::Folder);
        assert_eq!(s.download_folder(), custom);
        assert!(s.download_folder_custom());
        let raw: Value =
            serde_json::from_str(&fs::read_to_string(dir.join("preferences.json")).unwrap())
                .unwrap();
        assert_eq!(raw["download_mode"], "folder");
        assert_eq!(raw["download_dir"], custom.to_string_lossy().as_ref());

        s.set_download_folder(None);
        assert_eq!(s.download_folder(), downloads_dir());
        let raw_after: Value =
            serde_json::from_str(&fs::read_to_string(dir.join("preferences.json")).unwrap())
                .unwrap();
        assert!(raw_after.get("download_dir").is_none());
        assert_eq!(raw_after["download_mode"], "folder");
        let _ = fs::remove_dir_all(&dir);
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
