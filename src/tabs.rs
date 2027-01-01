use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use tao::window::Window;
use wry::{Rect, WebContext, WebView, WebViewBuilder};

use crate::gshield::{GShieldEngine, extract_host};
use crate::permissions::{PermissionBroker, PermissionMap};
use crate::storage::SavedTab;
use crate::{UserEvent, content_rect};

/// Opt-in WebView2 remote debugging port for an environment, driven by an
/// environment variable. Unset in normal use; used by automated smoke tests.
pub fn debug_port_builder<'a>(builder: WebViewBuilder<'a>, env_var: &str) -> WebViewBuilder<'a> {
    #[cfg(target_os = "windows")]
    {
        use wry::WebViewBuilderExtWindows;
        if let Ok(port) = std::env::var(env_var) {
            return builder.with_additional_browser_args(format!("--remote-debugging-port={port}"));
        }
    }
    let _ = env_var;
    builder
}

/// Injected into content pages so shortcuts, click-away popup closing,
/// media metadata reporting, and hover link preview all work seamlessly.
const SHORTCUT_SCRIPT_TEMPLATE: &str = r#"
(() => {
  if (window.__gbrowseShortcutsInstalled) return;
  window.__gbrowseShortcutsInstalled = true;

  // Per-tab secret shared only with the Rust IPC handler. The host object and
  // JSON.stringify are captured before any page script runs so page content
  // cannot observe the token or hijack outgoing messages.
  const IPC_TOKEN = "__GBROWSE_IPC_TOKEN__";
  const __ipc = (window.ipc && window.ipc.postMessage)
    ? window.ipc.postMessage.bind(window.ipc)
    : null;
  const __stringify = JSON.stringify;
  const sendMsg = (msg) => {
    try { if (__ipc) __ipc(__stringify(msg)); } catch (_) {}
  };

  const send = (cmd) => sendMsg({ type: "shortcut", cmd, token: IPC_TOKEN });

  window.addEventListener("pointerdown", () => {
    sendMsg({ type: "page_click", token: IPC_TOKEN });
  }, { capture: true, passive: true });

  window.addEventListener("keydown", (e) => {
    // Ignore synthetic (page-generated) key events so web content can never
    // fake shortcuts; only real user keypresses drive host actions.
    if (!e.isTrusted) return;
    const ctrl = e.ctrlKey || e.metaKey;
    const key = e.key.toLowerCase();

    if (ctrl && !e.shiftKey && !e.altKey) {
      if (key === "t") { e.preventDefault(); send("new_tab"); }
      else if (key === "w") { e.preventDefault(); send("close_tab"); }
      else if (key === "l") { e.preventDefault(); send("focus_url"); }
      else if (key === "r") { e.preventDefault(); send("reload"); }
      else if (key === "f") { e.preventDefault(); send("find"); }
      else if (key === "d") { e.preventDefault(); send("bookmark"); }
      else if (key === "tab") { e.preventDefault(); send("next_tab"); }
      else if (key === "=" || key === "+") { e.preventDefault(); send("zoom_in"); }
      else if (key === "-") { e.preventDefault(); send("zoom_out"); }
      else if (key === "0") { e.preventDefault(); send("zoom_reset"); }
      else if (key >= "1" && key <= "9") { e.preventDefault(); send("switch_tab:" + key); }
    } else if (ctrl && e.shiftKey && !e.altKey) {
      if (key === "t") { e.preventDefault(); send("reopen_tab"); }
      else if (key === "n") { e.preventDefault(); send("open_incognito"); }
      else if (key === "tab") { e.preventDefault(); send("prev_tab"); }
    } else if (e.altKey && !ctrl) {
      if (e.key === "ArrowLeft") { e.preventDefault(); send("back"); }
      else if (e.key === "ArrowRight") { e.preventDefault(); send("forward"); }
    } else if (e.key === "F5") {
      e.preventDefault();
      send("reload");
    } else if (e.key === "F11") {
      e.preventDefault();
      send("toggle_fullscreen");
    }
  }, true);

  // Fullscreen exit hint & top-edge floating X button.
  let fsToast = null;
  let fsTimer = null;
  let fsActive = false;

  const ensureFsToast = () => {
    if (fsToast) return fsToast;
    const el = document.createElement("div");
    el.id = "__gbrowse-fs-toast";
    el.style.cssText = [
      "position:fixed",
      "top:16px",
      "left:50%",
      "transform:translate(-50%, -20px)",
      "z-index:2147483647",
      "display:flex",
      "align-items:center",
      "gap:10px",
      "padding:8px 14px 8px 16px",
      "border-radius:999px",
      "background:rgba(15,18,24,0.88)",
      "color:#f8fafc",
      "border:1px solid rgba(255,255,255,0.16)",
      "backdrop-filter:blur(12px)",
      "box-shadow:0 10px 30px rgba(0,0,0,0.45)",
      "font:13px/1.2 system-ui,-apple-system,Segoe UI,sans-serif",
      "opacity:0",
      "pointer-events:none",
      "transition:opacity 180ms ease, transform 180ms ease",
      "user-select:none",
    ].join(";");

    const label = document.createElement("span");
    label.innerHTML = 'Press <kbd style="padding:2px 6px;border-radius:5px;border:1px solid rgba(255,255,255,0.28);background:rgba(255,255,255,0.1);font:600 11px system-ui,sans-serif;">F11</kbd> or <kbd style="padding:2px 6px;border-radius:5px;border:1px solid rgba(255,255,255,0.28);background:rgba(255,255,255,0.1);font:600 11px system-ui,sans-serif;">Esc</kbd> to exit full screen';

    const btn = document.createElement("button");
    btn.type = "button";
    btn.textContent = "✕";
    btn.title = "Exit full screen";
    btn.style.cssText = [
      "display:inline-flex",
      "align-items:center",
      "justify-content:center",
      "width:22px",
      "height:22px",
      "border:none",
      "border-radius:999px",
      "background:rgba(255,255,255,0.14)",
      "color:#ffffff",
      "font-size:12px",
      "cursor:pointer",
    ].join(";");
    btn.addEventListener("click", (ev) => {
      ev.stopPropagation();
      send("exit_fullscreen");
    });

    el.appendChild(label);
    el.appendChild(btn);
    (document.body || document.documentElement)?.appendChild(el);
    fsToast = el;
    return el;
  };

  const showFsToast = (ms) => {
    const el = ensureFsToast();
    if (!el) return;
    clearTimeout(fsTimer);
    el.style.opacity = "1";
    el.style.transform = "translate(-50%, 0)";
    el.style.pointerEvents = "auto";
    fsTimer = setTimeout(() => {
      el.style.opacity = "0";
      el.style.transform = "translate(-50%, -20px)";
      el.style.pointerEvents = "none";
    }, ms);
  };

  window.__gbrowseFullscreenUi = (active) => {
    fsActive = !!active;
    if (fsActive) {
      showFsToast(3200);
    } else if (fsToast) {
      clearTimeout(fsTimer);
      fsToast.style.opacity = "0";
      fsToast.style.transform = "translate(-50%, -20px)";
      fsToast.style.pointerEvents = "none";
    }
  };

  window.addEventListener("keydown", (e) => {
    if (fsActive && e.key === "Escape") {
      send("exit_fullscreen");
    }
  }, true);

  document.addEventListener("mousemove", (e) => {
    if (fsActive && e.clientY <= 6) {
      showFsToast(2400);
    }
  }, { passive: true });

  // Keep the address bar in sync for single-page apps (pushState / replaceState / popstate / hashchange).
  let lastHref = location.href;
  const reportUrlChange = () => {
    try {
      const next = location.href;
      if (next && next !== lastHref) {
        lastHref = next;
        sendMsg({ type: "url_change", url: next, token: IPC_TOKEN });
      }
    } catch (_) {}
  };
  const origPushState = history.pushState;
  history.pushState = function () {
    const res = origPushState.apply(this, arguments);
    reportUrlChange();
    return res;
  };
  const origReplaceState = history.replaceState;
  history.replaceState = function () {
    const res = origReplaceState.apply(this, arguments);
    reportUrlChange();
    return res;
  };
  window.addEventListener("popstate", reportUrlChange);
  window.addEventListener("hashchange", reportUrlChange);

  // Modern SPAs (e.g. YouTube) navigate through the Navigation API instead of
  // calling history.pushState/replaceState directly, so those hooks alone
  // never see the new URL. currententrychange/navigatesuccess fire once the
  // URL has actually changed; a deferred check also covers navigate timing.
  const scheduleUrlReport = () => {
    reportUrlChange();
    setTimeout(reportUrlChange, 0);
  };
  if (window.navigation && typeof window.navigation.addEventListener === "function") {
    window.navigation.addEventListener("currententrychange", scheduleUrlReport);
    window.navigation.addEventListener("navigatesuccess", scheduleUrlReport);
    window.navigation.addEventListener("navigate", scheduleUrlReport);
  }

  // Subtle hover link preview pill (bottom-left corner).
  let previewEl = null;
  const ensurePreview = () => {
    if (previewEl) return previewEl;
    const el = document.createElement("div");
    el.id = "__gbrowse-link-preview";
    el.style.cssText = [
      "position:fixed",
      "left:8px",
      "bottom:8px",
      "z-index:2147483647",
      "max-width:55vw",
      "padding:3px 9px",
      "border-radius:6px",
      "font:11px/1.4 system-ui,-apple-system,Segoe UI,sans-serif",
      "white-space:nowrap",
      "overflow:hidden",
      "text-overflow:ellipsis",
      "pointer-events:none",
      "opacity:0",
      "transition:opacity 100ms ease",
      "box-shadow:0 4px 12px rgba(0,0,0,0.28)",
      window.matchMedia && window.matchMedia("(prefers-color-scheme: light)").matches
        ? "background:rgba(255,255,255,0.95);color:#1f2937;border:1px solid #d1d5db"
        : "background:rgba(20,23,29,0.94);color:#e5e7eb;border:1px solid #2c313b"
    ].join(";");
    (document.body || document.documentElement)?.appendChild(el);
    previewEl = el;
    return el;
  };

  document.addEventListener("mouseover", (e) => {
    const a = e.target?.closest?.("a[href]");
    if (a && a.href && !a.href.startsWith("javascript:")) {
      const el = ensurePreview();
      el.textContent = a.href;
      el.style.opacity = "1";
    }
  }, { passive: true });

  document.addEventListener("mouseout", (e) => {
    const a = e.target?.closest?.("a[href]");
    if (a && previewEl) {
      previewEl.style.opacity = "0";
    }
  }, { passive: true });

  // Report actual media title/artist/artwork for Windows Now Playing (SMTC)
  // plus resumable-media state so paused playback stays controllable.
  let lastMetaKey = "";
  const pickArtwork = () => {
    // On YouTube, always use the guaranteed real JPEG thumbnail endpoint
    // (mediaSession artwork on YouTube is often AVIF/WebP, which Windows SMTC ignores).
    try {
      const u = new URL(location.href);
      if (u.hostname.endsWith("youtube.com")) {
        const vid = u.searchParams.get("v");
        if (vid) return `https://i.ytimg.com/vi/${vid}/hqdefault.jpg`;
      }
    } catch (_) {}
    const arts = navigator.mediaSession?.metadata?.artwork;
    if (Array.isArray(arts) && arts.length > 0) {
      const sorted = [...arts].sort((a, b) => {
        const aw = parseInt((a.sizes || "0").split("x")[0], 10) || 0;
        const bw = parseInt((b.sizes || "0").split("x")[0], 10) || 0;
        return bw - aw;
      });
      const safe = sorted.find(
        (a) => a?.src && !a.src.includes(".webp") && !a.src.includes(".avif") && !a.src.includes("vi_webp")
      );
      if (safe?.src) return safe.src;
    }
    const og = document.querySelector('meta[property="og:image"]');
    if (og?.content && !og.content.includes(".webp") && !og.content.includes(".avif")) {
      return og.content;
    }
    return "";
  };

  const reportMediaMeta = () => {
    try {
      const medias = Array.from(document.querySelectorAll("video, audio"));
      const meta = navigator.mediaSession?.metadata;
      if (document.hidden && medias.length === 0) return;
      if (!meta && medias.length === 0) {
        // Page no longer holds any media: clear a stale paused session.
        if (lastMetaKey !== "none") {
          lastMetaKey = "none";
          sendMsg({
            type: "media_meta",
            title: "",
            artist: "",
            artwork: "",
            has_media: false,
            ended: true,
            token: IPC_TOKEN,
          });
        }
        return;
      }
      const title = meta?.title || document.title || "";
      const artist = meta?.artist || "";
      const artwork = pickArtwork();
      const hasMedia = medias.length > 0;
      const ended = hasMedia && medias.every((m) => m.ended);
      if (!title && !artwork && !hasMedia) return;
      const key = title + "|" + artist + "|" + artwork + "|" + hasMedia + "|" + ended;
      if (key === lastMetaKey) return;
      lastMetaKey = key;
      sendMsg({
        type: "media_meta",
        title,
        artist,
        artwork,
        has_media: hasMedia,
        ended,
        token: IPC_TOKEN,
      });
    } catch (_) {}
  };

  setInterval(reportMediaMeta, 1500);
  for (const ev of ["play", "pause", "ended", "emptied", "loadedmetadata"]) {
    document.addEventListener(ev, reportMediaMeta, true);
  }
})();
"#;

