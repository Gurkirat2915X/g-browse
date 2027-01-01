#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio_meter;
mod downloads;
mod gshield;
mod media;
mod permissions;
mod storage;
mod tabs;
mod updater;
mod whats_new;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tao::{
    dpi::{LogicalPosition, LogicalSize, PhysicalPosition},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    window::{Fullscreen, Icon, WindowBuilder},
};
use wry::{Rect, WebContext, WebView, WebViewBuilder};

use audio_meter::{AudioMeter, BAND_COUNT};
use downloads::{DownloadManager, DownloadOps, reveal_in_explorer};
use gshield::GShieldEngine;
use media::{MediaCommand, MediaController};
use permissions::{PermissionBroker, PermissionDecision};
use storage::{
    HOME_SENTINEL, SETTINGS_SENTINEL, Storage, downloads_dir, home_page_url, is_home_url,
    is_settings_url, profile_dir, settings_page_url,
};
use tabs::TabManager;
use updater::{CURRENT_VERSION, UpdateStatus};

const BASE_TOOLBAR_HEIGHT: f64 = 82.0;
const VERTICAL_TOOLBAR_HEIGHT: f64 = 44.0;
const GSHIELD_POPUP_WIDTH: f64 = 352.0;
const GSHIELD_POPUP_HEIGHT: f64 = 430.0;
const DOWNLOADS_POPUP_WIDTH: f64 = 330.0;
const DOWNLOADS_POPUP_HEIGHT: f64 = 320.0;
const ISLAND_POPUP_WIDTH: f64 = 324.0;
const ISLAND_POPUP_HEIGHT: f64 = 166.0;
const PERMISSION_POPUP_WIDTH: f64 = 384.0;
const PERMISSION_POPUP_HEIGHT: f64 = 212.0;
const SITE_MENU_POPUP_WIDTH: f64 = 368.0;
const SITE_MENU_POPUP_HEIGHT: f64 = 380.0;
const SUGGESTIONS_POPUP_MAX_HEIGHT: f64 = 248.0;
const SIDEBAR_WIDTH_FULL: f64 = 220.0;
const SIDEBAR_WIDTH_RAIL: f64 = 52.0;
// Material 3 Expressive spatial springs (mirrors ui/src/motion.ts):
// expand on the default spatial spring, collapse on the faster spatial spring.
#[derive(Clone, Copy)]
struct SpringSpec {
    zeta: f64,
    stiffness: f64,
}
const SIDEBAR_SPRING_OPEN: SpringSpec = SpringSpec {
    zeta: 0.8,
    stiffness: 380.0,
};
const SIDEBAR_SPRING_CLOSE: SpringSpec = SpringSpec {
    zeta: 0.6,
    stiffness: 800.0,
};

struct SidebarSpring {
    position: f64,
    velocity: f64,
    target: f64,
    running: bool,
    zeta: f64,
    stiffness: f64,
    last_tick: Instant,
}

impl SidebarSpring {
    fn new(position: f64) -> Self {
        Self {
            position,
            velocity: 0.0,
            target: position,
            running: false,
            zeta: SIDEBAR_SPRING_OPEN.zeta,
            stiffness: SIDEBAR_SPRING_OPEN.stiffness,
            last_tick: Instant::now(),
        }
    }

    fn jump_to(&mut self, position: f64) {
        self.position = position;
        self.target = position;
        self.velocity = 0.0;
        self.running = false;
        self.last_tick = Instant::now();
    }

    fn animate_to(&mut self, target: f64, spec: SpringSpec) -> bool {
        self.target = target;
        self.zeta = spec.zeta;
        self.stiffness = spec.stiffness;
        self.last_tick = Instant::now();
        self.running = (self.position - target).abs() > 0.05 || self.velocity.abs() > 0.5;
        self.running
    }

    /// Advances the damped spring using fixed small substeps for stability.
    fn step(&mut self, now: Instant) -> bool {
        if !self.running {
            return false;
        }
        let dt = (now - self.last_tick).as_secs_f64().clamp(0.0, 0.05);
        self.last_tick = now;
        if dt > 0.0 {
            let w0 = self.stiffness.sqrt();
            let damping = 2.0 * self.zeta * w0;
            let substeps = ((dt / (1.0 / 240.0)).ceil() as usize).clamp(1, 16);
            let h = dt / substeps as f64;
            for _ in 0..substeps {
                let accel =
                    -self.stiffness * (self.position - self.target) - damping * self.velocity;
                self.velocity += accel * h;
                self.position += self.velocity * h;
            }
        }
        if (self.position - self.target).abs() < 0.2 && self.velocity.abs() < 1.5 {
            self.jump_to(self.target);
            return false;
        }
        true
    }
}

fn spawn_sidebar_ticker(
    proxy: tao::event_loop::EventLoopProxy<UserEvent>,
    id: u64,
    cancel: Arc<AtomicBool>,
) {
    std::thread::spawn(move || {
        while !cancel.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(8));
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            if proxy.send_event(UserEvent::SidebarAnimTick(id)).is_err() {
                break;
            }
        }
    });
}
/// Time the popup CLOSE animation takes before the WebView is hidden.
/// Keep in sync with `--motion-popup-close` in motion.css.
const POPUP_CLOSE_ANIM_MS: u64 = 150;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopupKind {
    GShield,
    Downloads,
    Island,
    SiteMenu,
    Permission,
}

fn suggestions_popup_rect(
    window_width: f64,
    sidebar_width: f64,
    toolbar_height: f64,
    height: f64,
) -> Rect {
    Rect {
        position: LogicalPosition::new(sidebar_width.max(0.0), toolbar_height).into(),
        size: LogicalSize::new(
            (window_width - sidebar_width).max(1.0),
            height.clamp(1.0, SUGGESTIONS_POPUP_MAX_HEIGHT),
        )
        .into(),
    }
}

fn site_menu_popup_rect(window_width: f64, toolbar_height: f64, anchor_left: f64) -> Rect {
    let max_x = (window_width - SITE_MENU_POPUP_WIDTH - 8.0).max(8.0);
    let x = (anchor_left - 16.0).clamp(8.0, max_x);
    Rect {
        position: LogicalPosition::new(x, toolbar_height + 4.0).into(),
        size: LogicalSize::new(SITE_MENU_POPUP_WIDTH, SITE_MENU_POPUP_HEIGHT).into(),
    }
}

fn schedule_popup_hide(
    proxy: &tao::event_loop::EventLoopProxy<UserEvent>,
    kind: PopupKind,
    token: u64,
) {
    let proxy = proxy.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(POPUP_CLOSE_ANIM_MS));
        let _ = proxy.send_event(UserEvent::PopupHide { kind, token });
    });
}

fn site_menu_payload(
    manager: &TabManager,
    storage: &Storage,
    home_file_url: &str,
    settings_file_url: &str,
    incognito: bool,
) -> Option<(String, Value)> {
    let active = manager.active_tab()?;
    if is_home_url(&active.url, home_file_url) || is_settings_url(&active.url, settings_file_url) {
        return None;
    }
    let origin = permissions::parse_origin(&active.url)?;
    let host = permissions::host_from_origin(&origin);
    let secure = origin.starts_with("https://");
    let payload = serde_json::json!({
        "origin": origin,
        "host": host,
        "secure": secure,
        "incognito": incognito,
        "permissions": storage.origin_permissions_json(&origin),
    });
    Some((origin, payload))
}

/// Pushes the current active site's permission list into the site menu popup.
/// Returns the active origin, or None when the active page has no web origin.
fn push_site_menu(
    popup: &WebView,
    manager: &TabManager,
    storage: &Storage,
    home_file_url: &str,
    settings_file_url: &str,
    incognito: bool,
) -> Option<String> {
    let (origin, payload) = site_menu_payload(
        manager,
        storage,
        home_file_url,
        settings_file_url,
        incognito,
    )?;
    let encoded = serde_json::to_string(&payload).ok()?;
    let _ = popup.evaluate_script(&format!(
        "window.__gbrowseSetSiteMenu && window.__gbrowseSetSiteMenu({encoded});"
    ));
    Some(origin)
}

