//! G-Shield: G-browse's built-in ad, tracker & annoyances blocker.
//!
//! - Network layer: Brave's `adblock` engine (EasyList syntax, `@@` exceptions,
//!   `$domain=`, `$script/$image/...`, `$redirect`, `$removeparam`)
//! - Cosmetic layer: per-page hide selectors from the engine + generic
//!   class/id rules + built-in defaults
//! - Scriptlet layer: uBlock Origin scriptlet resources resolved by the engine
//! - Built-in YouTube scriptlet shield (kept as a built-in init script)
//!
//! Platform hooks live in `windows.rs` (WebView2 `WebResourceRequested`,
//! `NavigationStarting`, document-start init scripts + IPC).

mod engine;
mod inject;
mod lists;
mod log;
mod resources;
mod rules;
#[cfg(target_os = "windows")]
pub mod windows;

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, RwLock, Weak};
use std::thread;
use std::time::Duration;

use adblock::Engine;
use adblock::request::Request;
use adblock::resources::Resource;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tao::event_loop::EventLoopProxy;

use crate::UserEvent;
use crate::storage::app_data_dir;
use crate::updater::CURRENT_VERSION;

use engine::RuleSource;
use inject::{validate_cosmetic_selector, validate_selector};
use lists::ListMetaMap;
use log::BlockLog;

pub use engine::build_engine;
pub use inject::{BOOTSTRAP_JS, PICKER_JS};
pub use rules::COSMETIC_AND_SCRIPTLET_JS;

const MAX_CUSTOM_RULES_BYTES: usize = 1024 * 1024;
const MAX_CUSTOM_RULES_LINES: usize = 20_000;
const MAX_SITE_RULES: usize = 2_000;
const MAX_REDIRECT_BODY_BYTES: usize = 2 * 1024 * 1024;
const MAX_LOG_LIMIT: usize = 500;

pub fn gshield_dir() -> PathBuf {
    app_data_dir().join("g-shield")
}

pub fn custom_rules_path() -> PathBuf {
    gshield_dir().join("custom-rules.txt")
}

fn site_rules_path(dir: &Path) -> PathBuf {
    dir.join("site-rules.json")
}

fn legacy_dir() -> PathBuf {
    app_data_dir().join("g-block")
}

/// One-time migration from the old `g-block` data directory to `g-shield`,
/// plus the legacy `filters.txt` -> `custom-rules.txt` rename.
fn migrate_legacy_layout(dir: &Path) {
    let old = legacy_dir();
    if old.exists() && !dir.exists() {
        let _ = fs::rename(&old, dir);
    }
    let old_rules = dir.join("filters.txt");
    let new_rules = dir.join("custom-rules.txt");
    if old_rules.exists() && !new_rules.exists() {
        let _ = fs::rename(&old_rules, &new_rules);
    }
}

pub(crate) fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, data)?;
    if fs::rename(&tmp, path).is_err() {
        let _ = fs::remove_file(path);
        fs::rename(&tmp, path)?;
    }
    Ok(())
}

fn read_file_capped(path: &Path, cap: usize) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    if meta.len() > cap as u64 {
        return None;
    }
    fs::read_to_string(path).ok()
}

/// Extracts a lowercase host from a URL string without external crates.
pub fn extract_host(url: &str) -> Option<String> {
    let rest = url.split_once("://").map(|(_, after)| after).unwrap_or(url);
    let authority = rest.split(['/', '?', '#']).next()?;
    let host_port = authority
        .rsplit_once('@')
        .map(|(_, h)| h)
        .unwrap_or(authority);
    let host = if host_port.starts_with('[') {
        host_port.split(']').next()?.trim_start_matches('[')
    } else {
        host_port.split(':').next()?
    };
    let clean = host.trim().to_lowercase();
    if clean.is_empty() { None } else { Some(clean) }
}

fn host_matches_list(host: &str, list: &[String]) -> bool {
    list.iter().any(|entry| {
        host == entry
            || host
                .strip_suffix(entry.as_str())
                .is_some_and(|prefix| prefix.ends_with('.'))
    })
}

// ---------------------------------------------------------------------------
// Config (v2; reads v1 files transparently)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct FeatureToggles {
    pub network: bool,
    pub cosmetic: bool,
    pub scriptlets: bool,
    pub redirect: bool,
    pub removeparam: bool,
}