fn shortcut_script(token: &str) -> String {
    SHORTCUT_SCRIPT_TEMPLATE.replace("__GBROWSE_IPC_TOKEN__", token)
}

static IPC_TOKEN_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Generates an unguessable per-tab token used to authenticate IPC messages
/// coming from our document-start scripts (web content shares the page realm
/// and could otherwise call `window.ipc.postMessage` directly).
fn new_ipc_token() -> String {
    let counter = IPC_TOKEN_COUNTER.fetch_add(1, Ordering::Relaxed);
    let random = RandomState::new();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut h1 = random.build_hasher();
    h1.write_u64(counter);
    h1.write_u128(nanos);
    let a = h1.finish();
    let mut h2 = random.build_hasher();
    h2.write_u64(a);
    h2.write_u64(counter);
    let b = h2.finish();
    format!("{a:016x}{b:016x}")
}

pub struct Tab {
    pub id: u64,
    /// Per-tab secret embedded in the injected document-start scripts and
    /// required on content-originated IPC messages.
    pub ipc_token: String,
    pub url: String,
    pub title: String,
    pub is_loading: bool,
    pub is_playing_audio: bool,
    /// True while the page reports at least one `<video>`/`<audio>` element or
    /// active media-session metadata (used to keep paused media controllable).
    pub has_media: bool,
    /// True when every media element has ended (or media disappeared), so a
    /// paused session should no longer be offered.
    pub media_ended: bool,
    pub is_muted: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub zoom: f64,
    pub last_active: Instant,
    pub media_title: String,
    pub media_artist: String,
    pub media_artwork: String,
    pub blocked_count: u64,
    pub shared_url: Arc<Mutex<String>>,
    pub webview: Option<WebView>,
}

