//! Native Windows System Media Transport Controls (SMTC) owned by `g-browse.exe`.
//!
//! Together with `--disable-features=HardwareMediaKeyHandling` on WebView2,
//! this makes Windows' "Now Playing" flyout display **G-browse** instead of WebView2
//! and routes hardware Play / Pause / Next / Previous keys to the playing tab.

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
    pending_artwork_url: Option<String>,
    // Keep the active thumbnail reference alive while Windows SMTC reads from it.
    current_thumb_ref: Option<windows::Storage::Streams::RandomAccessStreamReference>,
}

#[cfg(target_os = "windows")]
impl MediaController {
    pub fn new(window: &Window, proxy: EventLoopProxy<UserEvent>) -> Option<Self> {
        use tao::platform::windows::WindowExtWindows;
        use windows::Foundation::TypedEventHandler;
        use windows::Media::{
            MediaPlaybackStatus, SystemMediaTransportControls,
            SystemMediaTransportControlsButton,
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
            pending_artwork_url: None,
            current_thumb_ref: None,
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

        let _ = self.smtc.SetIsEnabled(is_playing);
        let _ = self.smtc.SetPlaybackStatus(if is_playing {
            MediaPlaybackStatus::Playing
        } else {
            MediaPlaybackStatus::Paused
        });

        if !is_playing {
            return;
        }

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
                && (url.starts_with("https://") || url.starts_with("http://"))
            {
                if self.last_artwork_url.as_deref() == Some(url) {
                    if let Some(thumb_ref) = &self.current_thumb_ref {
                        let _ = updater.SetThumbnail(thumb_ref);
                    }
                } else if self.pending_artwork_url.as_deref() != Some(url) {
                    self.pending_artwork_url = Some(url.to_string());
                    let fetch_url = url.to_string();
                    let proxy = self.proxy.clone();
                    std::thread::spawn(move || {
                        use std::os::windows::process::CommandExt;
                        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
                        match std::process::Command::new("curl.exe")
                            .args([
                                "-sL",
                                "--max-time",
                                "6",
                                "-H",
                                "Accept: image/jpeg,image/png",
                                &fetch_url,
                            ])
                            .creation_flags(CREATE_NO_WINDOW)
                            .output()
                        {
                            Ok(out) if out.status.success() && !out.stdout.is_empty() => {
                                let ext = if out.stdout.starts_with(&[0xFF, 0xD8]) {
                                    "jpg"
                                } else if out.stdout.starts_with(&[0x89, b'P', b'N', b'G']) {
                                    "png"
                                } else {
                                    eprintln!(
                                        "[G-browse SMTC] skipping non-JPEG/PNG artwork ({} bytes) for {}",
                                        out.stdout.len(),
                                        fetch_url
                                    );
                                    return;
                                };
                                let path = crate::storage::app_data_dir()
                                    .join(format!("now-playing.{ext}"));
                                if let Err(err) = std::fs::write(&path, &out.stdout) {
                                    eprintln!("[G-browse SMTC] write artwork failed: {err}");
                                    return;
                                }
                                eprintln!(
                                    "[G-browse SMTC] saved {ext} artwork ({} bytes) -> {}",
                                    out.stdout.len(),
                                    path.display()
                                );
                                let _ = proxy.send_event(UserEvent::ArtworkFetched {
                                    url: fetch_url,
                                    path,
                                });
                            }
                            Ok(out) => {
                                eprintln!(
                                    "[G-browse SMTC] curl failed ({}) for {}",
                                    out.status, fetch_url
                                );
                            }
                            Err(err) => {
                                eprintln!("[G-browse SMTC] failed to launch curl.exe: {err}");
                            }
                        }
                    });
                }
            }

            let _ = updater.Update();
        }
    }

    pub fn set_artwork_path(&mut self, url: String, path: std::path::PathBuf) {
        if self.pending_artwork_url.as_deref() != Some(url.as_str())
            && self.last_artwork_url.as_deref() != Some(url.as_str())
        {
            return;
        }
        self.pending_artwork_url = None;
        self.last_artwork_url = Some(url);

        // Open the real JPEG/PNG file asynchronously via StorageFile -> CreateFromFile.
        // WinRT's CreateFromUri rejects `file:///` URIs, while CreateFromFile is officially
        // supported by the Windows 11 SMTC flyout AND never blocks the UI thread!
        let path_str = path.to_string_lossy().to_string();
        let smtc = self.smtc.clone();
        let op = match windows::Storage::StorageFile::GetFileFromPathAsync(
            &windows_core::HSTRING::from(path_str.as_str()),
        ) {
            Ok(op) => op,
            Err(err) => {
                eprintln!("[G-browse SMTC] GetFileFromPathAsync failed: {err}");
                return;
            }
        };

        let handler = windows_future::AsyncOperationCompletedHandler::new(
            move |async_op, status| {
                if status != windows_future::AsyncStatus::Completed {
                    eprintln!("[G-browse SMTC] GetFileFromPathAsync status: {status:?}");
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
                    if let Err(err) = updater.SetThumbnail(&stream_ref) {
                        eprintln!("[G-browse SMTC] SetThumbnail failed: {err}");
                    }
                    if let Err(err) = updater.Update() {
                        eprintln!("[G-browse SMTC] Update failed: {err}");
                    } else {
                        eprintln!("[G-browse SMTC] thumbnail updated via CreateFromFile!");
                    }
                }
                Ok(())
            },
        );
        if let Err(err) = op.SetCompleted(&handler) {
            eprintln!("[G-browse SMTC] SetCompleted failed: {err}");
        }
    }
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

    pub fn set_artwork_path(&mut self, _url: String, _path: std::path::PathBuf) {}
}