fn percent_encode_query(input: &str) -> String {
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

fn parse_web_suggestions(raw: &[u8]) -> Vec<String> {
    let Ok(Value::Array(root)) = serde_json::from_slice::<Value>(raw) else {
        return Vec::new();
    };
    let Some(list) = root.get(1).and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out: Vec<String> = Vec::new();
    for item in list {
        let Some(s) = item.as_str() else {
            continue;
        };
        let s = s.trim();
        if s.is_empty() || s.len() > 120 || out.iter().any(|x| x.eq_ignore_ascii_case(s)) {
            continue;
        }
        out.push(s.to_string());
        if out.len() >= 8 {
            break;
        }
    }
    out
}

fn fetch_web_suggestions(query: &str) -> Option<Vec<String>> {
    let url = format!(
        "https://suggestqueries.google.com/complete/search?client=firefox&hl=en&q={}",
        percent_encode_query(query)
    );
    let (code, bytes) = updater::http_get_bytes(&url, 5).ok()?;
    if !(200..300).contains(&code) {
        return None;
    }
    let items = parse_web_suggestions(&bytes);
    if items.is_empty() { None } else { Some(items) }
}

fn push_settings_section(manager: &TabManager, settings_file_url: &str, section: &str) {
    if let Ok(section_json) = serde_json::to_string(section) {
        let script = format!(
            "window.__gbrowseSetSettingsSection && window.__gbrowseSetSettingsSection({section_json});"
        );
        for tab in &manager.tabs {
            if is_settings_url(&tab.url, settings_file_url)
                && let Some(wv) = &tab.webview
            {
                let _ = wv.evaluate_script(&script);
            }
        }
    }
}

fn permission_popup_rect(sidebar_width: f64, toolbar_height: f64) -> Rect {
    Rect {
        position: LogicalPosition::new(sidebar_width.max(0.0) + 12.0, toolbar_height + 8.0).into(),
        size: LogicalSize::new(PERMISSION_POPUP_WIDTH, PERMISSION_POPUP_HEIGHT).into(),
    }
}

fn island_popup_rect(window_width: f64, toolbar_height: f64) -> Rect {
    let x = (window_width - ISLAND_POPUP_WIDTH - 120.0).max(8.0);
    Rect {
        position: LogicalPosition::new(x, toolbar_height + 4.0).into(),
        size: LogicalSize::new(ISLAND_POPUP_WIDTH, ISLAND_POPUP_HEIGHT).into(),
    }
}

fn gshield_popup_rect(window_width: f64, toolbar_height: f64) -> Rect {
    let x = (window_width - GSHIELD_POPUP_WIDTH - 10.0).max(8.0);
    Rect {
        position: LogicalPosition::new(x, toolbar_height + 4.0).into(),
        size: LogicalSize::new(GSHIELD_POPUP_WIDTH, GSHIELD_POPUP_HEIGHT).into(),
    }
}

fn downloads_popup_rect(window_width: f64, toolbar_height: f64) -> Rect {
    let x = (window_width - DOWNLOADS_POPUP_WIDTH - 10.0).max(8.0);
    Rect {
        position: LogicalPosition::new(x, toolbar_height + 4.0).into(),
        size: LogicalSize::new(DOWNLOADS_POPUP_WIDTH, DOWNLOADS_POPUP_HEIGHT).into(),
    }
}

#[derive(Debug)]
pub enum UserEvent {
    ToolbarIpc(String),
    SidebarAnimTick(u64),
    Shortcut(String),
    TabUrlChanged {
        tab_id: u64,
        url: String,
    },
    /// Page-reported SPA URL change (pushState/replaceState/popstate/hashchange).
    /// `reported` is untrusted content: it is only used after validating it
    /// against the WebView's own document URL (same-origin).
    TabUrlSync {
        tab_id: u64,
        reported: String,
    },
    TabTitleChanged {
        tab_id: u64,
        title: String,
    },
    TabLoadChanged {
        tab_id: u64,
        is_loading: bool,
        url: String,
    },
    TabAudioChanged {
        tab_id: u64,
        is_playing: bool,
    },
    TabMediaMeta {
        tab_id: u64,
        title: String,
        artist: String,
        artwork: String,
        has_media: bool,
        ended: bool,
    },
    MediaCommand(MediaCommand),
    ArtworkFetched {
        url: String,
        path: std::path::PathBuf,
    },
    GShieldBlocked {
        tab_id: u64,
    },
    GShieldChanged,
    GShieldStateFlush,
    GShieldNavigate {
        tab_id: u64,
        url: String,
    },
    GShieldCosmeticReady {
        tab_id: u64,
    },
    GShieldGenericClasses {
        tab_id: u64,
        classes: Vec<String>,
        ids: Vec<String>,
    },
    GShieldPickerPick {
        tab_id: u64,
        selector: String,
    },
    OpenInNewTab(String),
    PermissionRequested,
    PopupHide {
        kind: PopupKind,
        token: u64,
    },
    DownloadStarted {
        id: u64,
        path: PathBuf,
        total_bytes: u64,
    },
    DownloadProgress {
        id: u64,
        received_bytes: u64,
        total_bytes: u64,
    },
    DownloadFinished {
        id: u64,
        state: &'static str,
    },
    UpdateCheckResult(UpdateStatus),
    UpdateInstalled,
    WhatsNewUpdated,
    WebSuggestions {
        query: String,
        items: Vec<String>,
    },
    FullscreenChanged(bool),
    HideSplash,
    ClosePopups,
    AudioBands([f32; BAND_COUNT]),
}

fn normalize_url(input: &str, home_file_url: &str, settings_file_url: &str) -> String {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case(HOME_SENTINEL) {
        return home_file_url.to_string();
    }
    if trimmed.eq_ignore_ascii_case(SETTINGS_SENTINEL) {
        return settings_file_url.to_string();
    }

    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("file://")
    {
        return trimmed.to_string();
    }

    // Local dev servers live on plain HTTP; everything else defaults to HTTPS.
    if !trimmed.contains(' ') && (lower.starts_with("localhost") || lower.starts_with("127.0.0.1"))
    {
        return format!("http://{trimmed}");
    }
    if !trimmed.contains(' ') && trimmed.contains('.') {
        return format!("https://{trimmed}");
    }

    let query: String = trimmed
        .bytes()
        .map(|b| match b {
            b' ' => "+".to_string(),
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect();

    format!("https://www.google.com/search?q={query}")
}

fn is_http_url(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

/// Returns the normalized `(scheme, host, port)` origin of an http(s) URL.
fn url_origin(raw: &str) -> Option<(String, String, u16)> {
    let (scheme, rest) = raw.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    let default_port = match scheme.as_str() {
        "http" => 80,
        "https" => 443,
        _ => return None,
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    // Strip any userinfo so `https://trusted.com@evil.com` is not mistaken
    // for the trusted host.
    let authority = authority.rsplit('@').next().unwrap_or(authority);
    if authority.is_empty() {
        return None;
    }
    let (host, port) = if let Some(rest) = authority.strip_prefix('[') {
        let (host, after) = rest.split_once(']')?;
        let port = match after.strip_prefix(':') {
            Some(p) if !p.is_empty() => p.parse().ok()?,
            None if after.is_empty() => default_port,
            _ => return None,
        };
        (host.to_ascii_lowercase(), port)
    } else if let Some((host, port)) = authority.rsplit_once(':') {
        if host.contains(':') {
            return None;
        }
        let port = if port.is_empty() {
            default_port
        } else {
            port.parse().ok()?
        };
        (host.to_ascii_lowercase(), port)
    } else {
        (authority.to_ascii_lowercase(), default_port)
    };
    if host.is_empty() {
        return None;
    }
    Some((scheme, host, port))
}

fn same_origin(a: &str, b: &str) -> bool {
    matches!((url_origin(a), url_origin(b)), (Some(x), Some(y)) if x == y)
}

/// Resolves the URL for a page-triggered SPA history update. The page-supplied
/// URL is untrusted (a malicious page can post arbitrary IPC messages): prefer
/// the document URL reported by the WebView engine, and only fall back to the
/// page-supplied URL when it is same-origin with the engine's current URL —
/// which is exactly what `history.pushState` itself permits.
fn trusted_spa_url(engine_url: &str, current_url: &str, reported: &str) -> Option<String> {
    if is_http_url(engine_url) {
        if engine_url != current_url {
            return Some(engine_url.to_string());
        }
        if is_http_url(reported) && reported != current_url && same_origin(reported, engine_url) {
            return Some(reported.to_string());
        }
        return None;
    }
    if is_http_url(reported) && reported != current_url && same_origin(reported, current_url) {
        return Some(reported.to_string());
    }
    None
}

/// Applies a browser-verified URL change to a tab: updates URL/nav state,
/// blocked-counter scope, session and history. Returns true when the tab is
/// the active one (caller then syncs the toolbar).
fn apply_tab_url(
    manager: &mut TabManager,
    storage: &mut Storage,
    tab_id: u64,
    url: String,
    incognito: bool,
    last_session_save: &mut Instant,
    session_dirty: &mut bool,
) -> bool {
    let Some(idx) = manager.find_index_by_id(tab_id) else {
        return false;
    };
    let is_active = idx == manager.active_index;
    let title = if let Some(tab) = manager.tabs.get_mut(idx) {
        let same_host = gshield::extract_host(&tab.url) == gshield::extract_host(&url);
        tab.url = url.clone();
        if !same_host {
            tab.blocked_count = 0;
        }
        if let Ok(mut u) = tab.shared_url.lock() {
            *u = url.clone();
        }
        if let Some(wv) = &tab.webview {
            let (back, fwd) = tabs::query_nav_state(wv);
            tab.can_go_back = back;
            tab.can_go_forward = fwd;
        }
        tab.title.clone()
    } else {
        String::new()
    };
    if !incognito {
        storage.record_visit(&url, &title);
        *session_dirty = true;
        if last_session_save.elapsed() >= Duration::from_secs(2) {
            storage.save_session(&manager.saved_tabs(), manager.active_index);
            *session_dirty = false;
            *last_session_save = Instant::now();
        }
    }
    is_active
}

fn toolbar_rect(width: f64, toolbar_height: f64) -> Rect {
    Rect {
        position: LogicalPosition::new(0.0, 0.0).into(),
        size: LogicalSize::new(width.max(1.0), toolbar_height.max(VERTICAL_TOOLBAR_HEIGHT)).into(),
    }
}

pub fn content_rect(width: f64, height: f64, toolbar_height: f64, sidebar_width: f64) -> Rect {
    let left = sidebar_width.clamp(0.0, (width - 1.0).max(0.0));
    Rect {
        position: LogicalPosition::new(left, toolbar_height).into(),
        size: LogicalSize::new((width - left).max(1.0), (height - toolbar_height).max(1.0)).into(),
    }
}

fn sidebar_rect(width: f64, window_height: f64, toolbar_height: f64) -> Rect {
    Rect {
        position: LogicalPosition::new(0.0, toolbar_height).into(),
        size: LogicalSize::new(width.max(1.0), (window_height - toolbar_height).max(1.0)).into(),
    }
}

fn sidebar_resting_width(storage: &Storage) -> f64 {
    if !storage.vertical_tabs_enabled() {
        0.0
    } else if storage.vertical_tabs_auto_collapse() {
        SIDEBAR_WIDTH_RAIL
    } else {
        SIDEBAR_WIDTH_FULL
    }
}

fn sidebar_current_width(storage: &Storage, hovered: bool) -> f64 {
    if !storage.vertical_tabs_enabled() {
        0.0
    } else if storage.vertical_tabs_auto_collapse() && !hovered {
        SIDEBAR_WIDTH_RAIL
    } else {
        SIDEBAR_WIDTH_FULL
    }
}

#[allow(clippy::too_many_arguments)]
fn sync_toolbar(
    toolbar: &WebView,
    gshield_popup: &WebView,
    sidebar: &WebView,
    manager: &TabManager,
    storage: &Storage,
    gshield: &GShieldEngine,
    home_file_url: &str,
    settings_file_url: &str,
) {
    // Batch every toolbar update into a single evaluate_script call: each
    // ExecuteScript round-trip to the toolbar WebView2 is a synchronous COM
    // call on the UI thread, and sync_toolbar fires on many navigation events.
    let mut script = String::new();
    let mut sidebar_script = String::new();
    if let Ok(payload) = serde_json::to_string(&manager.tabs_json()) {
        let tabs_call = format!("window.__gbrowseSetTabs && window.__gbrowseSetTabs({payload});\n");
        script.push_str(&tabs_call);
        sidebar_script.push_str(&tabs_call);
    }
    script.push_str(&format!(
        "window.__gbrowseSetVerticalTabs && window.__gbrowseSetVerticalTabs({});\n",
        storage.vertical_tabs_enabled()
    ));
    let mut popup_script: Option<String> = None;
    if let Some(active) = manager.active_tab() {
        let on_home = is_home_url(&active.url, home_file_url);
        let on_settings = is_settings_url(&active.url, settings_file_url);
        let display_url = if on_home {
            ""
        } else if on_settings {
            SETTINGS_SENTINEL
        } else {
            active.url.as_str()
        };
        if let Ok(url) = serde_json::to_string(display_url) {
            script.push_str(&format!(
                "window.__gbrowseSetUrl && window.__gbrowseSetUrl({url});\n"
            ));
        }
        let loading = if active.is_loading { "true" } else { "false" };
        script.push_str(&format!(
            "window.__gbrowseSetLoading && window.__gbrowseSetLoading({loading});\n"
        ));
        let bookmarked = if storage.is_bookmarked(&active.url) {
            "true"
        } else {
            "false"
        };
        script.push_str(&format!(
            "window.__gbrowseSetBookmarked && window.__gbrowseSetBookmarked({bookmarked});\n"
        ));
        let back = if active.can_go_back { "true" } else { "false" };
        let fwd = if active.can_go_forward {
            "true"
        } else {
            "false"
        };
        script.push_str(&format!(
            "window.__gbrowseSetNavState && window.__gbrowseSetNavState({back}, {fwd});\n"
        ));
        let shield_enabled = if on_home || on_settings || gshield.is_site_enabled(&active.url) {
            "true"
        } else {
            "false"
        };
        let blocked = active.blocked_count;
        let host = if on_home {
            "G-browse home".to_string()
        } else if on_settings {
            "G-browse settings".to_string()
        } else {
            gshield::extract_host(&active.url).unwrap_or_else(|| "this site".to_string())
        };
        let host_json = serde_json::to_string(&host).unwrap_or_else(|_| "\"\"".to_string());
        let rules_count = gshield.rules_count();
        let update = format!(
            "window.__gshieldUpdate && window.__gshieldUpdate({shield_enabled}, {blocked}, {host_json}, {rules_count});"
        );
        script.push_str(&update);
        popup_script = Some(update);
    }
    if !script.is_empty() {
        let _ = toolbar.evaluate_script(&script);
    }
    if !sidebar_script.is_empty() {
        let _ = sidebar.evaluate_script(&sidebar_script);
    }
    if let Some(update) = popup_script {
        let _ = gshield_popup.evaluate_script(&update);
    }
}

fn push_settings_data(
    manager: &TabManager,
    storage: &Storage,
    gshield: &GShieldEngine,
    settings_file_url: &str,
) {
    let payload = json!({
        "version": CURRENT_VERSION,
        "gshield_enabled": gshield.is_global_enabled(),
        "history": storage.history_json(),
        "bookmarks": storage.bookmarks_json(),
        "permissions": storage.permissions_json(),
        "gshield_rules": gshield.rules_count(),
        "downloads_dir": downloads_dir().to_string_lossy(),
        "search_suggestions": storage.search_suggestions_enabled(),
        "vertical_tabs": storage.vertical_tabs_enabled(),
        "vertical_tabs_auto_collapse": storage.vertical_tabs_auto_collapse(),
    });
    let Ok(encoded) = serde_json::to_string(&payload) else {
        return;
    };
    // Only ever deliver settings data (history + bookmarks) to the embedded
    // settings page. Never fall back to the active content webview — that
    // would hand a malicious site the user's entire browsing data.
    let script =
        format!("window.__gbrowseSetSettingsData && window.__gbrowseSetSettingsData({encoded});");
    let gshield_script = serde_json::to_string(&gshield.state_json())
        .ok()
        .map(|state| {
            format!("window.__gbrowseSetGShieldState && window.__gbrowseSetGShieldState({state});")
        });
    for tab in &manager.tabs {
        if is_settings_url(&tab.url, settings_file_url)
            && let Some(wv) = &tab.webview
        {
            let _ = wv.evaluate_script(&script);
            if let Some(state_script) = &gshield_script {
                let _ = wv.evaluate_script(state_script);
            }
        }
    }
    push_whats_new(manager, settings_file_url);
}

/// Pushes just the G-Shield state (settings/log) to open Settings tabs.
fn push_gshield_state(manager: &TabManager, gshield: &GShieldEngine, settings_file_url: &str) {
    let Ok(encoded) = serde_json::to_string(&gshield.state_json()) else {
        return;
    };
    let script =
        format!("window.__gbrowseSetGShieldState && window.__gbrowseSetGShieldState({encoded});");
    for tab in &manager.tabs {
        if is_settings_url(&tab.url, settings_file_url)
            && let Some(wv) = &tab.webview
        {
            let _ = wv.evaluate_script(&script);
        }
    }
}

fn push_whats_new(manager: &TabManager, settings_file_url: &str) {
    let Ok(encoded) = serde_json::to_string(&whats_new::state_json()) else {
        return;
    };
    let script = format!("window.__gbrowseSetWhatsNew && window.__gbrowseSetWhatsNew({encoded});");
    for tab in &manager.tabs {
        if is_settings_url(&tab.url, settings_file_url)
            && let Some(wv) = &tab.webview
        {
            let _ = wv.evaluate_script(&script);
        }
    }
}

/// Pushes the live G-Shield state into every open tab so the injected
/// cosmetic/scriptlet layers honor site & global toggles immediately —
/// they only see the state baked in at webview creation time.
fn push_gshield_state_to_tabs(manager: &TabManager, gshield: &GShieldEngine) {
    #[cfg(target_os = "windows")]
    {
        let features = gshield.features();
        for tab in &manager.tabs {
            if let Some(wv) = &tab.webview {
                gshield::windows::push_tab_state(
                    wv,
                    gshield.is_site_enabled(&tab.url),
                    features.cosmetic,
                    features.scriptlets,
                );
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (manager, gshield);
}

/// Picks the tab that owns the current media session: a tab actively playing
/// audio first, otherwise the last tab that played as long as it still holds
/// resumable (paused) media. Keeping the paused session means the dynamic
/// island pill, media popup, and Windows SMTC controls stay usable after pausing.
fn current_media_session<'a>(
    manager: &'a TabManager,
    audio_stack: &[u64],
    last_audio_tab_id: Option<u64>,
) -> Option<(&'a tabs::Tab, bool)> {
    if let Some(tab) = audio_stack.iter().rev().copied().find_map(|id| {
        let idx = manager.find_index_by_id(id)?;
        let tab = manager.tabs.get(idx)?;
        tab.is_playing_audio.then_some(tab)
    }) {
        return Some((tab, true));
    }
    let tab = last_audio_tab_id
        .and_then(|id| manager.find_index_by_id(id))
        .and_then(|idx| manager.tabs.get(idx))
        .filter(|t| (t.has_media || !t.media_title.is_empty()) && !t.media_ended)?;
    Some((tab, false))
}

/// Mirrors the current media session into Windows SMTC (playing or paused),
/// or clears it when no session exists.
fn sync_media_controller(
    media: &mut Option<MediaController>,
    manager: &TabManager,
    audio_stack: &[u64],
    last_audio_tab_id: Option<u64>,
) {
    let Some(mc) = media.as_mut() else {
        return;
    };
    match current_media_session(manager, audio_stack, last_audio_tab_id) {
        Some((tab, is_playing)) => {
            let title = if tab.media_title.is_empty() {
                tab.title.as_str()
            } else {
                tab.media_title.as_str()
            };
            let art = (!tab.media_artwork.is_empty()).then_some(tab.media_artwork.as_str());
            mc.update(is_playing, title, &tab.media_artist, art);
        }
        None => mc.clear(),
    }
}

fn main() -> wry::Result<()> {
    updater::cleanup_old_binary();
    let incognito = std::env::args().any(|a| a == "--incognito");
    let mut staged_update_tag: Option<String> = None;
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    // Silently check for updates & stage g-browse.exe.new in the background (applied on close/restart).
    // Both checks are throttled to once every 24 hours and never run in Incognito.
    if !incognito {
        updater::check_and_stage_update_async(proxy.clone(), false, true);
        whats_new::refresh_async(proxy.clone(), true);
    }

    let icon_bytes: &[u8] = if incognito {
        include_bytes!("../assets/icon-incognito-64.rgba")
    } else {
        include_bytes!("../assets/icon-64.rgba")
    };
    let window_icon = Icon::from_rgba(icon_bytes.to_vec(), 64, 64).ok();

    let window = WindowBuilder::new()
        .with_title(if incognito {
            "G-browse Incognito"
        } else {
            "G-browse"
        })
        .with_decorations(false)
        .with_window_icon(window_icon)
        .with_inner_size(LogicalSize::new(1240.0, 820.0))
        .build(&event_loop)
        .expect("failed to create window");
    tabs::apply_window_bg_brush(&window, incognito);

    let mut current_toolbar_height = BASE_TOOLBAR_HEIGHT;
    let mut is_fullscreen = false;
    let initial_size = window.inner_size().to_logical::<f64>(window.scale_factor());

    // Boot splash screen overlay (covers the entire window until initial content finishes loading)
    let mut splash: Option<WebView> = tabs::debug_port_builder(
        tabs::with_system_theme(WebViewBuilder::new(), incognito),
        "GBROWSE_SHELL_DEBUG_PORT",
    )
    .with_html(include_str!("../assets/splash.html"))
    .with_bounds(Rect {
        position: LogicalPosition::new(0.0, 0.0).into(),
        size: LogicalSize::new(initial_size.width.max(1.0), initial_size.height.max(1.0)).into(),
    })
    .build_as_child(&window)
    .ok();
    if let Some(sp) = &splash {
        if incognito {
            let _ = sp.evaluate_script(
                "window.__gbrowseSetIncognito && window.__gbrowseSetIncognito(true);",
            );
        }
        tabs::bring_to_front(sp);
    }

    // Safety fallback so an offline/slow first page never leaves the splash stuck.
    {
        let splash_proxy = proxy.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(2200));
            let _ = splash_proxy.send_event(UserEvent::HideSplash);
        });
    }

    // Top chrome (logo, tab strip, navigation bar, find bar, autocomplete dropdown)
    let toolbar_proxy = proxy.clone();
    let toolbar = tabs::debug_port_builder(
        tabs::with_system_theme(WebViewBuilder::new(), incognito),
        "GBROWSE_SHELL_DEBUG_PORT",
    )
    .with_html(include_str!("../ui/dist/toolbar.html"))
    .with_bounds(toolbar_rect(initial_size.width, current_toolbar_height))
    .with_ipc_handler(move |req| {
        let _ = toolbar_proxy.send_event(UserEvent::ToolbarIpc(req.body().to_string()));
    })
    .build_as_child(&window)?;

    // Floating G-Shield popup overlay (positioned over the webpage, zero black bar!)
    let gshield_popup_proxy = proxy.clone();
    let gshield_popup = tabs::debug_port_builder(
        tabs::with_system_theme(WebViewBuilder::new(), incognito),
        "GBROWSE_SHELL_DEBUG_PORT",
    )
    .with_html(include_str!("../ui/dist/gshield.html"))
    .with_bounds(gshield_popup_rect(
        initial_size.width,
        current_toolbar_height,
    ))
    .with_ipc_handler(move |req| {
        let _ = gshield_popup_proxy.send_event(UserEvent::ToolbarIpc(req.body().to_string()));
    })
    .build_as_child(&window)?;
    let _ = gshield_popup.set_visible(false);
    let mut gshield_popup_open = false;
    let mut picker_active: Option<u64> = None;

    // Floating Downloads popup overlay (all active downloads + last 3 completed)
    let dl_popup_proxy = proxy.clone();
    let downloads_popup = tabs::debug_port_builder(
        tabs::with_system_theme(WebViewBuilder::new(), incognito),
        "GBROWSE_SHELL_DEBUG_PORT",
    )
    .with_html(include_str!("../ui/dist/downloads.html"))
    .with_bounds(downloads_popup_rect(
        initial_size.width,
        current_toolbar_height,
    ))
    .with_ipc_handler(move |req| {
        let _ = dl_popup_proxy.send_event(UserEvent::ToolbarIpc(req.body().to_string()));
    })
    .build_as_child(&window)?;
    let _ = downloads_popup.set_visible(false);
    let mut downloads_popup_open = false;

    // Site permission prompt overlay (appears under the left side of the toolbar)
    let permission_popup_proxy = proxy.clone();
    let permission_popup_builder = tabs::with_system_theme(WebViewBuilder::new(), incognito);
    let permission_popup_builder = if incognito {
        permission_popup_builder
            .with_initialization_script("window.__gbrowseInitialIncognito = true;")
    } else {
        permission_popup_builder
    };
    let permission_popup =
        tabs::debug_port_builder(permission_popup_builder, "GBROWSE_SHELL_DEBUG_PORT")
            .with_html(include_str!("../ui/dist/permission.html"))
            .with_bounds(permission_popup_rect(0.0, current_toolbar_height))
            .with_ipc_handler(move |req| {
                let _ = permission_popup_proxy
                    .send_event(UserEvent::ToolbarIpc(req.body().to_string()));
            })
            .build_as_child(&window)?;
    let _ = permission_popup.set_visible(false);
    let mut permission_popup_open = false;
    let mut shown_permission_id: Option<u64> = None;

    // Site controls popover (lock / globe in the URL bar)
    let site_menu_proxy = proxy.clone();
    let site_menu_builder = tabs::with_system_theme(WebViewBuilder::new(), incognito);
    let site_menu_builder = if incognito {
        site_menu_builder.with_initialization_script("window.__gbrowseInitialIncognito = true;")
    } else {
        site_menu_builder
    };
    let site_menu_popup = tabs::debug_port_builder(site_menu_builder, "GBROWSE_SHELL_DEBUG_PORT")
        .with_html(include_str!("../ui/dist/site-menu.html"))
        .with_bounds(site_menu_popup_rect(
            initial_size.width,
            current_toolbar_height,
            300.0,
        ))
        .with_ipc_handler(move |req| {
            let _ = site_menu_proxy.send_event(UserEvent::ToolbarIpc(req.body().to_string()));
        })
        .build_as_child(&window)?;
    let _ = site_menu_popup.set_visible(false);
    let mut site_menu_popup_open = false;
    let mut site_menu_anchor_left: f64 = 300.0;
    let mut pending_settings_section: Option<&'static str> = None;

    // Floating address-bar suggestions overlay (anchored under the toolbar,
    // layered over the webpage just like G-Shield / media popups).
    let suggestions_popup_proxy = proxy.clone();
    let suggestions_builder = tabs::with_system_theme(WebViewBuilder::new(), incognito);
    let suggestions_builder = if incognito {
        suggestions_builder.with_initialization_script("window.__gbrowseInitialIncognito = true;")
    } else {
        suggestions_builder
    };
    let suggestions_popup =
        tabs::debug_port_builder(suggestions_builder, "GBROWSE_SHELL_DEBUG_PORT")
            .with_html(include_str!("../ui/dist/suggestions.html"))
            .with_bounds(suggestions_popup_rect(
                initial_size.width,
                0.0,
                current_toolbar_height,
                40.0,
            ))
            .with_ipc_handler(move |req| {
                let _ = suggestions_popup_proxy
                    .send_event(UserEvent::ToolbarIpc(req.body().to_string()));
            })
            .build_as_child(&window)?;
    let _ = suggestions_popup.set_visible(false);
    let mut suggestions_popup_open = false;
    let mut suggestions_popup_height: f64 = 40.0;
    let mut last_suggestions_payload: Option<String> = None;

    // Floating media controls popup overlay
    let island_popup_proxy = proxy.clone();
    let island_popup = tabs::debug_port_builder(
        tabs::with_system_theme(WebViewBuilder::new(), incognito),
        "GBROWSE_SHELL_DEBUG_PORT",
    )
    .with_html(include_str!("../ui/dist/island.html"))
    .with_bounds(island_popup_rect(
        initial_size.width,
        current_toolbar_height,
    ))
    .with_ipc_handler(move |req| {
        let _ = island_popup_proxy.send_event(UserEvent::ToolbarIpc(req.body().to_string()));
    })
    .build_as_child(&window)?;
    let _ = island_popup.set_visible(false);
    let mut island_popup_open = false;
    let mut last_suggest_query: Option<String> = None;

    let sync_now_playing = |toolbar: &WebView,
                            island: &WebView,
                            manager: &TabManager,
                            audio_stack: &[u64],
                            last_audio_tab_id: Option<u64>| {
        let payload = if let Some((tab, is_playing)) =
            current_media_session(manager, audio_stack, last_audio_tab_id)
        {
            let title = if tab.media_title.is_empty() {
                tab.title.as_str()
            } else {
                tab.media_title.as_str()
            };
            json!({
                "is_playing": is_playing,
                "tab_id": tab.id,
                "title": title,
                "artist": tab.media_artist,
                "artwork": tab.media_artwork,
                "is_muted": tab.is_muted,
            })
        } else {
            json!({
                "is_playing": false,
                "tab_id": 0,
                "title": "",
                "artist": "",
                "artwork": "",
                "is_muted": false,
            })
        };
        if let Ok(encoded) = serde_json::to_string(&payload) {
            let script = format!(
                "window.__gbrowseSetNowPlaying && window.__gbrowseSetNowPlaying({encoded});"
            );
            let _ = toolbar.evaluate_script(&script);
            let _ = island.evaluate_script(&script);
        }
    };
    let media_session_active =
        |manager: &TabManager, audio_stack: &[u64], last_audio_tab_id: Option<u64>| {
            current_media_session(manager, audio_stack, last_audio_tab_id).is_some()
        };

    let mut download_manager = DownloadManager::new();
    let download_ops = DownloadOps::default();
    let last_download_dir = Arc::new(Mutex::new(downloads_dir()));
    let sync_downloads = |toolbar: &WebView, popup: &WebView, dm: &DownloadManager| {
        if let Ok(encoded) = serde_json::to_string(&dm.to_json()) {
            let _ = popup.evaluate_script(&format!("window.__gbrowseSetDownloads({encoded});"));
        }
        let active_n = dm.active_count();
        let _ =
            toolbar.evaluate_script(&format!("window.__gbrowseSetActiveDownloads({active_n});"));
    };

    // Native Windows SMTC controller owned by g-browse.exe (shows "G-browse" in Now Playing)
    let mut media = MediaController::new(&window, proxy.clone());
    let mut audio_meter = AudioMeter::new();
    let mut last_popup_closed: Option<(&'static str, Instant)> = None;
    let mut audio_stack: Vec<u64> = Vec::new();
    let mut last_audio_tab_id: Option<u64> = None;
    let mut gshield_close_token: u64 = 0;
    let mut downloads_close_token: u64 = 0;
    let mut island_close_token: u64 = 0;
    let mut site_menu_close_token: u64 = 0;
    let mut permission_close_token: u64 = 0;

    // Shared persistent profile context (stores cookies, localStorage, IndexedDB)
    let data_dir = profile_dir();
    let _ = std::fs::create_dir_all(&data_dir);
    let mut web_context = WebContext::new(Some(data_dir));

    // Prepare custom G-Browse home & settings pages
    let base_home_url = home_page_url();
    let home_url = if incognito {
        format!("{base_home_url}?incognito=1")
    } else {
        base_home_url
    };
    let settings_url = settings_page_url();

    // Initialize G-Shield (3-layer ad & tracker blocker)
    let gshield = GShieldEngine::load(incognito, proxy.clone());

    // Load session, history & bookmarks (debounced saves for smooth browsing; skipped in Incognito)
    let mut storage = Storage::load(incognito);
    if storage.vertical_tabs_enabled() {
        current_toolbar_height = VERTICAL_TOOLBAR_HEIGHT;
        let _ = toolbar.set_bounds(toolbar_rect(initial_size.width, current_toolbar_height));
    }
    let permission_store = storage.permission_handle();
    let permission_broker = PermissionBroker::new();
    let mut session_dirty = false;
    let mut last_session_save = Instant::now();
    let mut last_gshield_ui = Instant::now() - Duration::from_secs(1);
    let mut last_gshield_state_push = Instant::now() - Duration::from_secs(1);
    let mut gshield_flush_scheduled = false;

    // Restore tabs lazily in normal mode; start fresh in Incognito.
    let mut manager = TabManager::new();
    let initial_active = if incognito {
        manager.add_lazy_tab(home_url.clone(), "G-browse Incognito".to_string());
        0
    } else {
        let session = storage.load_session();
        for saved in session.tabs {
            let resolved_url = if is_home_url(&saved.url, &home_url) {
                home_url.clone()
            } else if is_settings_url(&saved.url, &settings_url) {
                settings_url.clone()
            } else {
                saved.url
            };
            manager.add_lazy_tab(resolved_url, saved.title);
        }
        let mut active = session.active_index;
        // After an update, open Settings on the What's New page once.
        if whats_new::is_new() {
            let idx = if let Some(existing) = manager
                .tabs
                .iter()
                .position(|t| is_settings_url(&t.url, &settings_url))
            {
                existing
            } else {
                let i = manager.tabs.len();
                manager.add_lazy_tab(settings_url.clone(), "Settings — G-browse".to_string());
                i
            };
            manager.tabs[idx].url = settings_url.clone();
            manager.tabs[idx].title = "Settings — G-browse".to_string();
            active = idx;
        }
        active
    };
    let initial_sidebar_width = sidebar_resting_width(&storage);
    let bounds = content_rect(
        initial_size.width,
        initial_size.height,
        current_toolbar_height,
        initial_sidebar_width,
    );
    manager.activate(
        initial_active,
        &window,
        &mut web_context,
        &proxy,
        &gshield,
        &last_download_dir,
        &download_ops,
        &permission_store,
        &permission_broker,
        incognito,
        bounds,
    )?;

    // Vertical tabs sidebar (left, below the toolbar). Created after the
    // active page so hover-expanding the rail layers it over the page.
    let sidebar_proxy = proxy.clone();
    let sidebar_builder = tabs::with_system_theme(WebViewBuilder::new(), incognito);
    let sidebar_builder = if incognito {
        sidebar_builder.with_initialization_script("window.__gbrowseInitialIncognito = true;")
    } else {
        sidebar_builder
    };
    let sidebar = tabs::debug_port_builder(sidebar_builder, "GBROWSE_SHELL_DEBUG_PORT")
        .with_html(include_str!("../ui/dist/sidebar.html"))
        .with_bounds(sidebar_rect(
            sidebar_current_width(&storage, false),
            initial_size.height,
            current_toolbar_height,
        ))
        .with_ipc_handler(move |req| {
            let _ = sidebar_proxy.send_event(UserEvent::ToolbarIpc(req.body().to_string()));
        })
        .build_as_child(&window)?;
    let _ = sidebar.set_visible(storage.vertical_tabs_enabled());
    let mut sidebar_hovered = false;
    let mut sidebar_spring = SidebarSpring::new(sidebar_current_width(&storage, false));
    let mut sidebar_anim_id: u64 = 0;
    let mut sidebar_anim_cancel: Option<Arc<AtomicBool>> = None;

    if incognito {
        let _ = toolbar
            .evaluate_script("window.__gbrowseSetIncognito && window.__gbrowseSetIncognito(true);");
        let _ = gshield_popup
            .evaluate_script("window.__gbrowseSetIncognito && window.__gbrowseSetIncognito(true);");
        let _ = downloads_popup
            .evaluate_script("window.__gbrowseSetIncognito && window.__gbrowseSetIncognito(true);");
    }
    if let Some(sp) = &splash {
        tabs::bring_to_front(sp);
    }
    sync_toolbar(
        &toolbar,
        &gshield_popup,
        &sidebar,
        &manager,
        &storage,
        &gshield,
        &home_url,
        &settings_url,
    );

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;

        let window_logical = || window.inner_size().to_logical::<f64>(window.scale_factor());
        let apply_layout = |toolbar: &WebView,
                            manager: &TabManager,
                            tb_height: f64,
                            gb_open: bool,
                            dl_open: bool,
                            perm_open: bool,
                            site_open: bool,
                            sidebar: &WebView,
                            vertical_tabs: bool,
                            auto_collapse: bool,
                            sidebar_hovered: bool,
                            fullscreen: bool| {
            let sz = window_logical();
            let resting = if vertical_tabs {
                if auto_collapse {
                    SIDEBAR_WIDTH_RAIL
                } else {
                    SIDEBAR_WIDTH_FULL
                }
            } else {
                0.0
            };
            let _ = toolbar.set_bounds(toolbar_rect(sz.width, tb_height));
            if vertical_tabs && !fullscreen {
                let width = if auto_collapse && !sidebar_hovered {
                    SIDEBAR_WIDTH_RAIL
                } else {
                    SIDEBAR_WIDTH_FULL
                };
                let _ = sidebar.set_bounds(sidebar_rect(width, sz.height, tb_height));
                let _ = sidebar.set_visible(true);
                tabs::bring_to_front(sidebar);
            } else {
                let _ = sidebar.set_visible(false);
            }
            manager.resize_active(sz.width, sz.height, tb_height, resting);
            tabs::bring_to_front(toolbar);
            if gb_open {
                let _ = gshield_popup.set_bounds(gshield_popup_rect(sz.width, tb_height));
                tabs::bring_to_front(&gshield_popup);
            }
            if dl_open {
                let _ = downloads_popup.set_bounds(downloads_popup_rect(sz.width, tb_height));
                tabs::bring_to_front(&downloads_popup);
            }
            if perm_open {
                let _ = permission_popup.set_bounds(permission_popup_rect(resting, tb_height));
                tabs::bring_to_front(&permission_popup);
            }
            if site_open {
                let _ = site_menu_popup.set_bounds(site_menu_popup_rect(
                    sz.width,
                    tb_height,
                    site_menu_anchor_left,
                ));
                tabs::bring_to_front(&site_menu_popup);
            }
        };

        let close_popups = |gshield_open: &mut bool,
                            dl_open: &mut bool,
                            island_open: &mut bool,
                            site_open: &mut bool| {
            if *gshield_open {
                *gshield_open = false;
                let _ = gshield_popup.set_visible(false);
            }
            if *dl_open {
                *dl_open = false;
                let _ = downloads_popup.set_visible(false);
            }
            if *island_open {
                *island_open = false;
            }
            let _ = island_popup.set_visible(false);
            if *site_open {
                *site_open = false;
                let _ = site_menu_popup.set_visible(false);
            }
        };

        // ---- Shared popup enter/exit animation coordination ----------------
        macro_rules! show_popup_anim {
            ($wv:expr) => {{
                let _ = $wv.evaluate_script(
                    "window.__gbrowsePopupOpen && window.__gbrowsePopupOpen();",
                );
            }};
        }

        macro_rules! force_hide_gshield {
            () => {{
                gshield_close_token = gshield_close_token.wrapping_add(1);
                gshield_popup_open = false;
                let _ = gshield_popup.set_visible(false);
            }};
        }
        macro_rules! force_hide_downloads {
            () => {{
                downloads_close_token = downloads_close_token.wrapping_add(1);
                downloads_popup_open = false;
                let _ = downloads_popup.set_visible(false);
            }};
        }
        macro_rules! force_hide_island {
            () => {{
                island_close_token = island_close_token.wrapping_add(1);
                island_popup_open = false;
                let _ = island_popup.set_visible(false);
            }};
        }
        macro_rules! force_hide_site_menu {
            () => {{
                site_menu_close_token = site_menu_close_token.wrapping_add(1);
                site_menu_popup_open = false;
                let _ = site_menu_popup.set_visible(false);
                let _ = toolbar.evaluate_script(
                    "window.__gbrowseSetSiteMenuOpen && window.__gbrowseSetSiteMenuOpen(false);",
                );
            }};
        }

        macro_rules! hide_suggestions_popup {
            () => {{
                suggestions_popup_open = false;
                last_suggestions_payload = None;
                let _ = suggestions_popup.set_visible(false);
                let _ = toolbar.evaluate_script(
                    "window.__gbrowseCloseSuggestions && window.__gbrowseCloseSuggestions();",
                );
            }};
        }

        macro_rules! stop_sidebar_anim {
            () => {{
                if let Some(cancel) = sidebar_anim_cancel.take() {
                    cancel.store(true, Ordering::Relaxed);
                }
                sidebar_anim_id = sidebar_anim_id.wrapping_add(1);
            }};
        }

        macro_rules! hide_gshield_popup {
            () => {{
                if gshield_popup_open {
                    gshield_close_token = gshield_close_token.wrapping_add(1);
                    let _ = gshield_popup.evaluate_script(
                        "window.__gbrowsePopupClose && window.__gbrowsePopupClose();",
                    );
                    gshield_popup_open = false;
                    schedule_popup_hide(&proxy, PopupKind::GShield, gshield_close_token);
                }
            }};
        }
        macro_rules! hide_downloads_popup {
            () => {{
                if downloads_popup_open {
                    downloads_close_token = downloads_close_token.wrapping_add(1);
                    let _ = downloads_popup.evaluate_script(
                        "window.__gbrowsePopupClose && window.__gbrowsePopupClose();",
                    );
                    downloads_popup_open = false;
                    schedule_popup_hide(&proxy, PopupKind::Downloads, downloads_close_token);
                }
            }};
        }
        macro_rules! hide_island_popup {
            () => {{
                if island_popup_open {
                    island_close_token = island_close_token.wrapping_add(1);
                    let _ = island_popup.evaluate_script(
                        "window.__gbrowsePopupClose && window.__gbrowsePopupClose();",
                    );
                    island_popup_open = false;
                    schedule_popup_hide(&proxy, PopupKind::Island, island_close_token);
                }
            }};
        }
        macro_rules! hide_site_menu {
            () => {{
                if site_menu_popup_open {
                    site_menu_close_token = site_menu_close_token.wrapping_add(1);
                    let _ = site_menu_popup.evaluate_script(
                        "window.__gbrowsePopupClose && window.__gbrowsePopupClose();",
                    );
                    site_menu_popup_open = false;
                    schedule_popup_hide(&proxy, PopupKind::SiteMenu, site_menu_close_token);
                    let _ = toolbar.evaluate_script(
                        "window.__gbrowseSetSiteMenuOpen && window.__gbrowseSetSiteMenuOpen(false);",
                    );
                }
            }};
        }
        macro_rules! hide_permission_popup {
            () => {{
                if permission_popup_open {
                    permission_close_token = permission_close_token.wrapping_add(1);
                    let _ = permission_popup.evaluate_script(
                        "window.__gbrowsePopupClose && window.__gbrowsePopupClose();",
                    );
                    permission_popup_open = false;
                    schedule_popup_hide(&proxy, PopupKind::Permission, permission_close_token);
                }
            }};
        }

        macro_rules! refresh_site_menu {
            () => {{
                if site_menu_popup_open {
                    let still_valid = push_site_menu(
                        &site_menu_popup,
                        &manager,
                        &storage,
                        &home_url,
                        &settings_url,
                        incognito,
                    )
                    .is_some();
                    if !still_valid {
                        hide_site_menu!();
                    }
                }
            }};
        }

        // Shows the permission prompt for the active tab's first queued
        // request, or hides it when there is nothing to answer.
        macro_rules! refresh_permission_prompt {
            () => {{
                let active_id = manager.active_tab().map(|t| t.id);
                let next = active_id.and_then(|id| permission_broker.front_for_tab(id));
                match next {
                    Some(info) => {
                        // Prompt takes priority over the site controls popover.
                        hide_site_menu!();
                        let changed =
                            !permission_popup_open || shown_permission_id != Some(info.id);
                        if changed {
                            shown_permission_id = Some(info.id);
                            if let Ok(encoded) = serde_json::to_string(&info.to_json(incognito)) {
                                let _ = permission_popup.evaluate_script(&format!(
                                    "window.__gbrowseSetPermissionPrompt && window.__gbrowseSetPermissionPrompt({encoded});"
                                ));
                            }
                            let _ = permission_popup.set_bounds(permission_popup_rect(
                                sidebar_resting_width(&storage),
                                current_toolbar_height,
                            ));
                            permission_close_token = permission_close_token.wrapping_add(1);
                            let _ = permission_popup.set_visible(true);
                            permission_popup_open = true;
                            show_popup_anim!(permission_popup);
                        }
                        tabs::bring_to_front(&permission_popup);
                    }
                    None => {
                        hide_permission_popup!();
                        shown_permission_id = None;
                    }
                }
            }};
        }

        // Rate-limits page-triggerable `open_incognito` spawns (see the
        // shortcut whitelist in tabs.rs) to one window per 2 seconds.
        let mut last_incognito_spawn: Option<Instant> = None;

        // Activates a tab with fullscreen-correct bounds, persists the
        // session (never in Incognito mode), and syncs the toolbar UI.
        // Replaces eight near-identical copy-pasted blocks below.
        macro_rules! activate_and_sync {
            ($idx:expr, save: $save:expr, focus_url: $focus:expr) => {{
                let idx = $idx;
                hide_site_menu!();
                hide_suggestions_popup!();
                let bounds = if is_fullscreen {
                    let phys = window.inner_size();
                    Rect {
                        position: PhysicalPosition::new(0, 0).into(),
                        size: phys.into(),
                    }
                } else {
                    let sz = window_logical();
                    content_rect(
                        sz.width,
                        sz.height,
                        current_toolbar_height,
                        sidebar_resting_width(&storage),
                    )
                };
                let _ = manager.activate(
                    idx,
                    &window,
                    &mut web_context,
                    &proxy,
                    &gshield,
                    &last_download_dir,
                    &download_ops,
                    &permission_store,
                    &permission_broker,
                    incognito,
                    bounds,
                );
                if is_fullscreen {
                    if let Some(wv) = manager.active_tab().and_then(|t| t.webview.as_ref()) {
                        let _ = wv.evaluate_script(
                            "window.__gbrowseFullscreenUi && window.__gbrowseFullscreenUi(true);",
                        );
                        tabs::bring_to_front(wv);
                    }
                } else if storage.vertical_tabs_enabled() {
                    tabs::bring_to_front(&sidebar);
                }
                if $save && !incognito {
                    storage.save_session(&manager.saved_tabs(), manager.active_index);
                }
                // Drop media state for closed tabs so stale sessions (and the
                // audio meter) never linger after a tab goes away.
                audio_stack.retain(|&id| manager.find_index_by_id(id).is_some());
                if last_audio_tab_id
                    .is_some_and(|id| manager.find_index_by_id(id).is_none())
                {
                    last_audio_tab_id = None;
                }
                let active_playing_id = audio_stack.iter().rev().copied().find(|&id| {
                    manager
                        .find_index_by_id(id)
                        .and_then(|i| manager.tabs.get(i))
                        .is_some_and(|t| t.is_playing_audio)
                });
                audio_meter.set_active(active_playing_id.is_some(), &proxy);
                sync_media_controller(&mut media, &manager, &audio_stack, last_audio_tab_id);
                sync_now_playing(&toolbar, &island_popup, &manager, &audio_stack, last_audio_tab_id);
                if island_popup_open
                    && !media_session_active(&manager, &audio_stack, last_audio_tab_id)
                {
                    island_popup_open = false;
                    let _ = island_popup.set_visible(false);
                }
                sync_toolbar(&toolbar, &gshield_popup, &sidebar,
                    &manager,
                    &storage,
                    &gshield,
                    &home_url,
                    &settings_url,
                );
                if $focus {
                    let _ = toolbar.evaluate_script("window.__gbrowseFocusUrl();");
                }
                refresh_permission_prompt!();
            }};
        }

        let mut handle_action = |action: &str| {
            if let Some(digit) = action.strip_prefix("switch_tab:") {
                if let Ok(num) = digit.parse::<usize>()
                    && !manager.tabs.is_empty()
                {
                    let target = if num == 9 {
                        manager.tabs.len() - 1
                    } else {
                        (num.saturating_sub(1)).min(manager.tabs.len() - 1)
                    };
                    close_popups(
                        &mut gshield_popup_open,
                        &mut downloads_popup_open,
                        &mut island_popup_open,
                        &mut site_menu_popup_open,
                    );
                    activate_and_sync!(target, save: true, focus_url: false);
                }
                return;
            }
            match action {
            "new_tab" => {
                let idx = manager.tabs.len();
                manager.add_lazy_tab(home_url.clone(), "New Tab".to_string());
                activate_and_sync!(idx, save: true, focus_url: true);
            }
            "close_active_tab" | "close_tab" => {
                let idx = manager.active_index;
                if let Some(id) = manager.active_tab().map(|t| t.id) {
                    permission_broker.deny_tab(id);
                }
                if manager.tabs.len() <= 1 {
                    let _ = manager.close_at(idx);
                    manager.add_lazy_tab(home_url.clone(), "New Tab".to_string());
                } else {
                    let _ = manager.close_at(idx);
                }
                activate_and_sync!(manager.active_index, save: true, focus_url: false);
            }
            "reopen_tab" => {
                if let Some(saved) = manager.closed_tabs.pop() {
                    let idx = manager.tabs.len();
                    manager.add_lazy_tab(saved.url, saved.title);
                    activate_and_sync!(idx, save: true, focus_url: false);
                }
            }
            "next_tab" => {
                if manager.tabs.len() > 1 {
                    let next = (manager.active_index + 1) % manager.tabs.len();
                    activate_and_sync!(next, save: true, focus_url: false);
                }
            }
            "prev_tab" => {
                if manager.tabs.len() > 1 {
                    let prev = (manager.active_index + manager.tabs.len() - 1) % manager.tabs.len();
                    activate_and_sync!(prev, save: true, focus_url: false);
                }
            }
            "back" => {
                hide_site_menu!();
                if let Some(id) = manager.active_tab().map(|t| t.id) {
                    permission_broker.deny_tab(id);
                }
                if let Some(wv) = manager.active_tab().and_then(|t| t.webview.as_ref()) {
                    let _ = wv.evaluate_script("history.back()");
                }
                refresh_permission_prompt!();
            }
            "forward" => {
                hide_site_menu!();
                if let Some(id) = manager.active_tab().map(|t| t.id) {
                    permission_broker.deny_tab(id);
                }
                if let Some(wv) = manager.active_tab().and_then(|t| t.webview.as_ref()) {
                    let _ = wv.evaluate_script("history.forward()");
                }
                refresh_permission_prompt!();
            }
            "reload" => {
                hide_site_menu!();
                if let Some(id) = manager.active_tab().map(|t| t.id) {
                    permission_broker.deny_tab(id);
                }
                if let Some(wv) = manager.active_tab().and_then(|t| t.webview.as_ref()) {
                    let _ = wv.evaluate_script("location.reload()");
                }
                refresh_permission_prompt!();
            }
            "stop" => {
                if let Some(wv) = manager.active_tab().and_then(|t| t.webview.as_ref()) {
                    let _ = wv.evaluate_script("window.stop()");
                }
                if let Some(tab) = manager.active_tab_mut() {
                    tab.is_loading = false;
                }
                sync_toolbar(&toolbar, &gshield_popup, &sidebar, &manager, &storage, &gshield, &home_url, &settings_url);
            }
            "home" => {
                hide_site_menu!();
                if let Some(id) = manager.active_tab().map(|t| t.id) {
                    permission_broker.deny_tab(id);
                }
                if let Some(tab) = manager.active_tab_mut() {
                    tab.url = home_url.clone();
                    tab.blocked_count = 0;
                    if let Ok(mut u) = tab.shared_url.lock() {
                        *u = home_url.clone();
                    }
                    if let Some(wv) = &tab.webview {
                        let _ = wv.load_url(&home_url);
                    }
                }
                if !incognito {
                    storage.save_session(&manager.saved_tabs(), manager.active_index);
                }
                sync_toolbar(&toolbar, &gshield_popup, &sidebar, &manager, &storage, &gshield, &home_url, &settings_url);
                refresh_permission_prompt!();
            }
            "focus_url" => {
                let _ = toolbar.focus();
                let _ = toolbar.evaluate_script("window.__gbrowseFocusUrl();");
            }
            "find" => {
                let _ = toolbar.focus();
                let _ = toolbar.evaluate_script("window.__gbrowseOpenFind();");
            }
            "toggle_bookmark" | "bookmark" => {
                if let Some(tab) = manager.active_tab()
                    && !is_home_url(&tab.url, &home_url) {
                        let saved = storage.toggle_bookmark(&tab.url, &tab.title);
                        let flag = if saved { "true" } else { "false" };
                        let _ = toolbar
                            .evaluate_script(&format!("window.__gbrowseSetBookmarked({flag});"));
                    }
            }
            "toggle_gshield" => {
                if let Some(tab) = manager.active_tab_mut()
                    && !is_home_url(&tab.url, &home_url) {
                        let _enabled = gshield.toggle_site(&tab.url);
                        let tab_id = tab.id;
                        tab.blocked_count = 0;
                        if let Some(wv) = &tab.webview {
                            let _ = wv.evaluate_script("location.reload()");
                        }
                        permission_broker.deny_tab(tab_id);
                    }
                push_gshield_state_to_tabs(&manager, &gshield);
                sync_toolbar(&toolbar, &gshield_popup, &sidebar, &manager, &storage, &gshield, &home_url, &settings_url);
                refresh_permission_prompt!();
            }
            "open_filters" => {
                let path = gshield::custom_rules_path();
                #[cfg(target_os = "windows")]
                {
                    let _ = std::process::Command::new("notepad.exe").arg(path).spawn();
                }
                #[cfg(target_os = "macos")]
                {
                    let _ = std::process::Command::new("open").arg(path).spawn();
                }
                #[cfg(target_os = "linux")]
                {
                    let _ = std::process::Command::new("xdg-open").arg(path).spawn();
                }
            }
            "zoom_in" => {
                if let Some(tab) = manager.active_tab_mut() {
                    tab.zoom = (tab.zoom + 0.1).min(2.5);
                    if let Some(wv) = &tab.webview {
                        let _ = wv.zoom(tab.zoom);
                    }
                }
            }
            "zoom_out" => {
                if let Some(tab) = manager.active_tab_mut() {
                    tab.zoom = (tab.zoom - 0.1).max(0.5);
                    if let Some(wv) = &tab.webview {
                        let _ = wv.zoom(tab.zoom);
                    }
                }
            }
            "zoom_reset" => {
                if let Some(tab) = manager.active_tab_mut() {
                    tab.zoom = 1.0;
                    if let Some(wv) = &tab.webview {
                        let _ = wv.zoom(1.0);
                    }
                }
            }
            "toggle_fullscreen" => {
                let next = !is_fullscreen;
                let _ = proxy.send_event(UserEvent::FullscreenChanged(next));
            }
            "exit_fullscreen" => {
                if is_fullscreen {
                    let _ = proxy.send_event(UserEvent::FullscreenChanged(false));
                }
            }
            "open_incognito" => {
                // Web content can reach this via the (now-restricted) shortcut
                // whitelist, so cap spawning to one window per 2 seconds.
                let now = Instant::now();
                let recently_spawned = matches!(
                    last_incognito_spawn,
                    Some(t) if now.duration_since(t) < Duration::from_secs(2)
                );
                if !recently_spawned {
                    last_incognito_spawn = Some(now);
                    if let Ok(exe) = std::env::current_exe() {
                        let _ = std::process::Command::new(exe).arg("--incognito").spawn();
                    }
                }
            }
            "open_settings" => {
                close_popups(
                    &mut gshield_popup_open,
                    &mut downloads_popup_open,
                    &mut island_popup_open,
                    &mut site_menu_popup_open,
                );
                let idx = if let Some(existing) = manager
                    .tabs
                    .iter()
                    .position(|t| is_settings_url(&t.url, &settings_url))
                {
                    existing
                } else {
                    let i = manager.tabs.len();
                    manager.add_lazy_tab(settings_url.clone(), "Settings — G-browse".to_string());
                    i
                };
                activate_and_sync!(idx, save: false, focus_url: false);
                session_dirty = true;
                push_settings_data(&manager, &storage, &gshield, &settings_url);
            }
            "open_downloads_folder" => {
                let dir = last_download_dir
                    .lock()
                    .map(|p| p.clone())
                    .unwrap_or_else(|_| downloads_dir());
                let _ = std::fs::create_dir_all(&dir);
                #[cfg(target_os = "windows")]
                {
                    let _ = std::process::Command::new("explorer.exe").arg(dir).spawn();
                }
            }
            "clear_history" => {
                storage.clear_history();
                let _ = toolbar
                    .evaluate_script("window.__gbrowseSetSuggestions && window.__gbrowseSetSuggestions([]);");
                push_settings_data(&manager, &storage, &gshield, &settings_url);
            }
            "toggle_gshield_global" => {
                gshield.toggle_global();
                push_gshield_state_to_tabs(&manager, &gshield);
                push_settings_data(&manager, &storage, &gshield, &settings_url);
                sync_toolbar(&toolbar, &gshield_popup, &sidebar,
                    &manager,
                    &storage,
                    &gshield,
                    &home_url,
                    &settings_url,
                );
            }
            "check_updates" => {
                // Manual checks always bypass the 24-hour throttle; Incognito
                // checks still work but never persist state to disk.
                updater::check_and_stage_update_async(proxy.clone(), true, !incognito);
            }
            "restart_to_update" => {
                if !incognito {
                    storage.save_session(&manager.saved_tabs(), manager.active_index);
                }
                if updater::apply_staged_update(true) {
                    *control_flow = ControlFlow::Exit;
                }
            }
            _ => {}
        }
        };

        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                permission_broker.deny_all();
                if !incognito {
                    storage.save_session(&manager.saved_tabs(), manager.active_index);
                }
                if staged_update_tag.is_some() {
                    updater::apply_staged_update(false);
                }
                *control_flow = ControlFlow::Exit;
            }

            Event::WindowEvent {
                event: WindowEvent::Resized(new_size),
                ..
            } => {
                let logical = new_size.to_logical::<f64>(window.scale_factor());
                if is_fullscreen {
                    if let Some(wv) = manager.active_tab().and_then(|t| t.webview.as_ref()) {
                        let _ = wv.set_bounds(Rect {
                            position: PhysicalPosition::new(0, 0).into(),
                            size: new_size.into(),
                        });
                    }
                } else {
                    let resting = sidebar_resting_width(&storage);
                    let _ = toolbar.set_bounds(toolbar_rect(logical.width, current_toolbar_height));
                    if storage.vertical_tabs_enabled() {
                        let width = if sidebar_spring.running {
                            sidebar_spring
                                .position
                                .clamp(SIDEBAR_WIDTH_RAIL, SIDEBAR_WIDTH_FULL)
                        } else {
                            sidebar_current_width(&storage, sidebar_hovered)
                        };
                        let _ = sidebar.set_bounds(sidebar_rect(
                            width,
                            logical.height,
                            current_toolbar_height,
                        ));
                        let _ = sidebar.set_visible(true);
                        tabs::bring_to_front(&sidebar);
                    }
                    manager.resize_active(
                        logical.width,
                        logical.height,
                        current_toolbar_height,
                        resting,
                    );
                    if gshield_popup_open {
                        let _ = gshield_popup
                            .set_bounds(gshield_popup_rect(logical.width, current_toolbar_height));
                        tabs::bring_to_front(&gshield_popup);
                    }
                    if downloads_popup_open {
                        let _ = downloads_popup
                            .set_bounds(downloads_popup_rect(logical.width, current_toolbar_height));
                        tabs::bring_to_front(&downloads_popup);
                    }
                    if island_popup_open {
                        let _ = island_popup
                            .set_bounds(island_popup_rect(logical.width, current_toolbar_height));
                        let scale = window.scale_factor();
                        tabs::set_webview_rounded_region(
                            &island_popup,
                            (ISLAND_POPUP_WIDTH * scale).round() as i32,
                            (ISLAND_POPUP_HEIGHT * scale).round() as i32,
                            (18.0 * scale).round() as i32,
                        );
                        tabs::bring_to_front(&island_popup);
                    }
                    if permission_popup_open {
                        let _ = permission_popup
                            .set_bounds(permission_popup_rect(resting, current_toolbar_height));
                        tabs::bring_to_front(&permission_popup);
                    }
                    if site_menu_popup_open {
                        let _ = site_menu_popup.set_bounds(site_menu_popup_rect(
                            logical.width,
                            current_toolbar_height,
                            site_menu_anchor_left,
                        ));
                        tabs::bring_to_front(&site_menu_popup);
                    }
                    if suggestions_popup_open {
                        let _ = suggestions_popup.set_bounds(suggestions_popup_rect(
                            logical.width,
                            resting,
                            current_toolbar_height,
                            suggestions_popup_height,
                        ));
                        tabs::bring_to_front(&suggestions_popup);
                    }
                }
                if let Some(sp) = &splash {
                    let _ = sp.set_bounds(Rect {
                        position: LogicalPosition::new(0.0, 0.0).into(),
                        size: LogicalSize::new(logical.width.max(1.0), logical.height.max(1.0))
                            .into(),
                    });
                    tabs::bring_to_front(sp);
                }
            }

            Event::UserEvent(UserEvent::Shortcut(cmd)) => {
                handle_action(&cmd);
            }

            Event::UserEvent(UserEvent::OpenInNewTab(url)) => {
                let idx = manager.tabs.len();
                manager.add_lazy_tab(url, "New Tab".to_string());
                activate_and_sync!(idx, save: true, focus_url: false);
            }

            Event::UserEvent(UserEvent::PermissionRequested) => {
                permission_broker.resolve_auto_decisions();
                refresh_permission_prompt!();
            }

            Event::UserEvent(UserEvent::ToolbarIpc(body)) => {
                let Ok(value) = serde_json::from_str::<Value>(&body) else {
                    return;
                };
                match value.get("type").and_then(Value::as_str) {
                    Some("navigate") => {
                        if let Some(raw) = value.get("url").and_then(Value::as_str) {
                            hide_site_menu!();
                            hide_suggestions_popup!();
                            let target = normalize_url(raw, &home_url, &settings_url);
                            if let Some(id) = manager.active_tab().map(|t| t.id) {
                                permission_broker.deny_tab(id);
                            }
                            if let Some(tab) = manager.active_tab_mut() {
                                tab.url = target.clone();
                                tab.blocked_count = 0;
                                if let Ok(mut u) = tab.shared_url.lock() {
                                    *u = target.clone();
                                }
                                if let Some(wv) = &tab.webview {
                                    let _ = wv.load_url(&target);
                                }
                            }
                                if !incognito {
                                    storage.save_session(&manager.saved_tabs(), manager.active_index);
                                }
                                sync_toolbar(&toolbar, &gshield_popup, &sidebar, &manager, &storage, &gshield, &home_url, &settings_url);
                                refresh_permission_prompt!();
                            }
                        }
                    Some("select_tab") => {
                        if let Some(id) = value.get("id").and_then(Value::as_u64)
                            && let Some(idx) = manager.find_index_by_id(id)
                        {
                            activate_and_sync!(idx, save: true, focus_url: false);
                        }
                    }
                    Some("close_tab") => {
                        if let Some(id) = value.get("id").and_then(Value::as_u64)
                            && let Some(idx) = manager.find_index_by_id(id)
                        {
                            permission_broker.deny_tab(id);
                            if manager.tabs.len() <= 1 {
                                let _ = manager.close_at(idx);
                                manager.add_lazy_tab(home_url.clone(), "New Tab".to_string());
                            } else {
                                let _ = manager.close_at(idx);
                            }
                            activate_and_sync!(manager.active_index, save: true, focus_url: false);
                        }
                    }
                    Some("suggest") => {
                        let query = value
                            .get("query")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .trim();
                        let items: Vec<Value> = storage
                            .suggest(query, 5)
                            .into_iter()
                            .map(|s| {
                                json!({
                                    "url": s.url,
                                    "title": s.title,
                                    "kind": s.kind,
                                    "visits": s.visits,
                                    "last_visited": s.last_visited,
                                    "bookmarked": s.bookmarked,
                                })
                            })
                            .collect();
                        last_suggest_query = Some(query.to_string());
                        if let (Ok(encoded), Ok(query_json)) =
                            (serde_json::to_string(&items), serde_json::to_string(query))
                        {
                            let _ = toolbar.evaluate_script(&format!(
                                "window.__gbrowseSetSuggestions && window.__gbrowseSetSuggestions({encoded}, {query_json});"
                            ));
                        }
                        if !query.is_empty() && !incognito && storage.search_suggestions_enabled() {
                            let q = query.to_string();
                            let proxy = proxy.clone();
                            std::thread::spawn(move || {
                                if let Some(items) = fetch_web_suggestions(&q) {
                                    let _ =
                                        proxy.send_event(UserEvent::WebSuggestions { query: q, items });
                                }
                            });
                        }
                    }
                    Some("suggestions_render") => {
                        let items_val = value.get("items").cloned().unwrap_or_else(|| json!([]));
                        let items_empty = !items_val
                            .as_array()
                            .is_some_and(|items| !items.is_empty());
                        let closing = value
                            .get("closing")
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                        let payload = json!({
                            "items": items_val,
                            "query": value.get("query").and_then(Value::as_str).unwrap_or(""),
                            "selected_index": value
                                .get("selected_index")
                                .and_then(Value::as_i64)
                                .unwrap_or(-1),
                            "opening": value.get("opening").and_then(Value::as_bool).unwrap_or(false),
                            "closing": closing,
                        });
                        if let Ok(encoded) = serde_json::to_string(&payload) {
                            last_suggestions_payload = Some(encoded.clone());
                            // A closing frame only animates if this popup was
                            // already open; forced hides stay hidden even if the
                            // toolbar's deferred close frame arrives afterwards.
                            if items_empty || (closing && !suggestions_popup_open) {
                                suggestions_popup_open = false;
                                let _ = suggestions_popup.set_visible(false);
                            } else {
                                let _ = suggestions_popup.evaluate_script(&format!(
                                    "window.__gbrowseSetSuggestionsView && window.__gbrowseSetSuggestionsView({encoded});"
                                ));
                                suggestions_popup_height = value
                                    .get("height")
                                    .and_then(Value::as_f64)
                                    .unwrap_or(40.0)
                                    .clamp(1.0, SUGGESTIONS_POPUP_MAX_HEIGHT);
                                let sz = window_logical();
                                let _ = suggestions_popup.set_bounds(suggestions_popup_rect(
                                    sz.width,
                                    sidebar_resting_width(&storage),
                                    current_toolbar_height,
                                    suggestions_popup_height,
                                ));
                                if !suggestions_popup_open {
                                    suggestions_popup_open = true;
                                    let _ = suggestions_popup.set_visible(true);
                                }
                                tabs::bring_to_front(&suggestions_popup);
                            }
                        }
                    }
                    Some("request_suggestions_view") => {
                        if let Some(encoded) = &last_suggestions_payload {
                            let _ = suggestions_popup.evaluate_script(&format!(
                                "window.__gbrowseSetSuggestionsView && window.__gbrowseSetSuggestionsView({encoded});"
                            ));
                        }
                    }
                    Some("suggestions_pick") => {
                        if let Some(url) = value.get("url").and_then(Value::as_str)
                            && (url.starts_with("http://") || url.starts_with("https://"))
                            && let Ok(url_json) = serde_json::to_string(url)
                        {
                            suggestions_popup_open = false;
                            let _ = suggestions_popup.set_visible(false);
                            let _ = toolbar.evaluate_script(&format!(
                                "window.__gbrowsePickSuggestion && window.__gbrowsePickSuggestion({url_json});"
                            ));
                        }
                    }
                    Some("suggestions_hover") => {
                        if let Some(index) = value.get("index").and_then(Value::as_i64) {
                            let _ = toolbar.evaluate_script(&format!(
                                "window.__gbrowseSetSuggestionHover && window.__gbrowseSetSuggestionHover({index});"
                            ));
                        }
                    }
                    Some("suggestions_delete") => {
                        if let Some(url) = value.get("url").and_then(Value::as_str) {
                            storage.remove_history_entry(url);
                            push_settings_data(&manager, &storage, &gshield, &settings_url);
                            if let Ok(url_json) = serde_json::to_string(url) {
                                let _ = toolbar.evaluate_script(&format!(
                                    "window.__gbrowseRemoveSuggestion && window.__gbrowseRemoveSuggestion({url_json});"
                                ));
                            }
                        }
                    }
                    Some("find") => {
                        if let Some(query) = value.get("query").and_then(Value::as_str) {
                            let backwards = value
                                .get("backwards")
                                .and_then(Value::as_bool)
                                .unwrap_or(false);
                            if let Ok(q_json) = serde_json::to_string(query)
                                && let Some(wv) =
                                    manager.active_tab().and_then(|t| t.webview.as_ref())
                            {
                                let _ = wv.evaluate_script(&format!(
                                    "window.find({q_json}, false, {backwards}, true, false, false, false);"
                                ));
                            }
                        }
                    }
                    Some("gshield_popup_toggle") => {
                        let just_closed = matches!(
                            last_popup_closed,
                            Some(("gshield", t)) if t.elapsed() < Duration::from_millis(250)
                        );
                        if just_closed {
                            last_popup_closed = None;
                        } else if gshield_popup_open {
                            hide_gshield_popup!();
                        } else {
                            force_hide_downloads!();
                            force_hide_island!();
                            force_hide_site_menu!();
                            sync_toolbar(&toolbar, &gshield_popup, &sidebar,
                                &manager,
                                &storage,
                                &gshield,
                                &home_url,
                                &settings_url,
                            );
                            let sz = window_logical();
                            let _ = gshield_popup
                                .set_bounds(gshield_popup_rect(sz.width, current_toolbar_height));
                            gshield_close_token = gshield_close_token.wrapping_add(1);
                            gshield_popup_open = true;
                            let _ = gshield_popup.set_visible(true);
                            tabs::bring_to_front(&gshield_popup);
                            let _ = gshield_popup.focus();
                            show_popup_anim!(gshield_popup);
                        }
                    }
                    Some("gshield_popup_close") => {
                        if gshield_popup_open {
                            last_popup_closed = Some(("gshield", Instant::now()));
                        }
                        hide_gshield_popup!();
                    }
                    Some("downloads_popup_toggle") => {
                        let just_closed = matches!(
                            last_popup_closed,
                            Some(("downloads", t)) if t.elapsed() < Duration::from_millis(250)
                        );
                        if just_closed {
                            last_popup_closed = None;
                        } else if downloads_popup_open {
                            hide_downloads_popup!();
                        } else {
                            force_hide_gshield!();
                            force_hide_island!();
                            force_hide_site_menu!();
                            sync_downloads(&toolbar, &downloads_popup, &download_manager);
                            let sz = window_logical();
                            let _ = downloads_popup.set_bounds(downloads_popup_rect(
                                sz.width,
                                current_toolbar_height,
                            ));
                            downloads_close_token = downloads_close_token.wrapping_add(1);
                            downloads_popup_open = true;
                            let _ = downloads_popup.set_visible(true);
                            tabs::bring_to_front(&downloads_popup);
                            let _ = downloads_popup.focus();
                            show_popup_anim!(downloads_popup);
                        }
                    }
                    Some("downloads_popup_close") => {
                        if downloads_popup_open {
                            last_popup_closed = Some(("downloads", Instant::now()));
                        }
                        hide_downloads_popup!();
                    }
                    Some("island_popup_toggle") => {
                        let just_closed = matches!(
                            last_popup_closed,
                            Some(("island", t)) if t.elapsed() < Duration::from_millis(250)
                        );
                        if just_closed {
                            last_popup_closed = None;
                        } else if island_popup_open {
                            hide_island_popup!();
                        } else {
                            force_hide_gshield!();
                            force_hide_downloads!();
                            force_hide_site_menu!();
                            sync_now_playing(&toolbar, &island_popup, &manager, &audio_stack, last_audio_tab_id);
                            let sz = window_logical();
                            let _ = island_popup
                                .set_bounds(island_popup_rect(sz.width, current_toolbar_height));
                            let scale = window.scale_factor();
                            tabs::set_webview_rounded_region(
                                &island_popup,
                                (ISLAND_POPUP_WIDTH * scale).round() as i32,
                                (ISLAND_POPUP_HEIGHT * scale).round() as i32,
                                (18.0 * scale).round() as i32,
                            );
                            island_close_token = island_close_token.wrapping_add(1);
                            island_popup_open = true;
                            let _ = island_popup.set_visible(true);
                            tabs::bring_to_front(&island_popup);
                            let _ = island_popup.focus();
                            show_popup_anim!(island_popup);
                        }
                    }
                    Some("island_popup_close") => {
                        if island_popup_open {
                            last_popup_closed = Some(("island", Instant::now()));
                        }
                        hide_island_popup!();
                    }
                    Some("site_menu_toggle") => {
                        let prompt_active = manager
                            .active_tab()
                            .map(|t| t.id)
                            .and_then(|id| permission_broker.front_for_tab(id))
                            .is_some();
                        if prompt_active {
                            // The permission prompt takes priority over the site menu.
                            hide_site_menu!();
                        } else if site_menu_popup_open {
                            hide_site_menu!();
                        } else {
                            if let Some(anchor) = value.get("anchor_left").and_then(Value::as_f64) {
                                site_menu_anchor_left = anchor.clamp(0.0, window_logical().width);
                            }
                            force_hide_gshield!();
                            force_hide_downloads!();
                            force_hide_island!();
                            let origin = push_site_menu(
                                &site_menu_popup,
                                &manager,
                                &storage,
                                &home_url,
                                &settings_url,
                                incognito,
                            );
                            if origin.is_some() {
                                let sz = window_logical();
                                let _ = site_menu_popup.set_bounds(site_menu_popup_rect(
                                    sz.width,
                                    current_toolbar_height,
                                    site_menu_anchor_left,
                                ));
                                site_menu_close_token = site_menu_close_token.wrapping_add(1);
                                let _ = site_menu_popup.set_visible(true);
                                site_menu_popup_open = true;
                                tabs::bring_to_front(&site_menu_popup);
                                let _ = site_menu_popup.focus();
                                show_popup_anim!(site_menu_popup);
                                let _ = toolbar.evaluate_script(
                                    "window.__gbrowseSetSiteMenuOpen && window.__gbrowseSetSiteMenuOpen(true);",
                                );
                            }
                        }
                    }
                    Some("site_menu_close") => {
                        hide_site_menu!();
                    }
                    Some("site_menu_set_permission") => {
                        if site_menu_popup_open
                            && let Some((active_origin, _)) = site_menu_payload(
                                &manager,
                                &storage,
                                &home_url,
                                &settings_url,
                                incognito,
                            )
                        {
                            let origin =
                                value.get("origin").and_then(Value::as_str).unwrap_or("");
                            let kind = value.get("kind").and_then(Value::as_str).unwrap_or("");
                            let decision = value
                                .get("decision")
                                .and_then(Value::as_str)
                                .and_then(PermissionDecision::from_str);
                            if origin == active_origin
                                && permissions::is_valid_kind(kind)
                                && storage.has_permission(origin, kind)
                                && let Some(decision) = decision
                            {
                                storage.set_permission(origin, kind, decision, !incognito);
                                permission_broker.resolve_matching(origin, kind, decision);
                                push_settings_data(
                                    &manager,
                                    &storage,
                                    &gshield,
                                    &settings_url,
                                );
                                refresh_site_menu!();
                                refresh_permission_prompt!();
                            }
                        }
                    }
                    Some("site_menu_forget_permission") => {
                        if site_menu_popup_open
                            && let Some((active_origin, _)) = site_menu_payload(
                                &manager,
                                &storage,
                                &home_url,
                                &settings_url,
                                incognito,
                            )
                        {
                            let origin =
                                value.get("origin").and_then(Value::as_str).unwrap_or("");
                            let kind = value.get("kind").and_then(Value::as_str).unwrap_or("");
                            if origin == active_origin
                                && permissions::is_valid_kind(kind)
                                && storage.remove_permission(origin, kind, !incognito)
                            {
                                push_settings_data(
                                    &manager,
                                    &storage,
                                    &gshield,
                                    &settings_url,
                                );
                                refresh_site_menu!();
                                refresh_permission_prompt!();
                            }
                        }
                    }
                    Some("site_menu_reset") => {
                        if site_menu_popup_open
                            && let Some((active_origin, _)) = site_menu_payload(
                                &manager,
                                &storage,
                                &home_url,
                                &settings_url,
                                incognito,
                            )
                        {
                            let origin =
                                value.get("origin").and_then(Value::as_str).unwrap_or("");
                            if origin == active_origin {
                                storage.remove_origin_permissions(origin, !incognito);
                                push_settings_data(
                                    &manager,
                                    &storage,
                                    &gshield,
                                    &settings_url,
                                );
                                refresh_site_menu!();
                                refresh_permission_prompt!();
                            }
                        }
                    }
                    Some("request_site_menu") => {
                        refresh_site_menu!();
                    }
                    Some("open_settings_permissions") => {
                        hide_site_menu!();
                        close_popups(
                            &mut gshield_popup_open,
                            &mut downloads_popup_open,
                            &mut island_popup_open,
                            &mut site_menu_popup_open,
                        );
                        let existing = manager
                            .tabs
                            .iter()
                            .position(|t| is_settings_url(&t.url, &settings_url));
                        let existing_ready = existing
                            .and_then(|idx| manager.tabs.get(idx))
                            .is_some_and(|t| t.webview.is_some());
                        let idx = if let Some(existing) = existing {
                            existing
                        } else {
                            let i = manager.tabs.len();
                            manager
                                .add_lazy_tab(settings_url.clone(), "Settings — G-browse".to_string());
                            i
                        };
                        activate_and_sync!(idx, save: false, focus_url: false);
                        session_dirty = true;
                        push_settings_data(&manager, &storage, &gshield, &settings_url);
                        if existing_ready {
                            push_settings_section(&manager, &settings_url, "permissions");
                        } else {
                            // A newly-created (or freshly un-hibernated) Settings
                            // page handshakes with request_settings_data on mount;
                            // reply with the pending section then.
                            pending_settings_section = Some("permissions");
                        }
                    }
                    Some("island_media") => {
                        if let Some(cmd_str) = value.get("cmd").and_then(Value::as_str) {
                            let cmd = match cmd_str {
                                "play" => Some(MediaCommand::Play),
                                "pause" => Some(MediaCommand::Pause),
                                "next" => Some(MediaCommand::Next),
                                "prev" => Some(MediaCommand::Previous),
                                _ => None,
                            };
                            if let Some(cmd) = cmd {
                                let _ = proxy.send_event(UserEvent::MediaCommand(cmd));
                            }
                        }
                    }
                    Some("reveal_download") => {
                        if let Some(id) = value.get("id").and_then(Value::as_u64)
                            && let Some(path) = download_manager.find_completed_path(id)
                        {
                            reveal_in_explorer(path);
                        }
                    }
                    Some("cancel_download") => {
                        if let Some(id) = value.get("id").and_then(Value::as_u64) {
                            download_ops.cancel(id);
                            download_manager.finish(id, "cancelled");
                            sync_downloads(&toolbar, &downloads_popup, &download_manager);
                        }
                    }
                    Some("permission_decision") => {
                        if let (Some(id), Some(action)) = (
                            value.get("id").and_then(Value::as_u64),
                            value.get("decision").and_then(Value::as_str),
                        ) {
                            let decision = match action {
                                "allow" => Some(PermissionDecision::Allow),
                                "block" | "dismiss" => Some(PermissionDecision::Block),
                                _ => None,
                            };
                            if let Some(decision) = decision {
                                let is_current = manager
                                    .active_tab()
                                    .map(|t| t.id)
                                    .and_then(|tab_id| permission_broker.front_for_tab(tab_id))
                                    .is_some_and(|prompt| prompt.id == id);
                                if is_current
                                    && let Some(resolved) = permission_broker.resolve(id, decision)
                                {
                                    let remember = match action {
                                        "allow" => Some(PermissionDecision::Allow),
                                        "block" => Some(PermissionDecision::Block),
                                        _ => None,
                                    };
                                    if let Some(remember) = remember {
                                        storage.set_permission(
                                            &resolved.origin,
                                            resolved.kind,
                                            remember,
                                            !incognito,
                                        );
                                        permission_broker.resolve_matching(
                                            &resolved.origin,
                                            resolved.kind,
                                            remember,
                                        );
                                        push_settings_data(
                                            &manager,
                                            &storage,
                                            &gshield,
                                            &settings_url,
                                        );
                                    }
                                    refresh_site_menu!();
                                    refresh_permission_prompt!();
                                }
                            }
                        }
                    }
                    Some("request_permission_prompt") => {
                        let payload = manager
                            .active_tab()
                            .map(|t| t.id)
                            .and_then(|tab_id| permission_broker.front_for_tab(tab_id))
                            .map(|info| info.to_json(incognito))
                            .unwrap_or(Value::Null);
                        if let Ok(encoded) = serde_json::to_string(&payload) {
                            let _ = permission_popup.evaluate_script(&format!(
                                "window.__gbrowseSetPermissionPrompt && window.__gbrowseSetPermissionPrompt({encoded});"
                            ));
                        }
                    }
                    Some("remove_permission") => {
                        if let (Some(origin), Some(kind)) = (
                            value.get("origin").and_then(Value::as_str),
                            value.get("kind").and_then(Value::as_str),
                        ) && origin.len() <= 512
                            && kind.len() <= 64
                        {
                            storage.remove_permission(origin, kind, !incognito);
                            push_settings_data(&manager, &storage, &gshield, &settings_url);
                            refresh_site_menu!();
                        }
                    }
                    Some("clear_permissions") => {
                        storage.clear_permissions(!incognito);
                        push_settings_data(&manager, &storage, &gshield, &settings_url);
                        refresh_site_menu!();
                    }
                    Some("set_search_suggestions") => {
                        if let Some(enabled) = value.get("enabled").and_then(Value::as_bool)
                            && !incognito
                        {
                            storage.set_search_suggestions(enabled);
                            push_settings_data(&manager, &storage, &gshield, &settings_url);
                        }
                    }
                    Some("set_vertical_tabs") => {
                        if let Some(enabled) = value.get("enabled").and_then(Value::as_bool) {
                            storage.set_vertical_tabs(enabled);
                            sidebar_hovered = false;
                            apply_layout(
                                &toolbar,
                                &manager,
                                current_toolbar_height,
                                gshield_popup_open,
                                downloads_popup_open,
                                permission_popup_open,
                                site_menu_popup_open,
                                &sidebar,
                                storage.vertical_tabs_enabled(),
                                storage.vertical_tabs_auto_collapse(),
                                sidebar_hovered,
                                is_fullscreen,
                            );
                            stop_sidebar_anim!();
                            sidebar_spring.jump_to(sidebar_current_width(&storage, false));
                            if suggestions_popup_open {
                                let sz = window_logical();
                                let _ = suggestions_popup.set_bounds(suggestions_popup_rect(
                                    sz.width,
                                    sidebar_resting_width(&storage),
                                    current_toolbar_height,
                                    suggestions_popup_height,
                                ));
                                tabs::bring_to_front(&suggestions_popup);
                            }
                            push_settings_data(&manager, &storage, &gshield, &settings_url);
                            sync_toolbar(
                                &toolbar,
                                &gshield_popup,
                                &sidebar,
                                &manager,
                                &storage,
                                &gshield,
                                &home_url,
                                &settings_url,
                            );
                        }
                    }
                    Some("set_vertical_tabs_auto_collapse") => {
                        if let Some(enabled) = value.get("enabled").and_then(Value::as_bool) {
                            storage.set_vertical_tabs_auto_collapse(enabled);
                            sidebar_hovered = false;
                            apply_layout(
                                &toolbar,
                                &manager,
                                current_toolbar_height,
                                gshield_popup_open,
                                downloads_popup_open,
                                permission_popup_open,
                                site_menu_popup_open,
                                &sidebar,
                                storage.vertical_tabs_enabled(),
                                storage.vertical_tabs_auto_collapse(),
                                sidebar_hovered,
                                is_fullscreen,
                            );
                            stop_sidebar_anim!();
                            sidebar_spring.jump_to(sidebar_current_width(&storage, false));
                            if suggestions_popup_open {
                                let sz = window_logical();
                                let _ = suggestions_popup.set_bounds(suggestions_popup_rect(
                                    sz.width,
                                    sidebar_resting_width(&storage),
                                    current_toolbar_height,
                                    suggestions_popup_height,
                                ));
                                tabs::bring_to_front(&suggestions_popup);
                            }
                            push_settings_data(&manager, &storage, &gshield, &settings_url);
                            sync_toolbar(
                                &toolbar,
                                &gshield_popup,
                                &sidebar,
                                &manager,
                                &storage,
                                &gshield,
                                &home_url,
                                &settings_url,
                            );
                        }
                    }
                    Some("toggle_mute") => {
                        if let Some(id) = value.get("id").and_then(Value::as_u64)
                            && let Some(idx) = manager.find_index_by_id(id)
                            && let Some(tab) = manager.tabs.get_mut(idx)
                        {
                            tab.is_muted = !tab.is_muted;
                            if let Some(wv) = &tab.webview {
                                tabs::set_webview_muted(wv, tab.is_muted);
                            }
                            sync_now_playing(&toolbar, &island_popup, &manager, &audio_stack, last_audio_tab_id);
                            sync_toolbar(&toolbar, &gshield_popup, &sidebar,
                                &manager,
                                &storage,
                                &gshield,
                                &home_url,
                                &settings_url,
                            );
                        }
                    }
                    Some("reorder_tab") => {
                        if let (Some(from_id), Some(to_id)) = (
                            value.get("from_id").and_then(Value::as_u64),
                            value.get("to_id").and_then(Value::as_u64),
                        ) && manager.reorder(from_id, to_id)
                        {
                            session_dirty = true;
                            sync_toolbar(&toolbar, &gshield_popup, &sidebar,
                                &manager,
                                &storage,
                                &gshield,
                                &home_url,
                                &settings_url,
                            );
                        }
                    }
                    Some("remove_history") => {
                        if let Some(url) = value.get("url").and_then(Value::as_str) {
                            storage.remove_history_entry(url);
                            push_settings_data(&manager, &storage, &gshield, &settings_url);
                        }
                    }
                    Some("remove_bookmark") => {
                        if let Some(url) = value.get("url").and_then(Value::as_str) {
                            storage.remove_bookmark(url);
                            push_settings_data(&manager, &storage, &gshield, &settings_url);
                            sync_toolbar(&toolbar, &gshield_popup, &sidebar,
                                &manager,
                                &storage,
                                &gshield,
                                &home_url,
                                &settings_url,
                            );
                        }
                    }
                    Some("gshield_set_feature") => {
                        if let (Some(name), Some(enabled)) = (
                            value.get("name").and_then(Value::as_str),
                            value.get("enabled").and_then(Value::as_bool),
                        ) && gshield.set_feature(name, enabled)
                        {
                            push_gshield_state_to_tabs(&manager, &gshield);
                            push_settings_data(&manager, &storage, &gshield, &settings_url);
                            sync_toolbar(&toolbar, &gshield_popup, &sidebar,
                                &manager,
                                &storage,
                                &gshield,
                                &home_url,
                                &settings_url,
                            );
                        }
                    }
                    Some("gshield_add_allowlist") => {
                        if let Some(host) = value.get("host").and_then(Value::as_str) {
                            let _ = gshield.add_allowlist(host);
                            push_gshield_state_to_tabs(&manager, &gshield);
                            push_settings_data(&manager, &storage, &gshield, &settings_url);
                        }
                    }
                    Some("gshield_remove_allowlist") => {
                        if let Some(host) = value.get("host").and_then(Value::as_str) {
                            let _ = gshield.remove_allowlist(host);
                            push_gshield_state_to_tabs(&manager, &gshield);
                            push_settings_data(&manager, &storage, &gshield, &settings_url);
                        }
                    }
                    Some("gshield_set_list_enabled") => {
                        if let (Some(id), Some(enabled)) = (
                            value.get("id").and_then(Value::as_str),
                            value.get("enabled").and_then(Value::as_bool),
                        ) {
                            let _ = gshield.set_list_enabled(id, enabled);
                            push_gshield_state_to_tabs(&manager, &gshield);
                            push_settings_data(&manager, &storage, &gshield, &settings_url);
                        }
                    }
                    Some("gshield_add_subscription") => {
                        let url = value.get("url").and_then(Value::as_str).unwrap_or("");
                        let title = value.get("title").and_then(Value::as_str).unwrap_or("");
                        let _ = gshield.add_subscription(title, url);
                        push_gshield_state_to_tabs(&manager, &gshield);
                        push_settings_data(&manager, &storage, &gshield, &settings_url);
                    }
                    Some("gshield_remove_subscription") => {
                        if let Some(id) = value.get("id").and_then(Value::as_str) {
                            let _ = gshield.remove_subscription(id);
                            push_gshield_state_to_tabs(&manager, &gshield);
                            push_settings_data(&manager, &storage, &gshield, &settings_url);
                        }
                    }
                    Some("gshield_update_lists") => {
                        gshield.update_lists_now();
                        push_settings_data(&manager, &storage, &gshield, &settings_url);
                    }
                    Some("gshield_set_auto_update") => {
                        if let Some(enabled) = value.get("enabled").and_then(Value::as_bool) {
                            gshield.set_lists_auto_update(enabled);
                            push_settings_data(&manager, &storage, &gshield, &settings_url);
                        }
                    }
                    Some("gshield_set_update_interval") => {
                        if let Some(hours) = value.get("hours").and_then(Value::as_u64) {
                            gshield.set_update_interval_hours(hours);
                            push_settings_data(&manager, &storage, &gshield, &settings_url);
                        }
                    }
                    Some("gshield_save_custom_rules") => {
                        if let Some(text) = value.get("text").and_then(Value::as_str) {
                            let _ = gshield.save_custom_rules(text);
                            push_gshield_state_to_tabs(&manager, &gshield);
                            push_settings_data(&manager, &storage, &gshield, &settings_url);
                        }
                    }
                    Some("gshield_remove_site_rule") => {
                        if let (Some(host), Some(selector)) = (
                            value.get("host").and_then(Value::as_str),
                            value.get("selector").and_then(Value::as_str),
                        ) {
                            let _ = gshield.remove_site_rule(host, selector);
                            push_gshield_state_to_tabs(&manager, &gshield);
                            push_settings_data(&manager, &storage, &gshield, &settings_url);
                        }
                    }
                    Some("gshield_clear_log") => {
                        gshield.clear_log();
                        push_settings_data(&manager, &storage, &gshield, &settings_url);
                    }
                    Some("gshield_request_log") => {
                        let log = gshield.recent_log_json(200);
                        if let Ok(encoded) = serde_json::to_string(&log) {
                            let _ = gshield_popup.evaluate_script(&format!(
                                "window.__gshieldSetLog && window.__gshieldSetLog({encoded});"
                            ));
                        }
                    }
                    Some("gshield_pick_element") => {
                        if let Some(tab) = manager.active_tab()
                            && !is_home_url(&tab.url, &home_url)
                            && !is_settings_url(&tab.url, &settings_url)
                            && let Some(wv) = &tab.webview
                        {
                            let _ = wv.evaluate_script(gshield::PICKER_JS);
                            picker_active = Some(tab.id);
                        }
                        gshield_popup_open = false;
                        let _ = gshield_popup.set_visible(false);
                    }
                    Some("open_external_url") => {
                        if let Some(url) = value.get("url").and_then(Value::as_str)
                            && (url.starts_with("https://") || url.starts_with("http://"))
                        {
                            let _ = proxy.send_event(UserEvent::OpenInNewTab(url.to_string()));
                        }
                    }
                    Some("request_whats_new") => {
                        push_whats_new(&manager, &settings_url);
                    }
                    Some("whats_new_seen") => {
                        let _ = whats_new::mark_seen();
                        push_whats_new(&manager, &settings_url);
                    }
                    Some("request_settings_data") => {
                        push_settings_data(&manager, &storage, &gshield, &settings_url);
                        if let Some(section) = pending_settings_section.take() {
                            push_settings_section(&manager, &settings_url, section);
                        }
                        if let Some(tag) = &staged_update_tag
                            && let Ok(encoded) =
                                serde_json::to_string(&json!({ "status": "ready", "tag": tag }))
                        {
                            let script = format!(
                                "window.__gbrowseSetUpdateState && window.__gbrowseSetUpdateState({encoded});"
                            );
                            // Update state only ever goes to settings tabs —
                            // never to the active content webview.
                            for tab in &manager.tabs {
                                if is_settings_url(&tab.url, &settings_url)
                                    && let Some(wv) = &tab.webview
                                {
                                    let _ = wv.evaluate_script(&script);
                                }
                            }
                        }
                    }
                    // Handshake from the toolbar bundle: re-send everything
                    // (tabs, url, nav, shield, now-playing, downloads, and the
                    // incognito flag) so pushes that raced the bundle's
                    // execution are never lost.
                    Some("request_toolbar_state") => {
                        sync_toolbar(&toolbar, &gshield_popup, &sidebar,
                            &manager,
                            &storage,
                            &gshield,
                            &home_url,
                            &settings_url,
                        );
                        sync_now_playing(&toolbar, &island_popup, &manager, &audio_stack, last_audio_tab_id);
                        sync_downloads(&toolbar, &downloads_popup, &download_manager);
                        if incognito {
                            let _ = toolbar.evaluate_script(
                                "window.__gbrowseSetIncognito && window.__gbrowseSetIncognito(true);",
                            );
                        }
                    }
                    Some("request_sidebar_state") => {
                        sync_toolbar(
                            &toolbar,
                            &gshield_popup,
                            &sidebar,
                            &manager,
                            &storage,
                            &gshield,
                            &home_url,
                            &settings_url,
                        );
                        if incognito {
                            let _ = sidebar.evaluate_script(
                                "window.__gbrowseSetIncognito && window.__gbrowseSetIncognito(true);",
                            );
                        }
                    }
                    Some("sidebar_hover") => {
                        if let Some(hovered) = value.get("hovered").and_then(Value::as_bool)
                            && hovered != sidebar_hovered
                        {
                            sidebar_hovered = hovered;
                            if storage.vertical_tabs_enabled() && !is_fullscreen {
                                if storage.vertical_tabs_auto_collapse() {
                                    let target = if sidebar_hovered {
                                        SIDEBAR_WIDTH_FULL
                                    } else {
                                        SIDEBAR_WIDTH_RAIL
                                    };
                                    let spec = if sidebar_hovered {
                                        SIDEBAR_SPRING_OPEN
                                    } else {
                                        SIDEBAR_SPRING_CLOSE
                                    };
                                    stop_sidebar_anim!();
                                    let id = sidebar_anim_id;
                                    if sidebar_spring.animate_to(target, spec) {
                                        let cancel = Arc::new(AtomicBool::new(false));
                                        spawn_sidebar_ticker(proxy.clone(), id, cancel.clone());
                                        sidebar_anim_cancel = Some(cancel);
                                    } else {
                                        let sz = window_logical();
                                        let _ = sidebar.set_bounds(sidebar_rect(
                                            target,
                                            sz.height,
                                            current_toolbar_height,
                                        ));
                                    }
                                } else {
                                    let sz = window_logical();
                                    let _ = sidebar.set_bounds(sidebar_rect(
                                        SIDEBAR_WIDTH_FULL,
                                        sz.height,
                                        current_toolbar_height,
                                    ));
                                    sidebar_spring.jump_to(SIDEBAR_WIDTH_FULL);
                                }
                            }
                        }
                    }
                    Some("toolbar_height") => {
                        if let Some(h) = value.get("height").and_then(Value::as_f64) {
                            let min_height = if storage.vertical_tabs_enabled() {
                                VERTICAL_TOOLBAR_HEIGHT
                            } else {
                                BASE_TOOLBAR_HEIGHT
                            };
                            current_toolbar_height = h.clamp(min_height, 420.0);
                            apply_layout(
                                &toolbar,
                                &manager,
                                current_toolbar_height,
                                gshield_popup_open,
                                downloads_popup_open,
                                permission_popup_open,
                                site_menu_popup_open,
                                &sidebar,
                                storage.vertical_tabs_enabled(),
                                storage.vertical_tabs_auto_collapse(),
                                sidebar_hovered,
                                is_fullscreen,
                            );
                            if suggestions_popup_open {
                                let sz = window_logical();
                                let _ = suggestions_popup.set_bounds(suggestions_popup_rect(
                                    sz.width,
                                    sidebar_resting_width(&storage),
                                    current_toolbar_height,
                                    suggestions_popup_height,
                                ));
                                tabs::bring_to_front(&suggestions_popup);
                            }
                        }
                    }
                    Some("win_minimize") => {
                        window.set_minimized(true);
                    }
                    Some("win_maximize") => {
                        window.set_maximized(!window.is_maximized());
                    }
                    Some("win_close") => {
                        permission_broker.deny_all();
                        if !incognito {
                            storage.save_session(&manager.saved_tabs(), manager.active_index);
                        }
                        if staged_update_tag.is_some() {
                            updater::apply_staged_update(false);
                        }
                        *control_flow = ControlFlow::Exit;
                    }
                    Some("win_drag") => {
                        let _ = window.drag_window();
                    }
                    Some(other) => handle_action(other),
                    None => {}
                }
            }

            Event::UserEvent(UserEvent::TabUrlChanged { tab_id, url }) => {
                if url == "about:blank" || url.starts_with("data:") {
                    return;
                }
                if picker_active == Some(tab_id) {
                    picker_active = None;
                }
                let navigated = manager
                    .find_index_by_id(tab_id)
                    .and_then(|idx| manager.tabs.get(idx))
                    .is_some_and(|tab| tab.url != url);
                if navigated {
                    permission_broker.deny_tab(tab_id);
                }
                let is_active = apply_tab_url(
                    &mut manager,
                    &mut storage,
                    tab_id,
                    url,
                    incognito,
                    &mut last_session_save,
                    &mut session_dirty,
                );
                if is_active {
                    hide_site_menu!();
                    sync_toolbar(&toolbar, &gshield_popup, &sidebar, &manager, &storage, &gshield, &home_url, &settings_url);
                }
                if navigated {
                    refresh_permission_prompt!();
                }
            }

            Event::UserEvent(UserEvent::TabUrlSync { tab_id, reported }) => {
                let trusted = manager
                    .find_index_by_id(tab_id)
                    .and_then(|idx| manager.tabs.get(idx))
                    .and_then(|tab| {
                        let engine_url = tab
                            .webview
                            .as_ref()
                            .and_then(|wv| wv.url().ok())
                            .unwrap_or_default();
                        trusted_spa_url(&engine_url, &tab.url, &reported)
                    });
                let Some(url) = trusted else {
                    return;
                };
                if picker_active == Some(tab_id) {
                    picker_active = None;
                }
                let is_active = apply_tab_url(
                    &mut manager,
                    &mut storage,
                    tab_id,
                    url,
                    incognito,
                    &mut last_session_save,
                    &mut session_dirty,
                );
                if is_active {
                    hide_site_menu!();
                    sync_toolbar(&toolbar, &gshield_popup, &sidebar, &manager, &storage, &gshield, &home_url, &settings_url);
                }
            }

            Event::UserEvent(UserEvent::TabTitleChanged { tab_id, title }) => {
                if let Some(idx) = manager.find_index_by_id(tab_id) {
                    let is_active = idx == manager.active_index;
                    let url = if let Some(tab) = manager.tabs.get_mut(idx) {
                        tab.title = title.clone();
                        tab.url.clone()
                    } else {
                        String::new()
                    };
                    if !incognito {
                        storage.update_history_title(&url, &title);
                        session_dirty = true;
                        if last_session_save.elapsed() >= Duration::from_secs(2) {
                            storage.save_session(&manager.saved_tabs(), manager.active_index);
                            session_dirty = false;
                            last_session_save = Instant::now();
                        }
                    }
                    if current_media_session(&manager, &audio_stack, last_audio_tab_id)
                        .is_some_and(|(t, _)| t.id == tab_id)
                    {
                        sync_media_controller(&mut media, &manager, &audio_stack, last_audio_tab_id);
                        sync_now_playing(&toolbar, &island_popup, &manager, &audio_stack, last_audio_tab_id);
                    }
                    if is_active {
                        if title.trim().is_empty() {
                            window.set_title("G-browse");
                        } else {
                            window.set_title(&format!("{title} - G-browse"));
                        }
                    }
                    // Lightweight tab-strip title update instead of a full
                    // toolbar sync — pages can change document.title often.
                    if let Ok(title_json) = serde_json::to_string(&title) {
                        let _ = toolbar.evaluate_script(&format!(
                            "window.__gbrowseSetTabTitle && window.__gbrowseSetTabTitle({tab_id}, {title_json});"
                        ));
                    }
                }
            }

            Event::UserEvent(UserEvent::TabLoadChanged {
                tab_id,
                is_loading,
                url,
            }) => {
                if let Some(idx) = manager.find_index_by_id(tab_id) {
                    if let Some(tab) = manager.tabs.get_mut(idx) {
                        tab.is_loading = is_loading;
                        if is_loading {
                            // New document: drop media metadata so a paused
                            // session doesn't leak across navigations.
                            tab.media_title.clear();
                            tab.media_artist.clear();
                            tab.media_artwork.clear();
                            tab.has_media = false;
                            tab.media_ended = false;
                        }
                        if !url.is_empty() && url != "about:blank" && !url.starts_with("data:") {
                            tab.url = url.clone();
                            if let Ok(mut u) = tab.shared_url.lock() {
                                *u = url.clone();
                            }
                        }
                        if let Some(wv) = &tab.webview {
                            let (back, fwd) = tabs::query_nav_state(wv);
                            tab.can_go_back = back;
                            tab.can_go_forward = fwd;
                        }
                    }
                    if is_loading {
                        if idx == manager.active_index {
                            hide_site_menu!();
                        }
                        sync_media_controller(&mut media, &manager, &audio_stack, last_audio_tab_id);
                        sync_now_playing(&toolbar, &island_popup, &manager, &audio_stack, last_audio_tab_id);
                        if island_popup_open
                            && !media_session_active(&manager, &audio_stack, last_audio_tab_id)
                        {
                            island_popup_open = false;
                            let _ = island_popup.set_visible(false);
                        }
                    }
                    sync_toolbar(&toolbar, &gshield_popup, &sidebar, &manager, &storage, &gshield, &home_url, &settings_url);
                    if !is_loading && is_settings_url(&url, &settings_url) {
                        push_settings_data(&manager, &storage, &gshield, &settings_url);
                    }
                    if !is_loading
                        && idx == manager.active_index
                        && let Some(sp) = splash.take()
                    {
                        let _ = sp.set_visible(false);
                        drop(sp);
                    }
                }
            }

            Event::UserEvent(UserEvent::TabAudioChanged { tab_id, is_playing }) => {
                if let Some(idx) = manager.find_index_by_id(tab_id) {
                    if let Some(tab) = manager.tabs.get_mut(idx) {
                        tab.is_playing_audio = is_playing;
                        // If a background tab stopped playing audio, hide it to save CPU/GPU.
                        if idx != manager.active_index && !is_playing
                            && let Some(wv) = &tab.webview {
                                let _ = wv.set_visible(false);
                            }
                    }

                    // Most-recently-started stack: newest playing tab moves to the top.
                    audio_stack.retain(|&id| id != tab_id);
                    if is_playing {
                        audio_stack.push(tab_id);
                        last_audio_tab_id = Some(tab_id);
                    }
                    // Prune any closed tabs from the stack.
                    audio_stack.retain(|&id| manager.find_index_by_id(id).is_some());

                    let active_playing_id = audio_stack.iter().rev().copied().find(|&id| {
                        manager
                            .find_index_by_id(id)
                            .and_then(|i| manager.tabs.get(i))
                            .is_some_and(|t| t.is_playing_audio)
                    });
                    if let Some(top_id) = active_playing_id {
                        last_audio_tab_id = Some(top_id);
                    }
                    audio_meter.set_active(active_playing_id.is_some(), &proxy);

                    // Paused media keeps its session (last_audio_tab_id) so the
                    // dynamic island pill, popup, and Windows SMTC stay usable.
                    sync_media_controller(&mut media, &manager, &audio_stack, last_audio_tab_id);
                    sync_now_playing(&toolbar, &island_popup, &manager, &audio_stack, last_audio_tab_id);
                    if island_popup_open
                        && !media_session_active(&manager, &audio_stack, last_audio_tab_id)
                    {
                        island_popup_open = false;
                        let _ = island_popup.set_visible(false);
                    }
                    sync_toolbar(&toolbar, &gshield_popup, &sidebar, &manager, &storage, &gshield, &home_url, &settings_url);
                }
            }

            Event::UserEvent(UserEvent::TabMediaMeta {
                tab_id,
                title,
                artist,
                artwork,
                has_media,
                ended,
            }) => {
                if let Some(idx) = manager.find_index_by_id(tab_id) {
                    if let Some(tab) = manager.tabs.get_mut(idx) {
                        tab.media_title = title;
                        tab.media_artist = artist;
                        tab.media_artwork = artwork;
                        tab.has_media = has_media;
                        tab.media_ended = ended;
                    }
                    sync_media_controller(&mut media, &manager, &audio_stack, last_audio_tab_id);
                    sync_now_playing(&toolbar, &island_popup, &manager, &audio_stack, last_audio_tab_id);
                    if island_popup_open
                        && !media_session_active(&manager, &audio_stack, last_audio_tab_id)
                    {
                        island_popup_open = false;
                        let _ = island_popup.set_visible(false);
                    }
                }
            }

            Event::UserEvent(UserEvent::ArtworkFetched { url, path }) => {
                if let Some(mc) = &mut media {
                    mc.set_artwork_path(url, path);
                }
            }

            Event::UserEvent(UserEvent::MediaCommand(cmd)) => {
                let target_idx = audio_stack
                    .iter()
                    .rev()
                    .copied()
                    .find_map(|id| {
                        let i = manager.find_index_by_id(id)?;
                        manager.tabs.get(i)?.is_playing_audio.then_some(i)
                    })
                    .or_else(|| last_audio_tab_id.and_then(|id| manager.find_index_by_id(id)))
                    .unwrap_or(manager.active_index);

                if let Some(wv) = manager.tabs.get(target_idx).and_then(|t| t.webview.as_ref()) {
                    let js = match cmd {
                        MediaCommand::Play => {
                            r#"(() => {
                              const all = Array.from(document.querySelectorAll('video, audio'));
                              const m = all.find(e => !e.paused && !e.ended)
                                || all.find(e => !e.ended && e.currentTime > 0)
                                || all.find(e => !e.ended)
                                || all[0];
                              const btn = document.querySelector('.ytp-play-button');
                              if (m) {
                                const p = m.play();
                                if (p && p.catch) p.catch(() => { if (btn) btn.click(); });
                              } else if (btn) {
                                btn.click();
                              }
                            })();"#
                        }
                        MediaCommand::Pause => {
                            r#"(() => {
                              document.querySelectorAll('video, audio').forEach(m => { if (!m.paused) m.pause(); });
                            })();"#
                        }
                        MediaCommand::Next => {
                            r#"(() => {
                              const btn = document.querySelector('.ytp-next-button');
                              if (btn) btn.click();
                            })();"#
                        }
                        MediaCommand::Previous => {
                            r#"(() => {
                              const btn = document.querySelector('.ytp-prev-button');
                              if (btn) btn.click();
                              else { const m = document.querySelector('video, audio'); if (m) m.currentTime = 0; }
                            })();"#
                        }
                    };
                    let _ = wv.evaluate_script(js);
                }
            }

            Event::UserEvent(UserEvent::UpdateCheckResult(status)) => {
                let payload = match status {
                    UpdateStatus::UpToDate => json!({ "status": "up_to_date" }),
                    UpdateStatus::Downloading(tag) => {
                        json!({ "status": "downloading", "tag": tag })
                    }
                    UpdateStatus::ReadyToRestart(info) => {
                        let tag = info.tag_name;
                        staged_update_tag = Some(tag.clone());
                        json!({ "status": "ready", "tag": tag })
                    }
                    UpdateStatus::Error(err) => {
                        json!({ "status": "error", "message": err })
                    }
                };
                if let Ok(encoded) = serde_json::to_string(&payload) {
                    let script = format!(
                        "window.__gbrowseSetUpdateState && window.__gbrowseSetUpdateState({encoded});"
                    );
                    // Update state only ever goes to settings tabs — never
                    // to the active content webview.
                    for tab in &manager.tabs {
                        if is_settings_url(&tab.url, &settings_url)
                            && let Some(wv) = &tab.webview
                        {
                            let _ = wv.evaluate_script(&script);
                        }
                    }
                }
            }

            Event::UserEvent(UserEvent::WhatsNewUpdated) => {
                push_whats_new(&manager, &settings_url);
            }

            Event::UserEvent(UserEvent::WebSuggestions { query, items }) => {
                if !incognito
                    && storage.search_suggestions_enabled()
                    && last_suggest_query.as_deref() == Some(query.as_str())
                    && let Ok(encoded) =
                        serde_json::to_string(&json!({ "query": query, "items": items }))
                {
                    let _ = toolbar.evaluate_script(&format!(
                        "window.__gbrowseSetWebSuggestions && window.__gbrowseSetWebSuggestions({encoded});"
                    ));
                }
            }

            Event::UserEvent(UserEvent::UpdateInstalled) => {
                if !incognito {
                    storage.save_session(&manager.saved_tabs(), manager.active_index);
                }
                *control_flow = ControlFlow::Exit;
            }

            Event::UserEvent(UserEvent::SidebarAnimTick(id)) => {
                if id != sidebar_anim_id {
                    return;
                }
                let running = sidebar_spring.step(Instant::now());
                if storage.vertical_tabs_enabled() && !is_fullscreen {
                    let sz = window_logical();
                    let width = sidebar_spring
                        .position
                        .clamp(SIDEBAR_WIDTH_RAIL, SIDEBAR_WIDTH_FULL);
                    let _ = sidebar.set_bounds(sidebar_rect(
                        width,
                        sz.height,
                        current_toolbar_height,
                    ));
                }
                if !running {
                    if let Some(cancel) = sidebar_anim_cancel.take() {
                        cancel.store(true, Ordering::Relaxed);
                    }
                    if storage.vertical_tabs_enabled() && !is_fullscreen {
                        let sz = window_logical();
                        let width = sidebar_spring
                            .target
                            .clamp(SIDEBAR_WIDTH_RAIL, SIDEBAR_WIDTH_FULL);
                        let _ = sidebar.set_bounds(sidebar_rect(
                            width,
                            sz.height,
                            current_toolbar_height,
                        ));
                    }
                }
            }

            Event::UserEvent(UserEvent::FullscreenChanged(enter)) => {
                is_fullscreen = enter;
                if enter {
                    close_popups(
                        &mut gshield_popup_open,
                        &mut downloads_popup_open,
                        &mut island_popup_open,
                        &mut site_menu_popup_open,
                    );
                    hide_suggestions_popup!();
                    let _ = toolbar.set_visible(false);
                    let _ = sidebar.set_visible(false);
                    sidebar_hovered = false;
                    stop_sidebar_anim!();
                    sidebar_spring.jump_to(sidebar_current_width(&storage, false));
                    window.set_fullscreen(Some(Fullscreen::Borderless(None)));
                    let phys = window.inner_size();
                    if let Some(wv) = manager.active_tab().and_then(|t| t.webview.as_ref()) {
                        let _ = wv.set_bounds(Rect {
                            position: PhysicalPosition::new(0, 0).into(),
                            size: phys.into(),
                        });
                        tabs::bring_to_front(wv);
                        let _ = wv.evaluate_script(
                            "window.__gbrowseFullscreenUi && window.__gbrowseFullscreenUi(true);",
                        );
                    }
                    if permission_popup_open {
                        tabs::bring_to_front(&permission_popup);
                    }
                } else {
                    if let Some(wv) = manager.active_tab().and_then(|t| t.webview.as_ref()) {
                        let _ = wv.evaluate_script(
                            "window.__gbrowseFullscreenUi && window.__gbrowseFullscreenUi(false);",
                        );
                    }
                    window.set_fullscreen(None);
                    let _ = toolbar.set_visible(true);
                    let sz = window_logical();
                    let resting = sidebar_resting_width(&storage);
                    let _ = toolbar.set_bounds(toolbar_rect(sz.width, current_toolbar_height));
                    manager.resize_active(
                        sz.width,
                        sz.height,
                        current_toolbar_height,
                        resting,
                    );
                    sidebar_hovered = false;
                    stop_sidebar_anim!();
                    let sidebar_width = sidebar_current_width(&storage, false);
                    sidebar_spring.jump_to(sidebar_width);
                    if storage.vertical_tabs_enabled() {
                        let _ = sidebar.set_bounds(sidebar_rect(
                            sidebar_width,
                            sz.height,
                            current_toolbar_height,
                        ));
                        let _ = sidebar.set_visible(true);
                    }
                    tabs::bring_to_front(&toolbar);
                    if storage.vertical_tabs_enabled() {
                        tabs::bring_to_front(&sidebar);
                    }
                    if permission_popup_open {
                        let _ = permission_popup
                            .set_bounds(permission_popup_rect(resting, current_toolbar_height));
                        tabs::bring_to_front(&permission_popup);
                    }
                    if site_menu_popup_open {
                        let _ = site_menu_popup.set_bounds(site_menu_popup_rect(
                            sz.width,
                            current_toolbar_height,
                            site_menu_anchor_left,
                        ));
                        tabs::bring_to_front(&site_menu_popup);
                    }
                }
            }

            Event::UserEvent(UserEvent::HideSplash) => {
                if let Some(sp) = splash.take() {
                    let _ = sp.set_visible(false);
                    drop(sp);
                }
            }

            Event::UserEvent(UserEvent::ClosePopups) => {
                hide_gshield_popup!();
                hide_downloads_popup!();
                hide_island_popup!();
                hide_site_menu!();
                hide_suggestions_popup!();
            }

            Event::UserEvent(UserEvent::PopupHide { kind, token }) => match kind {
                PopupKind::GShield => {
                    if !gshield_popup_open && token == gshield_close_token {
                        let _ = gshield_popup.set_visible(false);
                    }
                }
                PopupKind::Downloads => {
                    if !downloads_popup_open && token == downloads_close_token {
                        let _ = downloads_popup.set_visible(false);
                    }
                }
                PopupKind::Island => {
                    if !island_popup_open && token == island_close_token {
                        let _ = island_popup.set_visible(false);
                    }
                }
                PopupKind::SiteMenu => {
                    if !site_menu_popup_open && token == site_menu_close_token {
                        let _ = site_menu_popup.set_visible(false);
                    }
                }
                PopupKind::Permission => {
                    if !permission_popup_open && token == permission_close_token {
                        let _ = permission_popup.set_visible(false);
                    }
                }
            },

            Event::UserEvent(UserEvent::AudioBands(bands)) => {
                if let Ok(encoded) = serde_json::to_string(&bands) {
                    let script = format!(
                        "window.__gbrowseSetAudioBands && window.__gbrowseSetAudioBands({encoded});"
                    );
                    let _ = toolbar.evaluate_script(&script);
                    if island_popup_open {
                        let _ = island_popup.evaluate_script(&script);
                    }
                }
            }

            Event::UserEvent(UserEvent::GShieldBlocked { tab_id }) => {
                if let Some(idx) = manager.find_index_by_id(tab_id) {
                    let (count, enabled, host) = if let Some(tab) = manager.tabs.get_mut(idx) {
                        tab.blocked_count = tab.blocked_count.saturating_add(1);
                        let h = gshield::extract_host(&tab.url)
                            .unwrap_or_else(|| "this site".to_string());
                        (tab.blocked_count, gshield.is_site_enabled(&tab.url), h)
                    } else {
                        (0, true, String::new())
                    };
                    if idx == manager.active_index
                        && (count == 1 || last_gshield_ui.elapsed() >= Duration::from_millis(120))
                    {
                        last_gshield_ui = Instant::now();
                        let flag = if enabled { "true" } else { "false" };
                        let host_json =
                            serde_json::to_string(&host).unwrap_or_else(|_| "\"\"".to_string());
                        let rules_count = gshield.rules_count();
                        let script = format!(
                            "window.__gshieldUpdate({flag}, {count}, {host_json}, {rules_count});"
                        );
                        let _ = toolbar.evaluate_script(&script);
                        if gshield_popup_open {
                            let _ = gshield_popup.evaluate_script(&script);
                        }
                    }
                    // Keep an open Settings page's blocked log/state fresh while
                    // browsing (throttled so busy pages don't spam evaluate_script).
                    let settings_open = manager.tabs.iter().any(|t| {
                        is_settings_url(&t.url, &settings_url) && t.webview.is_some()
                    });
                    if settings_open {
                        if last_gshield_state_push.elapsed() >= Duration::from_millis(500) {
                            last_gshield_state_push = Instant::now();
                            push_gshield_state(&manager, &gshield, &settings_url);
                        } else if !gshield_flush_scheduled {
                            // Coalesce bursts with a trailing flush. A timer
                            // thread (instead of ControlFlow::WaitUntil) can't
                            // be starved by unrelated events arriving first.
                            gshield_flush_scheduled = true;
                            let delay = Duration::from_millis(500)
                                .saturating_sub(last_gshield_state_push.elapsed());
                            let flush_proxy = proxy.clone();
                            std::thread::spawn(move || {
                                std::thread::sleep(delay);
                                let _ = flush_proxy.send_event(UserEvent::GShieldStateFlush);
                            });
                        }
                    }
                }
            }

            Event::UserEvent(UserEvent::GShieldStateFlush) => {
                gshield_flush_scheduled = false;
                let settings_open = manager.tabs.iter().any(|t| {
                    is_settings_url(&t.url, &settings_url) && t.webview.is_some()
                });
                if settings_open {
                    last_gshield_state_push = Instant::now();
                    push_gshield_state(&manager, &gshield, &settings_url);
                }
            }

            Event::UserEvent(UserEvent::GShieldChanged) => {
                push_gshield_state_to_tabs(&manager, &gshield);
                push_settings_data(&manager, &storage, &gshield, &settings_url);
                sync_toolbar(&toolbar, &gshield_popup, &sidebar,
                    &manager,
                    &storage,
                    &gshield,
                    &home_url,
                    &settings_url,
                );
            }

            Event::UserEvent(UserEvent::GShieldNavigate { tab_id, url }) => {
                if let Some(idx) = manager.find_index_by_id(tab_id)
                    && let Some(tab) = manager.tabs.get(idx)
                    && let Some(wv) = &tab.webview
                {
                    let _ = wv.load_url(&url);
                }
            }

            Event::UserEvent(UserEvent::GShieldCosmeticReady { tab_id }) => {
                if let Some(idx) = manager.find_index_by_id(tab_id)
                    && let Some(tab) = manager.tabs.get(idx)
                    && let Some(wv) = &tab.webview
                {
                    let page_url = tab
                        .shared_url
                        .lock()
                        .map(|u| u.clone())
                        .unwrap_or_else(|_| tab.url.clone());
                    let payload = gshield.cosmetic_payload(&page_url);
                    if let Ok(selectors_json) = serde_json::to_string(&payload.selectors) {
                        let mut script = format!(
                            "window.__gshieldPayload && window.__gshieldPayload({{selectors:{selectors_json}}});"
                        );
                        if !payload.scriptlets.trim().is_empty() {
                            script.push_str(
                                "\nif (window.__gshieldEnabled !== false && window.__gshieldScriptlets !== false && !window.__gshieldPayloadRan) { window.__gshieldPayloadRan = true; try {\n",
                            );
                            script.push_str(&payload.scriptlets);
                            script.push_str("\n} catch (e) {} }");
                        }
                        let _ = wv.evaluate_script(&script);
                    }
                }
            }

            Event::UserEvent(UserEvent::GShieldGenericClasses { tab_id, classes, ids }) => {
                if let Some(idx) = manager.find_index_by_id(tab_id)
                    && let Some(tab) = manager.tabs.get(idx)
                    && let Some(wv) = &tab.webview
                {
                    let page_url = tab
                        .shared_url
                        .lock()
                        .map(|u| u.clone())
                        .unwrap_or_else(|_| tab.url.clone());
                    let selectors = gshield.generic_selectors(&page_url, &classes, &ids);
                    if !selectors.is_empty()
                        && let Ok(encoded) = serde_json::to_string(&selectors)
                    {
                        let _ = wv.evaluate_script(&format!(
                            "window.__gshieldAddSelectors && window.__gshieldAddSelectors({encoded});"
                        ));
                    }
                }
            }

            Event::UserEvent(UserEvent::GShieldPickerPick { tab_id, selector }) => {
                if picker_active == Some(tab_id) {
                    picker_active = None;
                    if let Some(idx) = manager.find_index_by_id(tab_id) {
                        let host = manager
                            .tabs
                            .get(idx)
                            .map(|t| gshield::extract_host(&t.url).unwrap_or_default())
                            .unwrap_or_default();
                        if !host.is_empty()
                            && let Ok(rule) = gshield.add_site_rule(&host, &selector)
                        {
                            if let Some(wv) =
                                manager.tabs.get(idx).and_then(|t| t.webview.as_ref())
                                && let Ok(sel_json) = serde_json::to_string(&rule.selector)
                            {
                                let _ = wv.evaluate_script(&format!(
                                    "window.__gshieldAddSelectors && window.__gshieldAddSelectors([{sel_json}]);"
                                ));
                            }
                            push_settings_data(&manager, &storage, &gshield, &settings_url);
                        }
                    }
                }
            }

            Event::UserEvent(UserEvent::DownloadStarted {
                id,
                path,
                total_bytes,
            }) => {
                download_manager.add_active(id, path, total_bytes);
                sync_downloads(&toolbar, &downloads_popup, &download_manager);
                // Auto-open the Downloads popup when a new download starts.
                gshield_popup_open = false;
                island_popup_open = false;
                let _ = gshield_popup.set_visible(false);
                let _ = island_popup.set_visible(false);
                downloads_popup_open = true;
                let sz = window_logical();
                let _ = downloads_popup
                    .set_bounds(downloads_popup_rect(sz.width, current_toolbar_height));
                let _ = downloads_popup.set_visible(true);
                tabs::bring_to_front(&downloads_popup);
            }

            Event::UserEvent(UserEvent::DownloadProgress {
                id,
                received_bytes,
                total_bytes,
            }) => {
                download_manager.update_progress(id, received_bytes, total_bytes);
                sync_downloads(&toolbar, &downloads_popup, &download_manager);
            }

            Event::UserEvent(UserEvent::DownloadFinished { id, state }) => {
                download_ops.remove(id);
                download_manager.finish(id, state);
                sync_downloads(&toolbar, &downloads_popup, &download_manager);
                if !incognito && session_dirty && last_session_save.elapsed() >= Duration::from_secs(2) {
                    storage.save_session(&manager.saved_tabs(), manager.active_index);
                    session_dirty = false;
                    last_session_save = Instant::now();
                }
            }

            _ => {}
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{
        normalize_url, parse_web_suggestions, percent_encode_query, same_origin, trusted_spa_url,
        url_origin,
    };

    const HOME: &str = "file:///C:/home.html";
    const SETTINGS: &str = "file:///C:/settings.html";

    #[test]
    fn url_origin_normalizes_and_rejects_non_http() {
        assert_eq!(
            url_origin("HTTPS://Example.COM:443/path?q=1"),
            Some(("https".into(), "example.com".into(), 443))
        );
        assert_eq!(
            url_origin("http://example.com"),
            Some(("http".into(), "example.com".into(), 80))
        );
        assert_eq!(
            url_origin("http://user:pw@example.com:8080/x"),
            Some(("http".into(), "example.com".into(), 8080))
        );
        assert_eq!(url_origin("file:///C:/home.html"), None);
        assert_eq!(url_origin("about:blank"), None);
        assert_eq!(
            url_origin("https://[::1]:8443/x"),
            Some(("https".into(), "::1".into(), 8443))
        );
    }

    #[test]
    fn percent_encodes_suggest_queries() {
        assert_eq!(percent_encode_query("rust book"), "rust+book");
        assert_eq!(percent_encode_query("c++ & more"), "c%2B%2B+%26+more");
    }

    #[test]
    fn parses_and_filters_web_suggestions() {
        let raw = br#"["rust",["rust","rust book","Rust","rust-lang","", "  ", 42],"x"]"#;
        let out = parse_web_suggestions(raw);
        assert_eq!(out, vec!["rust", "rust book", "rust-lang"]);
        assert!(parse_web_suggestions(b"not json").is_empty());
        assert!(parse_web_suggestions(br#"["q"]"#).is_empty());
    }

    #[test]
    fn same_origin_checks_scheme_host_and_port() {
        assert!(same_origin("https://site.com/a", "https://site.com:443/b"));
        assert!(!same_origin("https://site.com/a", "http://site.com/a"));
        assert!(!same_origin(
            "https://site.com/a",
            "https://site.com.evil.com/a"
        ));
        assert!(!same_origin(
            "https://site.com/a",
            "https://site.com:8443/a"
        ));
        assert!(!same_origin(
            "https://site.com/a",
            "https://site.com@evil.com/a"
        ));
    }

    #[test]
    fn trusted_spa_url_blocks_cross_origin_spoof() {
        // Page content can post `url_change` IPC freely, but a forged URL on
        // another origin must never reach the address bar/history.
        assert_eq!(
            trusted_spa_url(
                "https://evil.com/page",
                "https://evil.com/page",
                "https://bank.example/login"
            ),
            None
        );
        assert_eq!(
            trusted_spa_url(
                "https://evil.com/page",
                "https://evil.com/page",
                "https://evil.com.evil2.com/x"
            ),
            None
        );
        // Same-origin SPA path changes are legitimate (pushState semantics).
        assert_eq!(
            trusted_spa_url(
                "https://site.com/a",
                "https://site.com/a",
                "https://site.com/b?x=1"
            ),
            Some("https://site.com/b?x=1".to_string())
        );
        // The WebView's own document URL wins when it has already moved.
        assert_eq!(
            trusted_spa_url(
                "https://site.com/b",
                "https://site.com/a",
                "https://evil.com/x"
            ),
            Some("https://site.com/b".to_string())
        );
        // No-op when nothing changed.
        assert_eq!(
            trusted_spa_url(
                "https://site.com/a",
                "https://site.com/a",
                "https://site.com/a"
            ),
            None
        );
        // Non-http engine URLs cannot legitimize an http(s) page report.
        assert_eq!(
            trusted_spa_url(
                "file:///C:/home.html",
                "file:///C:/home.html",
                "https://evil.com/"
            ),
            None
        );
    }

    #[test]
    fn normalize_url_routes_sentinels() {
        assert_eq!(normalize_url("g-browse://home", HOME, SETTINGS), HOME);
        assert_eq!(normalize_url("", HOME, SETTINGS), HOME);
        assert_eq!(
            normalize_url("g-browse://settings", HOME, SETTINGS),
            SETTINGS
        );
    }

    #[test]
    fn normalize_url_keeps_explicit_schemes() {
        assert_eq!(
            normalize_url("http://example.com", HOME, SETTINGS),
            "http://example.com"
        );
        assert_eq!(
            normalize_url("https://example.com/x", HOME, SETTINGS),
            "https://example.com/x"
        );
        assert_eq!(
            normalize_url("file:///C:/doc.html", HOME, SETTINGS),
            "file:///C:/doc.html"
        );
        assert_eq!(
            normalize_url("HTTPS://Example.com/Path", HOME, SETTINGS),
            "HTTPS://Example.com/Path"
        );
        assert_eq!(
            normalize_url("LocalHost:3000/x", HOME, SETTINGS),
            "http://LocalHost:3000/x"
        );
        assert_eq!(
            normalize_url("127.0.0.1:8080", HOME, SETTINGS),
            "http://127.0.0.1:8080"
        );
    }

    #[test]
    fn normalize_url_defaults_domains_to_https() {
        assert_eq!(
            normalize_url("example.com", HOME, SETTINGS),
            "https://example.com"
        );
        assert_eq!(
            normalize_url("sub.example.com/path", HOME, SETTINGS),
            "https://sub.example.com/path"
        );
    }

    #[test]
    fn normalize_url_uses_http_for_localhost() {
        assert_eq!(
            normalize_url("localhost", HOME, SETTINGS),
            "http://localhost"
        );
        assert_eq!(
            normalize_url("localhost:3000", HOME, SETTINGS),
            "http://localhost:3000"
        );
    }

    #[test]
    fn normalize_url_encodes_search_queries() {
        assert_eq!(
            normalize_url("hello world & 100%", HOME, SETTINGS),
            "https://www.google.com/search?q=hello+world+%26+100%25"
        );
    }
}
