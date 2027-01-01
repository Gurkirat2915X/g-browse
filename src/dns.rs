//! Secure DNS (DNS-over-HTTPS) settings and Chromium/WebView2 launch flags.

use std::sync::Mutex;

use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DnsMode {
    System,
    Secure,
}

impl DnsMode {
    pub fn as_str(self) -> &'static str {
        match self {
            DnsMode::System => "system",
            DnsMode::Secure => "secure",
        }
    }
    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "system" => Some(DnsMode::System),
            "secure" => Some(DnsMode::Secure),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DnsSettings {
    pub mode: DnsMode,
    /// Preset id or `"custom"`.
    pub provider: String,
    pub custom_url: String,
    /// Fall back to system DNS when DoH is unavailable (automatic mode).
    pub fallback: bool,
}

impl Default for DnsSettings {
    fn default() -> Self {
        Self {
            mode: DnsMode::System,
            provider: "cloudflare".into(),
            custom_url: String::new(),
            fallback: false,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct DnsProvider {
    pub id: &'static str,
    pub name: &'static str,
    pub template: &'static str,
}

pub const PROVIDERS: &[DnsProvider] = &[
    DnsProvider {
        id: "cloudflare",
        name: "Cloudflare (1.1.1.1)",
        template: "https://cloudflare-dns.com/dns-query{?dns}",
    },
    DnsProvider {
        id: "cloudflare-family",
        name: "Cloudflare Family",
        template: "https://family.cloudflare-dns.com/dns-query{?dns}",
    },
    DnsProvider {
        id: "quad9",
        name: "Quad9",
        template: "https://dns.quad9.net/dns-query{?dns}",
    },
    DnsProvider {
        id: "google",
        name: "Google Public DNS",
        template: "https://dns.google/dns-query{?dns}",
    },
    DnsProvider {
        id: "adguard",
        name: "AdGuard DNS",
        template: "https://dns.adguard-dns.com/dns-query{?dns}",
    },
];

/// Normalizes a custom DoH endpoint into a Chromium URI template.
pub fn normalize_template(url: &str) -> Result<String, String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err("Custom DNS URL is required".into());
    }
    let lower = trimmed.to_ascii_lowercase();
    if !(lower.starts_with("https://")
        || lower.starts_with("http://localhost")
        || lower.starts_with("http://127.0.0.1"))
    {
        return Err("DoH URL must use HTTPS".into());
    }
    if trimmed.contains('{') {
        return Ok(trimmed.to_string());
    }
    // Chromium expects an RFC 6570 URI template.
    if trimmed.contains('?') {
        Ok(format!("{trimmed}{{&dns}}"))
    } else {
        Ok(format!("{trimmed}{{?dns}}"))
    }
}

impl DnsSettings {
    pub fn template(&self) -> Option<String> {
        if self.mode != DnsMode::Secure {
            return None;
        }
        if self.provider == "custom" {
            normalize_template(&self.custom_url).ok()
        } else {
            PROVIDERS
                .iter()
                .find(|p| p.id == self.provider)
                .map(|p| p.template.to_string())
        }
    }

    pub fn browser_args(&self) -> String {
        let Some(template) = self.template() else {
            return String::new();
        };
        let mode = if self.fallback { "automatic" } else { "secure" };
        format!(
            "--enable-features=DnsOverHttps --dns-over-https-mode={mode} --dns-over-https-templates={template}"
        )
    }

    pub fn fingerprint(&self) -> String {
        format!(
            "{}|{}|{}|{}",
            self.mode.as_str(),
            self.provider,
            self.custom_url.trim(),
            self.fallback
        )
    }
}

pub fn settings_from_prefs(get: impl Fn(&str) -> Option<Value>) -> DnsSettings {
    let mode = get("dns_mode")
        .and_then(|v| v.as_str().map(DnsMode::from_str))
        .flatten()
        .unwrap_or(DnsMode::System);
    let provider = get("dns_provider")
        .and_then(|v| v.as_str().map(str::to_string))
        .filter(|id| id == "custom" || PROVIDERS.iter().any(|p| p.id == id))
        .unwrap_or_else(|| "cloudflare".into());
    let custom_url = get("dns_custom_url")
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default();
    let fallback = get("dns_fallback")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    DnsSettings {
        mode,
        provider,
        custom_url,
        fallback,
    }
}

static ACTIVE_DNS: Mutex<Option<(String, String)>> = Mutex::new(None);

pub fn set_active(settings: &DnsSettings) {
    if let Ok(mut slot) = ACTIVE_DNS.lock() {
        *slot = Some((settings.fingerprint(), settings.browser_args()));
    }
}

pub fn restart_required(settings: &DnsSettings) -> bool {
    ACTIVE_DNS
        .lock()
        .ok()
        .and_then(|slot| slot.as_ref().map(|(fp, _)| fp.clone()))
        .is_some_and(|active| active != settings.fingerprint())
}

pub fn active_browser_args() -> String {
    ACTIVE_DNS
        .lock()
        .ok()
        .and_then(|slot| slot.as_ref().map(|(_, args)| args.clone()))
        .unwrap_or_default()
}

pub fn settings_json(settings: &DnsSettings) -> Value {
    let providers: Vec<Value> = PROVIDERS
        .iter()
        .map(|p| json!({ "id": p.id, "name": p.name, "template": p.template }))
        .collect();
    json!({
        "mode": settings.mode.as_str(),
        "provider": settings.provider,
        "custom_url": settings.custom_url,
        "fallback": settings.fallback,
        "template": settings.template(),
        "restart_required": restart_required(settings),
        "providers": providers,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_mode_emits_no_flags() {
        let settings = DnsSettings::default();
        assert!(settings.browser_args().is_empty());
        assert!(settings.template().is_none());
    }

    #[test]
    fn secure_preset_emits_doh_flags() {
        let settings = DnsSettings {
            mode: DnsMode::Secure,
            provider: "cloudflare".into(),
            custom_url: String::new(),
            fallback: false,
        };
        let args = settings.browser_args();
        assert!(args.contains("--dns-over-https-mode=secure"));
        assert!(args.contains("https://cloudflare-dns.com/dns-query{?dns}"));
        assert!(args.contains("--enable-features=DnsOverHttps"));
    }

    #[test]
    fn custom_url_normalization_and_validation() {
        assert_eq!(
            normalize_template("https://dns.example/dns-query").unwrap(),
            "https://dns.example/dns-query{?dns}"
        );
        assert_eq!(
            normalize_template("https://dns.example/q?x=1").unwrap(),
            "https://dns.example/q?x=1{&dns}"
        );
        assert_eq!(
            normalize_template("https://dns.example/q{?dns}").unwrap(),
            "https://dns.example/q{?dns}"
        );
        assert!(normalize_template("http://dns.example/q").is_err());
        assert!(normalize_template("").is_err());
    }

    #[test]
    fn fallback_uses_automatic_mode() {
        let settings = DnsSettings {
            mode: DnsMode::Secure,
            provider: "quad9".into(),
            custom_url: String::new(),
            fallback: true,
        };
        assert!(
            settings
                .browser_args()
                .contains("--dns-over-https-mode=automatic")
        );
    }
}
