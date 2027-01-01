//! Download manager with native Windows "Save As" dialog (`GetSaveFileNameW`),
//! real-time WebView2 progress/speed tracking, multi-download support,
//! and keeping all active downloads plus the last 3 completed downloads.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use serde_json::{Value, json};

use crate::storage::downloads_dir;

const MAX_RECENT_DOWNLOADS: usize = 3;
static NEXT_DL_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug)]
pub struct DownloadItem {
    pub id: u64,
    pub filename: String,
    pub path: PathBuf,
    pub received_bytes: u64,
    pub total_bytes: u64,
    pub speed_bps: u64,
    pub state: &'static str, // "downloading" | "completed" | "failed" | "cancelled"
    last_sample_at: Instant,
    last_sample_bytes: u64,
}

pub struct DownloadManager {
    pub active: Vec<DownloadItem>,
    pub recent: Vec<DownloadItem>, // capped to MAX_RECENT_DOWNLOADS (3)
    pub last_dir: PathBuf,
}

impl DownloadManager {
    pub fn new() -> Self {
        Self {
            active: Vec::new(),
            recent: Vec::new(),
            last_dir: downloads_dir(),
        }
    }

    pub fn active_count(&self) -> usize {
        self.active.len()
    }

    pub fn add_active(&mut self, id: u64, path: PathBuf, total_bytes: u64) {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            self.last_dir = parent.to_path_buf();
        }
        let filename = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "download".to_string());
        self.active.push(DownloadItem {
            id,
            filename,
            path,
            received_bytes: 0,
            total_bytes,
            speed_bps: 0,
            state: "downloading",
            last_sample_at: Instant::now(),
            last_sample_bytes: 0,
        });
    }

    pub fn update_progress(&mut self, id: u64, received: u64, total: u64) {
        if let Some(item) = self.active.iter_mut().find(|d| d.id == id) {
            item.received_bytes = received;
            if total > 0 {
                item.total_bytes = total;
            }
            let elapsed = item.last_sample_at.elapsed().as_secs_f64();
            if elapsed >= 0.35 {
                let delta = received.saturating_sub(item.last_sample_bytes);
                item.speed_bps = (delta as f64 / elapsed) as u64;
                item.last_sample_at = Instant::now();
                item.last_sample_bytes = received;
            }
        }
    }

    pub fn finish(&mut self, id: u64, state: &'static str) {
        if let Some(pos) = self.active.iter().position(|d| d.id == id) {
            let mut item = self.active.remove(pos);
            item.state = state;
            item.speed_bps = 0;
            if state == "completed" && item.total_bytes > 0 {
                item.received_bytes = item.total_bytes;
            }
            self.recent.insert(0, item);
            self.recent.truncate(MAX_RECENT_DOWNLOADS);
        }
    }

    pub fn find_completed_path(&self, id: u64) -> Option<&Path> {
        self.recent
            .iter()
            .find(|d| d.id == id && d.state == "completed")
            .map(|d| d.path.as_path())
    }

    pub fn to_json(&self) -> Value {
        let map_item = |d: &DownloadItem| {
            json!({
                "id": d.id,
                "filename": d.filename,
                "path": d.path.to_string_lossy(),
                "received_bytes": d.received_bytes,
                "total_bytes": d.total_bytes,
                "speed_bps": d.speed_bps,
                "state": d.state,
            })
        };
        json!({
            "active": self.active.iter().map(map_item).collect::<Vec<_>>(),
            "recent": self.recent.iter().map(map_item).collect::<Vec<_>>(),
        })
    }
}

pub fn reveal_in_explorer(path: &Path) {
    #[cfg(target_os = "windows")]
    {
        if path.exists() {
            let arg = format!("/select,{}", path.to_string_lossy());
            let _ = std::process::Command::new("explorer.exe").arg(arg).spawn();
        } else if let Some(parent) = path.parent() {
            let _ = std::process::Command::new("explorer.exe")
                .arg(parent)
                .spawn();
        }
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open")
            .args(["-R", &path.to_string_lossy()])
            .spawn();
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(parent) = path.parent() {
            let _ = std::process::Command::new("xdg-open").arg(parent).spawn();
        }
    }
}

