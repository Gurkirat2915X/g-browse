use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tao::window::Window;
use wry::{Rect, WebContext, WebView, WebViewBuilder};

use crate::adblock::GBlockEngine;
use crate::storage::{SavedTab, downloads_dir};
use crate::{UserEvent, content_rect};

/// Injected into content pages so keyboard shortcuts work even when the webpage has focus.
const SHORTCUT_SCRIPT: &str = r#"
(() => {
  if (window.__gbrowseShortcutsInstalled) return;
  window.__gbrowseShortcutsInstalled = true;

  const send = (cmd) => {
    try {
      window.ipc.postMessage(JSON.stringify({ type: "shortcut", cmd }));
    } catch (_) {}
  };

  window.addEventListener("keydown", (e) => {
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
    } else if (ctrl && e.shiftKey && !e.altKey) {
      if (key === "t") { e.preventDefault(); send("reopen_tab"); }
      else if (key === "tab") { e.preventDefault(); send("prev_tab"); }
    } else if (e.altKey && !ctrl) {
      if (e.key === "ArrowLeft") { e.preventDefault(); send("back"); }
      else if (e.key === "ArrowRight") { e.preventDefault(); send("forward"); }
    } else if (e.key === "F5") {
      e.preventDefault();
      send("reload");
    }
  }, true);

  // Report actual media title/artist/artwork for Windows Now Playing (SMTC).
  let lastMetaKey = "";
  const pickArtwork = () => {
    const arts = navigator.mediaSession?.metadata?.artwork;
    if (Array.isArray(arts) && arts.length > 0) {
      const sorted = [...arts].sort((a, b) => {
        const aw = parseInt((a.sizes || "0").split("x")[0], 10) || 0;
        const bw = parseInt((b.sizes || "0").split("x")[0], 10) || 0;
        return bw - aw;
      });
      if (sorted[0]?.src) return sorted[0].src;
    }
    const og = document.querySelector('meta[property="og:image"]');
    if (og?.content) return og.content;
    return "";
  };

  const reportMediaMeta = () => {
    try {
      const meta = navigator.mediaSession?.metadata;
      const title = meta?.title || document.title || "";
      const artist = meta?.artist || "";
      const artwork = pickArtwork();
      if (!title && !artwork) return;
      const key = title + "|" + artist + "|" + artwork;
      if (key === lastMetaKey) return;
      lastMetaKey = key;
      window.ipc.postMessage(JSON.stringify({
        type: "media_meta",
        title,
        artist,
        artwork,
      }));
    } catch (_) {}
  };

  setInterval(reportMediaMeta, 1500);
})();
"#;

pub struct Tab {
    pub id: u64,
    pub url: String,
    pub title: String,
    pub is_loading: bool,
    pub is_playing_audio: bool,
    pub media_title: String,
    pub media_artist: String,
    pub media_artwork: String,
    pub blocked_count: u64,
    pub shared_url: Arc<Mutex<String>>,
    pub webview: Option<WebView>,
}

#[cfg(target_os = "windows")]
fn detect_windows_theme() -> wry::Theme {
    let output = std::process::Command::new("reg")
        .args([
            "query",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
            "/v",
            "AppsUseLightTheme",
        ])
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
}