#[cfg(target_os = "windows")]
fn detect_windows_theme() -> wry::Theme {
    use std::os::windows::process::CommandExt;
    use std::sync::OnceLock;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    static CACHED_THEME: OnceLock<wry::Theme> = OnceLock::new();
    *CACHED_THEME.get_or_init(|| {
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
                return wry::Theme::Dark;
            }
            if text.contains("0x1") {
                return wry::Theme::Light;
            }
        }
        wry::Theme::Auto
    })
}

pub fn theme_bg_rgb(incognito: bool) -> (u8, u8, u8) {
    if incognito {
        return (22, 16, 36); // #161024 deep purple
    }
    #[cfg(target_os = "windows")]
    {
        match detect_windows_theme() {
            wry::Theme::Light => (244, 246, 249), // #f4f6f9
            _ => (17, 19, 24),                    // #111318
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        (17, 19, 24)
    }
}

/// Paints the native Win32 parent window background with the active browser theme color
/// so there is zero white flash on boot or window resize.
#[cfg(target_os = "windows")]
pub fn apply_window_bg_brush(window: &Window, incognito: bool) {
    use tao::platform::windows::WindowExtWindows;
    use windows::Win32::Foundation::{COLORREF, HWND};
    use windows::Win32::Graphics::Gdi::{CreateSolidBrush, InvalidateRect};
    use windows::Win32::UI::WindowsAndMessaging::{GCLP_HBRBACKGROUND, SetClassLongPtrW};

    let (r, g, b) = theme_bg_rgb(incognito);
    // Win32 COLORREF is 0x00BBGGRR.
    let color = COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16));
    let hwnd = HWND(window.hwnd() as *mut core::ffi::c_void);
    unsafe {
        let brush = CreateSolidBrush(color);
        SetClassLongPtrW(hwnd, GCLP_HBRBACKGROUND, brush.0 as isize);
        let _ = InvalidateRect(Some(hwnd), None, true);
    }
}