#[cfg(target_os = "windows")]
fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Opens the native Windows "Save As" dialog pre-filled with `suggested_name` and `default_dir`.
#[cfg(target_os = "windows")]
pub fn pick_save_path(
    owner_hwnd: isize,
    suggested_name: &str,
    default_dir: &Path,
) -> Option<PathBuf> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Controls::Dialogs::{
        GetSaveFileNameW, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };
    use windows_core::{PCWSTR, PWSTR};

    let mut file_buf = vec![0u16; 1024];
    let name_wide: Vec<u16> = suggested_name.encode_utf16().collect();
    let copy_len = name_wide.len().min(file_buf.len() - 1);
    file_buf[..copy_len].copy_from_slice(&name_wide[..copy_len]);

    let initial_dir = to_wide_null(&default_dir.to_string_lossy());
    let filter: Vec<u16> = "All Files (*.*)\0*.*\0\0".encode_utf16().collect();
    let title = to_wide_null("Save As — G-browse");

    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: HWND(owner_hwnd as *mut core::ffi::c_void),
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(file_buf.as_mut_ptr()),
        nMaxFile: file_buf.len() as u32,
        lpstrInitialDir: PCWSTR(initial_dir.as_ptr()),
        lpstrTitle: PCWSTR(title.as_ptr()),
        Flags: OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };

    let ok = unsafe { GetSaveFileNameW(&mut ofn) }.as_bool();
    if !ok {
        return None;
    }

    let len = file_buf
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(file_buf.len());
    let path_str = String::from_utf16_lossy(&file_buf[..len]);
    if path_str.trim().is_empty() {
        None
    } else {
        Some(PathBuf::from(path_str))
    }
}

#[cfg(target_os = "windows")]
#[derive(Clone, Default)]
pub struct DownloadOps(
    std::rc::Rc<
        std::cell::RefCell<
            HashMap<
                u64,
                webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2DownloadOperation,
            >,
        >,
    >,
);

#[cfg(target_os = "windows")]
impl DownloadOps {
    pub fn insert(
        &self,
        id: u64,
        op: webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2DownloadOperation,
    ) {
        self.0.borrow_mut().insert(id, op);
    }

    pub fn remove(&self, id: u64) {
        self.0.borrow_mut().remove(&id);
    }

    pub fn cancel(&self, id: u64) {
        if let Some(op) = self.0.borrow_mut().remove(&id) {
            unsafe {
                let _ = op.Cancel();
            }
        }
    }
}

#[cfg(not(target_os = "windows"))]
#[derive(Clone, Default)]
pub struct DownloadOps;

#[cfg(not(target_os = "windows"))]
impl DownloadOps {
    pub fn remove(&self, _id: u64) {}
    pub fn cancel(&self, _id: u64) {}
}