pub fn with_system_theme<'a>(builder: WebViewBuilder<'a>) -> WebViewBuilder<'a> {
    #[cfg(target_os = "windows")]
    {
        use wry::WebViewBuilderExtWindows;
        // Disable WebView2's built-in SMTC so G-browse owns the Windows "Now Playing" card.
        builder
            .with_theme(detect_windows_theme())
            .with_additional_browser_args("--disable-features=HardwareMediaKeyHandling")
    }
    #[cfg(not(target_os = "windows"))]
    {
        builder
    }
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
            url,
            title,
            is_loading: false,
            is_playing_audio: false,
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

    /// Creates the underlying WebView for a lazy/uninitialized tab when it is first viewed.
    pub fn ensure_webview(
        &mut self,
        index: usize,
        window: &Window,
        web_context: &mut WebContext,
        proxy: &tao::event_loop::EventLoopProxy<UserEvent>,
        gblock: &GBlockEngine,
        bounds: Rect,
    ) -> wry::Result<()> {
        let Some(tab) = self.tabs.get_mut(index) else {
            return Ok(());
        };
        if tab.webview.is_some() {
            return Ok(());
        }

        let tab_id = tab.id;
        let initial_url = tab.url.clone();

        let nav_proxy = proxy.clone();
        let title_proxy = proxy.clone();
        let load_proxy = proxy.clone();
        let new_tab_proxy = proxy.clone();
        let ipc_proxy = proxy.clone();
        let dl_start_proxy = proxy.clone();
        let dl_done_proxy = proxy.clone();

        let webview = with_system_theme(WebViewBuilder::new_with_web_context(web_context))
            .with_url(&initial_url)
            .with_bounds(bounds)
            .with_initialization_script(SHORTCUT_SCRIPT)
            .with_ipc_handler(move |req| {
                // Only forward whitelisted shortcut & media metadata messages from content pages.
                if let Ok(val) = serde_json::from_str::<Value>(req.body()) {
                    match val.get("type").and_then(Value::as_str) {
                        Some("shortcut") => {
                            if let Some(cmd) = val.get("cmd").and_then(Value::as_str) {
                                let _ = ipc_proxy.send_event(UserEvent::Shortcut(cmd.to_string()));
                            }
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
                            let _ = ipc_proxy.send_event(UserEvent::TabMediaMeta {
                                tab_id,
                                title,
                                artist,
                                artwork,
                            });
                        }
                        _ => {}
                    }
                }
            })
            .with_navigation_handler(move |url| {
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
                let _ = new_tab_proxy.send_event(UserEvent::OpenInNewTab(url));
                wry::NewWindowResponse::Deny
            })
            .with_download_started_handler(move |url, dest| {
                let filename = url
                    .split('/')
                    .next_back()
                    .and_then(|s| s.split('?').next())
                    .filter(|s| !s.is_empty())
                    .unwrap_or("download");
                let dl_dir = downloads_dir();
                let _ = std::fs::create_dir_all(&dl_dir);
                *dest = dl_dir.join(filename);
                let _ = dl_start_proxy.send_event(UserEvent::DownloadStatus {
                    text: format!("Downloading {filename}..."),
                    done: false,
                });
                true
            })
            .with_download_completed_handler(move |_url, path, success| {
                let label = path
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| "file".to_string());
                let text = if success {
                    format!("Saved {label}")
                } else {
                    format!("Failed: {label}")
                };
                let _ = dl_done_proxy.send_event(UserEvent::DownloadStatus { text, done: true });
            })
            .build_as_child(window)?;

        attach_audio_listener(&webview, tab_id, proxy.clone());
        #[cfg(target_os = "windows")]
        crate::adblock::windows::attach_gblock(
            &webview,
            tab_id,
            gblock.clone(),
            tab.shared_url.clone(),
            proxy.clone(),
        );
        #[cfg(not(target_os = "windows"))]
        let _ = gblock;
        tab.webview = Some(webview);
        Ok(())
    }

    pub fn activate(
        &mut self,
        index: usize,
        window: &Window,
        web_context: &mut WebContext,
        proxy: &tao::event_loop::EventLoopProxy<UserEvent>,
        gblock: &GBlockEngine,
        bounds: Rect,
    ) -> wry::Result<()> {
        if index >= self.tabs.len() {
            return Ok(());
        }

        // Ensure the target tab's webview exists (lazy creation).
        self.ensure_webview(index, window, web_context, proxy, gblock, bounds)?;
        self.active_index = index;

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

    pub fn resize_active(&self, width: f64, height: f64, toolbar_height: f64) {
        let rect = content_rect(width, height, toolbar_height);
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
                    "is_loading": t.is_loading,
                    "is_playing_audio": t.is_playing_audio,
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
