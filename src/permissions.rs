//! Site permission model and WebView2 permission interception.
//!
//! WebView2 asks the host whenever a page wants a sensitive capability
//! (camera, microphone, location, notifications, ...). We decide:
//! - remembered per-origin decisions answer immediately (persisted in
//!   `permissions.json` in normal windows, session-only in Incognito);
//! - everything else is deferred and queued for the in-browser prompt UI.

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermissionDecision {
    Allow,
    Block,
}

impl PermissionDecision {
    pub fn as_str(self) -> &'static str {
        match self {
            PermissionDecision::Allow => "allow",
            PermissionDecision::Block => "block",
        }
    }

    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "allow" => Some(PermissionDecision::Allow),
            "block" => Some(PermissionDecision::Block),
            _ => None,
        }
    }
}

/// origin -> permission kind -> "allow" | "block"
pub type PermissionMap = BTreeMap<String, BTreeMap<String, String>>;

pub struct PermissionInfo {
    pub label: &'static str,
    pub action: &'static str,
    pub note: &'static str,
}

/// Stable id for a `COREWEBVIEW2_PERMISSION_KIND` raw value. Using raw
/// integers keeps this module platform-independent and unit-testable.
pub fn kind_from_raw(raw: i32) -> &'static str {
    match raw {
        1 => "microphone",
        2 => "camera",
        3 => "location",
        4 => "notifications",
        5 => "sensors",
        6 => "clipboard-read",
        7 => "multiple-downloads",
        8 => "file-read-write",
        9 => "autoplay",
        10 => "local-fonts",
        11 => "midi",
        12 => "window-management",
        _ => "unknown",
    }
}