#[cfg(not(target_os = "windows"))]
pub fn apply_window_bg_brush(_window: &Window, _incognito: bool) {}

pub fn with_system_theme<'a>(builder: WebViewBuilder<'a>, incognito: bool) -> WebViewBuilder<'a> {
    let (r, g, b) = theme_bg_rgb(incognito);
    #[cfg(target_os = "windows")]
    {
        use wry::WebViewBuilderExtWindows;
        let theme = if incognito {
            wry::Theme::Dark
        } else {
            detect_windows_theme()
        };
        // Disable WebView2's built-in SMTC so G-browse owns the Windows "Now Playing" card.
        builder
            .with_theme(theme)
            .with_background_color((r, g, b, 255))
            .with_incognito(incognito)
            .with_additional_browser_args(
                "--disable-features=HardwareMediaKeyHandling --enable-gpu-rasterization --enable-zero-copy",
            )
    }
    #[cfg(not(target_os = "windows"))]
    {
        builder
            .with_background_color((r, g, b, 255))
            .with_incognito(incognito)
    }
}

#[cfg(target_os = "windows")]
pub fn set_webview_muted(wv: &WebView, muted: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_8;
    use windows_core::Interface;
    use wry::WebViewExtWindows;

    if let Ok(core8) = wv.webview().cast::<ICoreWebView2_8>() {
        unsafe {
            let _ = core8.SetIsMuted(muted);
        }
    }
}

#[cfg(not(target_os = "windows"))]
pub fn set_webview_muted(_wv: &WebView, _muted: bool) {}

#[cfg(target_os = "windows")]
pub fn query_nav_state(wv: &WebView) -> (bool, bool) {
    use windows_core::BOOL;
    use wry::WebViewExtWindows;

    let core = wv.webview();
    let mut back = BOOL::default();
    let mut fwd = BOOL::default();
    unsafe {
        let _ = core.CanGoBack(&mut back);
        let _ = core.CanGoForward(&mut fwd);
    }
    (back.as_bool(), fwd.as_bool())
}

#[cfg(not(target_os = "windows"))]
pub fn query_nav_state(_wv: &WebView) -> (bool, bool) {
    (true, true)
}

/// Clips a child WebView window to a rounded rectangle so floating cards have no square corners.
#[cfg(target_os = "windows")]
pub fn set_webview_rounded_region(wv: &WebView, width_px: i32, height_px: i32, radius_px: i32) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn};
    use wry::WebViewExtWindows;

    unsafe {
        let mut parent = HWND::default();
        let _ = wv.controller().ParentWindow(&mut parent);
        // Find the WebView2 widget child or clip the controller host HWND via bounds.
        let rgn = CreateRoundRectRgn(
            0,
            0,
            width_px + 1,
            height_px + 1,
            radius_px * 2,
            radius_px * 2,
        );
        if !rgn.is_invalid() {
            use windows::Win32::UI::WindowsAndMessaging::{GW_CHILD, GetWindow, GetWindowRect};
            let mut child = GetWindow(parent, GW_CHILD).ok();
            while let Some(hwnd) = child {
                let mut rect = windows::Win32::Foundation::RECT::default();
                if GetWindowRect(hwnd, &mut rect).is_ok() {
                    let cw = rect.right - rect.left;
                    let ch = rect.bottom - rect.top;
                    if (cw - width_px).abs() <= 2 && (ch - height_px).abs() <= 2 {
                        let _ = SetWindowRgn(hwnd, Some(rgn), true);
                        return;
                    }
                }
                child = GetWindow(hwnd, windows::Win32::UI::WindowsAndMessaging::GW_HWNDNEXT).ok();
            }
            let _ = windows::Win32::Graphics::Gdi::DeleteObject(rgn.into());
        }
    }
}

#[cfg(not(target_os = "windows"))]
pub fn set_webview_rounded_region(_wv: &WebView, _width_px: i32, _height_px: i32, _radius_px: i32) {
}

