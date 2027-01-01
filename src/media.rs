//! Native Windows System Media Transport Controls (SMTC) owned by `g-browse.exe`.
//!
//! Together with `--disable-features=HardwareMediaKeyHandling` on WebView2,
//! this makes Windows' "Now Playing" flyout display **G-browse** instead of WebView2
//! and routes hardware Play / Pause / Next / Previous keys to the playing tab.

use std::sync::{Arc, Mutex};

use tao::event_loop::EventLoopProxy;
use tao::window::Window;

use crate::UserEvent;

#[derive(Clone, Copy, Debug)]
pub enum MediaCommand {
    Play,
    Pause,
    Next,
    Previous,
}

#[cfg(target_os = "windows")]
pub struct MediaController {
    smtc: windows::Media::SystemMediaTransportControls,
    proxy: EventLoopProxy<UserEvent>,
    last_artwork_url: Option<String>,
    /// URL whose artwork fetch is currently in flight. Shared with the fetch
    /// thread so a failed fetch can unlatch it and allow a later retry.
    pending_artwork_url: Arc<Mutex<Option<String>>>,
}

#[cfg(target_os = "windows")]
impl MediaController {
    pub fn new(window: &Window, proxy: EventLoopProxy<UserEvent>) -> Option<Self> {
        use tao::platform::windows::WindowExtWindows;
        use windows::Foundation::TypedEventHandler;
        use windows::Media::{
            MediaPlaybackStatus, SystemMediaTransportControls, SystemMediaTransportControlsButton,
            SystemMediaTransportControlsButtonPressedEventArgs,
        };
        use windows::Win32::Foundation::HWND;
        use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;
        use windows_core::factory;

        let hwnd = HWND(window.hwnd() as *mut core::ffi::c_void);
        let interop =
            factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>().ok()?;
        let smtc: SystemMediaTransportControls = unsafe { interop.GetForWindow(hwnd).ok()? };

        let _ = smtc.SetIsEnabled(false);
        let _ = smtc.SetIsPlayEnabled(true);
        let _ = smtc.SetIsPauseEnabled(true);
        let _ = smtc.SetIsNextEnabled(true);
        let _ = smtc.SetIsPreviousEnabled(true);
        let _ = smtc.SetPlaybackStatus(MediaPlaybackStatus::Closed);

        let btn_proxy = proxy.clone();
        let handler = TypedEventHandler::<
            SystemMediaTransportControls,
            SystemMediaTransportControlsButtonPressedEventArgs,
        >::new(move |_, args| {
            let Some(args) = args.as_ref() else {
                return Ok(());
            };
            let Ok(button) = args.Button() else {
                return Ok(());
            };
            let cmd = match button {
                SystemMediaTransportControlsButton::Play => Some(MediaCommand::Play),
                SystemMediaTransportControlsButton::Pause => Some(MediaCommand::Pause),
                SystemMediaTransportControlsButton::Next => Some(MediaCommand::Next),
                SystemMediaTransportControlsButton::Previous => Some(MediaCommand::Previous),
                _ => None,
            };
            if let Some(cmd) = cmd {
                let _ = btn_proxy.send_event(UserEvent::MediaCommand(cmd));
            }
            Ok(())
        });
        let _ = smtc.ButtonPressed(&handler);

        Some(Self {
            smtc,
            proxy,
            last_artwork_url: None,
            pending_artwork_url: Arc::new(Mutex::new(None)),
        })
    }

    pub fn update(
        &mut self,
        is_playing: bool,
        title: &str,
        artist: &str,
        artwork_url: Option<&str>,
    ) {
        use windows::Media::{MediaPlaybackStatus, MediaPlaybackType};
        use windows_core::HSTRING;

        // Keep SMTC enabled while paused so G-browse stays in the Windows Now
        // Playing flyout and hardware media keys can resume playback. Only
        // `clear()` disables SMTC once there is no media session at all.
        let _ = self.smtc.SetIsEnabled(true);
        let _ = self.smtc.SetPlaybackStatus(if is_playing {
            MediaPlaybackStatus::Playing
        } else {
            MediaPlaybackStatus::Paused
        });

        if let Ok(updater) = self.smtc.DisplayUpdater() {
            let _ = updater.SetType(MediaPlaybackType::Music);
            if let Ok(music) = updater.MusicProperties() {
                let clean_title = if title.trim().is_empty() {
                    "Playing media"
                } else {
                    title.trim()
                };
                let clean_artist = if artist.trim().is_empty() {
                    "G-browse"
                } else {
                    artist.trim()
                };
                let _ = music.SetTitle(&HSTRING::from(clean_title));
                let _ = music.SetArtist(&HSTRING::from(clean_artist));
            }

            if let Some(url) = artwork_url
                && url.starts_with("https://")
            {
                // Fetch only if this URL is neither already applied nor in
                // flight. SMTC's DisplayUpdater retains the thumbnail property
                // itself, so an already-applied URL needs no re-application.
                let should_fetch = if let Ok(mut pending) = self.pending_artwork_url.lock() {
                    let already_known = pending.as_deref() == Some(url)
                        || self.last_artwork_url.as_deref() == Some(url);
                    if already_known {
                        false
                    } else {
                        *pending = Some(url.to_string());
                        true
                    }
                } else {
                    false
                };
                if should_fetch {
                    let fetch_url = url.to_string();
                    let proxy = self.proxy.clone();
                    let pending_latch = self.pending_artwork_url.clone();
                    std::thread::spawn(move || match fetch_artwork(&fetch_url) {
                        Some(path) => {
                            let _ = proxy.send_event(UserEvent::ArtworkFetched {
                                url: fetch_url,
                                path,
                            });
                        }
                        None => {
                            // Failed (offline / 404 / not an image / oversized):
                            // unlatch so a later metadata update can retry.
                            if let Ok(mut pending) = pending_latch.lock()
                                && pending.as_deref() == Some(fetch_url.as_str())
                            {
                                *pending = None;
                            }
                        }
                    });
                }
            } else {
                // This track carries no usable artwork (absent, or a non-https
                // URL we refuse to fetch): clear the stale thumbnail so the old
                // track's art doesn't linger under the new title, and reset the
                // latches so this artwork can still be fetched if it shows up later.
                let _ = updater.SetThumbnail(None);
                self.last_artwork_url = None;
                if let Ok(mut pending) = self.pending_artwork_url.lock() {
                    *pending = None;
                }
            }

            let _ = updater.Update();
        }
    }