/// Stable, bounded identifier safe for storage and IPC (`letters/digits/-/_`).
pub fn is_valid_kind(kind: &str) -> bool {
    !kind.is_empty()
        && kind.len() <= 64
        && kind
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub fn info_for_kind(kind: &str) -> PermissionInfo {
    let (label, action, note) = match kind {
        "microphone" => (
            "Microphone",
            "use your microphone",
            "The site will be able to record audio from your microphone.",
        ),
        "camera" => (
            "Camera",
            "use your camera",
            "The site will be able to record video from your camera.",
        ),
        "location" => (
            "Location",
            "know your location",
            "The site will be able to see your approximate location.",
        ),
        "notifications" => (
            "Notifications",
            "show notifications",
            "The site will be able to send notifications to your desktop.",
        ),
        "sensors" => (
            "Motion and light sensors",
            "use motion and light sensors",
            "The site will be able to read motion and ambient light sensors.",
        ),
        "clipboard-read" => (
            "Clipboard",
            "see your clipboard",
            "The site will be able to read text and images from your clipboard.",
        ),
        "multiple-downloads" => (
            "Multiple downloads",
            "download multiple files automatically",
            "The site will be able to save multiple files without asking each time.",
        ),
        "file-read-write" => (
            "File access",
            "view and edit files",
            "The site will be able to view and edit files you choose on this device.",
        ),
        "autoplay" => (
            "Autoplay",
            "play media automatically",
            "The site will be able to play audio and video without asking first.",
        ),
        "local-fonts" => (
            "Local fonts",
            "use local fonts",
            "The site will be able to use fonts installed on this device.",
        ),
        "midi" => (
            "MIDI devices",
            "control MIDI devices",
            "The site will be able to control MIDI music devices.",
        ),
        "window-management" => (
            "Window management",
            "arrange windows on your display",
            "The site will be able to manage windows on your displays.",
        ),
        _ => (
            "Additional permission",
            "use an additional feature",
            "The site is requesting an additional browser permission.",
        ),
    };
    PermissionInfo {
        label,
        action,
        note,
    }
}

/// Parses an http(s) URL into a canonical origin key:
/// `scheme://host` or `scheme://host:port` (default ports omitted, host
/// lowercased, IPv6 hosts bracketed, userinfo stripped).
pub fn parse_origin(raw: &str) -> Option<String> {
    let (scheme, rest) = raw.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    let default_port = match scheme.as_str() {
        "http" => 80,
        "https" => 443,
        _ => return None,
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() {
        return None;
    }
    let authority = authority.rsplit('@').next().unwrap_or(authority);
    if authority.is_empty() {
        return None;
    }
    let (host, port) = if let Some(after_bracket) = authority.strip_prefix('[') {
        let (host, after) = after_bracket.split_once(']')?;
        if host.is_empty() {
            return None;
        }
        let port = match after.strip_prefix(':') {
            Some(p) if !p.is_empty() => p.parse::<u16>().ok()?,
            None if after.is_empty() => default_port,
            _ => return None,
        };
        (format!("[{}]", host.to_ascii_lowercase()), port)
    } else if let Some((host, port)) = authority.rsplit_once(':') {
        if host.is_empty() || host.contains(':') {
            return None;
        }
        let port = if port.is_empty() {
            default_port
        } else {
            port.parse::<u16>().ok()?
        };
        (host.to_ascii_lowercase(), port)
    } else {
        (authority.to_ascii_lowercase(), default_port)
    };
    if host.is_empty() {
        return None;
    }
    if port == default_port {
        Some(format!("{scheme}://{host}"))
    } else {
        Some(format!("{scheme}://{host}:{port}"))
    }
}

pub fn host_from_origin(origin: &str) -> String {
    let rest = origin
        .split_once("://")
        .map(|(_, after)| after)
        .unwrap_or(origin);
    rest.trim_end_matches('/').to_string()
}

pub fn lookup_decision(
    map: &PermissionMap,
    origin: &str,
    kind: &str,
) -> Option<PermissionDecision> {
    map.get(origin)?
        .get(kind)
        .and_then(|value| PermissionDecision::from_str(value))
}

pub fn load_permissions(path: &Path) -> PermissionMap {
    let Ok(raw) = fs::read_to_string(path) else {
        return PermissionMap::new();
    };
    let Ok(Value::Object(root)) = serde_json::from_str::<Value>(&raw) else {
        return PermissionMap::new();
    };
    let mut map = PermissionMap::new();
    for (origin, value) in root {
        // Only canonically-normalized http(s) origins are valid keys.
        if parse_origin(&origin).as_deref() != Some(origin.as_str()) {
            continue;
        }
        let Some(kinds) = value.as_object() else {
            continue;
        };
        let mut entries = BTreeMap::new();
        for (kind, decision) in kinds {
            if !is_valid_kind(kind) {
                continue;
            }
            let Some(decision) = decision.as_str().and_then(PermissionDecision::from_str) else {
                continue;
            };
            entries.insert(kind.clone(), decision.as_str().to_string());
        }
        if !entries.is_empty() {
            map.insert(origin, entries);
        }
    }
    map
}

pub fn permissions_to_json(map: &PermissionMap) -> Value {
    let mut root = serde_json::Map::new();
    for (origin, kinds) in map {
        let mut entries = serde_json::Map::new();
        for (kind, decision) in kinds {
            entries.insert(kind.clone(), Value::String(decision.clone()));
        }
        root.insert(origin.clone(), Value::Object(entries));
    }
    Value::Object(root)
}

#[derive(Clone)]
pub struct PromptInfo {
    pub id: u64,
    pub origin: String,
    pub host: String,
    pub kind: &'static str,
    pub label: &'static str,
    pub action: &'static str,
    pub note: &'static str,
}

impl PromptInfo {
    pub fn to_json(&self, incognito: bool) -> Value {
        json!({
            "id": self.id,
            "origin": self.origin,
            "host": self.host,
            "kind": self.kind,
            "label": self.label,
            "action": self.action,
            "note": self.note,
            "incognito": incognito,
        })
    }
}

#[derive(Clone, Debug)]
pub struct ResolvedPermission {
    pub origin: String,
    pub kind: &'static str,
}

pub struct PendingRequest {
    pub id: u64,
    pub tab_id: u64,
    pub origin: String,
    pub kind: &'static str,
    /// Set for requests that can be answered immediately (remembered decision
    /// or non-http(s) origin). The event loop resolves these via
    /// `resolve_auto_decisions` instead of showing a prompt.
    predecision: Option<PermissionDecision>,
    #[cfg(target_os = "windows")]
    args: webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2PermissionRequestedEventArgs,
    #[cfg(target_os = "windows")]
    deferral: webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Deferral,
}

impl PendingRequest {
    fn resolve(self, decision: PermissionDecision) {
        #[cfg(target_os = "windows")]
        unsafe {
            apply_decision(&self.args, decision);
            let _ = self.deferral.Complete();
        }
        #[cfg(not(target_os = "windows"))]
        let _ = (self, decision);
    }
}

static NEXT_PROMPT_ID: AtomicU64 = AtomicU64::new(1);

fn next_prompt_id() -> u64 {
    NEXT_PROMPT_ID.fetch_add(1, Ordering::Relaxed)
}

#[derive(Clone)]
pub struct PermissionBroker {
    queue: Rc<RefCell<VecDeque<PendingRequest>>>,
}

impl PermissionBroker {
    pub fn new() -> Self {
        Self {
            queue: Rc::new(RefCell::new(VecDeque::new())),
        }
    }

    pub fn queue(&self) -> Rc<RefCell<VecDeque<PendingRequest>>> {
        self.queue.clone()
    }

    pub fn front_for_tab(&self, tab_id: u64) -> Option<PromptInfo> {
        let queue = self.queue.borrow();
        let request = queue
            .iter()
            .find(|r| r.predecision.is_none() && r.tab_id == tab_id)?;
        let info = info_for_kind(request.kind);
        Some(PromptInfo {
            id: request.id,
            origin: request.origin.clone(),
            host: host_from_origin(&request.origin),
            kind: request.kind,
            label: info.label,
            action: info.action,
            note: info.note,
        })
    }

    pub fn resolve(&self, id: u64, decision: PermissionDecision) -> Option<ResolvedPermission> {
        let request = {
            let mut queue = self.queue.borrow_mut();
            let pos = queue.iter().position(|r| r.id == id)?;
            queue.remove(pos)?
        };
        let resolved = ResolvedPermission {
            origin: request.origin.clone(),
            kind: request.kind,
        };
        request.resolve(decision);
        Some(resolved)
    }

    /// Resolves every queued request for one tab (used when the tab closes or
    /// navigates away). Returns how many requests were denied.
    pub fn deny_tab(&self, tab_id: u64) -> usize {
        let removed = {
            let mut queue = self.queue.borrow_mut();
            let mut keep = VecDeque::with_capacity(queue.len());
            let mut removed = Vec::new();
            while let Some(request) = queue.pop_front() {
                if request.tab_id == tab_id {
                    removed.push(request);
                } else {
                    keep.push_back(request);
                }
            }
            *queue = keep;
            removed
        };
        let count = removed.len();
        for request in removed {
            request.resolve(PermissionDecision::Block);
        }
        count
    }

    pub fn deny_all(&self) -> usize {
        let removed = {
            let mut queue = self.queue.borrow_mut();
            std::mem::take(&mut *queue)
        };
        let count = removed.len();
        for request in removed {
            request.resolve(PermissionDecision::Block);
        }
        count
    }

    /// Resolves any queued requests that already have a final answer
    /// (remembered decisions or non-http(s) origins). Must be called from the
    /// event loop, never from inside the WebView2 event callback.
    pub fn resolve_auto_decisions(&self) -> usize {
        let resolved = {
            let mut queue = self.queue.borrow_mut();
            let mut keep = VecDeque::with_capacity(queue.len());
            let mut resolved = Vec::new();
            while let Some(request) = queue.pop_front() {
                if let Some(decision) = request.predecision {
                    resolved.push((request, decision));
                } else {
                    keep.push_back(request);
                }
            }
            *queue = keep;
            resolved
        };
        let count = resolved.len();
        for (request, decision) in resolved {
            request.resolve(decision);
        }
        count
    }

    /// Applies a just-saved decision to any other queued requests for the
    /// same site + permission (e.g. a page that asked twice while the prompt
    /// was still open).
    pub fn resolve_matching(
        &self,
        origin: &str,
        kind: &str,
        decision: PermissionDecision,
    ) -> usize {
        let removed = {
            let mut queue = self.queue.borrow_mut();
            let mut keep = VecDeque::with_capacity(queue.len());
            let mut removed = Vec::new();
            while let Some(request) = queue.pop_front() {
                if request.origin == origin && request.kind == kind {
                    removed.push(request);
                } else {
                    keep.push_back(request);
                }
            }
            *queue = keep;
            removed
        };
        let count = removed.len();
        for request in removed {
            request.resolve(decision);
        }
        count
    }
}

#[cfg(target_os = "windows")]
fn take_pwstr(p: windows_core::PWSTR) -> String {
    let s = unsafe { p.to_string().unwrap_or_default() };
    unsafe {
        windows::Win32::System::Com::CoTaskMemFree(Some(p.as_ptr() as *const core::ffi::c_void));
    }
    s
}

#[cfg(target_os = "windows")]
unsafe fn apply_decision(
    args: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2PermissionRequestedEventArgs,
    decision: PermissionDecision,
) {
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use windows_core::Interface;

    if let Ok(args3) = args.cast::<ICoreWebView2PermissionRequestedEventArgs3>() {
        let _ = unsafe { args3.SetSavesInProfile(false) };
    }
    if let Ok(args2) = args.cast::<ICoreWebView2PermissionRequestedEventArgs2>() {
        let _ = unsafe { args2.SetHandled(true) };
    }
    let state = match decision {
        PermissionDecision::Allow => COREWEBVIEW2_PERMISSION_STATE_ALLOW,
        PermissionDecision::Block => COREWEBVIEW2_PERMISSION_STATE_DENY,
    };
    let _ = unsafe { args.SetState(state) };
}

#[cfg(target_os = "windows")]
pub fn attach_permission_handler(
    wv: &wry::WebView,
    tab_id: u64,
    page_url: Arc<Mutex<String>>,
    store: Arc<Mutex<PermissionMap>>,
    queue: Rc<RefCell<VecDeque<PendingRequest>>>,
    proxy: tao::event_loop::EventLoopProxy<crate::UserEvent>,
) {
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use webview2_com::PermissionRequestedEventHandler;
    use wry::WebViewExtWindows;

    let core = wv.webview();
    let handler = PermissionRequestedEventHandler::create(Box::new(move |sender, args| {
        let Some(args) = args else {
            return Ok(());
        };

        let kind = unsafe {
            let mut raw = COREWEBVIEW2_PERMISSION_KIND(0);
            let _ = args.PermissionKind(&mut raw);
            kind_from_raw(raw.0)
        };

        let mut uri_ptr = windows_core::PWSTR::null();
        let mut origin = if unsafe { args.Uri(&mut uri_ptr) }.is_ok() && !uri_ptr.is_null() {
            parse_origin(&take_pwstr(uri_ptr))
        } else {
            None
        };
        // Some permission kinds leave the event's Uri empty or stale on
        // current runtimes; fall back to the WebView's tracked document URL
        // (kept in sync from the engine's navigation events).
        if origin.is_none()
            && let Ok(current) = page_url.lock()
        {
            origin = parse_origin(&current);
        }
        if origin.is_none()
            && let Some(sender) = sender
        {
            let mut source_ptr = windows_core::PWSTR::null();
            if unsafe { sender.Source(&mut source_ptr) }.is_ok() && !source_ptr.is_null() {
                origin = parse_origin(&take_pwstr(source_ptr));
            }
        }

        let (origin_key, predecision) = match origin {
            Some(origin) => {
                let remembered = store
                    .lock()
                    .ok()
                    .and_then(|map| lookup_decision(&map, &origin, kind));
                (origin, remembered)
            }
            // Internal pages and non-http(s) schemes never get a prompt.
            None => (String::new(), Some(PermissionDecision::Block)),
        };

        let Ok(deferral) = (unsafe { args.GetDeferral() }) else {
            unsafe { apply_decision(&args, PermissionDecision::Block) };
            return Ok(());
        };

        let pending = PendingRequest {
            id: next_prompt_id(),
            tab_id,
            origin: origin_key,
            kind,
            predecision,
            args,
            deferral,
        };
        queue.borrow_mut().push_back(pending);
        let _ = proxy.send_event(crate::UserEvent::PermissionRequested);
        Ok(())
    }));

    let mut token: i64 = 0;
    unsafe {
        let _ = core.add_PermissionRequested(&handler, &mut token);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_parsing_normalizes_ports_and_rejects_non_http() {
        assert_eq!(
            parse_origin("https://Example.COM:443/path?q=1"),
            Some("https://example.com".to_string())
        );
        assert_eq!(
            parse_origin("http://example.com:8080/x"),
            Some("http://example.com:8080".to_string())
        );
        assert_eq!(
            parse_origin("https://user:pw@example.com/x"),
            Some("https://example.com".to_string())
        );
        assert_eq!(
            parse_origin("http://[::1]:3000/x"),
            Some("http://[::1]:3000".to_string())
        );
        assert_eq!(parse_origin("file:///C:/x.html"), None);
        assert_eq!(parse_origin("about:blank"), None);
        assert_eq!(parse_origin("https:///missing-host"), None);
    }

    #[test]
    fn permission_kinds_map_to_stable_ids_and_copy() {
        assert_eq!(kind_from_raw(1), "microphone");
        assert_eq!(kind_from_raw(4), "notifications");
        assert_eq!(kind_from_raw(12), "window-management");
        assert_eq!(kind_from_raw(99), "unknown");
        assert_eq!(info_for_kind("camera").label, "Camera");
        assert!(info_for_kind("camera").action.contains("camera"));
        assert!(!info_for_kind("unknown").note.is_empty());
    }

    #[test]
    fn permission_json_round_trips_and_sanitizes() {
        let mut map = PermissionMap::new();
        let mut kinds = BTreeMap::new();
        kinds.insert("notifications".to_string(), "allow".to_string());
        kinds.insert("microphone".to_string(), "block".to_string());
        map.insert("https://example.com".to_string(), kinds);
        let value = permissions_to_json(&map);
        assert_eq!(
            value["https://example.com"]["notifications"].as_str(),
            Some("allow")
        );

        let dir = std::env::temp_dir().join("g-browse-permission-tests");
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("permissions-roundtrip.json");
        let _ = fs::write(&path, serde_json::to_string(&value).unwrap_or_default());
        let loaded = load_permissions(&path);
        assert_eq!(
            lookup_decision(&loaded, "https://example.com", "notifications"),
            Some(PermissionDecision::Allow)
        );
        assert_eq!(
            lookup_decision(&loaded, "https://example.com", "microphone"),
            Some(PermissionDecision::Block)
        );
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn host_from_origin_strips_scheme() {
        assert_eq!(host_from_origin("http://localhost:3000"), "localhost:3000");
        assert_eq!(host_from_origin("https://example.com"), "example.com");
    }
}