/// Attaches WebView2's `add_DownloadStarting` handler with native Save As prompt and live progress.
#[cfg(target_os = "windows")]
pub fn attach_downloads(
    wv: &wry::WebView,
    owner_hwnd: isize,
    last_dir: Arc<Mutex<PathBuf>>,
    ops: DownloadOps,
    proxy: tao::event_loop::EventLoopProxy<crate::UserEvent>,
) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED, COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED,
        ICoreWebView2_4,
    };
    use webview2_com::{
        BytesReceivedChangedEventHandler, DownloadStartingEventHandler, StateChangedEventHandler,
    };
    use windows_core::{Interface, PCWSTR, PWSTR};
    use wry::WebViewExtWindows;

    let Ok(core4) = wv.webview().cast::<ICoreWebView2_4>() else {
        return;
    };

    let handler = DownloadStartingEventHandler::create(Box::new(move |_sender, args| {
        let Some(args) = args else {
            return Ok(());
        };
        let Ok(op) = (unsafe { args.DownloadOperation() }) else {
            return Ok(());
        };

        // Always hide WebView2's default mini download dialog; use G-browse's popup.
        let _ = unsafe { args.SetHandled(true) };

        let mut path_ptr = PWSTR::null();
        let suggested =
            if unsafe { args.ResultFilePath(&mut path_ptr) }.is_ok() && !path_ptr.is_null() {
                let full = unsafe { path_ptr.to_string().unwrap_or_default() };
                // ResultFilePath returns a CoTaskMemAlloc'd string that the
                // caller owns — free it so every download start doesn't leak.
                unsafe {
                    windows::Win32::System::Com::CoTaskMemFree(Some(
                        path_ptr.as_ptr() as *const core::ffi::c_void
                    ));
                }
                Path::new(&full)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| "download".to_string())
            } else {
                "download".to_string()
            };

        let start_dir = last_dir
            .lock()
            .map(|p| p.clone())
            .unwrap_or_else(|_| downloads_dir());
        let _ = std::fs::create_dir_all(&start_dir);

        let Some(chosen_path) = pick_save_path(owner_hwnd, &suggested, &start_dir) else {
            let _ = unsafe { args.SetCancel(true) };
            return Ok(());
        };

        if let Some(parent) = chosen_path.parent()
            && let Ok(mut guard) = last_dir.lock()
        {
            *guard = parent.to_path_buf();
        }

        let wide_dest = to_wide_null(&chosen_path.to_string_lossy());
        let _ = unsafe { args.SetResultFilePath(PCWSTR(wide_dest.as_ptr())) };

        let id = NEXT_DL_ID.fetch_add(1, Ordering::Relaxed);
        let mut total_bytes: i64 = 0;
        let _ = unsafe { op.TotalBytesToReceive(&mut total_bytes) };
        ops.insert(id, op.clone());

        let _ = proxy.send_event(crate::UserEvent::DownloadStarted {
            id,
            path: chosen_path,
            total_bytes: total_bytes.max(0) as u64,
        });

        let progress_proxy = proxy.clone();
        let bytes_handler = BytesReceivedChangedEventHandler::create(Box::new(move |op, _| {
            if let Some(op) = op {
                let mut received: i64 = 0;
                let mut total: i64 = 0;
                let _ = unsafe { op.BytesReceived(&mut received) };
                let _ = unsafe { op.TotalBytesToReceive(&mut total) };
                let _ = progress_proxy.send_event(crate::UserEvent::DownloadProgress {
                    id,
                    received_bytes: received.max(0) as u64,
                    total_bytes: total.max(0) as u64,
                });
            }
            Ok(())
        }));
        let mut bytes_token: i64 = 0;
        let _ = unsafe { op.add_BytesReceivedChanged(&bytes_handler, &mut bytes_token) };

        let state_proxy = proxy.clone();
        let state_handler = StateChangedEventHandler::create(Box::new(move |op, _| {
            if let Some(op) = op {
                let mut state = COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED;
                if unsafe { op.State(&mut state) }.is_ok() {
                    if state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
                        let _ = state_proxy.send_event(crate::UserEvent::DownloadFinished {
                            id,
                            state: "completed",
                        });
                    } else if state == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED {
                        let _ = state_proxy.send_event(crate::UserEvent::DownloadFinished {
                            id,
                            state: "failed",
                        });
                    }
                }
            }
            Ok(())
        }));
        let mut state_token: i64 = 0;
        let _ = unsafe { op.add_StateChanged(&state_handler, &mut state_token) };

        Ok(())
    }));

    let mut token: i64 = 0;
    let _ = unsafe { core4.add_DownloadStarting(&handler, &mut token) };
}
