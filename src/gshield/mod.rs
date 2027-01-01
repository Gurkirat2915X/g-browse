//! G-Shield: G-browse's built-in 3-layer ad & tracker blocker.
//!
//! - Layer 1: Network request blocking (domain + URL pattern + EasyList-lite
//!   rules: `||` anchors, `@@` exceptions, `$domain=` restrictions)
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

pub fn gshield_dir() -> PathBuf {
    app_data_dir().join("g-shield")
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

/// Upper bounds on stored network rules (built-in defaults + filters.txt
/// combined). `should_block` runs synchronously on the WebView2 UI thread
/// for EVERY subresource of EVERY tab, so runaway EasyList imports are
/// capped instead of allowed to stall browsing. Rules beyond a cap are
/// ignored with a one-time warning.
const MAX_BLOCKED_DOMAINS: usize = 50_000;
const MAX_BLOCKED_PATTERNS: usize = 20_000;

/// Page-host restriction parsed from an EasyList `$domain=a,b|~c` option:
/// the carrying rule only applies when the page host equals (or is a
/// subdomain of) an include entry, and never when it matches a
/// `~`-negated exclude entry.
#[derive(Default)]
struct DomainRestriction {
    includes: Vec<String>,
    excludes: Vec<String>,
}

impl DomainRestriction {
    fn matches_page_host(&self, page_host: Option<&str>) -> bool {
        // No page host (e.g. a malformed page URL) means the restriction
        // cannot be confirmed, so the rule must not block.
        let Some(host) = page_host else {
            return false;
        };
        if !self.excludes.is_empty() && host_matches_any(host, &self.excludes) {
            return false;
        }
        self.includes.is_empty() || host_matches_any(host, &self.includes)
    }
}

/// `||domain^$domain=…` — blocks `domain`, but only on restricted page hosts.
struct RestrictedDomain {
    domain: String,
    restriction: DomainRestriction,
}

/// `pattern$domain=…` — blocks URLs containing `pattern`, but only on
/// restricted page hosts.
struct RestrictedPattern {
    pattern: String,
    restriction: DomainRestriction,
}

#[derive(Default)]
struct GShieldState {
    global_enabled: bool,
    blocked_domains: HashSet<String>,
    blocked_patterns: Vec<String>,
    /// `$domain=`-restricted `||domain^` rules. Kept separate from
    /// `blocked_domains` so the hot unrestricted path stays a single
    /// hash-set lookup.
    restricted_domains: Vec<RestrictedDomain>,
    /// `$domain=`-restricted substring rules, kept separate for the same
    /// reason.
    restricted_patterns: Vec<RestrictedPattern>,
    /// EasyList `@@||domain^` exception hosts — requests to these are never
    /// blocked (checked before every block rule).
    exception_domains: HashSet<String>,
    allowlist: HashSet<String>,
}

/// True for EasyList/AdGuard cosmetic-selector syntax (`##`, `#@#`, `#?#`,
/// `#$#`, `#%#`, `#@%#`). These rules target DOM elements, not network
/// requests, so they can never match a request URL — drop them instead of
/// storing dead weight.
fn is_cosmetic_rule(rule: &str) -> bool {
    rule.contains("##")
        || rule.contains("#@#")
        || rule.contains("#?#")
        || rule.contains("#$#")
        || rule.contains("#%#")
        || rule.contains("#@%#")
}

/// Extracts the `$domain=a,b|~c` restriction from an EasyList option list.
///
/// Returns `None` when no usable `domain=` option is present — the caller
/// then treats the rule as unconstrained (today's behavior for all other
/// options). EasyList separates the entries with `|`, but comma-separated
/// entries also appear in the wild — both are accepted. The entry list runs
/// to the end of the option string: a trailing unknown option swallowed that
/// way can only add a phantom entry that never matches a real page host.
fn parse_domain_option(options: &str) -> Option<DomainRestriction> {
    let chunks: Vec<&str> = options.split(',').collect();
    let idx = chunks.iter().position(|c| c.starts_with("domain="))?;
    let joined = chunks[idx..].join(",");
    let value = joined.strip_prefix("domain=")?;

    let mut restriction = DomainRestriction::default();
    for entry in value.split([',', '|']) {
        let (negated, clean) = match entry.trim().strip_prefix('~') {
            Some(rest) => (true, rest.trim()),
            None => (false, entry.trim()),
        };
        if clean.is_empty() || clean.contains('*') {
            continue;
        }
        let domain = clean.to_lowercase();
        if negated {
            restriction.excludes.push(domain);
        } else {
            restriction.includes.push(domain);
        }
    }
    // A `$domain=` with no usable entries behaves as if it were absent.
    if restriction.includes.is_empty() && restriction.excludes.is_empty() {
        return None;
    }
    Some(restriction)
}

/// Parses EasyList-lite filter rules from `raw` into `state` (layered on
/// top of the built-in defaults `load()` has already inserted).
///
/// Supported rule forms:
/// - `||domain^`              block every request to `domain` (subdomains included)
/// - `@@||domain^`            exception: requests to `domain` are never blocked
/// - `<rule>$domain=a,b|~c`   the rule applies only on pages whose host is
///   (a subdomain of) `a`/`b`, never on `~`-negated hosts
/// - `substring` (5+ chars)   block any http(s) URL containing it
///
/// Skipped as dead weight that can never match a request: `!` comments,
/// `[...]` section headers, cosmetic rules, single-`|`-anchored or other
/// pipe-containing base rules (URLs cannot contain `|`), and
/// `*`-containing domains.
///
/// Other/unknown options (`$third-party`, `$script`, `image=`, …) keep the
/// historic behavior: the base rule applies and the option is ignored.
fn parse_filter_rules(raw: &str, state: &mut GShieldState) {
    let mut warned_domain_cap = false;
    let mut warned_pattern_cap = false;

    for line in raw.lines() {
        let rule = line.trim();
        if rule.is_empty() || rule.starts_with('!') || rule.starts_with('[') {
            continue;
        }
        if is_cosmetic_rule(rule) {
            continue;
        }

        // `@@||domain^` exceptions whitelist a request host (checked with
        // dot-boundary suffix semantics in `should_block`). Any other `@@`
        // form stays ignored exactly as before.
        if let Some(rest) = rule.strip_prefix("@@") {
            if let Some(domain_part) = rest.strip_prefix("||") {
                let domain = domain_part
                    .split(['^', '/', '$'])
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_lowercase();
                if !domain.is_empty() && !domain.contains('*') && !domain.contains('|') {
                    state.exception_domains.insert(domain);
                }
            }
            continue;
        }

        // Everything before the first `$` is the base rule; the rest is an
        // option list (`domain=`, `third-party`, …).
        let (base, options) = rule.split_once('$').unwrap_or((rule, ""));

        if let Some(domain_part) = base.strip_prefix("||") {
            let domain = domain_part
                .split(['^', '/'])
                .next()
                .unwrap_or("")
                .trim()
                .to_lowercase();
            // `*` wildcards and stray pipes can never match a real host.
            if domain.is_empty() || domain.contains('*') || domain.contains('|') {
                continue;
            }
            if state.blocked_domains.len() + state.restricted_domains.len() >= MAX_BLOCKED_DOMAINS {
                warn_rule_cap_once(&mut warned_domain_cap, "domain", MAX_BLOCKED_DOMAINS);
                continue;
            }
            match parse_domain_option(options) {
                Some(restriction) => state.restricted_domains.push(RestrictedDomain {
                    domain,
                    restriction,
                }),
                None => {
                    state.blocked_domains.insert(domain);
                }
            }
        } else {
            // Single-`|`-anchored rules (`|http://ads.`) — and any other
            // pipe-containing base — can never match a URL.
            if base.contains('|') {
                continue;
            }
            let pattern = base.trim().to_lowercase();
            if pattern.len() < 5 {
                continue;
            }
            if state.blocked_patterns.len() + state.restricted_patterns.len()
                >= MAX_BLOCKED_PATTERNS
            {
                warn_rule_cap_once(&mut warned_pattern_cap, "pattern", MAX_BLOCKED_PATTERNS);
                continue;
            }
            match parse_domain_option(options) {
                Some(restriction) => state.restricted_patterns.push(RestrictedPattern {
                    pattern,
                    restriction,
                }),
                None => state.blocked_patterns.push(pattern),
            }
        }
    }
}

/// Prints the one-time rule-cap warning (at most once per category per
/// `load()`).
fn warn_rule_cap_once(warned: &mut bool, kind: &str, cap: usize) {
    if *warned {
        return;
    }
    *warned = true;
    eprintln!("g-shield: {cap} {kind}-rule cap reached; further {kind} rules are ignored");
}

/// Thread-safe G-Shield engine shared across all tabs.
#[derive(Clone)]
pub struct GShieldEngine {
    state: Arc<RwLock<GShieldState>>,
    config_path: PathBuf,
}

impl GShieldEngine {
    pub fn load() -> Self {
        let dir = gshield_dir();
        let _ = fs::create_dir_all(&dir);
        let config_path = dir.join("config.json");
        let filters_path = dir.join("filters.txt");

        let mut state = GShieldState {
            global_enabled: true,
            ..Default::default()
        };

        for d in rules::DEFAULT_BLOCKED_DOMAINS {
            state.blocked_domains.insert((*d).to_lowercase());
        }
        for p in rules::DEFAULT_BLOCKED_PATTERNS {
            state.blocked_patterns.push((*p).to_lowercase());
        }

        // Load optional user / EasyList-lite rules from `%LOCALAPPDATA%\g-browse\g-shield\filters.txt`.
        if let Ok(raw) = fs::read_to_string(&filters_path) {
            parse_filter_rules(&raw, &mut state);
        } else {
            let starter = "! G-Shield custom filter rules - one per line, EasyList-lite semantics:\n\
                           !\n\
                           !   ||domain^                     block every request to `domain` and its subdomains\n\
                           !   ||domain^$domain=a.com|~b.com block `domain` only on pages whose host is `a.com`\n\
                           !                                 (or a subdomain), never on `~b.com` pages\n\
                           !   @@||domain^                   exception: requests to `domain` are never blocked\n\
                           !   substring (5+ characters)     block any http(s) URL containing the substring\n\
                           !\n\
                           !   `!` lines are comments; `[Adblock Plus]` headers are ignored. Cosmetic\n\
                           !   rules (##, #@#, #?#, ...), * wildcards, and |-anchored rules are skipped.\n\
                           !   Other options ($third-party, $script, ...) are ignored: the base rule\n\
                           !   still applies.\n\
                           !   Caps: at most 50000 domain rules and 20000 substring rules are kept\n\
                           !   (built-ins + this file combined); further rules are ignored.\n\
                           !\n\
                           ! Examples:\n\
                           ! ||ads.example.com^\n\
                           ! ||tracker.example.net^$domain=videos.example.net\n\
                           ! @@||cdn.example.com^\n\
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
            .map(|g| {
                g.blocked_domains.len()
                    + g.blocked_patterns.len()
                    + g.restricted_domains.len()
                    + g.restricted_patterns.len()
            })
            .unwrap_or(0)
    }

    /// Test-only constructor: builds an engine from explicit state without
    /// touching `%LOCALAPPDATA%\g-browse` or the filesystem.
    #[cfg(test)]
    fn from_parts(state: GShieldState) -> Self {
        Self {
            state: Arc::new(RwLock::new(state)),
            config_path: PathBuf::new(),
        }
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

        // The page host is only needed when a per-site rule exists — skip
        // the extraction/allocation entirely on the common unrestricted
        // path (this runs on the UI thread for every subresource).
        let page_host = if guard.allowlist.is_empty()
            && guard.restricted_domains.is_empty()
            && guard.restricted_patterns.is_empty()
        {
            None
        } else {
            extract_host(page_url)
        };

        // Site allowlist: G-Shield is off for this site entirely.
        if let Some(host) = page_host.as_deref()
            && !guard.allowlist.is_empty()
            && host_matches_set(host, &guard.allowlist)
        {
            return false;
        }

        let lower = request_url.to_lowercase();
        let req_host = extract_host_slice(&lower);

        // EasyList `@@||domain^` exceptions: a request host listed here is
        // never blocked — checked BEFORE every block rule below.
        if let Some(host) = req_host
            && !guard.exception_domains.is_empty()
            && host_matches_set(host, &guard.exception_domains)
        {
            return false;
        }

        // Unrestricted rules: hash-set domain lookup + linear pattern scan.
        if let Some(host) = req_host
            && host_matches_set(host, &guard.blocked_domains)
        {
            return true;
        }
        if guard.blocked_patterns.iter().any(|p| lower.contains(p)) {
            return true;
        }

        // `$domain=`-restricted rules: small vectors, only touched when a
        // user filter actually uses the option.
        if let Some(host) = req_host {
            for rule in &guard.restricted_domains {
                if host_matches_domain(host, &rule.domain)
                    && rule.restriction.matches_page_host(page_host.as_deref())
                {
                    return true;
                }
            }
        }
        for rule in &guard.restricted_patterns {
            if rule.restriction.matches_page_host(page_host.as_deref())
                && lower.contains(&rule.pattern)
            {
                return true;
            }
        }

        false
    }
}

/// Zero-allocation host slice extractor for already-lowercased URLs.
fn extract_host_slice(lower_url: &str) -> Option<&str> {
    let rest = lower_url
        .split_once("://")
        .map(|(_, after)| after)
        .unwrap_or(lower_url);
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

/// Dot-boundary suffix match of `host` against a single `domain` — the
/// single-rule equivalent of `host_matches_set` (`sub.example.com` matches
/// `example.com`; `evilexample.com` does not).
fn host_matches_domain(host: &str, domain: &str) -> bool {
    host == domain
        || host
            .strip_suffix(domain)
            .is_some_and(|prefix| prefix.ends_with('.'))
}

/// `host_matches_domain` across a whole restriction list.
fn host_matches_any(host: &str, domains: &[String]) -> bool {
    domains.iter().any(|d| host_matches_domain(host, d))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds an engine purely from filter-rule text — no files, no network,
    /// none of the built-in defaults.
    fn engine_from_rules(rules: &str) -> GShieldEngine {
        let mut state = GShieldState {
            global_enabled: true,
            ..Default::default()
        };
        parse_filter_rules(rules, &mut state);
        GShieldEngine::from_parts(state)
    }

    #[test]
    fn host_matches_set_dot_boundary() {
        let set: HashSet<String> = ["doubleclick.net".to_string()].into_iter().collect();
        // Exact match.
        assert!(host_matches_set("doubleclick.net", &set));
        // Subdomain match.
        assert!(host_matches_set("ads.doubleclick.net", &set));
        // Fake suffix must NOT match.
        assert!(!host_matches_set("evildoubleclick.net", &set));
        // The domain as a prefix of another host must NOT match.
        assert!(!host_matches_set("doubleclick.net.evil.com", &set));
    }

    #[test]
    fn host_matches_domain_dot_boundary() {
        assert!(host_matches_domain("tracker.net", "tracker.net"));
        assert!(host_matches_domain("a.b.tracker.net", "tracker.net"));
        assert!(!host_matches_domain("xtracker.net", "tracker.net"));
    }

    #[test]
    fn parse_skips_headers_comments_and_lowercases() {
        let e = engine_from_rules("[Adblock Plus]\n! a comment\n||Ads.Example.COM^\n");
        let g = e.state.read().unwrap();
        assert_eq!(g.blocked_domains.len(), 1);
        assert!(g.blocked_domains.contains("ads.example.com"));
    }

    #[test]
    fn parse_exception_rules() {
        let e = engine_from_rules("@@||Allowed.COM^\n");
        let g = e.state.read().unwrap();
        assert!(g.exception_domains.contains("allowed.com"));
        assert!(g.blocked_domains.is_empty());
    }

    #[test]
    fn parse_domain_restricted_rule() {
        let e = engine_from_rules("||Tracker.net^$domain=SiteA.com|~bad.sitea.com\n");
        let g = e.state.read().unwrap();
        // Must NOT become a global block of tracker.net.
        assert!(g.blocked_domains.is_empty());
        assert_eq!(g.restricted_domains.len(), 1);
        let r = &g.restricted_domains[0];
        assert_eq!(r.domain, "tracker.net");
        assert_eq!(r.restriction.includes, vec!["sitea.com".to_string()]);
        assert_eq!(r.restriction.excludes, vec!["bad.sitea.com".to_string()]);
    }

    #[test]
    fn parse_unknown_options_fall_back_to_base_rule() {
        let e = engine_from_rules("||optioned.net^$third-party\n/banner/$script\n");
        let g = e.state.read().unwrap();
        assert!(g.blocked_domains.contains("optioned.net"));
        assert!(g.blocked_patterns.contains(&"/banner/".to_string()));
        assert!(g.restricted_domains.is_empty());
        assert!(g.restricted_patterns.is_empty());
    }

    #[test]
    fn parse_rejects_unmatchable_rules() {
        let e = engine_from_rules(
            "|http://ads.\n\
             example.com#@#.ad\n\
             example.com##.ad\n\
             ||wild*card.com^\n\
             ||pi|pe.com^\n",
        );
        let g = e.state.read().unwrap();
        assert!(g.blocked_domains.is_empty());
        assert!(g.blocked_patterns.is_empty());
        assert!(g.exception_domains.is_empty());
    }

    #[test]
    fn domain_restricted_rule_blocks_only_on_matching_pages() {
        let e = engine_from_rules("||tracker.net^$domain=SiteA.com\n");
        // Listed page host (and subdomains) → blocked.
        assert!(e.should_block("https://tracker.net/x", "https://sitea.com/"));
        assert!(e.should_block("https://tracker.net/x", "https://sub.sitea.com/"));
        // Subdomains of the blocked host too.
        assert!(e.should_block("https://cdn.tracker.net/x", "https://sitea.com/"));
        // Unlisted page hosts → NOT blocked (no global over-blocking).
        assert!(!e.should_block("https://tracker.net/x", "https://other.com/"));
        assert!(!e.should_block("https://tracker.net/x", "https://sitea.com.evil.net/"));
    }

    #[test]
    fn domain_restriction_negation_excludes_pages() {
        let e = engine_from_rules("||tracker.net^$domain=sitea.com|~bad.sitea.com\n");
        assert!(e.should_block("https://tracker.net/x", "https://good.sitea.com/"));
        assert!(!e.should_block("https://tracker.net/x", "https://bad.sitea.com/"));
        assert!(!e.should_block("https://tracker.net/x", "https://sub.bad.sitea.com/"));
    }

    #[test]
    fn negation_only_domain_option_applies_everywhere_else() {
        let e = engine_from_rules("||tracker.net^$domain=~private.com\n");
        assert!(e.should_block("https://tracker.net/x", "https://anywhere.com/"));
        assert!(!e.should_block("https://tracker.net/x", "https://private.com/"));
        assert!(!e.should_block("https://tracker.net/x", "https://sub.private.com/"));
    }

    #[test]
    fn restricted_pattern_blocks_only_on_matching_pages() {
        let e = engine_from_rules("/trackerpixel/$domain=siteb.com\n");
        assert!(e.should_block(
            "https://cdn.example.com/img/trackerpixel/a.gif",
            "https://siteb.com/"
        ));
        assert!(e.should_block(
            "https://cdn.example.com/img/trackerpixel/a.gif",
            "https://sub.siteb.com/"
        ));
        assert!(!e.should_block(
            "https://cdn.example.com/img/trackerpixel/a.gif",
            "https://elsewhere.com/"
        ));
    }

    #[test]
    fn exception_set_bypasses_domain_and_pattern_blocking() {
        // Same host in both the block and exception sets (as real EasyLists
        // do): the exception wins.
        let e = engine_from_rules("||blocked.com^\n@@||blocked.com^\n/pagead/\n");
        assert!(!e.should_block("https://blocked.com/x", "https://page.com/"));
        // Exceptions cover subdomains of the whitelisted host.
        let e2 = engine_from_rules("||cdn.allowed.com^\n@@||allowed.com^\n");
        assert!(!e2.should_block("https://cdn.allowed.com/x", "https://page.com/"));
        // Exceptions also beat substring patterns.
        let e3 = engine_from_rules("/pagead/\n@@||blocked.com^\n");
        assert!(!e3.should_block("https://blocked.com/pagead/x", "https://page.com/"));
        // Control: without the exception, the pattern still blocks.
        assert!(e.should_block("https://other.com/pagead/x", "https://page.com/"));
    }

    #[test]
    fn site_allowlist_behavior_unchanged() {
        let mut state = GShieldState {
            global_enabled: true,
            ..Default::default()
        };
        state.blocked_domains.insert("doubleclick.net".to_string());
        state.allowlist.insert("trusted.com".to_string());
        let e = GShieldEngine::from_parts(state);
        assert!(!e.should_block("https://doubleclick.net/x", "https://trusted.com/"));
        assert!(!e.should_block("https://doubleclick.net/x", "https://sub.trusted.com/"));
        assert!(e.should_block("https://doubleclick.net/x", "https://news.com/"));
    }

    #[test]
    fn rule_caps_are_enforced() {
        let mut rules = String::new();
        for i in 0..(MAX_BLOCKED_DOMAINS + 10) {
            rules.push_str(&format!("||cap{i}.example.com^\n"));
        }
        let mut state = GShieldState::default();
        parse_filter_rules(&rules, &mut state);
        assert_eq!(state.blocked_domains.len(), MAX_BLOCKED_DOMAINS);
        assert!(state.restricted_domains.is_empty());

        let mut rules = String::new();
        for i in 0..(MAX_BLOCKED_PATTERNS + 10) {
            rules.push_str(&format!("/cappattern{i}/\n"));
        }
        let mut state = GShieldState::default();
        parse_filter_rules(&rules, &mut state);
        assert_eq!(state.blocked_patterns.len(), MAX_BLOCKED_PATTERNS);
        assert!(state.restricted_patterns.is_empty());
    }
}
