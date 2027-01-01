//! Appearance preferences: System / Light / Dark mode plus color skins.
//!
//! The effective palette is computed in Rust and injected into every G-browse
//! WebView as CSS custom properties, keeping native window colors, WebView2
//! theme and all bundled UI surfaces in sync.

use std::sync::Mutex;

use serde_json::{Map, Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppearanceMode {
    System,
    Light,
    Dark,
}

impl AppearanceMode {
    pub const ALL: [AppearanceMode; 3] = [
        AppearanceMode::System,
        AppearanceMode::Light,
        AppearanceMode::Dark,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            AppearanceMode::System => "system",
            AppearanceMode::Light => "light",
            AppearanceMode::Dark => "dark",
        }
    }

    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "system" => Some(AppearanceMode::System),
            "light" => Some(AppearanceMode::Light),
            "dark" => Some(AppearanceMode::Dark),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AppearanceMode::System => "System",
            AppearanceMode::Light => "Light",
            AppearanceMode::Dark => "Dark",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorTheme {
    Graphite,
    Ocean,
    Violet,
    Rose,
    Emerald,
    Amber,
    Nord,
    Onyx,
}

impl ColorTheme {
    pub const ALL: [ColorTheme; 8] = [
        ColorTheme::Graphite,
        ColorTheme::Ocean,
        ColorTheme::Violet,
        ColorTheme::Rose,
        ColorTheme::Emerald,
        ColorTheme::Amber,
        ColorTheme::Nord,
        ColorTheme::Onyx,
    ];

    pub fn id(self) -> &'static str {
        match self {
            ColorTheme::Graphite => "graphite",
            ColorTheme::Ocean => "ocean",
            ColorTheme::Violet => "violet",
            ColorTheme::Rose => "rose",
            ColorTheme::Emerald => "emerald",
            ColorTheme::Amber => "amber",
            ColorTheme::Nord => "nord",
            ColorTheme::Onyx => "onyx",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ColorTheme::Graphite => "Graphite",
            ColorTheme::Ocean => "Ocean",
            ColorTheme::Violet => "Violet",
            ColorTheme::Rose => "Rose",
            ColorTheme::Emerald => "Emerald",
            ColorTheme::Amber => "Amber",
            ColorTheme::Nord => "Nord",
            ColorTheme::Onyx => "Onyx",
        }
    }

    pub fn from_str(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|skin| skin.id() == value)
    }

    /// Accent color (light hex, dark hex) and an optional surface tint.
    fn definition(
        self,
    ) -> (
        &'static str,
        &'static str,
        Option<(&'static str, &'static str)>,
    ) {
        match self {
            ColorTheme::Graphite => ("#2563eb", "#4f8cff", None),
            ColorTheme::Ocean => ("#0284c7", "#38bdf8", Some(("#dff4fb", "#0f2b3b"))),
            ColorTheme::Violet => ("#7c3aed", "#a78bfa", Some(("#efe8ff", "#24173b"))),
            ColorTheme::Rose => ("#e11d48", "#fb7185", Some(("#fff0f4", "#3a1524"))),
            ColorTheme::Emerald => ("#059669", "#34d399", Some(("#e6fbf1", "#102e23"))),
            ColorTheme::Amber => ("#d97706", "#fbbf24", Some(("#fff6e3", "#33220e"))),
            ColorTheme::Nord => ("#3b82a0", "#88c0d0", Some(("#eaf1f8", "#1b2531"))),
            ColorTheme::Onyx => ("#2563eb", "#60a5fa", Some(("#fafafa", "#000000"))),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThemeState {
    pub mode: AppearanceMode,
    pub skin: ColorTheme,
}

impl Default for ThemeState {
    fn default() -> Self {
        Self {
            mode: AppearanceMode::System,
            skin: ColorTheme::Graphite,
        }
    }
}

static ACTIVE_THEME: Mutex<Option<ThemeState>> = Mutex::new(None);
static ACTIVE_HOME_BG: Mutex<Option<String>> = Mutex::new(None);

pub fn set_active_home_background(url: Option<String>) {
    if let Ok(mut slot) = ACTIVE_HOME_BG.lock() {
        *slot = url;
    }
}

pub fn active_home_background() -> Option<String> {
    ACTIVE_HOME_BG.lock().ok().and_then(|slot| slot.clone())
}

pub fn set_active_theme(state: ThemeState) {
    if let Ok(mut slot) = ACTIVE_THEME.lock() {
        *slot = Some(state);
    }
}

pub fn active_theme() -> ThemeState {
    ACTIVE_THEME
        .lock()
        .ok()
        .and_then(|slot| *slot)
        .unwrap_or_default()
}

/// Reads Windows' current app light/dark preference. Unlike the old
/// once-per-process cache this is safe to call repeatedly for live updates.
pub fn detect_system_dark() -> bool {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let output = std::process::Command::new("reg")
            .args([
                "query",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
                "/v",
                "AppsUseLightTheme",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        if let Ok(out) = output {
            let text = String::from_utf8_lossy(&out.stdout);
            if text.contains("0x0") {
                return true;
            }
            if text.contains("0x1") {
                return false;
            }
        }
        false
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

pub fn resolve_dark(mode: AppearanceMode) -> bool {
    match mode {
        AppearanceMode::Light => false,
        AppearanceMode::Dark => true,
        AppearanceMode::System => detect_system_dark(),
    }
}

fn parse_hex(hex: &str) -> (i32, i32, i32) {
    let h = hex.trim_start_matches('#');
    if h.len() < 6 {
        return (0, 0, 0);
    }
    let r = i32::from_str_radix(&h[0..2], 16).unwrap_or(0);
    let g = i32::from_str_radix(&h[2..4], 16).unwrap_or(0);
    let b = i32::from_str_radix(&h[4..6], 16).unwrap_or(0);
    (r, g, b)
}

fn mix(a: &str, b: &str, t: f64) -> String {
    let (ar, ag, ab) = parse_hex(a);
    let (br, bg, bb) = parse_hex(b);
    let r = (ar as f64 + (br - ar) as f64 * t).round().clamp(0.0, 255.0) as u8;
    let g = (ag as f64 + (bg - ag) as f64 * t).round().clamp(0.0, 255.0) as u8;
    let bl = (ab as f64 + (bb - ab) as f64 * t).round().clamp(0.0, 255.0) as u8;
    format!("#{r:02x}{g:02x}{bl:02x}")
}

fn rgba(hex: &str, alpha: f64) -> String {
    let (r, g, b) = parse_hex(hex);
    format!("rgba({r}, {g}, {b}, {alpha:.2})")
}

fn palette(skin: ColorTheme, dark: bool) -> Map<String, Value> {
    let (accent_light, accent_dark, tint) = skin.definition();
    let accent = if dark { accent_dark } else { accent_light };
    let tint_color = tint.map(|(l, d)| if dark { d } else { l });

    let base = |fallback: &'static str, weight: f64| -> String {
        match tint_color {
            Some(t) => mix(fallback, t, weight),
            None => fallback.to_string(),
        }
    };

    let bg_base = if skin == ColorTheme::Onyx && dark {
        "#000000".to_string()
    } else {
        base(if dark { "#111318" } else { "#f4f6f9" }, 0.55)
    };
    let bg_strip = if skin == ColorTheme::Onyx && dark {
        "#000000".to_string()
    } else {
        base(if dark { "#0d0f13" } else { "#e6eaf0" }, 0.45)
    };
    let bg_nav = if skin == ColorTheme::Onyx && dark {
        "#050505".to_string()
    } else {
        base(if dark { "#171a21" } else { "#f8f9fb" }, 0.5)
    };
    let bg_panel = if skin == ColorTheme::Onyx && dark {
        "#080808".to_string()
    } else {
        base(if dark { "#14171d" } else { "#ffffff" }, 0.45)
    };
    let bg_input = if skin == ColorTheme::Onyx && dark {
        "#0b0b0b".to_string()
    } else {
        base(if dark { "#111318" } else { "#ffffff" }, 0.4)
    };
    let bg_tab = if skin == ColorTheme::Onyx && dark {
        "#070707".to_string()
    } else {
        base(if dark { "#151820" } else { "#edf0f5" }, 0.55)
    };
    let bg_tab_hover = if skin == ColorTheme::Onyx && dark {
        "#171717".to_string()
    } else {
        base(if dark { "#1b1f29" } else { "#e2e7ef" }, 0.5)
    };
    let bg_hover = if skin == ColorTheme::Onyx && dark {
        "#1c1c1c".to_string()
    } else {
        base(if dark { "#242935" } else { "#e5e9f0" }, 0.45)
    };
    let border = base(if dark { "#262b36" } else { "#d5dbe5" }, 0.35);
    let border_soft = base(if dark { "#1e222a" } else { "#dce1ea" }, 0.3);
    let border_input = base(if dark { "#2c313b" } else { "#cbd3e0" }, 0.35);

    let mut map = Map::new();
    let mut put = |k: &str, v: String| {
        map.insert(k.to_string(), Value::String(v));
    };
    put("--bg-base", bg_base.clone());
    put("--bg-strip", bg_strip);
    put("--bg-nav", bg_nav);
    put("--bg-panel", bg_panel);
    put("--bg-input", bg_input);
    put("--bg-tab", bg_tab);
    put("--bg-tab-hover", bg_tab_hover);
    put("--bg-hover", bg_hover);
    put("--border", border.clone());
    put("--border-soft", border_soft.clone());
    put("--border-input", border_input);
    put("--accent", accent.to_string());
    put(
        "--accent-soft",
        rgba(accent, if dark { 0.16 } else { 0.12 }),
    );
    put(
        "--text",
        if dark { "#e6e8ec" } else { "#1c222e" }.to_string(),
    );
    put(
        "--text-strong",
        if dark { "#f3f5f8" } else { "#111622" }.to_string(),
    );
    put(
        "--text-muted",
        if dark { "#9aa3b2" } else { "#525d70" }.to_string(),
    );
    put(
        "--text-icon",
        if dark { "#b7bdc8" } else { "#414b5c" }.to_string(),
    );
    put(
        "--text-dim",
        if dark { "#7d8696" } else { "#667185" }.to_string(),
    );
    put(
        "--dl-bg",
        if dark {
            mix("#1e293b", accent, 0.25)
        } else {
            mix("#dbeafe", accent, 0.2)
        },
    );
    put(
        "--dl-fg",
        if dark {
            mix("#7dd3fc", accent, 0.35)
        } else {
            mix("#1d4ed8", accent, 0.35)
        },
    );
    put(
        "--dl-done-bg",
        if dark { "#142c24" } else { "#dcfce7" }.to_string(),
    );
    put(
        "--dl-done-fg",
        if dark { "#6ee7b7" } else { "#15803d" }.to_string(),
    );
    put(
        "--shield-on",
        if dark { "#34d399" } else { "#16a34a" }.to_string(),
    );
    put(
        "--shield-on-bg",
        if dark {
            "rgba(52, 211, 153, 0.14)".to_string()
        } else {
            "rgba(22, 163, 74, 0.12)".to_string()
        },
    );
    put(
        "--scrollbar-thumb",
        if dark {
            mix("#3a4150", accent, 0.15)
        } else {
            mix("#c3ccda", accent, 0.15)
        },
    );
    put(
        "--scrollbar-thumb-hover",
        if dark {
            mix("#566074", accent, 0.25)
        } else {
            mix("#94a0b3", accent, 0.25)
        },
    );
    put("--np-accent-rgb", "139, 92, 246".to_string());
    put("--np-accent", "rgb(139, 92, 246)".to_string());
    put("--np-on-accent", "#ffffff".to_string());
    map
}

pub fn payload_for(state: ThemeState) -> Value {
    let dark = resolve_dark(state.mode);
    json!({
        "mode": state.mode.as_str(),
        "resolved": if dark { "dark" } else { "light" },
        "skin": state.skin.id(),
        "vars": Value::Object(palette(state.skin, dark)),
        "home_background": active_home_background(),
    })
}

pub fn init_script(state: ThemeState) -> String {
    let payload = payload_for(state);
    format!("window.__gbrowseInitialTheme = {payload};")
}

pub fn update_script(state: ThemeState) -> String {
    let payload = payload_for(state);
    format!("window.__gbrowseSetTheme && window.__gbrowseSetTheme({payload});")
}

pub fn bg_rgb(state: ThemeState) -> (u8, u8, u8) {
    let dark = resolve_dark(state.mode);
    let vars = palette(state.skin, dark);
    let hex = vars
        .get("--bg-base")
        .and_then(Value::as_str)
        .unwrap_or("#111318");
    let (r, g, b) = parse_hex(hex);
    (r as u8, g as u8, b as u8)
}

pub fn settings_json(state: ThemeState) -> Value {
    let modes: Vec<Value> = AppearanceMode::ALL
        .into_iter()
        .map(|m| json!({ "id": m.as_str(), "label": m.label() }))
        .collect();
    let skins: Vec<Value> = ColorTheme::ALL
        .into_iter()
        .map(|skin| {
            let light = Value::Object(palette(skin, false));
            let dark = Value::Object(palette(skin, true));
            json!({
                "id": skin.id(),
                "label": skin.label(),
                "light": light,
                "dark": dark,
            })
        })
        .collect();
    json!({
        "mode": state.mode.as_str(),
        "skin": state.skin.id(),
        "modes": modes,
        "skins": skins,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_skin_has_distinct_palettes_in_both_modes() {
        for skin in ColorTheme::ALL {
            let light = palette(skin, false);
            let dark = palette(skin, true);
            assert_ne!(light.get("--bg-base"), dark.get("--bg-base"));
            assert!(light.contains_key("--accent"));
            assert!(dark.contains_key("--accent"));
        }
        assert_ne!(
            palette(ColorTheme::Ocean, true).get("--accent"),
            palette(ColorTheme::Rose, true).get("--accent")
        );
    }

    #[test]
    fn payload_reports_effective_mode() {
        let payload = payload_for(ThemeState {
            mode: AppearanceMode::Light,
            skin: ColorTheme::Violet,
        });
        assert_eq!(payload["resolved"], "light");
        assert_eq!(payload["skin"], "violet");
        assert!(payload["vars"]["--bg-base"].is_string());
    }
}
