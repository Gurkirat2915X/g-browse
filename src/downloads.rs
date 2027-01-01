//! Download manager with native Windows "Save As" dialog (`GetSaveFileNameW`),
//! real-time WebView2 progress/speed tracking, multi-download support,
//! and keeping all active downloads plus the last 3 completed downloads.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use serde_json::{Value, json};

use crate::storage::{DownloadMode, Storage, downloads_dir};

const MAX_RECENT_DOWNLOADS: usize = 3;
static NEXT_DL_ID: AtomicU64 = AtomicU64::new(1);

/// Shared runtime download location settings plus the last directory used by
/// the native Save As dialog.
#[derive(Clone, Debug)]
pub struct DownloadPrefs {
    pub mode: DownloadMode,
    pub folder: PathBuf,
    pub last_dir: PathBuf,
}

impl DownloadPrefs {
    pub fn from_storage(storage: &Storage) -> Self {
        let folder = storage.download_folder();
        Self {
            mode: storage.download_mode(),
            last_dir: folder.clone(),
            folder,
        }
    }

    pub fn update_from_storage(&mut self, storage: &Storage) {
        let old_folder = self.folder.clone();
        self.mode = storage.download_mode();
        self.folder = storage.download_folder();
        if self.last_dir == old_folder || !self.last_dir.is_dir() {
            self.last_dir = self.folder.clone();
        }
    }
}

/// Returns a non-colliding destination path inside `dir`, appending ` (n)` to
/// the stem when a file with the suggested name already exists.
pub fn unique_download_path(dir: &Path, suggested_name: &str) -> PathBuf {
    let safe_name = Path::new(suggested_name)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| "download".to_string());
    let candidate = dir.join(&safe_name);
    if !candidate.exists() {
        return candidate;
    }
    let path = Path::new(&safe_name);
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "download".to_string());
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_string())
        .unwrap_or_default();
    for n in 1..10_000u32 {
        let name = if ext.is_empty() {
            format!("{stem} ({n})")
        } else {
            format!("{stem} ({n}).{ext}")
        };
        let candidate = dir.join(name);
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(format!(
        "{stem} (copy).{}",
        if ext.is_empty() { "bin" } else { &ext }
    ))
}

#[derive(Clone, Debug)]
pub struct DownloadItem {
    pub id: u64,
    pub filename: String,
    pub path: PathBuf,
    pub received_bytes: u64,
    pub total_bytes: u64,
    pub speed_bps: u64,
    pub state: &'static str, // "downloading" | "completed" | "failed" | "cancelled"
    finished_at: u64,
    last_sample_at: Instant,
    last_sample_bytes: u64,
}

pub fn next_download_id() -> u64 {
    NEXT_DL_ID.fetch_add(1, Ordering::Relaxed)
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
            finished_at: 0,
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
            item.finished_at = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            if state == "completed" && item.total_bytes > 0 {
                item.received_bytes = item.total_bytes;
            }
            self.recent.insert(0, item);
            self.recent.truncate(MAX_RECENT_DOWNLOADS);
        }
    }

    /// Clears finished download history entries within the range starting at
    /// `cutoff_secs` (0 = all time). Active downloads and files on disk are
    /// untouched.
    pub fn clear_history(&mut self, cutoff_secs: u64) -> usize {
        let before = self.recent.len();
        if cutoff_secs == 0 {
            self.recent.clear();
        } else {
            self.recent.retain(|d| d.finished_at < cutoff_secs);
        }
        before - self.recent.len()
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

/// Opens the native Windows folder picker for the default download folder.
#[cfg(target_os = "windows")]
pub fn pick_folder_path(owner_hwnd: isize, initial_dir: &Path) -> Option<PathBuf> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        CoTaskMemFree,
    };
    use windows::Win32::UI::Shell::{
        FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog,
        IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
    };
    use windows_core::PCWSTR;

    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dialog.GetOptions().ok()?;
        dialog
            .SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST)
            .ok()?;
        let title: Vec<u16> = "Choose downloads folder - G-browse"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let _ = dialog.SetTitle(PCWSTR(title.as_ptr()));
        if initial_dir.is_dir() {
            let init: Vec<u16> = initial_dir
                .to_string_lossy()
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            if let Ok(folder) = SHCreateItemFromParsingName::<
                PCWSTR,
                Option<&windows::Win32::System::Com::IBindCtx>,
                IShellItem,
            >(PCWSTR(init.as_ptr()), None)
            {
                let _ = dialog.SetFolder(&folder);
            }
        }
        dialog
            .Show(Some(HWND(owner_hwnd as *mut core::ffi::c_void)))
            .ok()?;
        let item = dialog.GetResult().ok()?;
        let path_ptr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = path_ptr.to_string().ok()?;
        CoTaskMemFree(Some(path_ptr.0 as *const core::ffi::c_void));
        let trimmed = path.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(PathBuf::from(trimmed))
        }
    }
}

