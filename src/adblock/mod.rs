//! G-block: G-browse's built-in 3-layer ad & tracker blocker.
//!
//! - Layer 1: Network request blocking (domain + URL pattern + optional EasyList-lite rules)
//! - Layer 2: Cosmetic CSS filtering (hides ad slots & promoted cards)
//! - Layer 3: YouTube scriptlets (strips `adPlacements`/`playerAds`/`adSlots` + fallback skip)
//!
//! Platform hooks:
//! - Windows: `windows.rs` (WebView2 `WebResourceRequested` + `AddScriptToExecuteOnDocumentCreated`)
//! - macOS / Linux: future `WKContentRuleList` / `WebKitUserContentFilterStore` hooks

mod rules;
#[cfg(target_os = "windows")]
pub mod windows;

use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use serde_json::{Value, json};

use crate::storage::app_data_dir;

pub use rules::COSMETIC_AND_SCRIPTLET_JS;

pub fn gblock_dir() -> PathBuf {
    app_data_dir().join("g-block")
}

/// Extracts a lowercase host from a URL string without external crates.
pub fn extract_host(url: &str) -> Option<String> {
    let rest = url
        .split_once("://")
        .map(|(_, after)| after)
        .unwrap_or(url);
    let authority = rest.split(['/', '?', '#']).next()?;
    let host_port = authority.rsplit_once('@').map(|(_, h)| h).unwrap_or(authority);
    let host = if host_port.starts_with('[') {
        host_port.split(']').next()?.trim_start_matches('[')
    } else {
        host_port.split(':').next()?
    };
    let clean = host.trim().to_lowercase();
    if clean.is_empty() {
        None
    } else {
        Some(clean)
    }
}

#[derive(Default)]
struct GBlockState {
    global_enabled: bool,
    blocked_domains: HashSet<String>,
    blocked_patterns: Vec<String>,
    allowlist: HashSet<String>,
}

/// Thread-safe G-block engine shared across all tabs.
#[derive(Clone)]
pub struct GBlockEngine {
    state: Arc<RwLock<GBlockState>>,
    config_path: PathBuf,
}

impl GBlockEngine {
    pub fn load() -> Self {
        let dir = gblock_dir();
        let _ = fs::create_dir_all(&dir);
        let config_path = dir.join("config.json");
        let filters_path = dir.join("filters.txt");

        let mut state = GBlockState {
            global_enabled: true,
            ..Default::default()
        };

        for d in rules::DEFAULT_BLOCKED_DOMAINS {
            state.blocked_domains.insert((*d).to_lowercase());
        }
        for p in rules::DEFAULT_BLOCKED_PATTERNS {
            state.blocked_patterns.push((*p).to_lowercase());
        }

        // Load optional user / EasyList-lite rules from `%LOCALAPPDATA%\g-browse\g-block\filters.txt`.
        if let Ok(raw) = fs::read_to_string(&filters_path) {
            for line in raw.lines() {
                let rule = line.trim();
                if rule.is_empty() || rule.starts_with('!') || rule.starts_with('[') {
                    continue;
                }
                if let Some(domain_part) = rule.strip_prefix("||") {
                    let domain = domain_part
                        .split(['^', '/', '$'])
                        .next()
                        .unwrap_or("")
                        .trim()
                        .to_lowercase();
                    if !domain.is_empty() && !domain.contains('*') {
                        state.blocked_domains.insert(domain);
                    }
                } else if !rule.starts_with("@@") && !rule.contains("##") && !rule.contains("#?#") {
                    let pattern = rule.split('$').next().unwrap_or("").trim().to_lowercase();
                    if pattern.len() >= 5 {
                        state.blocked_patterns.push(pattern);
                    }
                }
            }
        } else {
            let starter = "! Add custom G-block rules here (one per line)\n\
                           ! Examples:\n\
                           ! ||ads.example.com^\n\
                           ! /banner-ad/\n";
            let _ = fs::write(&filters_path, starter);
        }

        // Load saved global toggle & per-site allowlist.
        if let Ok(raw) = fs::read_to_string(&config_path)
            && let Ok(val) = serde_json::from_str::<Value>(&raw)
        {
            if let Some(enabled) = val.get("global_enabled").and_then(Value::as_bool) {
                state.global_enabled = enabled;
            }
            if let Some(arr) = val.get("allowlist").and_then(Value::as_array) {
                for item in arr {
                    if let Some(domain) = item.as_str() {
                        let clean = domain.trim().to_lowercase();
                        if !clean.is_empty() {
                            state.allowlist.insert(clean);
                        }
                    }
                }
            }
        }

        Self {
            state: Arc::new(RwLock::new(state)),
            config_path,
        }
    }

