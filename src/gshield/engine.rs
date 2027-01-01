//! Builds a fresh `adblock::Engine` from ordered rule sources.
//!
//! Building is pure CPU work (~100-150 ms for EasyList + EasyPrivacy), so it
//! runs on the G-Shield worker thread after startup; only the fast built-in
//! source set is built synchronously during load.

use std::sync::Arc;

use adblock::Engine;
use adblock::lists::{FilterSet, ParseOptions};
use adblock::resources::Resource;

/// One rule list fed into the engine, in order. The index in the source slice
/// is the adblock-rust `source_index` used for matched-rule attribution.
pub struct RuleSource {
    /// Human-readable name shown in the blocked log / settings.
    pub name: String,
    /// Subscription id when this source is a downloadable filter list.
    pub list_id: Option<String>,
    pub text: String,
}

pub struct BuiltEngine {
    pub engine: Arc<Engine>,
    pub rules_count: usize,
    /// Rule counts per source, aligned with the input source slice.
    /// First tuple item is the source name; counts are (network, cosmetic).
    pub source_counts: Vec<(String, u32, u32)>,
}

pub fn build_engine(sources: &[RuleSource], resources: &[Resource]) -> BuiltEngine {
    // debug = true keeps raw rule text + source/line locations on match
    // results, which the blocked log needs. Costs ~12 ms extra build time.
    let mut set = FilterSet::new(true);
    let total = sources.len();
    for source in sources {
        set.add_filter_list(source.text.clone(), ParseOptions::default());
    }

    let mut engine = Engine::new_with_filter_set(set);
    engine.use_resources(resources.iter().cloned());
    // debug-info feature gives per-source network/cosmetic rule counts.
    let info = engine.get_debug_info();

    let mut source_counts = Vec::with_capacity(total);
    let mut rules_count = 0usize;
    for (i, source) in sources.iter().enumerate() {
        let (net, cos) = info
            .source_info
            .get(i)
            .map(|s| (s.network_filter_count, s.cosmetic_filter_count))
            .unwrap_or((0, 0));
        rules_count += net as usize + cos as usize;
        source_counts.push((source.name.clone(), net, cos));
    }

    BuiltEngine {
        engine: Arc::new(engine),
        rules_count,
        source_counts,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gshield::resources::builtin_resources;

    fn source(name: &str, text: &str) -> RuleSource {
        RuleSource {
            name: name.to_string(),
            list_id: None,
            text: text.to_string(),
        }
    }

    #[test]
    fn counts_align_with_source_order() {
        let resources = builtin_resources();
        let built = build_engine(
            &[
                source("empty", ""),
                source("one", "||ads.example.com^\nexample.com##.ad-banner\n"),
                source("two", "||tracker.example.net^\n"),
            ],
            &resources,
        );
        assert_eq!(built.source_counts.len(), 3);
        assert_eq!(built.source_counts[0].1, 0);
        assert_eq!(built.source_counts[1].1, 1);
        assert_eq!(built.source_counts[1].2, 1);
        assert_eq!(built.source_counts[2].1, 1);
        assert_eq!(built.rules_count, 3);
    }
}
