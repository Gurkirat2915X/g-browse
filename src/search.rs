//! Search engine preferences, preset definitions, URL building and
//! suggestion-endpoint parsing.

use std::sync::Mutex;

use serde_json::{Value, json};

static ACTIVE_SEARCH: Mutex<Option<SearchEngine>> = Mutex::new(None);

pub fn set_active(engine: SearchEngine) {
    if let Ok(mut slot) = ACTIVE_SEARCH.lock() {
        *slot = Some(engine);
    }
}

pub fn active() -> SearchEngine {
    ACTIVE_SEARCH
        .lock()
        .ok()
        .and_then(|slot| slot.clone())
        .unwrap_or_else(default_google)
}

pub fn init_script() -> String {
    let payload = to_json(&active());
    format!("window.__gbrowseInitialSearchEngine = {payload};")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchEngine {
    pub id: String,
    pub name: String,
    /// URL template containing `%s` for the percent-encoded query.
    pub search_url: String,
    /// Optional autocomplete URL template containing `%s`.
    pub suggest_url: Option<String>,
    pub custom: bool,
}

pub fn percent_encode_query(input: &str) -> String {
    let mut out = String::new();
    for b in input.as_bytes() {
        match *b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char);
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub fn validate_search_template(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err("Search URL is required".to_string());
    }
    if !trimmed.contains("%s") {
        return Err("Search URL must contain %s where the query goes".to_string());
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("https://") {
        return Ok(());
    }
    if lower.starts_with("http://localhost")
        || lower.starts_with("http://127.0.0.1")
        || lower.starts_with("http://[::1]")
    {
        return Ok(());
    }
    Err("Search URL must use HTTPS".to_string())
}

pub fn validate_suggest_template(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    if !trimmed.contains("%s") {
        return Err("Suggestions URL must contain %s where the query goes".to_string());
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("https://")
        || lower.starts_with("http://localhost")
        || lower.starts_with("http://127.0.0.1")
    {
        return Ok(());
    }
    Err("Suggestions URL must use HTTPS".to_string())
}

pub fn fmt_template(template: &str, query: &str) -> String {
    template.replace("%s", &percent_encode_query(query))
}

pub fn presets() -> Vec<SearchEngine> {
    vec![
        SearchEngine {
            id: "google".into(),
            name: "Google".into(),
            search_url: "https://www.google.com/search?q=%s".into(),
            suggest_url: Some(
                "https://suggestqueries.google.com/complete/search?client=firefox&hl=en&q=%s"
                    .into(),
            ),
            custom: false,
        },
        SearchEngine {
            id: "bing".into(),
            name: "Bing".into(),
            search_url: "https://www.bing.com/search?q=%s".into(),
            suggest_url: Some("https://api.bing.com/osjson.aspx?query=%s".into()),
            custom: false,
        },
        SearchEngine {
            id: "duckduckgo".into(),
            name: "DuckDuckGo".into(),
            search_url: "https://duckduckgo.com/?q=%s".into(),
            suggest_url: Some("https://duckduckgo.com/ac/?q=%s&type=list".into()),
            custom: false,
        },
        SearchEngine {
            id: "brave".into(),
            name: "Brave Search".into(),
            search_url: "https://search.brave.com/search?q=%s".into(),
            suggest_url: None,
            custom: false,
        },
        SearchEngine {
            id: "startpage".into(),
            name: "Startpage".into(),
            search_url: "https://www.startpage.com/sp/search?query=%s".into(),
            suggest_url: None,
            custom: false,
        },
        SearchEngine {
            id: "ecosia".into(),
            name: "Ecosia".into(),
            search_url: "https://www.ecosia.org/search?q=%s".into(),
            suggest_url: None,
            custom: false,
        },
        SearchEngine {
            id: "yahoo".into(),
            name: "Yahoo".into(),
            search_url: "https://search.yahoo.com/search?p=%s".into(),
            suggest_url: None,
            custom: false,
        },
    ]
}

pub fn default_google() -> SearchEngine {
    presets().into_iter().next().unwrap_or(SearchEngine {
        id: "google".into(),
        name: "Google".into(),
        search_url: "https://www.google.com/search?q=%s".into(),
        suggest_url: None,
        custom: false,
    })
}

pub fn resolve(id: &str, custom: Option<&SearchEngine>) -> SearchEngine {
    if id == "custom" {
        if let Some(custom) = custom {
            return custom.clone();
        }
        return default_google();
    }
    presets()
        .into_iter()
        .find(|p| p.id == id)
        .unwrap_or_else(default_google)
}

pub fn custom_from_json(value: &Value) -> Option<SearchEngine> {
    let obj = value.as_object()?;
    let name = obj.get("name")?.as_str()?.trim();
    let search_url = obj.get("search_url")?.as_str()?.trim();
    if name.is_empty() || name.len() > 40 || validate_search_template(search_url).is_err() {
        return None;
    }
    let suggest_url = obj
        .get("suggest_url")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|u| validate_suggest_template(u).is_ok())
        .map(str::to_string);
    Some(SearchEngine {
        id: "custom".into(),
        name: name.to_string(),
        search_url: search_url.to_string(),
        suggest_url,
        custom: true,
    })
}

pub fn to_json(engine: &SearchEngine) -> Value {
    json!({
        "id": engine.id,
        "name": engine.name,
        "search_url": engine.search_url,
        "suggest_url": engine.suggest_url,
        "supports_suggestions": engine.suggest_url.is_some(),
        "custom": engine.custom,
    })
}

/// Builds a search URL for the engine using its `%s` template.
pub fn search_url_for(engine: &SearchEngine, query: &str) -> String {
    fmt_template(&engine.search_url, query)
}

/// Flexible suggestion parser: OpenSearch `[query, [...]]`, plain string
/// arrays, `{"phrase": "..."}` arrays, and common object wrappers.
pub fn parse_suggestions(raw: &[u8]) -> Vec<String> {
    let Ok(value) = serde_json::from_slice::<Value>(raw) else {
        return Vec::new();
    };
    if let Value::Array(arr) = &value
        && arr.len() == 1
        && arr.first().is_some_and(Value::is_string)
    {
        return Vec::new();
    }
    let mut out: Vec<String> = Vec::new();
    let mut push = |s: &str| {
        let s = s.trim();
        if s.is_empty() || s.len() > 120 || out.iter().any(|x| x.eq_ignore_ascii_case(s)) {
            return;
        }
        if out.len() < 8 {
            out.push(s.to_string());
        }
    };
    fn walk(value: &Value, push: &mut impl FnMut(&str), depth: usize) {
        if depth > 3 {
            return;
        }
        match value {
            Value::String(s) => push(s),
            Value::Array(arr) => {
                // OpenSearch puts suggestions in the second element; plain
                // lists and object lists are also handled.
                if arr.len() >= 2 && arr.first().is_some_and(Value::is_string) && arr[1].is_array()
                {
                    walk(&arr[1], push, depth + 1);
                } else {
                    for item in arr {
                        walk(item, push, depth + 1);
                    }
                }
            }
            Value::Object(obj) => {
                for key in ["suggestions", "items", "results", "data"] {
                    if let Some(inner) = obj.get(key) {
                        walk(inner, push, depth + 1);
                        return;
                    }
                }
                for key in ["phrase", "query", "suggestion", "value", "text"] {
                    if let Some(Value::String(s)) = obj.get(key) {
                        push(s);
                        return;
                    }
                }
            }
            _ => {}
        }
    }
    walk(&value, &mut push, 0);
    out.truncate(8);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_encode_queries() {
        let google = default_google();
        assert_eq!(
            search_url_for(&google, "hello world & 100%"),
            "https://www.google.com/search?q=hello+world+%26+100%25"
        );
        let ddg = resolve("duckduckgo", None);
        assert!(search_url_for(&ddg, "rust").starts_with("https://duckduckgo.com/?q=rust"));
    }

    #[test]
    fn custom_engine_validation() {
        assert!(validate_search_template("https://example.com/s?q=%s").is_ok());
        assert!(validate_search_template("http://example.com/s?q=%s").is_err());
        assert!(validate_search_template("https://example.com/s").is_err());
        assert!(validate_suggest_template("").is_ok());
        assert!(validate_suggest_template("https://example.com/s?q=%s").is_ok());
        let engine = custom_from_json(&json!({
            "name": "Example",
            "search_url": "https://example.com/s?q=%s",
            "suggest_url": "https://example.com/s?q=%s"
        }))
        .unwrap();
        assert!(engine.custom);
        assert_eq!(engine.name, "Example");
        assert!(
            custom_from_json(&json!({ "name": "", "search_url": "https://x.test/?q=%s" }))
                .is_none()
        );
    }

    #[test]
    fn suggestion_parser_handles_common_shapes() {
        assert_eq!(
            parse_suggestions(br#"["rust",["rust","rust book","Rust",""]]"#),
            vec!["rust", "rust book"]
        );
        assert_eq!(parse_suggestions(br#"["rust",["a","b"]]"#), vec!["a", "b"]);
        assert_eq!(parse_suggestions(br#"["a","b","a"]"#), vec!["a", "b"]);
        assert_eq!(
            parse_suggestions(br#"[{"phrase":"one"},{"phrase":"two"}]"#),
            vec!["one", "two"]
        );
        assert_eq!(
            parse_suggestions(br#"{"suggestions":[{"query":"q1"},{"query":"q2"}]}"#),
            vec!["q1", "q2"]
        );
        assert!(parse_suggestions(b"not json").is_empty());
    }

    #[test]
    fn unknown_engine_falls_back_to_google() {
        let engine = resolve("unknown", None);
        assert_eq!(engine.id, "google");
    }
}