impl Default for FeatureToggles {
    fn default() -> Self {
        Self {
            network: true,
            cosmetic: true,
            scriptlets: true,
            redirect: true,
            removeparam: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Subscription {
    pub id: String,
    pub title: String,
    pub url: String,
    pub enabled: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct GShieldConfig {
    pub version: u32,
    pub global_enabled: bool,
    pub allowlist: Vec<String>,
    pub features: FeatureToggles,
    pub lists_auto_update: bool,
    pub lists_update_interval_hours: u64,
    pub subscriptions: Vec<Subscription>,
}

impl Default for GShieldConfig {
    fn default() -> Self {
        Self {
            version: 2,
            global_enabled: true,
            allowlist: Vec::new(),
            features: FeatureToggles::default(),
            lists_auto_update: true,
            lists_update_interval_hours: 24,
            subscriptions: default_subscriptions(),
        }
    }
}

pub fn default_subscriptions() -> Vec<Subscription> {
    vec![
        Subscription {
            id: "easylist".to_string(),
            title: "EasyList".to_string(),
            url: "https://easylist.to/easylist/easylist.txt".to_string(),
            enabled: true,
        },
        Subscription {
            id: "easyprivacy".to_string(),
            title: "EasyPrivacy".to_string(),
            url: "https://easylist.to/easylist/easyprivacy.txt".to_string(),
            enabled: true,
        },
        Subscription {
            id: "ublock-filters".to_string(),
            title: "uBlock filters".to_string(),
            url:
                "https://raw.githubusercontent.com/uBlockOrigin/uAssets/master/filters/filters.txt"
                    .to_string(),
            enabled: false,
        },
        Subscription {
            id: "ublock-badware".to_string(),
            title: "uBlock filters - Badware risks".to_string(),
            url:
                "https://raw.githubusercontent.com/uBlockOrigin/uAssets/master/filters/badware.txt"
                    .to_string(),
            enabled: false,
        },
        Subscription {
            id: "easylist-cookie".to_string(),
            title: "EasyList Cookie".to_string(),
            url: "https://secure.fanboy.co.nz/fanboy-cookiemonster.txt".to_string(),
            enabled: false,
        },
    ]
}

/// Normalizes config values and migrates legacy subscription URLs.
/// Returns true when a persisted change (URL migration) needs writing.
fn normalize_config(cfg: &mut GShieldConfig) -> bool {
    let mut migrated = false;
    cfg.version = 2;
    cfg.allowlist = cfg
        .allowlist
        .iter()
        .map(|h| h.trim().to_lowercase())
        .filter(|h| !h.is_empty() && !h.contains('/') && !h.contains(' '))
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    cfg.allowlist.sort();
    cfg.lists_update_interval_hours = cfg.lists_update_interval_hours.clamp(1, 168);
    let mut fixed: Vec<Subscription> = Vec::new();
    for mut sub in cfg.subscriptions.drain(..) {
        sub.title = sub.title.trim().to_string();
        sub.url = sub.url.trim().to_string();
        let migrated_url = lists::migrate_legacy_filter_url(&sub.url);
        if migrated_url != sub.url {
            sub.url = migrated_url;
            migrated = true;
        }
        if !lists::is_safe_id(&sub.id) {
            sub.id = lists::make_id(&sub.title, &fixed);
        }
        if sub.title.is_empty() {
            sub.title = sub
                .url
                .split_once("://")
                .map(|(_, r)| r.split('/').next().unwrap_or(r))
                .unwrap_or(&sub.url)
                .to_string();
        }
        if fixed.iter().any(|s| s.id == sub.id) {
            sub.id = lists::make_id(&sub.title, &fixed);
        }
        fixed.push(sub);
    }
    cfg.subscriptions = fixed;
    migrated
}

/// Reads `config.json`; returns `(config, needs_write)`.
fn load_config_file(path: &Path) -> (GShieldConfig, bool) {
    let Some(raw) = read_file_capped(path, 256 * 1024) else {
        return (GShieldConfig::default(), false);
    };
    let is_v2 = serde_json::from_str::<Value>(&raw)
        .ok()
        .and_then(|v| v.get("version").and_then(Value::as_u64))
        == Some(2);
    let mut cfg = serde_json::from_str::<GShieldConfig>(&raw).unwrap_or_default();
    let migrated = normalize_config(&mut cfg);
    (cfg, !is_v2 || migrated)
}

// ---------------------------------------------------------------------------
// Randomized test fixtures
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SiteRule {
    pub host: String,
    pub selector: String,
}

fn load_site_rules(dir: &Path) -> Vec<SiteRule> {
    let Some(raw) = read_file_capped(&site_rules_path(dir), 512 * 1024) else {
        return Vec::new();
    };
    serde_json::from_str::<Vec<SiteRule>>(&raw).unwrap_or_default()
}

fn save_site_rules(dir: &Path, rules: &[SiteRule]) -> Result<(), String> {
    let json = serde_json::to_string_pretty(rules).map_err(|e| format!("serialize: {e}"))?;
    write_atomic(&site_rules_path(dir), json.as_bytes()).map_err(|e| format!("write: {e}"))
}

// ---------------------------------------------------------------------------
// Request decision
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum LookupAction {
    Allow,
    Block,
    Redirect { content_type: String, body: Vec<u8> },
}

#[derive(Debug, Clone)]
pub struct CheckResult {
    pub action: LookupAction,
    pub matched_rule: Option<String>,
    pub matched_source: Option<String>,
}

impl CheckResult {
    pub fn allow() -> Self {
        Self {
            action: LookupAction::Allow,
            matched_rule: None,
            matched_source: None,
        }
    }
}

fn decode_data_uri(uri: &str) -> Option<(String, Vec<u8>)> {
    let rest = uri.strip_prefix("data:")?;
    let (meta, data) = rest.split_once(',')?;
    let is_base64 = meta
        .split(';')
        .any(|part| part.trim().eq_ignore_ascii_case("base64"));
    if !is_base64 {
        return None;
    }
    let mime = meta.split(';').next().unwrap_or("").trim();
    let mime = if mime.is_empty() {
        "application/octet-stream"
    } else {
        mime
    };
    let bytes = BASE64_STANDARD.decode(data.as_bytes()).ok()?;
    if bytes.len() > MAX_REDIRECT_BODY_BYTES {
        return None;
    }
    Some((mime.to_string(), bytes))
}

pub struct CosmeticPayload {
    pub selectors: Vec<String>,
    pub scriptlets: String,
}

// ---------------------------------------------------------------------------
// Worker (background list updates + engine rebuilds)
// ---------------------------------------------------------------------------

enum WorkerCmd {
    Rebuild,
    UpdateLists { force: bool },
}

struct UpdateOutcome {
    content_changed: bool,
    meta_changed: bool,
}

fn worker_loop(
    weak: Weak<GShieldInner>,
    rx: Receiver<WorkerCmd>,
    proxy: EventLoopProxy<UserEvent>,
) {
    loop {
        let cmd = match rx.recv_timeout(Duration::from_secs(900)) {
            Ok(cmd) => cmd,
            Err(RecvTimeoutError::Timeout) => WorkerCmd::UpdateLists { force: false },
            Err(RecvTimeoutError::Disconnected) => break,
        };
        let Some(inner) = weak.upgrade() else {
            break;
        };
        match cmd {
            WorkerCmd::Rebuild => {
                rebuild_now(&inner);
                let _ = proxy.send_event(UserEvent::GShieldChanged);
            }
            WorkerCmd::UpdateLists { force } => {
                let outcome = update_lists(&inner, force);
                if outcome.content_changed {
                    rebuild_now(&inner);
                }
                if outcome.content_changed || outcome.meta_changed {
                    let _ = proxy.send_event(UserEvent::GShieldChanged);
                }
            }
        }
    }
}

fn update_lists(inner: &GShieldInner, force: bool) -> UpdateOutcome {
    let mut outcome = UpdateOutcome {
        content_changed: false,
        meta_changed: false,
    };
    if !inner.persist {
        return outcome;
    }
    let cfg = match inner.config.read() {
        Ok(c) => c.clone(),
        Err(_) => return outcome,
    };
    if !force && !cfg.lists_auto_update {
        return outcome;
    }

    let ua = format!("g-browse/{CURRENT_VERSION}");
    let mut meta = match inner.meta.lock() {
        Ok(m) => m.clone(),
        Err(_) => return outcome,
    };
    inner.updating.store(true, Ordering::SeqCst);

    for sub in &cfg.subscriptions {
        if !sub.enabled || !lists::is_safe_id(&sub.id) {
            continue;
        }
        if lists::validate_subscription_url(&sub.url).is_err() {
            let entry = meta.entry(sub.id.clone()).or_default();
            if entry.error.as_deref() != Some("invalid subscription URL") {
                entry.error = Some("invalid subscription URL".to_string());
                outcome.meta_changed = true;
            }
            continue;
        }
        let entry = meta.entry(sub.id.clone()).or_default();
        if !force && !lists::is_stale(entry, cfg.lists_update_interval_hours) {
            continue;
        }
        let previous_error = entry.error.clone();
        let previous_updated = entry.updated_at;
        match lists::download_list(&inner.dir, sub, entry, &ua) {
            Ok(true) => {
                outcome.content_changed = true;
                outcome.meta_changed = true;
            }
            Ok(false) => {
                if entry.error != previous_error
                    || entry.error.is_some()
                    || entry.updated_at != previous_updated
                {
                    entry.error = None;
                    outcome.meta_changed = true;
                }
            }
            Err(err) => {
                entry.error = Some(err);
                outcome.meta_changed = true;
            }
        }
    }

    inner.updating.store(false, Ordering::SeqCst);
    if let Ok(mut guard) = inner.meta.lock() {
        *guard = meta;
    }
    if (outcome.meta_changed || outcome.content_changed)
        && let Ok(m) = inner.meta.lock()
    {
        let _ = lists::save_meta(&inner.dir, &m);
    }
    outcome
}

fn collect_sources(dir: &Path, cfg: &GShieldConfig) -> Vec<RuleSource> {
    let mut out = Vec::new();
    out.push(RuleSource {
        name: "Built-in rules".to_string(),
        list_id: None,
        text: resources::builtin_rules(),
    });
    let custom = read_file_capped(&dir.join("custom-rules.txt"), MAX_CUSTOM_RULES_BYTES)
        .or_else(|| read_file_capped(&dir.join("filters.txt"), MAX_CUSTOM_RULES_BYTES))
        .unwrap_or_default();
    out.push(RuleSource {
        name: "Custom rules".to_string(),
        list_id: None,
        text: custom,
    });
    let picker_text = load_site_rules(dir)
        .into_iter()
        .filter(|r| !r.host.trim().is_empty() && !r.selector.trim().is_empty())
        .map(|r| format!("{}##{}", r.host.trim(), r.selector.trim()))
        .collect::<Vec<_>>()
        .join("\n");
    out.push(RuleSource {
        name: "Element picker".to_string(),
        list_id: None,
        text: picker_text,
    });
    for sub in &cfg.subscriptions {
        if !sub.enabled || !lists::is_safe_id(&sub.id) {
            continue;
        }
        let path = lists::list_file(dir, &sub.id);
        if let Some(text) = read_file_capped(&path, lists::MAX_LIST_BYTES) {
            out.push(RuleSource {
                name: sub.title.clone(),
                list_id: Some(sub.id.clone()),
                text,
            });
        }
    }
    out
}

fn rebuild_now(inner: &GShieldInner) {
    let cfg = match inner.config.read() {
        Ok(c) => c.clone(),
        Err(_) => return,
    };
    let sources = collect_sources(&inner.dir, &cfg);
    let built = build_engine(&sources, &inner.resources);

    if let Ok(mut guard) = inner.engine.write() {
        *guard = built.engine;
    }
    let names: Vec<String> = built
        .source_counts
        .iter()
        .map(|(name, _, _)| name.clone())
        .collect();
    if let Ok(mut guard) = inner.source_names.write() {
        *guard = names;
    }
    inner.rules_count.store(built.rules_count, Ordering::SeqCst);

    if inner.persist
        && let Ok(mut meta) = inner.meta.lock()
    {
        let mut changed = false;
        for (i, source) in sources.iter().enumerate() {
            let Some(id) = &source.list_id else {
                continue;
            };
            if let Some((_, net, cos)) = built.source_counts.get(i) {
                let entry = meta.entry(id.clone()).or_default();
                let total = (*net + *cos) as usize;
                if entry.rules != total {
                    entry.rules = total;
                    changed = true;
                }
            }
        }
        if changed {
            let _ = lists::save_meta(&inner.dir, &meta);
        }
    }
}

// ---------------------------------------------------------------------------
// Engine facade
// ---------------------------------------------------------------------------

struct GShieldInner {
    dir: PathBuf,
    persist: bool,
    config: RwLock<GShieldConfig>,
    engine: RwLock<Arc<Engine>>,
    resources: Arc<Vec<Resource>>,
    source_names: RwLock<Vec<String>>,
    rules_count: AtomicUsize,
    meta: Mutex<ListMetaMap>,
    log: Mutex<BlockLog>,
    worker_tx: Mutex<Option<Sender<WorkerCmd>>>,
    updating: AtomicBool,
}

#[derive(Clone)]
pub struct GShieldEngine {
    inner: Arc<GShieldInner>,
}

impl GShieldEngine {
    pub fn load(incognito: bool, proxy: EventLoopProxy<UserEvent>) -> Self {
        let dir = gshield_dir();
        migrate_legacy_layout(&dir);
        let persist = !incognito;
        if persist {
            let _ = fs::create_dir_all(&dir);
        }

        let config_path = dir.join("config.json");
        let (cfg, needs_v2_write) = load_config_file(&config_path);
        if persist
            && needs_v2_write
            && let Ok(json) = serde_json::to_string_pretty(&cfg)
        {
            let _ = write_atomic(&config_path, json.as_bytes());
        }
        if persist && !dir.join("custom-rules.txt").exists() {
            let _ = fs::write(dir.join("custom-rules.txt"), CUSTOM_RULES_STARTER);
        }

        let resources = Arc::new(resources::builtin_resources());
        let mut meta = lists::load_meta(&dir);
        let sources = collect_sources(&dir, &cfg);
        let built = build_engine(&sources, &resources);

        if persist {
            let mut changed = false;
            for (i, source) in sources.iter().enumerate() {
                let Some(id) = &source.list_id else {
                    continue;
                };
                if let Some((_, net, cos)) = built.source_counts.get(i) {
                    let entry = meta.entry(id.clone()).or_default();
                    let total = (*net + *cos) as usize;
                    if entry.rules != total {
                        entry.rules = total;
                        changed = true;
                    }
                }
            }
            if changed {
                let _ = lists::save_meta(&dir, &meta);
            }
        }

        let source_names = built
            .source_counts
            .iter()
            .map(|(name, _, _)| name.clone())
            .collect();

        let inner = Arc::new(GShieldInner {
            dir,
            persist,
            config: RwLock::new(cfg),
            engine: RwLock::new(built.engine),
            resources,
            source_names: RwLock::new(source_names),
            rules_count: AtomicUsize::new(built.rules_count),
            meta: Mutex::new(meta),
            log: Mutex::new(BlockLog::new()),
            worker_tx: Mutex::new(None),
            updating: AtomicBool::new(false),
        });

        let engine = Self { inner };

        if persist {
            let (tx, rx) = mpsc::channel::<WorkerCmd>();
            if let Ok(mut guard) = engine.inner.worker_tx.lock() {
                *guard = Some(tx.clone());
            }
            let weak = Arc::downgrade(&engine.inner);
            let _ = thread::Builder::new()
                .name("gshield-worker".to_string())
                .spawn(move || worker_loop(weak, rx, proxy));

            // Kick a startup update check when auto-update is on and any
            // enabled list is missing or stale.
            let cfg = engine.load_config();
            if cfg.lists_auto_update {
                let meta = engine
                    .inner
                    .meta
                    .lock()
                    .map(|m| m.clone())
                    .unwrap_or_default();
                let needs_update = cfg.subscriptions.iter().any(|sub| {
                    sub.enabled
                        && lists::is_safe_id(&sub.id)
                        && !lists::list_file(&engine.inner.dir, &sub.id).exists()
                        || (sub.enabled
                            && meta
                                .get(&sub.id)
                                .map(|m| lists::is_stale(m, cfg.lists_update_interval_hours))
                                .unwrap_or(true))
                });
                if needs_update {
                    let _ = tx.send(WorkerCmd::UpdateLists { force: false });
                }
            }
        }

        engine
    }

    fn load_config(&self) -> GShieldConfig {
        self.inner
            .config
            .read()
            .map(|c| c.clone())
            .unwrap_or_default()
    }

    fn save_config(&self, cfg: &GShieldConfig) {
        if !self.inner.persist {
            return;
        }
        if let Ok(json) = serde_json::to_string_pretty(cfg) {
            let _ = write_atomic(&self.inner.dir.join("config.json"), json.as_bytes());
        }
    }

    fn update_config<R>(&self, f: impl FnOnce(&mut GShieldConfig) -> R) -> Option<R> {
        let mut guard = self.inner.config.write().ok()?;
        let result = f(&mut guard);
        let _ = normalize_config(&mut guard);
        self.save_config(&guard);
        Some(result)
    }

    fn send_worker(&self, cmd: WorkerCmd) -> bool {
        if let Ok(guard) = self.inner.worker_tx.lock()
            && let Some(tx) = guard.as_ref()
        {
            return tx.send(cmd).is_ok();
        }
        false
    }

    fn trigger_rebuild(&self) {
        if !self.send_worker(WorkerCmd::Rebuild) {
            rebuild_now(&self.inner);
        }
    }

    pub fn is_global_enabled(&self) -> bool {
        self.load_config().global_enabled
    }

    pub fn toggle_global(&self) -> bool {
        self.update_config(|cfg| {
            cfg.global_enabled = !cfg.global_enabled;
            cfg.global_enabled
        })
        .unwrap_or(true)
    }

    pub fn is_site_enabled(&self, page_url: &str) -> bool {
        let cfg = self.load_config();
        site_allowed(&cfg, page_url)
    }

    pub fn toggle_site(&self, page_url: &str) -> bool {
        let Some(host) = extract_host(page_url) else {
            return true;
        };
        self.update_config(|cfg| {
            if let Some(pos) = cfg.allowlist.iter().position(|h| h == &host) {
                cfg.allowlist.remove(pos);
                true
            } else {
                cfg.allowlist.push(host.clone());
                false
            }
        })
        .unwrap_or(true)
    }

    pub fn add_allowlist(&self, host: &str) -> Result<(), String> {
        let host = host.trim().to_lowercase();
        if host.is_empty()
            || host.len() > 253
            || host.contains('/')
            || host.contains(' ')
            || host.contains('*')
            || host.contains(':')
        {
            return Err("enter a plain domain like example.com".to_string());
        }
        self.update_config(|cfg| {
            if !cfg.allowlist.iter().any(|h| h == &host) {
                cfg.allowlist.push(host);
            }
        });
        Ok(())
    }

    pub fn remove_allowlist(&self, host: &str) -> Result<(), String> {
        let host = host.trim().to_lowercase();
        self.update_config(|cfg| {
            cfg.allowlist.retain(|h| h != &host);
        });
        Ok(())
    }

    pub fn features(&self) -> FeatureToggles {
        self.load_config().features
    }

    pub fn set_feature(&self, name: &str, enabled: bool) -> bool {
        self.update_config(|cfg| match name {
            "network" => {
                cfg.features.network = enabled;
                true
            }
            "cosmetic" => {
                cfg.features.cosmetic = enabled;
                true
            }
            "scriptlets" => {
                cfg.features.scriptlets = enabled;
                true
            }
            "redirect" => {
                cfg.features.redirect = enabled;
                true
            }
            "removeparam" => {
                cfg.features.removeparam = enabled;
                true
            }
            _ => false,
        })
        .unwrap_or(false)
    }

    pub fn rules_count(&self) -> usize {
        self.inner.rules_count.load(Ordering::SeqCst)
    }

    pub fn is_updating(&self) -> bool {
        self.inner.updating.load(Ordering::SeqCst)
    }

    /// Evaluates a network request against the current engine. Thread-safe and
    /// allocation-light; called from the WebView2 UI thread for every request.
    pub fn check_request(
        &self,
        request_url: &str,
        page_url: &str,
        resource_type: &str,
        method: &str,
    ) -> CheckResult {
        if !(request_url.starts_with("http://") || request_url.starts_with("https://")) {
            return CheckResult::allow();
        }
        let cfg = self.load_config();
        if !cfg.global_enabled || !cfg.features.network {
            return CheckResult::allow();
        }
        if !page_url.is_empty() && !site_allowed(&cfg, page_url) {
            return CheckResult::allow();
        }

        let engine = match self.inner.engine.read() {
            Ok(g) => g.clone(),
            Err(_) => return CheckResult::allow(),
        };
        let source_url = if page_url.is_empty() {
            request_url
        } else {
            page_url
        };
        let Ok(req) = Request::new(request_url, source_url, resource_type, method) else {
            return CheckResult::allow();
        };
        let res = engine.check_network_request(&req);
        if !res.should_block() {
            return CheckResult {
                action: LookupAction::Allow,
                matched_rule: None,
                matched_source: None,
            };
        }

        let mut matched_rule = None;
        let mut matched_source = None;
        if let Some(debug) = &res.filter {
            matched_rule = debug.raw_line.clone();
            if let Some(loc) = &debug.source_location {
                matched_source = self
                    .inner
                    .source_names
                    .read()
                    .ok()
                    .and_then(|names| names.get(loc.source_index as usize).cloned());
            }
        }

        let action = if cfg.features.redirect
            && let Some(uri) = res.redirect.as_deref()
            && let Some((content_type, body)) = decode_data_uri(uri)
        {
            LookupAction::Redirect { content_type, body }
        } else {
            LookupAction::Block
        };

        CheckResult {
            action,
            matched_rule,
            matched_source,
        }
    }

    /// Returns a cleaned navigation URL when a `$removeparam` rule applies.
    pub fn rewrite_url(&self, url: &str) -> Option<String> {
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return None;
        }
        let cfg = self.load_config();
        if !cfg.global_enabled || !cfg.features.removeparam || !site_allowed(&cfg, url) {
            return None;
        }
        let engine = self.inner.engine.read().ok()?.clone();
        let req = Request::new(url, url, "document", "get").ok()?;
        let res = engine.check_network_request(&req);
        if res.should_block() {
            return None;
        }
        let rewritten = res.rewritten_url?;
        if rewritten != url {
            Some(rewritten)
        } else {
            None
        }
    }

    pub fn log_block(
        &self,
        tab_id: u64,
        page_url: &str,
        url: &str,
        resource_type: &str,
        result: &CheckResult,
    ) {
        let action = match result.action {
            LookupAction::Block => "blocked",
            LookupAction::Redirect { .. } => "redirected",
            LookupAction::Allow => return,
        };
        let host = extract_host(page_url).unwrap_or_default();
        if let Ok(mut log) = self.inner.log.lock() {
            log.push(
                tab_id,
                &host,
                url,
                resource_type,
                action,
                result.matched_rule.as_deref(),
                result.matched_source.as_deref(),
            );
        }
    }

    pub fn recent_log_json(&self, limit: usize) -> Value {
        let limit = limit.clamp(1, MAX_LOG_LIMIT);
        let entries = self
            .inner
            .log
            .lock()
            .map(|log| log.recent(limit))
            .unwrap_or_default();
        Value::Array(entries)
    }

    pub fn clear_log(&self) {
        if let Ok(mut log) = self.inner.log.lock() {
            log.clear();
        }
    }

    /// Per-page cosmetic selectors + scriptlet JS from the engine.
    pub fn cosmetic_payload(&self, page_url: &str) -> CosmeticPayload {
        let cfg = self.load_config();
        let active = site_allowed(&cfg, page_url);
        let cosmetic = active && cfg.features.cosmetic;
        let scriptlets = active && cfg.features.scriptlets;
        if !cosmetic && !scriptlets {
            return CosmeticPayload {
                selectors: Vec::new(),
                scriptlets: String::new(),
            };
        }
        let engine = match self.inner.engine.read() {
            Ok(g) => g.clone(),
            Err(_) => {
                return CosmeticPayload {
                    selectors: Vec::new(),
                    scriptlets: String::new(),
                };
            }
        };
        let cos = engine.url_cosmetic_resources(page_url);
        let selectors = if cosmetic {
            cos.hide_selectors
                .iter()
                .filter_map(|s| validate_cosmetic_selector(s))
                .collect()
        } else {
            Vec::new()
        };
        CosmeticPayload {
            selectors,
            scriptlets: if scriptlets {
                cos.injected_script
            } else {
                String::new()
            },
        }
    }

    /// Generic class/id selectors for the classes/ids seen on the page.
    pub fn generic_selectors(
        &self,
        page_url: &str,
        classes: &[String],
        ids: &[String],
    ) -> Vec<String> {
        let cfg = self.load_config();
        if !cfg.features.cosmetic || !site_allowed(&cfg, page_url) {
            return Vec::new();
        }
        let Ok(engine) = self.inner.engine.read().map(|g| g.clone()) else {
            return Vec::new();
        };
        let cos = engine.url_cosmetic_resources(page_url);
        if cos.generichide {
            return Vec::new();
        }
        engine
            .hidden_class_id_selectors(
                classes.iter().map(|s| s.as_str()),
                ids.iter().map(|s| s.as_str()),
                &cos.exceptions,
            )
            .into_iter()
            .filter_map(|s| validate_cosmetic_selector(&s))
            .collect()
    }

    // ---- List management ------------------------------------------------

    pub fn update_lists_now(&self) {
        if !self.send_worker(WorkerCmd::UpdateLists { force: true }) && self.inner.persist {
            // no worker (should not happen for persistent engines) — run sync
            let outcome = update_lists(&self.inner, true);
            if outcome.content_changed {
                rebuild_now(&self.inner);
            }
        }
    }

    pub fn set_lists_auto_update(&self, on: bool) {
        self.update_config(|cfg| cfg.lists_auto_update = on);
    }

    pub fn set_update_interval_hours(&self, hours: u64) {
        self.update_config(|cfg| cfg.lists_update_interval_hours = hours.clamp(1, 168));
    }

    pub fn set_list_enabled(&self, id: &str, enabled: bool) -> Result<(), String> {
        let found = self
            .update_config(|cfg| {
                if let Some(sub) = cfg.subscriptions.iter_mut().find(|s| s.id == id) {
                    sub.enabled = enabled;
                    true
                } else {
                    false
                }
            })
            .unwrap_or(false);
        if !found {
            return Err("unknown filter list".to_string());
        }
        self.trigger_rebuild();
        if enabled {
            let _ = self.send_worker(WorkerCmd::UpdateLists { force: false });
        }
        Ok(())
    }

    pub fn add_subscription(&self, title: &str, url: &str) -> Result<String, String> {
        let url = lists::validate_subscription_url(url)?;
        let title = title.trim();
        let id = self
            .update_config(|cfg| {
                let title = if title.is_empty() {
                    extract_host(&url).unwrap_or_else(|| "Custom list".to_string())
                } else {
                    title.to_string()
                };
                let id = lists::make_id(&title, &cfg.subscriptions);
                cfg.subscriptions.push(Subscription {
                    id: id.clone(),
                    title,
                    url,
                    enabled: true,
                });
                id
            })
            .ok_or_else(|| "failed to update config".to_string())?;
        let _ = self.send_worker(WorkerCmd::UpdateLists { force: false });
        Ok(id)
    }

    pub fn remove_subscription(&self, id: &str) -> Result<(), String> {
        if !lists::is_safe_id(id) {
            return Err("unknown filter list".to_string());
        }
        let found = self
            .update_config(|cfg| {
                let before = cfg.subscriptions.len();
                cfg.subscriptions.retain(|s| s.id != id);
                cfg.subscriptions.len() != before
            })
            .unwrap_or(false);
        if !found {
            return Err("unknown filter list".to_string());
        }
        // In incognito the engine is read-only: never touch the persistent
        // profile's list cache/meta from an incognito window.
        if self.inner.persist {
            let _ = fs::remove_file(lists::list_file(&self.inner.dir, id));
        }
        if let Ok(mut meta) = self.inner.meta.lock() {
            meta.remove(id);
            if self.inner.persist {
                let _ = lists::save_meta(&self.inner.dir, &meta);
            }
        }
        self.trigger_rebuild();
        Ok(())
    }

    // ---- Custom rules / picker rules -----------------------------------

    pub fn custom_rules(&self) -> String {
        read_file_capped(
            &self.inner.dir.join("custom-rules.txt"),
            MAX_CUSTOM_RULES_BYTES,
        )
        .unwrap_or_default()
    }

    pub fn save_custom_rules(&self, text: &str) -> Result<(), String> {
        if text.len() > MAX_CUSTOM_RULES_BYTES {
            return Err("custom rules exceed the 1 MB limit".to_string());
        }
        let lines = text.lines().count();
        if lines > MAX_CUSTOM_RULES_LINES {
            return Err(format!(
                "custom rules exceed the {MAX_CUSTOM_RULES_LINES} line limit"
            ));
        }
        if self.inner.persist {
            write_atomic(&self.inner.dir.join("custom-rules.txt"), text.as_bytes())
                .map_err(|e| format!("save failed: {e}"))?;
        }
        self.trigger_rebuild();
        Ok(())
    }

    pub fn site_rules(&self) -> Vec<SiteRule> {
        load_site_rules(&self.inner.dir)
    }

    pub fn add_site_rule(&self, host: &str, selector: &str) -> Result<SiteRule, String> {
        let host = host.trim().to_lowercase();
        if host.is_empty()
            || host.len() > 253
            || host.contains('/')
            || host.contains(' ')
            || host.contains('#')
        {
            return Err("invalid host".to_string());
        }
        let selector = validate_selector(selector)?;
        let mut rules = self.site_rules();
        if rules
            .iter()
            .any(|r| r.host == host && r.selector == selector)
        {
            return Ok(SiteRule { host, selector });
        }
        if rules.len() >= MAX_SITE_RULES {
            return Err("site rule limit reached".to_string());
        }
        let rule = SiteRule {
            host: host.clone(),
            selector,
        };
        rules.push(rule.clone());
        if self.inner.persist {
            save_site_rules(&self.inner.dir, &rules)?;
        }
        self.trigger_rebuild();
        Ok(rule)
    }

    pub fn remove_site_rule(&self, host: &str, selector: &str) -> Result<(), String> {
        let host = host.trim().to_lowercase();
        let mut rules = self.site_rules();
        let before = rules.len();
        rules.retain(|r| !(r.host == host && r.selector == selector));
        if rules.len() == before {
            return Err("rule not found".to_string());
        }
        if self.inner.persist {
            save_site_rules(&self.inner.dir, &rules)?;
        }
        self.trigger_rebuild();
        Ok(())
    }

    // ---- State for UI ---------------------------------------------------

    pub fn state_json(&self) -> Value {
        let cfg = self.load_config();
        let meta = self
            .inner
            .meta
            .lock()
            .map(|m| m.clone())
            .unwrap_or_default();
        let subscriptions: Vec<Value> = cfg
            .subscriptions
            .iter()
            .map(|sub| {
                let m = meta.get(&sub.id);
                json!({
                    "id": sub.id,
                    "title": sub.title,
                    "url": sub.url,
                    "enabled": sub.enabled,
                    "rules": m.map(|m| m.rules).unwrap_or(0),
                    "last_updated": m.and_then(|m| m.updated_at),
                    "error": m.and_then(|m| m.error.clone()),
                })
            })
            .collect();
        let site_rules = self.site_rules();
        json!({
            "global_enabled": cfg.global_enabled,
            "features": cfg.features,
            "allowlist": cfg.allowlist,
            "rules": self.rules_count(),
            "subscriptions": subscriptions,
            "lists_auto_update": cfg.lists_auto_update,
            "lists_update_interval_hours": cfg.lists_update_interval_hours,
            "custom_rules": self.custom_rules(),
            "site_rules": site_rules,
            "updating": self.is_updating(),
            "log": self.recent_log_json(MAX_LOG_LIMIT),
        })
    }
}

fn site_allowed(cfg: &GShieldConfig, page_url: &str) -> bool {
    if !cfg.global_enabled {
        return false;
    }
    let Some(host) = extract_host(page_url) else {
        return true;
    };
    !host_matches_list(&host, &cfg.allowlist)
}

const CUSTOM_RULES_STARTER: &str = "! G-Shield custom filter rules — standard Adblock Plus / uBlock syntax\n\
!\n\
!   ||domain^                       block requests to domain and subdomains\n\
!   ||domain^$script,image          restrict to resource types\n\
!   ||domain^$third-party           only when requested cross-site\n\
!   ||domain^$domain=a.com|~b.com   only on pages matching the domain list\n\
!   @@||domain^                     exception: never block\n\
!   ||domain^$redirect=noop.js      serve a harmless stub instead of blocking\n\
!   ||domain^$removeparam=utm_source strip a query parameter\n\
!   ##.ad-banner                    hide elements (cosmetic)\n\
!   example.com##.ad-banner         site-specific cosmetic rule\n\
!   example.com##+js(set-constant, canRunAds, false)   scriptlet\n\
!\n\
! Lines starting with `!` are comments. Rules can also be edited from\n\
! Settings -> G-Shield -> Custom rules. Limit: 1 MB / 20000 lines.\n";

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "gshield-test-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        dir
    }

    fn test_engine(name: &str, cfg: GShieldConfig, rules: &str) -> GShieldEngine {
        let dir = temp_dir(name);
        let resources = Arc::new(resources::builtin_resources());
        let sources = vec![RuleSource {
            name: "Test rules".to_string(),
            list_id: None,
            text: rules.to_string(),
        }];
        let built = build_engine(&sources, &resources);
        let inner = Arc::new(GShieldInner {
            dir,
            persist: false,
            config: RwLock::new(cfg),
            engine: RwLock::new(built.engine),
            resources,
            source_names: RwLock::new(vec!["Test rules".to_string()]),
            rules_count: AtomicUsize::new(built.rules_count),
            meta: Mutex::new(ListMetaMap::new()),
            log: Mutex::new(BlockLog::new()),
            worker_tx: Mutex::new(None),
            updating: AtomicBool::new(false),
        });
        GShieldEngine { inner }
    }

    #[test]
    fn extract_host_parses_urls() {
        assert_eq!(
            extract_host("https://www.Example.com:8443/path?q=1"),
            Some("www.example.com".to_string())
        );
        assert_eq!(extract_host("file:///C:/x"), None);
        assert_eq!(
            extract_host("https://user@host.com/x"),
            Some("host.com".to_string())
        );
        assert_eq!(extract_host(""), None);
    }

    #[test]
    fn blocks_network_with_type_and_exception() {
        let cfg = GShieldConfig::default();
        let engine = test_engine(
            "net",
            cfg,
            "||ads.example.com^$script\n@@||ads.example.com/allowed.js$script,domain=good.example\n||pagead2.googlesyndication.com^\n",
        );
        let res = engine.check_request(
            "https://ads.example.com/ad.js",
            "https://example.com/",
            "script",
            "get",
        );
        assert_eq!(res.action, LookupAction::Block);
        assert_eq!(
            res.matched_rule.as_deref(),
            Some("||ads.example.com^$script")
        );
        assert_eq!(res.matched_source.as_deref(), Some("Test rules"));

        // Same URL as an image is not matched by the $script rule.
        let res = engine.check_request(
            "https://ads.example.com/ad.js",
            "https://example.com/",
            "image",
            "get",
        );
        assert_eq!(res.action, LookupAction::Allow);

        // Exception applies only on good.example.
        let res = engine.check_request(
            "https://ads.example.com/allowed.js",
            "https://good.example/",
            "script",
            "get",
        );
        assert_eq!(res.action, LookupAction::Allow);
        let res = engine.check_request(
            "https://ads.example.com/allowed.js",
            "https://other.example/",
            "script",
            "get",
        );
        assert_eq!(res.action, LookupAction::Block);

        let res = engine.check_request(
            "https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js",
            "https://news.example/",
            "script",
            "get",
        );
        assert_eq!(res.action, LookupAction::Block);
    }

    #[test]
    fn redirect_and_toggle() {
        let cfg = GShieldConfig::default();
        let engine = test_engine(
            "redirect",
            cfg,
            "||tracker.example.com/redir.js$script,redirect=noop.js\n",
        );
        let res = engine.check_request(
            "https://tracker.example.com/redir.js",
            "https://example.com/",
            "script",
            "get",
        );
        match &res.action {
            LookupAction::Redirect { content_type, body } => {
                assert!(
                    content_type.contains("javascript"),
                    "content_type={content_type}"
                );
                assert!(!body.is_empty());
            }
            other => panic!("expected redirect, got {other:?}"),
        }

        assert!(engine.set_feature("redirect", false));
        let res = engine.check_request(
            "https://tracker.example.com/redir.js",
            "https://example.com/",
            "script",
            "get",
        );
        assert_eq!(res.action, LookupAction::Block);
        // Restore for subsequent assertions.
        assert!(engine.set_feature("redirect", true));
    }

    #[test]
    fn removeparam_rewrites_only_when_enabled() {
        let cfg = GShieldConfig::default();
        let engine = test_engine(
            "removeparam",
            cfg,
            "||shop.example.com^$removeparam=utm_source\n",
        );
        assert_eq!(
            engine
                .rewrite_url("https://shop.example.com/page?utm_source=x&keep=1")
                .as_deref(),
            Some("https://shop.example.com/page?keep=1")
        );
        assert_eq!(
            engine.rewrite_url("https://shop.example.com/page?keep=1"),
            None
        );
        assert!(engine.set_feature("removeparam", false));
        assert_eq!(
            engine.rewrite_url("https://shop.example.com/page?utm_source=x&keep=1"),
            None
        );
    }

    #[test]
    fn global_and_site_allowlist() {
        let cfg = GShieldConfig::default();
        let engine = test_engine("allow", cfg, "||ads.example.com^\n");
        assert!(engine.is_site_enabled("https://example.com/"));
        let enabled = engine.toggle_site("https://example.com/page");
        assert!(!enabled);
        assert!(!engine.is_site_enabled("https://example.com/"));
        assert!(!engine.is_site_enabled("https://sub.example.com/"));
        assert!(engine.is_site_enabled("https://notexample.com/"));
        // Allowlisted page: requests allowed.
        let res = engine.check_request(
            "https://ads.example.com/x",
            "https://example.com/",
            "script",
            "get",
        );
        assert_eq!(res.action, LookupAction::Allow);
        // Other pages still blocked.
        let res = engine.check_request(
            "https://ads.example.com/x",
            "https://elsewhere.com/",
            "script",
            "get",
        );
        assert_eq!(res.action, LookupAction::Block);
        // Toggle back.
        assert!(engine.toggle_site("https://example.com/"));
        assert!(engine.is_site_enabled("https://example.com/"));
        // Global off disables everything.
        assert!(!engine.toggle_global());
        let res = engine.check_request(
            "https://ads.example.com/x",
            "https://elsewhere.com/",
            "script",
            "get",
        );
        assert_eq!(res.action, LookupAction::Allow);
    }

    #[test]
    fn cosmetic_payload_and_scriptlets() {
        let cfg = GShieldConfig::default();
        let engine = test_engine(
            "cosmetic",
            cfg,
            "example.com##.ad-banner\nexample.com##+js(set-constant, canRunAds, false)\n##.generic-ad\n",
        );
        let payload = engine.cosmetic_payload("https://example.com/page");
        assert!(payload.selectors.iter().any(|s| s == ".ad-banner"));
        assert!(payload.scriptlets.contains("setConstant"));
        // Generic rule is matched via classes/ids.
        let generic =
            engine.generic_selectors("https://example.com/page", &["generic-ad".to_string()], &[]);
        assert!(generic.iter().any(|s| s == ".generic-ad"));
        // Disabling cosmetic suppresses selectors.
        assert!(engine.set_feature("cosmetic", false));
        let payload = engine.cosmetic_payload("https://example.com/page");
        assert!(payload.selectors.is_empty());
        assert!(payload.scriptlets.contains("setConstant"));
        assert!(engine.set_feature("scriptlets", false));
        let payload = engine.cosmetic_payload("https://example.com/page");
        assert!(payload.scriptlets.is_empty());
    }

    #[test]
    fn config_v1_migration() {
        let dir = temp_dir("cfg");
        let path = dir.join("config.json");
        fs::write(
            &path,
            r#"{"global_enabled":false,"allowlist":["Example.com","example.com","a.test"]}"#,
        )
        .unwrap();
        let (cfg, needs_write) = load_config_file(&path);
        assert!(needs_write);
        assert!(!cfg.global_enabled);
        assert_eq!(
            cfg.allowlist,
            vec!["a.test".to_string(), "example.com".to_string()]
        );
        assert!(cfg.features.network);
        assert!(cfg.features.redirect);
        assert!(
            cfg.subscriptions
                .iter()
                .any(|s| s.id == "easylist" && s.enabled)
        );
        assert!(
            cfg.subscriptions
                .iter()
                .any(|s| s.id == "easyprivacy" && s.enabled)
        );
        assert!(
            cfg.subscriptions
                .iter()
                .any(|s| s.id == "easylist-cookie" && !s.enabled)
        );

        // Writing v2 then re-reading reports no migration needed.
        fs::write(&path, serde_json::to_string_pretty(&cfg).unwrap()).unwrap();
        let (cfg2, needs_write2) = load_config_file(&path);
        assert!(!needs_write2);
        assert_eq!(cfg2.allowlist, cfg.allowlist);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn config_migrates_legacy_ublock_urls() {
        let dir = temp_dir("cfg-url");
        let path = dir.join("config.json");
        let mut cfg = GShieldConfig::default();
        for sub in &mut cfg.subscriptions {
            if sub.id == "ublock-filters" {
                sub.url =
                    "https://raw.githubusercontent.com/gorhill/uBlock/master/filters/filters.txt"
                        .to_string();
            }
            if sub.id == "ublock-badware" {
                sub.url =
                    "https://raw.githubusercontent.com/gorhill/uBlock/master/filters/badware.txt"
                        .to_string();
            }
        }
        fs::write(&path, serde_json::to_string_pretty(&cfg).unwrap()).unwrap();
        let (migrated, needs_write) = load_config_file(&path);
        assert!(needs_write);
        assert!(
            migrated
                .subscriptions
                .iter()
                .any(|s| s.id == "ublock-filters"
                    && s.url
                        == "https://raw.githubusercontent.com/uBlockOrigin/uAssets/master/filters/filters.txt")
        );
        assert!(
            migrated
                .subscriptions
                .iter()
                .any(|s| s.id == "ublock-badware"
                    && s.url
                        == "https://raw.githubusercontent.com/uBlockOrigin/uAssets/master/filters/badware.txt")
        );
        // The saved migrated config no longer needs rewriting.
        fs::write(&path, serde_json::to_string_pretty(&migrated).unwrap()).unwrap();
        let (_, needs_write_again) = load_config_file(&path);
        assert!(!needs_write_again);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn config_missing_uses_defaults() {
        let (cfg, needs_write) =
            load_config_file(Path::new("definitely-missing-gshield-config.json"));
        assert!(!needs_write);
        assert!(cfg.global_enabled);
        assert_eq!(cfg.subscriptions.len(), 5);
    }

    #[test]
    fn log_records_and_clears() {
        let engine = test_engine("log", GShieldConfig::default(), "||ads.example.com^\n");
        let res = engine.check_request(
            "https://ads.example.com/ad.js",
            "https://example.com/",
            "script",
            "get",
        );
        engine.log_block(
            3,
            "https://example.com/",
            "https://ads.example.com/ad.js",
            "script",
            &res,
        );
        let entries = engine.recent_log_json(10);
        let arr = entries.as_array().unwrap();
        assert_eq!(arr.len(), 1);
        assert_eq!(arr[0]["page_host"], "example.com");
        assert_eq!(arr[0]["action"], "blocked");
        assert_eq!(arr[0]["source"], "Test rules");
        engine.clear_log();
        assert!(engine.recent_log_json(10).as_array().unwrap().is_empty());
    }

    #[test]
    fn site_rules_validate_and_rebuild() {
        let dir = temp_dir("siterules");
        let cfg = GShieldConfig::default();
        let resources = Arc::new(resources::builtin_resources());
        let built = build_engine(&[], &resources);
        let inner = Arc::new(GShieldInner {
            dir: dir.clone(),
            persist: true,
            config: RwLock::new(cfg),
            engine: RwLock::new(built.engine),
            resources,
            source_names: RwLock::new(Vec::new()),
            rules_count: AtomicUsize::new(built.rules_count),
            meta: Mutex::new(ListMetaMap::new()),
            log: Mutex::new(BlockLog::new()),
            worker_tx: Mutex::new(None),
            updating: AtomicBool::new(false),
        });
        let engine = GShieldEngine { inner };
        assert!(engine.add_site_rule("example.com", ".ad-box").is_ok());
        // Duplicate is idempotent.
        assert!(engine.add_site_rule("example.com", ".ad-box").is_ok());
        assert_eq!(engine.site_rules().len(), 1);
        // Dangerous selectors rejected.
        assert!(
            engine
                .add_site_rule("example.com", "a{display:none}")
                .is_err()
        );
        assert!(engine.add_site_rule("example.com", "a@import").is_err());
        // Picker rule becomes a cosmetic selector for that host.
        let payload = engine.cosmetic_payload("https://example.com/");
        assert!(payload.selectors.iter().any(|s| s == ".ad-box"));
        assert!(engine.remove_site_rule("example.com", ".ad-box").is_ok());
        assert!(engine.site_rules().is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn custom_rules_save_and_apply() {
        let dir = temp_dir("custom");
        let cfg = GShieldConfig::default();
        let resources = Arc::new(resources::builtin_resources());
        let built = build_engine(&[], &resources);
        let inner = Arc::new(GShieldInner {
            dir: dir.clone(),
            persist: true,
            config: RwLock::new(cfg),
            engine: RwLock::new(built.engine),
            resources,
            source_names: RwLock::new(Vec::new()),
            rules_count: AtomicUsize::new(built.rules_count),
            meta: Mutex::new(ListMetaMap::new()),
            log: Mutex::new(BlockLog::new()),
            worker_tx: Mutex::new(None),
            updating: AtomicBool::new(false),
        });
        let engine = GShieldEngine { inner };
        engine.save_custom_rules("||custom-ads.example^\n").unwrap();
        assert!(engine.custom_rules().contains("custom-ads.example"));
        let res = engine.check_request(
            "https://custom-ads.example/x.js",
            "https://example.org/",
            "script",
            "get",
        );
        assert_eq!(res.action, LookupAction::Block);
        assert!(
            engine
                .save_custom_rules(&"x".repeat(MAX_CUSTOM_RULES_BYTES + 1))
                .is_err()
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn state_json_exposes_settings() {
        let engine = test_engine("state", GShieldConfig::default(), "||ads.example.com^\n");
        let state = engine.state_json();
        assert_eq!(state["global_enabled"], true);
        assert_eq!(state["features"]["network"], true);
        assert_eq!(state["features"]["redirect"], true);
        assert_eq!(state["subscriptions"].as_array().unwrap().len(), 5);
        assert!(state["log"].is_array());
    }
}
