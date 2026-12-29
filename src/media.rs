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
        let interop = factory::<
            SystemMediaTransportControls,
            ISystemMediaTransportControlsInterop,
        >()
        .ok()?;
        let smtc: SystemMediaTransportControls = unsafe { interop.GetForWindow(hwnd).ok()? };

        let _ = smtc.SetIsEnabled(false);
        let _ = smtc.SetIsPlayEnabled(true);
        let _ = smtc.SetIsPauseEnabled(true);
        let _ = smtc.SetIsNextEnabled(true);
        let _ = smtc.SetIsPreviousEnabled(true);
        let _ = smtc.SetPlaybackStatus(MediaPlaybackStatus::Closed);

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
                let _ = proxy.send_event(UserEvent::MediaCommand(cmd));
            }
            Ok(())
        });
        let _ = smtc.ButtonPressed(&handler);

        Some(Self { smtc })
    }

    pub fn update(&self, is_playing: bool, title: &str, artist: &str, artwork_url: Option<&str>) {
        use windows::Foundation::Uri;
        use windows::Media::{MediaPlaybackStatus, MediaPlaybackType};
        use windows::Storage::Streams::RandomAccessStreamReference;
        use windows_core::HSTRING;

        let _ = self.smtc.SetIsEnabled(is_playing);
        let _ = self.smtc.SetPlaybackStatus(if is_playing {
            MediaPlaybackStatus::Playing
        } else {
            MediaPlaybackStatus::Paused
        });

        if is_playing && let Ok(updater) = self.smtc.DisplayUpdater() {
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
                && let Ok(uri) = Uri::CreateUri(&HSTRING::from(url))
                && let Ok(stream_ref) = RandomAccessStreamReference::CreateFromUri(&uri)
            {
                let _ = updater.SetThumbnail(&stream_ref);
            }
            let _ = updater.Update();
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

    pub fn update(&self, _is_playing: bool, _title: &str, _artist: &str, _artwork_url: Option<&str>) {}
}
