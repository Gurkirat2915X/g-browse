//! In-memory blocked-request ring buffer (session-only, never persisted).

use std::collections::VecDeque;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

pub const BLOCK_LOG_CAP: usize = 500;
const MAX_URL_LEN: usize = 512;

#[derive(Clone, Debug)]
pub struct BlockLogEntry {
    pub timestamp: u64,
    pub tab_id: u64,
    pub page_host: String,
    pub url: String,
    pub resource_type: String,
    pub action: &'static str, // "blocked" | "redirected"
    pub rule: Option<String>,
    pub source: Option<String>,
}

impl BlockLogEntry {
    pub fn to_json(&self) -> Value {
        json!({
            "ts": self.timestamp,
            "tab_id": self.tab_id,
            "page_host": self.page_host,
            "url": self.url,
            "resource_type": self.resource_type,
            "action": self.action,
            "rule": self.rule,
            "source": self.source,
        })
    }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn truncate_url(url: &str) -> String {
    if url.chars().count() <= MAX_URL_LEN {
        return url.to_string();
    }
    let mut out: String = url.chars().take(MAX_URL_LEN).collect();
    out.push('…');
    out
}

pub struct BlockLog {
    entries: VecDeque<BlockLogEntry>,
}

impl Default for BlockLog {
    fn default() -> Self {
        Self::new()
    }
}

impl BlockLog {
    pub fn new() -> Self {
        Self {
            entries: VecDeque::with_capacity(64),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        tab_id: u64,
        page_host: &str,
        url: &str,
        resource_type: &str,
        action: &'static str,
        rule: Option<&str>,
        source: Option<&str>,
    ) {
        if self.entries.len() >= BLOCK_LOG_CAP {
            self.entries.pop_front();
        }
        self.entries.push_back(BlockLogEntry {
            timestamp: now_secs(),
            tab_id,
            page_host: page_host.to_string(),
            url: truncate_url(url),
            resource_type: resource_type.to_string(),
            action,
            rule: rule.map(|s| s.to_string()),
            source: source.map(|s| s.to_string()),
        });
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Newest entries first, capped at the ring buffer size.
    pub fn recent(&self, limit: usize) -> Vec<Value> {
        self.entries
            .iter()
            .rev()
            .take(limit)
            .map(BlockLogEntry::to_json)
            .collect()
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.entries.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_buffer_caps_and_clears() {
        let mut log = BlockLog::new();
        for i in 0..(BLOCK_LOG_CAP + 25) {
            log.push(
                1,
                "example.com",
                &format!("https://ads.example/{i}"),
                "script",
                "blocked",
                Some("||ads.example^"),
                None,
            );
        }
        assert_eq!(log.len(), BLOCK_LOG_CAP);
        let recent = log.recent(3);
        assert_eq!(recent.len(), 3);
        // newest first
        assert_eq!(
            recent[0]["url"],
            format!("https://ads.example/{}", BLOCK_LOG_CAP + 24)
        );
        log.clear();
        assert_eq!(log.len(), 0);
        assert!(log.recent(10).is_empty());
    }

    #[test]
    fn long_urls_are_truncated() {
        let mut log = BlockLog::new();
        let long = format!("https://example.com/{}", "a".repeat(2000));
        log.push(7, "example.com", &long, "image", "blocked", None, None);
        let recent = log.recent(1);
        let url = recent[0]["url"].as_str().unwrap();
        assert!(url.chars().count() <= MAX_URL_LEN + 1);
    }
}