#[cfg(not(target_os = "windows"))]
pub fn pick_folder_path(_owner_hwnd: isize, _initial_dir: &Path) -> Option<PathBuf> {
    None
}

/// Opens the native Windows Open File dialog filtered to supported images.
#[cfg(target_os = "windows")]
pub fn pick_image_path(owner_hwnd: isize, initial_dir: &Path) -> Option<PathBuf> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };
    use windows_core::{PCWSTR, PWSTR};

    let mut file_buf = vec![0u16; 1024];
    let initial_dir = to_wide_null(&initial_dir.to_string_lossy());
    // Filter pairs: description\0pattern\0...\0\0
    let filter: Vec<u16> =
        "Images (*.png;*.jpg;*.jpeg;*.webp;*.gif;*.bmp)\0*.png;*.jpg;*.jpeg;*.webp;*.gif;*.bmp\0All Files (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect();
    let title = to_wide_null("Choose home background - G-browse");

    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: HWND(owner_hwnd as *mut core::ffi::c_void),
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(file_buf.as_mut_ptr()),
        nMaxFile: file_buf.len() as u32,
        lpstrInitialDir: PCWSTR(initial_dir.as_ptr()),
        lpstrTitle: PCWSTR(title.as_ptr()),
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    let ok = unsafe { GetOpenFileNameW(&mut ofn) }.as_bool();
    if !ok {
        return None;
    }
    let len = file_buf
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(file_buf.len());
    let path = String::from_utf16_lossy(&file_buf[..len]);
    if path.trim().is_empty() {
        None
    } else {
        Some(PathBuf::from(path))
    }
}

#[cfg(not(target_os = "windows"))]
pub fn pick_image_path(_owner_hwnd: isize, _initial_dir: &Path) -> Option<PathBuf> {
    None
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
    download_prefs: Arc<Mutex<DownloadPrefs>>,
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

        let prefs_snapshot = download_prefs
            .lock()
            .map(|p| p.clone())
            .unwrap_or_else(|_| {
                let folder = downloads_dir();
                DownloadPrefs {
                    mode: DownloadMode::Ask,
                    folder: folder.clone(),
                    last_dir: folder,
                }
            });
        let chosen_path = match prefs_snapshot.mode {
            DownloadMode::Ask => {
                let start_dir = if prefs_snapshot.last_dir.is_dir() {
                    prefs_snapshot.last_dir.clone()
                } else {
                    prefs_snapshot.folder.clone()
                };
                let _ = std::fs::create_dir_all(&start_dir);
                let Some(path) = pick_save_path(owner_hwnd, &suggested, &start_dir) else {
                    let _ = unsafe { args.SetCancel(true) };
                    return Ok(());
                };
                if let Some(parent) = path.parent()
                    && let Ok(mut guard) = download_prefs.lock()
                {
                    guard.last_dir = parent.to_path_buf();
                }
                path
            }
            DownloadMode::Folder => {
                let mut dir = prefs_snapshot.folder.clone();
                if !dir.is_dir() {
                    let _ = std::fs::create_dir_all(&dir);
                }
                if !dir.is_dir() {
                    dir = downloads_dir();
                    let _ = std::fs::create_dir_all(&dir);
                }
                unique_download_path(&dir, &suggested)
            }
        };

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

#[cfg(test)]
mod tests {
    use super::unique_download_path;
    use std::fs;

    #[test]
    fn unique_download_path_avoids_overwrites() {
        let dir = std::env::temp_dir().join(format!(
            "g-browse-download-path-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let first = unique_download_path(&dir, "report.pdf");
        assert_eq!(first, dir.join("report.pdf"));
        fs::write(&first, b"one").unwrap();
        let second = unique_download_path(&dir, "report.pdf");
        assert_eq!(second, dir.join("report (1).pdf"));
        fs::write(&second, b"two").unwrap();
        let third = unique_download_path(&dir, "report.pdf");
        assert_eq!(third, dir.join("report (2).pdf"));
        // Path separators in the suggested name cannot escape the folder.
        let safe = unique_download_path(&dir, "../../evil.txt");
        assert_eq!(safe, dir.join("evil.txt"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unique_download_path_handles_missing_extension() {
        let dir = std::env::temp_dir().join(format!(
            "g-browse-download-path-test2-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("README"), b"x").unwrap();
        assert_eq!(unique_download_path(&dir, "README"), dir.join("README (1)"));
        let _ = fs::remove_dir_all(&dir);
    }
}
