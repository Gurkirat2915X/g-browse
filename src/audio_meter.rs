//! Real-time audio beat / frequency-band analyzer using Windows WASAPI Loopback
//! and a lightweight 512-sample Hann-windowed radix-2 FFT (zero extra crates).
//!
//! Runs on a low-priority background thread ONLY while a tab is playing audio.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use tao::event_loop::EventLoopProxy;

use crate::UserEvent;

pub const BAND_COUNT: usize = 6;
const FFT_SIZE: usize = 512;

pub struct AudioMeter {
    stop_flag: Option<Arc<AtomicBool>>,
}

impl AudioMeter {
    pub fn new() -> Self {
        Self { stop_flag: None }
    }

    pub fn set_active(&mut self, active: bool, proxy: &EventLoopProxy<UserEvent>) {
        if active {
            if self.stop_flag.is_some() {
                return;
            }
            let stop = Arc::new(AtomicBool::new(false));
            self.stop_flag = Some(stop.clone());
            let p = proxy.clone();
            std::thread::spawn(move || {
                #[cfg(target_os = "windows")]
                run_wasapi_loopback(stop, p);
                #[cfg(not(target_os = "windows"))]
                let _ = (stop, p);
            });
        } else {
            self.stop();
            let _ = proxy.send_event(UserEvent::AudioBands([0.0; BAND_COUNT]));
        }
    }

    pub fn stop(&mut self) {
        if let Some(flag) = self.stop_flag.take() {
            flag.store(true, Ordering::Relaxed);
        }
    }
}

impl Drop for AudioMeter {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Computes an in-place radix-2 Cooley-Tukey FFT on `re` / `im` (length must be a power of 2).
fn fft_radix2(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }

    let mut len = 2;
    while len <= n {
        let half = len >> 1;
        let angle = -2.0 * std::f32::consts::PI / (len as f32);
        let wlen_re = angle.cos();
        let wlen_im = angle.sin();
        let mut i = 0;
        while i < n {
            let mut w_re = 1.0f32;
            let mut w_im = 0.0f32;
            for k in 0..half {
                let u_re = re[i + k];
                let u_im = im[i + k];
                let v_re = re[i + k + half] * w_re - im[i + k + half] * w_im;
                let v_im = re[i + k + half] * w_im + im[i + k + half] * w_re;
                re[i + k] = u_re + v_re;
                im[i + k] = u_im + v_im;
                re[i + k + half] = u_re - v_re;
                im[i + k + half] = u_im - v_im;
                let next_re = w_re * wlen_re - w_im * wlen_im;
                w_im = w_re * wlen_im + w_im * wlen_re;
                w_re = next_re;
            }
            i += len;
        }
        len <<= 1;
    }
}

fn compute_bands(samples: &[f32], sample_rate: f32, smoothed: &mut [f32; BAND_COUNT]) {
    let mut re = [0.0f32; FFT_SIZE];
    let mut im = [0.0f32; FFT_SIZE];
    let n_f = FFT_SIZE as f32;

    for i in 0..FFT_SIZE {
        let w = 0.5 * (1.0 - (2.0 * std::f32::consts::PI * (i as f32) / (n_f - 1.0)).cos());
        re[i] = samples[i] * w;
    }
    fft_radix2(&mut re, &mut im);

    // 6 logarithmic frequency bands (Hz): sub-bass/kick -> treble
    let edges: [f32; BAND_COUNT + 1] = [40.0, 110.0, 260.0, 620.0, 1500.0, 4000.0, 12000.0];
    let bin_hz = sample_rate / n_f;
    let max_bin = FFT_SIZE / 2 - 1;

    for b in 0..BAND_COUNT {
        let lo = ((edges[b] / bin_hz).floor() as usize).clamp(1, max_bin);
        let hi = ((edges[b + 1] / bin_hz).ceil() as usize).clamp(lo, max_bin);
        let mut sum = 0.0f32;
        let count = (hi - lo + 1) as f32;
        for k in lo..=hi {
            sum += (re[k] * re[k] + im[k] * im[k]).sqrt();
        }
        let avg = sum / count;
        // Boost higher bands slightly so vocals & hats read nicely alongside bass kicks.
        let tilt = 1.0 + (b as f32) * 0.45;
        let norm = ((avg * tilt) / 14.0).clamp(0.0, 1.0);
        // Fast attack, smooth decay for silky beat response.
        if norm > smoothed[b] {
            smoothed[b] = smoothed[b] * 0.35 + norm * 0.65;
        } else {
            smoothed[b] = smoothed[b] * 0.78 + norm * 0.22;
        }
    }
}