#[cfg(target_os = "windows")]
pub fn bring_to_front(wv: &WebView) {
    use windows::Win32::UI::WindowsAndMessaging::{
        HWND_TOP, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
    };
    use wry::WebViewExtWindows;

    unsafe {
        let _ = SetWindowPos(
            wv.hwnd(),
            Some(HWND_TOP),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

#[cfg(not(target_os = "windows"))]
pub fn bring_to_front(_wv: &WebView) {}

#[cfg(target_os = "windows")]
fn attach_fullscreen_listener(wv: &WebView, proxy: tao::event_loop::EventLoopProxy<UserEvent>) {
    use webview2_com::ContainsFullScreenElementChangedEventHandler;
    use windows_core::BOOL;
    use wry::WebViewExtWindows;

    let core = wv.webview();
    let handler =
        ContainsFullScreenElementChangedEventHandler::create(Box::new(move |sender, _| {
            if let Some(core) = sender {
                let mut is_fs = BOOL::default();
                if unsafe { core.ContainsFullScreenElement(&mut is_fs) }.is_ok() {
                    let _ = proxy.send_event(UserEvent::FullscreenChanged(is_fs.as_bool()));
                }
            }
            Ok(())
        }));

    let mut token: i64 = 0;
    unsafe {
        let _ = core.add_ContainsFullScreenElementChanged(&handler, &mut token);
    }
}

#[cfg(not(target_os = "windows"))]
fn attach_fullscreen_listener(_wv: &WebView, _proxy: tao::event_loop::EventLoopProxy<UserEvent>) {}

#[cfg(target_os = "windows")]
fn attach_audio_listener(
    wv: &WebView,
    tab_id: u64,
    proxy: tao::event_loop::EventLoopProxy<UserEvent>,
) {
    use webview2_com::IsDocumentPlayingAudioChangedEventHandler;
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_8;
    use windows_core::{BOOL, Interface};
    use wry::WebViewExtWindows;

    let Ok(core8) = wv.webview().cast::<ICoreWebView2_8>() else {
        return;
    };

    let handler = IsDocumentPlayingAudioChangedEventHandler::create(Box::new(move |sender, _| {
        if let Some(core) = sender
            && let Ok(core8) = core.cast::<ICoreWebView2_8>()
        {
            let mut playing = BOOL::default();
            if unsafe { core8.IsDocumentPlayingAudio(&mut playing) }.is_ok() {
                let _ = proxy.send_event(UserEvent::TabAudioChanged {
                    tab_id,
                    is_playing: playing.as_bool(),
                });
            }
        }
        Ok(())
    }));

    let mut token: i64 = 0;
    unsafe {
        let _ = core8.add_IsDocumentPlayingAudioChanged(&handler, &mut token);
    }
}

#[cfg(not(target_os = "windows"))]
fn attach_audio_listener(
    _wv: &WebView,
    _tab_id: u64,
    _proxy: tao::event_loop::EventLoopProxy<UserEvent>,
) {
}

/// Shortcut commands a content page is allowed to trigger. Deliberately
/// excludes every privileged `handle_action` arm (clear_history,
/// toggle_gshield, open_filters, open_settings, open_downloads_folder,
/// check_updates, restart_to_update, toggle_gshield_global) so web content
/// can only drive navigation, tabs, zoom, and fullscreen.
/// Extracts a bounded list of short strings from a JSON object field.
fn string_array(val: &Value, key: &str, max_items: usize, max_len: usize) -> Vec<String> {
    val.get(key)
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .filter(|s| !s.is_empty() && s.len() <= max_len)
                .take(max_items)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn is_page_shortcut(cmd: &str) -> bool {
    const ALLOWED: &[&str] = &[
        "new_tab",
        "close_tab",
        "focus_url",
        "reload",
        "find",
        "bookmark",
        "next_tab",
        "prev_tab",
        "reopen_tab",
        "open_incognito",
        "zoom_in",
        "zoom_out",
        "zoom_reset",
        "back",
        "forward",
        "toggle_fullscreen",
        "exit_fullscreen",
    ];
    if let Some(digit) = cmd.strip_prefix("switch_tab:")
        && !digit.is_empty()
        && digit.bytes().all(|b| b.is_ascii_digit())
    {
        return true;
    }
    ALLOWED.contains(&cmd)
}

/// Favicons are fetched straight from the site itself — no third-party
/// favicon service, so browsing stays between the user and the site.
fn favicon_for(url: &str) -> Option<String> {
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return None;
    }
    let host = extract_host(url)?;
    Some(format!("https://{host}/favicon.ico"))
}

pub struct TabManager {
    next_id: u64,
    pub tabs: Vec<Tab>,
    pub active_index: usize,
    pub closed_tabs: Vec<SavedTab>,
}

impl TabManager {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            tabs: Vec::new(),
            active_index: 0,
            closed_tabs: Vec::new(),
        }
    }

    pub fn add_lazy_tab(&mut self, url: String, title: String) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        let shared_url = Arc::new(Mutex::new(url.clone()));
        self.tabs.push(Tab {
            id,
            ipc_token: new_ipc_token(),
            url,
            title,
            is_loading: false,
            is_playing_audio: false,
            has_media: false,
            media_ended: false,
            is_muted: false,
            can_go_back: false,
            can_go_forward: false,
            zoom: 1.0,
            last_active: Instant::now(),
            media_title: String::new(),
            media_artist: String::new(),
            media_artwork: String::new(),
            blocked_count: 0,
            shared_url,
            webview: None,
        });
        id
    }

    pub fn active_tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active_index)
    }

    pub fn active_tab_mut(&mut self) -> Option<&mut Tab> {
        self.tabs.get_mut(self.active_index)
    }

    pub fn find_index_by_id(&self, id: u64) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }

    /// Reorders a tab via drag-and-drop while keeping `active_index` pointing to the same tab.
    pub fn reorder(&mut self, from_id: u64, to_id: u64) -> bool {
        if from_id == to_id {
            return false;
        }
        let active_id = self.active_tab().map(|t| t.id);
        let (Some(from_idx), Some(to_idx)) =
            (self.find_index_by_id(from_id), self.find_index_by_id(to_id))
        else {
            return false;
        };
        let tab = self.tabs.remove(from_idx);
        self.tabs.insert(to_idx, tab);
        if let Some(aid) = active_id
            && let Some(new_active) = self.find_index_by_id(aid)
        {
            self.active_index = new_active;
        }
        true
    }

    /// Unloads silent, inactive tabs that have not been touched for `max_idle`.
    pub fn hibernate_inactive(&mut self, max_idle: Duration) {
        let now = Instant::now();
        for (i, tab) in self.tabs.iter_mut().enumerate() {
            if i == self.active_index || tab.is_playing_audio || tab.is_loading {
                continue;
            }
            if tab.webview.is_some() && now.duration_since(tab.last_active) >= max_idle {
                tab.webview = None;
                tab.media_title.clear();
                tab.media_artist.clear();
                tab.media_artwork.clear();
                tab.has_media = false;
                tab.media_ended = false;
            }
        }
    }

    /// Creates the underlying WebView for a lazy/hibernated tab when it is first viewed.
    #[allow(clippy::too_many_arguments)]
    pub fn ensure_webview(
        &mut self,
        index: usize,
        window: &Window,
        web_context: &mut WebContext,
        proxy: &tao::event_loop::EventLoopProxy<UserEvent>,
        gshield: &GShieldEngine,
        last_download_dir: &Arc<Mutex<std::path::PathBuf>>,
        download_ops: &crate::downloads::DownloadOps,
        permission_store: &Arc<Mutex<PermissionMap>>,
        permission_broker: &PermissionBroker,
        incognito: bool,
        bounds: Rect,
    ) -> wry::Result<()> {
        let Some(tab) = self.tabs.get_mut(index) else {
            return Ok(());
        };
        if tab.webview.is_some() {
            return Ok(());
        }

        let tab_id = tab.id;
        let ipc_token = tab.ipc_token.clone();
        let ipc_handler_token = ipc_token.clone();
        let initial_url = tab.url.clone();

        let nav_proxy = proxy.clone();
        let title_proxy = proxy.clone();
        let load_proxy = proxy.clone();
        let new_tab_proxy = proxy.clone();
        let ipc_proxy = proxy.clone();
        let nav_shared_url = tab.shared_url.clone();
        let init_enabled = gshield.is_site_enabled(&initial_url);
        let init_features = gshield.features();

        let builder =
            with_system_theme(WebViewBuilder::new_with_web_context(web_context), incognito);
        // Load embedded settings.html via with_html so IPC never drops on Windows user paths containing spaces.
        // Recognize the settings page ONLY by its local file:// URL or the
        // sentinel — a remote URL that merely ends with the same path (e.g.
        // https://evil.com/g-browse/settings.html) must never be trusted.
        let normalized_initial = initial_url
            .replace("%20", " ")
            .replace('\\', "/")
            .to_lowercase();
        let is_embedded_settings = (normalized_initial.starts_with("file:///")
            && normalized_initial.ends_with("/g-browse/settings.html"))
            || initial_url.eq_ignore_ascii_case(crate::storage::SETTINGS_SENTINEL);
        let builder = if is_embedded_settings {
            // Settings opened inside an Incognito window starts directly in the
            // incognito theme (the bundle reads this init-script flag on boot).
            if incognito {
                builder
                    .with_html(include_str!("../ui/dist/settings.html"))
                    .with_initialization_script("window.__gbrowseInitialIncognito = true;")
            } else {
                builder.with_html(include_str!("../ui/dist/settings.html"))
            }
        } else {
            builder.with_url(&initial_url)
        };
        // Opt-in remote debugging for the content-tab WebView2 environment
        // (separate user-data folder from toolbar/popups, so it needs its own
        // port). Used by automated smoke tests; unset in normal use.
        let builder = debug_port_builder(builder, "GBROWSE_REMOTE_DEBUGGING_PORT");
        let builder = builder
            .with_bounds(bounds)
            .with_initialization_script(shortcut_script(&ipc_token));
        // Document-start G-Shield script (bootstrap + built-in shield) must be
        // registered through the builder so it is active for the FIRST page.
        #[cfg(target_os = "windows")]
        let builder = builder.with_initialization_script(crate::gshield::windows::tab_init_script(
            init_enabled,
            init_features.cosmetic,
            init_features.scriptlets,
            &ipc_token,
        ));
        let _ = &init_features;
        let webview = builder
            .with_ipc_handler(move |req| {
                // Only forward whitelisted shortcut, click-away, & media metadata messages.
                if let Ok(val) = serde_json::from_str::<Value>(req.body()) {
                    let kind = val.get("type").and_then(Value::as_str);
                    // Messages generated by our injected content scripts must
                    // carry the per-tab token. Page scripts share the JS realm
                    // and cannot read it (it lives only in the injected
                    // closures), so a malicious page cannot forge shortcuts
                    // (close all tabs, open incognito windows, etc.).
                    // `gshield_picker_pick` is injected at runtime after page
                    // scripts, so it relies on the picker_active guard instead.
                    let content_script_msg = matches!(
                        kind,
                        Some("page_click")
                            | Some("gshield_cosmetic_ready")
                            | Some("gshield_generic_classes")
                            | Some("url_change")
                            | Some("shortcut")
                            | Some("media_meta")
                    );
                    let token_ok = val.get("token").and_then(Value::as_str)
                        == Some(ipc_handler_token.as_str());
                    if content_script_msg && !token_ok {
                        return;
                    }
                    match kind {
                        Some("page_click") => {
                            let _ = ipc_proxy.send_event(UserEvent::ClosePopups);
                        }
                        Some("gshield_cosmetic_ready") => {
                            let _ =
                                ipc_proxy.send_event(UserEvent::GShieldCosmeticReady { tab_id });
                        }
                        Some("gshield_generic_classes") => {
                            let classes = string_array(&val, "classes", 1500, 200);
                            let ids = string_array(&val, "ids", 1500, 200);
                            if !classes.is_empty() || !ids.is_empty() {
                                let _ = ipc_proxy.send_event(UserEvent::GShieldGenericClasses {
                                    tab_id,
                                    classes,
                                    ids,
                                });
                            }
                        }
                        Some("gshield_picker_pick") => {
                            if let Some(selector) = val.get("selector").and_then(Value::as_str)
                                && !selector.is_empty()
                                && selector.len() <= 300
                            {
                                let _ = ipc_proxy.send_event(UserEvent::GShieldPickerPick {
                                    tab_id,
                                    selector: selector.to_string(),
                                });
                            }
                        }
                        Some("url_change") => {
                            // Never trust the page-supplied URL: it is only a
                            // notification that the page changed history
                            // state. The host re-reads the real document URL
                            // from the WebView and only accepts same-origin
                            // fallbacks (see `trusted_spa_url` in main.rs).
                            if let Some(url) = val.get("url").and_then(Value::as_str)
                                && url.len() <= 4096
                                && (url.starts_with("http://") || url.starts_with("https://"))
                            {
                                let _ = ipc_proxy.send_event(UserEvent::TabUrlSync {
                                    tab_id,
                                    reported: url.to_string(),
                                });
                            }
                        }
                        Some("shortcut") => {
                            // Only the exact commands the injected shortcut
                            // script generates may pass. Arbitrary web content
                            // must never reach privileged handle_action arms
                            // (history, g-shield toggles, updater, spawns...).
                            if let Some(cmd) = val.get("cmd").and_then(Value::as_str)
                                && is_page_shortcut(cmd)
                            {
                                let _ = ipc_proxy.send_event(UserEvent::Shortcut(cmd.to_string()));
                            }
                        }
                        // Privileged actions (settings data, history &
                        // bookmark edits, updater, folder/filters) may only
                        // ever originate from the embedded settings page —
                        // never from arbitrary web content.
                        Some("request_settings_data")
                        | Some("open_filters")
                        | Some("open_downloads_folder")
                        | Some("clear_history")
                        | Some("remove_history")
                        | Some("remove_bookmark")
                        | Some("remove_permission")
                        | Some("clear_permissions")
                        | Some("set_search_suggestions")
                        | Some("set_vertical_tabs")
                        | Some("set_vertical_tabs_auto_collapse")
                        | Some("check_updates")
                        | Some("restart_to_update")
                        | Some("toggle_gshield_global")
                        | Some("gshield_set_feature")
                        | Some("gshield_add_allowlist")
                        | Some("gshield_remove_allowlist")
                        | Some("gshield_set_list_enabled")
                        | Some("gshield_add_subscription")
                        | Some("gshield_remove_subscription")
                        | Some("gshield_update_lists")
                        | Some("gshield_set_auto_update")
                        | Some("gshield_set_update_interval")
                        | Some("gshield_save_custom_rules")
                        | Some("gshield_remove_site_rule")
                        | Some("gshield_clear_log")
                        | Some("open_external_url")
                        | Some("request_whats_new")
                        | Some("whats_new_seen")
                            if is_embedded_settings =>
                        {
                            let _ =
                                ipc_proxy.send_event(UserEvent::ToolbarIpc(req.body().to_string()));
                        }
                        Some("media_meta") => {
                            let title = val
                                .get("title")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            let artist = val
                                .get("artist")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            let artwork = val
                                .get("artwork")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            let has_media = val
                                .get("has_media")
                                .and_then(Value::as_bool)
                                .unwrap_or(false);
                            let ended = val.get("ended").and_then(Value::as_bool).unwrap_or(false);
                            let _ = ipc_proxy.send_event(UserEvent::TabMediaMeta {
                                tab_id,
                                title,
                                artist,
                                artwork,
                                has_media,
                                ended,
                            });
                        }
                        _ => {}
                    }
                }
            })
            .with_navigation_handler(move |url| {
                if let Ok(mut shared) = nav_shared_url.lock() {
                    *shared = url.clone();
                }
                let _ = nav_proxy.send_event(UserEvent::TabUrlChanged { tab_id, url });
                true
            })
            .with_document_title_changed_handler(move |title| {
                let _ = title_proxy.send_event(UserEvent::TabTitleChanged { tab_id, title });
            })
            .with_on_page_load_handler(move |event, url| {
                let is_loading = matches!(event, wry::PageLoadEvent::Started);
                let _ = load_proxy.send_event(UserEvent::TabLoadChanged {
                    tab_id,
                    is_loading,
                    url,
                });
            })
            .with_new_window_req_handler(move |url, _features| {
                // Only web URLs may be opened from page content; never let a
                // page spawn tabs for file:// or custom schemes.
                if url.starts_with("http://") || url.starts_with("https://") {
                    let _ = new_tab_proxy.send_event(UserEvent::OpenInNewTab(url));
                }
                wry::NewWindowResponse::Deny
            })
            .build_as_child(window)?;

        attach_audio_listener(&webview, tab_id, proxy.clone());
        attach_fullscreen_listener(&webview, proxy.clone());
        #[cfg(target_os = "windows")]
        {
            use tao::platform::windows::WindowExtWindows;
            crate::gshield::windows::attach_gshield(
                &webview,
                tab_id,
                gshield.clone(),
                tab.shared_url.clone(),
                proxy.clone(),
            );
            crate::downloads::attach_downloads(
                &webview,
                window.hwnd(),
                last_download_dir.clone(),
                download_ops.clone(),
                proxy.clone(),
            );
            crate::permissions::attach_permission_handler(
                &webview,
                tab_id,
                tab.shared_url.clone(),
                permission_store.clone(),
                permission_broker.queue(),
                proxy.clone(),
            );
        }
        #[cfg(not(target_os = "windows"))]
        let _ = (
            gshield,
            last_download_dir,
            download_ops,
            permission_store,
            permission_broker,
        );

        if tab.is_muted {
            set_webview_muted(&webview, true);
        }
        if (tab.zoom - 1.0).abs() > 0.01 {
            let _ = webview.zoom(tab.zoom);
        }
        tab.webview = Some(webview);
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn activate(
        &mut self,
        index: usize,
        window: &Window,
        web_context: &mut WebContext,
        proxy: &tao::event_loop::EventLoopProxy<UserEvent>,
        gshield: &GShieldEngine,
        last_download_dir: &Arc<Mutex<std::path::PathBuf>>,
        download_ops: &crate::downloads::DownloadOps,
        permission_store: &Arc<Mutex<PermissionMap>>,
        permission_broker: &PermissionBroker,
        incognito: bool,
        bounds: Rect,
    ) -> wry::Result<()> {
        if index >= self.tabs.len() {
            return Ok(());
        }

        // Ensure the target tab's webview exists (lazy creation).
        self.ensure_webview(
            index,
            window,
            web_context,
            proxy,
            gshield,
            last_download_dir,
            download_ops,
            permission_store,
            permission_broker,
            incognito,
            bounds,
        )?;
        self.active_index = index;
        if let Some(t) = self.tabs.get_mut(index) {
            t.last_active = Instant::now();
            if let Some(wv) = &t.webview {
                let (back, fwd) = query_nav_state(wv);
                t.can_go_back = back;
                t.can_go_forward = fwd;
            }
        }

        // Auto-hibernate silent inactive tabs untouched for 30+ minutes.
        self.hibernate_inactive(Duration::from_secs(30 * 60));

        for (i, tab) in self.tabs.iter().enumerate() {
            if let Some(wv) = &tab.webview {
                if i == index {
                    let _ = wv.set_visible(true);
                    let _ = wv.set_bounds(bounds);
                    bring_to_front(wv);
                } else if tab.is_playing_audio {
                    // Smart hybrid: keep audio-playing tabs logically visible behind
                    // the active tab so WebView2 does not suspend media playback.
                    let _ = wv.set_visible(true);
                } else {
                    let _ = wv.set_visible(false);
                }
            }
        }

        if let Some(active) = self.tabs.get(index) {
            if active.title.is_empty() {
                window.set_title("G-browse");
            } else {
                window.set_title(&format!("{} — G-browse", active.title));
            }
        }

        Ok(())
    }

    pub fn resize_active(&self, width: f64, height: f64, toolbar_height: f64, sidebar_width: f64) {
        let rect = content_rect(width, height, toolbar_height, sidebar_width);
        if let Some(wv) = self.active_tab().and_then(|t| t.webview.as_ref()) {
            let _ = wv.set_bounds(rect);
        }
    }

    pub fn close_at(&mut self, index: usize) -> Option<SavedTab> {
        if index >= self.tabs.len() {
            return None;
        }
        let removed = self.tabs.remove(index);
        let saved = SavedTab {
            url: removed.url,
            title: removed.title,
        };
        self.closed_tabs.push(saved.clone());
        if self.closed_tabs.len() > 20 {
            self.closed_tabs.remove(0);
        }
        // Keep active_index pointing at the same tab: closing a tab to the
        // left shifts every later tab down by one.
        if index < self.active_index {
            self.active_index -= 1;
        }
        if self.active_index >= self.tabs.len() && !self.tabs.is_empty() {
            self.active_index = self.tabs.len() - 1;
        }
        Some(saved)
    }

    pub fn saved_tabs(&self) -> Vec<SavedTab> {
        self.tabs
            .iter()
            .map(|t| SavedTab {
                url: t.url.clone(),
                title: t.title.clone(),
            })
            .collect()
    }

    pub fn tabs_json(&self) -> Value {
        let active_id = self.active_tab().map(|t| t.id).unwrap_or(0);
        let list: Vec<Value> = self
            .tabs
            .iter()
            .map(|t| {
                json!({
                    "id": t.id,
                    "title": if t.title.trim().is_empty() { "New Tab" } else { t.title.as_str() },
                    "url": t.url,
                    "favicon": favicon_for(&t.url),
                    "is_loading": t.is_loading,
                    "is_playing_audio": t.is_playing_audio,
                    "is_muted": t.is_muted,
                    "lazy": t.webview.is_none(),
                })
            })
            .collect();
        json!({
            "active_id": active_id,
            "tabs": list,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_tab_left_of_active_keeps_active_tab() {
        let mut manager = TabManager::new();
        let a = manager.add_lazy_tab("https://a.test/".to_string(), "A".into());
        let b = manager.add_lazy_tab("https://b.test/".to_string(), "B".into());
        let c = manager.add_lazy_tab("https://c.test/".to_string(), "C".into());
        let d = manager.add_lazy_tab("https://d.test/".to_string(), "D".into());
        assert_eq!((a, b, c, d), (1, 2, 3, 4));

        // Tabs: [A, B, C, D], active = C (index 2). Close A (index 0).
        manager.active_index = 2;
        manager.close_at(0);
        assert_eq!(manager.active_index, 1);
        assert_eq!(manager.active_tab().map(|t| t.id), Some(c));

        // Closing the tab to the right of the active tab keeps it active.
        manager.active_index = 0; // B
        manager.close_at(2); // D
        assert_eq!(manager.active_index, 0);
        assert_eq!(manager.active_tab().map(|t| t.id), Some(b));

        // Closing the active last tab selects the previous tab.
        manager.active_index = 1; // C
        manager.close_at(1);
        assert_eq!(manager.active_index, 0);
        assert_eq!(manager.active_tab().map(|t| t.id), Some(b));

        // Closing the only tab leaves an empty, valid state.
        manager.close_at(0);
        assert_eq!(manager.active_index, 0);
        assert!(manager.active_tab().is_none());
    }

    #[test]
    fn shortcut_script_embeds_per_tab_token() {
        let js = shortcut_script("0123456789abcdef");
        assert!(js.contains("const IPC_TOKEN = \"0123456789abcdef\";"));
        assert!(!js.contains("__GBROWSE_IPC_TOKEN__"));
        assert!(js.contains("token: IPC_TOKEN"));
        // Token capture must happen before page scripts could patch IPC.
        assert!(js.contains("window.ipc.postMessage.bind(window.ipc)"));
        let a = new_ipc_token();
        let b = new_ipc_token();
        assert_eq!(a.len(), 32);
        assert_ne!(a, b);
    }
}