    /// Ends the media session (tab closed, navigated away, or media ended).
    pub fn clear(&mut self) {
        use windows::Media::MediaPlaybackStatus;
        let _ = self.smtc.SetPlaybackStatus(MediaPlaybackStatus::Closed);
        let _ = self.smtc.SetIsEnabled(false);
    }

    pub fn set_artwork_path(&mut self, url: String, path: std::path::PathBuf) {
        {
            let Ok(mut pending) = self.pending_artwork_url.lock() else {
                return;
            };
            if pending.as_deref() != Some(url.as_str())
                && self.last_artwork_url.as_deref() != Some(url.as_str())
            {
                return;
            }
            if pending.as_deref() == Some(url.as_str()) {
                *pending = None;
            }
        }
        self.last_artwork_url = Some(url);

        // Open the real JPEG/PNG file asynchronously via StorageFile -> CreateFromFile.
        // WinRT's CreateFromUri rejects `file:///` URIs, while CreateFromFile is officially
        // supported by the Windows 11 SMTC flyout AND never blocks the UI thread!
        let path_str = path.to_string_lossy().to_string();
        let smtc = self.smtc.clone();
        let Ok(op) = windows::Storage::StorageFile::GetFileFromPathAsync(
            &windows_core::HSTRING::from(path_str.as_str()),
        ) else {
            return;
        };

        let handler =
            windows_future::AsyncOperationCompletedHandler::new(move |async_op, status| {
                if status != windows_future::AsyncStatus::Completed {
                    return Ok(());
                }
                if let Ok(async_op) = async_op.ok()
                    && let Ok(file) = async_op.GetResults()
                    && let Ok(stream_ref) =
                        windows::Storage::Streams::RandomAccessStreamReference::CreateFromFile(
                            &file,
                        )
                    && let Ok(updater) = smtc.DisplayUpdater()
                {
                    let _ = updater.SetType(windows::Media::MediaPlaybackType::Music);
                    let _ = updater.SetThumbnail(&stream_ref);
                    let _ = updater.Update();
                }
                Ok(())
            });
        let _ = op.SetCompleted(&handler);
    }
}

/// Fetches `url` in-process with `ureq` (no subprocess) and returns the written
/// artwork path. Only https URLs are fetched; a 10 s timeout and an 8 MiB size
/// cap (checked against Content-Length up front and enforced by a running byte
/// count while reading) bound the request. Returns `None` on any failure; the
/// caller treats that as a no-op so a later metadata update can retry.
#[cfg(target_os = "windows")]
fn fetch_artwork(url: &str) -> Option<std::path::PathBuf> {
    use std::io::Read;
    use std::time::Duration;

    const MAX_ARTWORK_BYTES: usize = 8 * 1024 * 1024;

    if !url.starts_with("https://") {
        return None;
    }

    let response = ureq::get(url)
        .timeout(Duration::from_secs(10))
        .set("Accept", "image/jpeg,image/png")
        .call()
        .ok()?;

    // Stay https-only end to end: refuse responses that redirected off https.
    if !response.get_url().starts_with("https://") {
        return None;
    }

    // Hard size cap: refuse up front when Content-Length is known...
    let content_length = response
        .header("Content-Length")
        .and_then(|v| v.parse::<usize>().ok());
    if content_length.is_some_and(|len| len > MAX_ARTWORK_BYTES) {
        return None;
    }

    // ...and keep counting while reading (chunked or lying servers).
    let mut body = Vec::with_capacity(content_length.unwrap_or(0).min(MAX_ARTWORK_BYTES));
    let mut reader = response.into_reader();
    let mut chunk = [0u8; 16 * 1024];
    loop {
        let n = match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => n,
            Err(_) => return None,
        };
        body.extend_from_slice(&chunk[..n]);
        if body.len() > MAX_ARTWORK_BYTES {
            return None;
        }
    }

    // Sniff the magic bytes: only JPEG and PNG are accepted.
    let ext = if body.starts_with(&[0xFF, 0xD8]) {
        "jpg"
    } else if body.starts_with(&[0x89, b'P', b'N', b'G']) {
        "png"
    } else {
        return None;
    };

    let path = crate::storage::app_data_dir().join(format!("now-playing.{ext}"));
    std::fs::write(&path, &body).ok()?;
    Some(path)
}

#[cfg(not(target_os = "windows"))]
pub struct MediaController;

#[cfg(not(target_os = "windows"))]
impl MediaController {
    pub fn new(_window: &Window, _proxy: EventLoopProxy<UserEvent>) -> Option<Self> {
        None
    }

    pub fn update(
        &mut self,
        _is_playing: bool,
        _title: &str,
        _artist: &str,
        _artwork_url: Option<&str>,
    ) {
    }

    pub fn clear(&mut self) {}

    pub fn set_artwork_path(&mut self, _url: String, _path: std::path::PathBuf) {}
}