#[cfg(target_os = "windows")]
fn run_wasapi_loopback(stop: Arc<AtomicBool>, proxy: EventLoopProxy<UserEvent>) {
    use std::time::{Duration, Instant};
    use windows::Win32::Media::Audio::{
        AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, IAudioCaptureClient,
        IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator, WAVEFORMATEX, eConsole, eRender,
    };
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
        CoUninitialize,
    };

    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);

        let Ok(enumerator): windows_core::Result<IMMDeviceEnumerator> =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
        else {
            CoUninitialize();
            return;
        };

        let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole) else {
            CoUninitialize();
            return;
        };

        let Ok(audio_client) = device.Activate::<IAudioClient>(CLSCTX_ALL, None) else {
            CoUninitialize();
            return;
        };

        let Ok(pwfx) = audio_client.GetMixFormat() else {
            CoUninitialize();
            return;
        };
        let fmt: WAVEFORMATEX = *pwfx;
        let sample_rate = (fmt.nSamplesPerSec.max(8000)) as f32;
        let channels = (fmt.nChannels.max(1)) as usize;
        let bits = fmt.wBitsPerSample;

        // 100ms buffer duration in 100-nanosecond units
        let hns_duration = 1_000_000i64;
        if audio_client
            .Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK,
                hns_duration,
                0,
                pwfx,
                None,
            )
            .is_err()
        {
            CoTaskMemFree(Some(pwfx as *const _));
            CoUninitialize();
            return;
        }
        CoTaskMemFree(Some(pwfx as *const _));

        let Ok(capture_client) = audio_client.GetService::<IAudioCaptureClient>() else {
            CoUninitialize();
            return;
        };

        if audio_client.Start().is_err() {
            CoUninitialize();
            return;
        }

        let mut ring = [0.0f32; FFT_SIZE];
        let mut ring_pos = 0usize;
        let mut smoothed = [0.0f32; BAND_COUNT];
        let mut last_sent = [-1.0f32; BAND_COUNT];
        let mut last_send = Instant::now();

        while !stop.load(Ordering::Relaxed) {
            let mut packet_len = capture_client.GetNextPacketSize().unwrap_or(0);
            while packet_len > 0 && !stop.load(Ordering::Relaxed) {
                let mut data_ptr = std::ptr::null_mut();
                let mut frames = 0u32;
                let mut flags = 0u32;
                if capture_client
                    .GetBuffer(&mut data_ptr, &mut frames, &mut flags, None, None)
                    .is_ok()
                {
                    let n_frames = frames as usize;
                    if !data_ptr.is_null() && (flags & 0x2) == 0 {
                        // AUDCLNT_BUFFERFLAGS_SILENT = 0x2
                        if bits == 32 {
                            let samples = std::slice::from_raw_parts(
                                data_ptr as *const f32,
                                n_frames * channels,
                            );
                            for f in 0..n_frames {
                                let mut mono = 0.0f32;
                                for c in 0..channels {
                                    mono += samples[f * channels + c];
                                }
                                ring[ring_pos] = mono / (channels as f32);
                                ring_pos = (ring_pos + 1) % FFT_SIZE;
                            }
                        } else if bits == 16 {
                            let samples = std::slice::from_raw_parts(
                                data_ptr as *const i16,
                                n_frames * channels,
                            );
                            for f in 0..n_frames {
                                let mut mono = 0.0f32;
                                for c in 0..channels {
                                    mono += (samples[f * channels + c] as f32) / 32768.0;
                                }
                                ring[ring_pos] = mono / (channels as f32);
                                ring_pos = (ring_pos + 1) % FFT_SIZE;
                            }
                        }
                    } else {
                        for _ in 0..n_frames.min(FFT_SIZE) {
                            ring[ring_pos] = 0.0;
                            ring_pos = (ring_pos + 1) % FFT_SIZE;
                        }
                    }
                    let _ = capture_client.ReleaseBuffer(frames);
                }
                packet_len = capture_client.GetNextPacketSize().unwrap_or(0);
            }

            if last_send.elapsed() >= Duration::from_millis(36) {
                let mut ordered = [0.0f32; FFT_SIZE];
                for i in 0..FFT_SIZE {
                    ordered[i] = ring[(ring_pos + i) % FFT_SIZE];
                }
                compute_bands(&ordered, sample_rate, &mut smoothed);
                let changed = smoothed
                    .iter()
                    .zip(last_sent.iter())
                    .any(|(a, b)| (a - b).abs() > 0.015);
                if changed {
                    last_sent = smoothed;
                    let _ = proxy.send_event(UserEvent::AudioBands(smoothed));
                }
                last_send = Instant::now();
            }

            std::thread::sleep(Duration::from_millis(16));
        }

        let _ = audio_client.Stop();
        CoUninitialize();
    }
}
