//! Built-in G-Shield rule source + scriptlet/redirect resource bundle.

use std::sync::OnceLock;

use adblock::resources::Resource;

use super::rules::{DEFAULT_BLOCKED_DOMAINS, DEFAULT_BLOCKED_PATTERNS};

const RESOURCES_JSON: &str = include_str!("../../assets/gshield/resources.json");

/// uBlock Origin 1.78.2 scriptlet + redirect resources, converted to
/// adblock-rust `Resource` JSON by `scripts/build-ubo-resources.mjs`.
pub fn builtin_resources() -> Vec<Resource> {
    static CACHE: OnceLock<Vec<Resource>> = OnceLock::new();
    CACHE
        .get_or_init(|| serde_json::from_str::<Vec<Resource>>(RESOURCES_JSON).unwrap_or_default())
        .clone()
}

/// G-Shield's built-in filter rules in standard Adblock Plus syntax, derived
/// from the curated default domain/pattern lists.
pub fn builtin_rules() -> String {
    let mut out = String::from("! G-Shield built-in rules\n");
    for domain in DEFAULT_BLOCKED_DOMAINS {
        out.push_str("||");
        out.push_str(domain);
        out.push_str("^\n");
    }
    for pattern in DEFAULT_BLOCKED_PATTERNS {
        // Wrapping in `*` keeps these generic wildcard rules (never regexes,
        // even when the pattern starts and ends with `/`).
        out.push('*');
        out.push_str(pattern);
        out.push_str("*\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resources_bundle_parses() {
        let resources = builtin_resources();
        assert!(resources.len() > 150, "got {}", resources.len());
        assert!(resources.iter().any(|r| r.name == "set-constant.js"));
        assert!(resources.iter().any(|r| r.name == "noop.js"));
        assert!(resources.iter().any(|r| r.name == "1x1.gif"));
    }

    #[test]
    fn builtin_rules_cover_defaults() {
        let rules = builtin_rules();
        assert!(rules.contains("||doubleclick.net^"));
        assert!(rules.contains("*google_ad_client=*"));
        assert!(rules.contains("*/pagead/*"));
    }
}