    pub fn is_global_enabled(&self) -> bool {
        self.state.read().map(|g| g.global_enabled).unwrap_or(true)
    }

    pub fn toggle_global(&self) -> bool {
        let (enabled, snapshot) = {
            let Ok(mut guard) = self.state.write() else {
                return true;
            };
            guard.global_enabled = !guard.global_enabled;
            let mut list: Vec<String> = guard.allowlist.iter().cloned().collect();
            list.sort();
            (guard.global_enabled, list)
        };
        let payload = json!({ "global_enabled": enabled, "allowlist": snapshot });
        if let Ok(data) = serde_json::to_string_pretty(&payload) {
            let _ = fs::write(&self.config_path, data);
        }
        enabled
    }

    pub fn is_site_enabled(&self, page_url: &str) -> bool {
        let Ok(guard) = self.state.read() else {
            return true;
        };
        if !guard.global_enabled {
            return false;
        }
        let Some(host) = extract_host(page_url) else {
            return true;
        };
        !host_matches_set(&host, &guard.allowlist)
    }

    pub fn toggle_site(&self, page_url: &str) -> bool {
        let Some(host) = extract_host(page_url) else {
            return true;
        };
        let (global_enabled, enabled, snapshot) = {
            let Ok(mut guard) = self.state.write() else {
                return true;
            };
            let enabled = if guard.allowlist.remove(&host) {
                true
            } else {
                guard.allowlist.insert(host);
                false
            };
            let mut list: Vec<String> = guard.allowlist.iter().cloned().collect();
            list.sort();
            (guard.global_enabled, enabled, list)
        };

        let payload = json!({ "global_enabled": global_enabled, "allowlist": snapshot });
        if let Ok(data) = serde_json::to_string_pretty(&payload) {
            let _ = fs::write(&self.config_path, data);
        }
        enabled
    }

    pub fn rules_count(&self) -> usize {
        self.state
            .read()
            .map(|g| g.blocked_domains.len() + g.blocked_patterns.len())
            .unwrap_or(0)
    }

    pub fn allowlist_js(&self) -> String {
        let list: Vec<String> = self
            .state
            .read()
            .map(|g| g.allowlist.iter().cloned().collect())
            .unwrap_or_default();
        let encoded = serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_string());
        format!("window.__gblockAllowlist = {encoded};")
    }

    /// Returns true if `request_url` should be blocked when loading on `page_url`.
    pub fn should_block(&self, request_url: &str, page_url: &str) -> bool {
        if !(request_url.starts_with("http://") || request_url.starts_with("https://")) {
            return false;
        }
        let Ok(guard) = self.state.read() else {
            return false;
        };
        if !guard.global_enabled {
            return false;
        }

        if !guard.allowlist.is_empty()
            && let Some(page_host) = extract_host(page_url)
            && host_matches_set(&page_host, &guard.allowlist)
        {
            return false;
        }

        let lower = request_url.to_lowercase();
        if let Some(req_host) = extract_host_slice(&lower)
            && host_matches_set(req_host, &guard.blocked_domains)
        {
            return true;
        }

        guard.blocked_patterns.iter().any(|p| lower.contains(p))
    }
}

/// Zero-allocation host slice extractor for already-lowercased URLs.
fn extract_host_slice(lower_url: &str) -> Option<&str> {
    let rest = lower_url
        .split_once("://")
        .map(|(_, after)| after)
        .unwrap_or(lower_url);
    let authority = rest.split(['/', '?', '#']).next()?;
    let host_port = authority.rsplit_once('@').map(|(_, h)| h).unwrap_or(authority);
    let host = if host_port.starts_with('[') {
        host_port.split(']').next()?.trim_start_matches('[')
    } else {
        host_port.split(':').next()?
    };
    let clean = host.trim();
    (!clean.is_empty()).then_some(clean)
}

fn host_matches_set(host: &str, set: &HashSet<String>) -> bool {
    let mut current = host;
    loop {
        if set.contains(current) {
            return true;
        }
        match current.split_once('.') {
            Some((_, rest)) => current = rest,
            None => return false,
        }
    }
}
