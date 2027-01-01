//! Real-time audio beat / frequency-band analyzer using Windows WASAPI Loopback
//! and a lightweight 512-sample Hann-windowed radix-2 FFT (zero extra crates).
//!
//! Runs on a low-priority background thread ONLY while a tab is playing audio.

use std::sync::Arc;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};

use tao::event_loop::EventLoopProxy;

use crate::UserEvent;

pub const BAND_COUNT: usize = 6;
const FFT_SIZE: usize = 512;

/// Shared state between `AudioMeter` and its capture thread.
///
/// `stop` asks the thread to wind down; `alive` is cleared by the thread just
/// before it exits, so a WASAPI setup failure (no device, service disabled)
/// unlatches the meter instead of sticking it dead for the whole session.
struct WorkerFlags {
    stop: AtomicBool,
    alive: AtomicBool,
}

pub struct AudioMeter {
    worker: Option<Arc<WorkerFlags>>,
}

impl AudioMeter {
    pub fn new() -> Self {
        Self { worker: None }
    }

    pub fn set_active(&mut self, active: bool, proxy: &EventLoopProxy<UserEvent>) {
        if active {
            if let Some(worker) = &self.worker
                && worker.alive.load(Ordering::Relaxed)
            {
                return; // capture thread already running
            }
            // No worker yet, or the previous one died on its own (WASAPI setup
            // failure): clear the latch and attempt a fresh capture.
            let worker = Arc::new(WorkerFlags {
                stop: AtomicBool::new(false),
                alive: AtomicBool::new(true),
            });
            self.worker = Some(worker.clone());
            let p = proxy.clone();
            std::thread::spawn(move || {
                #[cfg(target_os = "windows")]
                run_wasapi_loopback(worker, p);
                #[cfg(not(target_os = "windows"))]
                {
                    worker.alive.store(false, Ordering::Relaxed);
                    let _ = p;
                }
            });
        } else {
            self.stop();
            let _ = proxy.send_event(UserEvent::AudioBands([0.0; BAND_COUNT]));
        }
    }

    pub fn stop(&mut self) {
        if let Some(worker) = self.worker.take() {
            worker.stop.store(true, Ordering::Relaxed);
        }
    }
}

impl Drop for AudioMeter {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Precomputed DSP tables: the Hann window and the FFT twiddle factors.
///
/// The window used to be recomputed (512 `cos()` calls) on every ~36 ms tick,
/// and the FFT advanced its twiddles through a recurrence that accumulates f32
/// drift. Building both tables once keeps the per-tick path allocation-free
/// and the twiddles exact.
struct DspTables {
    hann: [f32; FFT_SIZE],
    twiddle_re: [f32; FFT_SIZE / 2],
    twiddle_im: [f32; FFT_SIZE / 2],
}

static DSP: LazyLock<DspTables> = LazyLock::new(|| {
    let n = FFT_SIZE as f32;
    let mut hann = [0.0f32; FFT_SIZE];
    for (i, w) in hann.iter_mut().enumerate() {
        *w = 0.5 * (1.0 - (2.0 * std::f32::consts::PI * (i as f32) / (n - 1.0)).cos());
    }
    let mut twiddle_re = [0.0f32; FFT_SIZE / 2];
    let mut twiddle_im = [0.0f32; FFT_SIZE / 2];
    for k in 0..FFT_SIZE / 2 {
        let angle = -2.0 * std::f32::consts::PI * (k as f32) / n;
        twiddle_re[k] = angle.cos();
        twiddle_im[k] = angle.sin();
    }
    DspTables {
        hann,
        twiddle_re,
        twiddle_im,
    }
});

/// Computes an in-place radix-2 Cooley-Tukey FFT on `re` / `im`. The slice
/// length must be a power of 2 equal to `FFT_SIZE`, matching the precomputed
/// twiddle table. Twiddles are looked up directly instead of being advanced
/// through a recurrence, so no f32 drift accumulates across butterflies.
fn fft_radix2(re: &mut [f32], im: &mut [f32], twiddle_re: &[f32], twiddle_im: &[f32]) {
    debug_assert_eq!(re.len(), FFT_SIZE);
    debug_assert_eq!(im.len(), FFT_SIZE);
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
        // exp(-2πi·k/len) == table[k * (n / len)] for a table of size n/2.
        let step = n / len;
        let mut i = 0;
        while i < n {
            for k in 0..half {
                let w_re = twiddle_re[k * step];
                let w_im = twiddle_im[k * step];
                let u_re = re[i + k];
                let u_im = im[i + k];
                let v_re = re[i + k + half] * w_re - im[i + k + half] * w_im;
                let v_im = re[i + k + half] * w_im + im[i + k + half] * w_re;
                re[i + k] = u_re + v_re;
                im[i + k] = u_im + v_im;
                re[i + k + half] = u_re - v_re;
                im[i + k + half] = u_im - v_im;
            }
            i += len;
        }
        len <<= 1;
    }
}

fn compute_bands(samples: &[f32], sample_rate: f32, smoothed: &mut [f32; BAND_COUNT]) {
    let dsp = &*DSP;
    let mut re = [0.0f32; FFT_SIZE];
    let mut im = [0.0f32; FFT_SIZE];
    let n_f = FFT_SIZE as f32;

    for i in 0..FFT_SIZE {
        re[i] = samples[i] * dsp.hann[i];
    }
    fft_radix2(&mut re, &mut im, &dsp.twiddle_re, &dsp.twiddle_im);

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
        let raw = ((avg * tilt) / 14.0).clamp(0.0, 1.0);
        // Soft noise floor: quiet background energy decays to zero instead of
        // flickering the bars, while real low-volume passages stay responsive.
        let gate = 0.03f32;
        let norm = ((raw - gate) / (1.0 - gate)).clamp(0.0, 1.0);
        // Snappy attack for beats, gentler damping for quiet passages so low
        // audio doesn't jitter on every meter tick.
        let low_level = norm < 0.28 && smoothed[b] < 0.28;
        let (attack, decay) = if low_level {
            (0.34, 0.10)
        } else {
            (0.65, 0.24)
        };
        if norm > smoothed[b] {
            smoothed[b] += (norm - smoothed[b]) * attack;
        } else {
            smoothed[b] += (norm - smoothed[b]) * decay;
        }
    }
}

/// Zero-fills `n_frames` of ring time.
///
/// A silent (or undecodable) packet still occupies `n_frames` of real time, so
/// the ring position must advance by the full packet length — the previous
/// `n_frames.min(FFT_SIZE)` write drifted it out of sync with playback. A full
/// revolution of zeros is identical to clearing the whole ring, so only the
/// remainder `n_frames % FFT_SIZE` needs writing one-by-one.
fn write_silence(ring: &mut [f32; FFT_SIZE], pos: &mut usize, n_frames: usize) {
    if n_frames >= FFT_SIZE {
        *ring = [0.0; FFT_SIZE];
    }
    for _ in 0..n_frames % FFT_SIZE {
        ring[*pos] = 0.0;
        *pos = (*pos + 1) % FFT_SIZE;
    }
}

/// The sample layout of the loopback mix format we can actually decode.
#[cfg(target_os = "windows")]
#[derive(Clone, Copy, Debug)]
enum SampleFormat {
    /// 16-bit integer PCM.
    Pcm16,
    /// 32-bit IEEE float.
    Float32,
    /// Anything else (e.g. 32-bit *integer* PCM or 24-bit): fed as silence so
    /// the meter decays to zero instead of freezing or reading garbage.
    Undecodable,
}

#[cfg(target_os = "windows")]
use windows::Win32::Media::Audio::{
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, IAudioCaptureClient, IAudioClient,
    IMMDeviceEnumerator, MMDeviceEnumerator, WAVEFORMATEX, WAVEFORMATEXTENSIBLE, eConsole, eRender,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize,
};

/// Classifies a WASAPI mix format. `wBitsPerSample` alone is ambiguous — 32-bit
/// *integer* PCM is a legal mix format and would be reinterpreted as f32
/// garbage — so the `wFormatTag` decides (plus the SubFormat GUID for
/// WAVE_FORMAT_EXTENSIBLE).
#[cfg(target_os = "windows")]
fn decode_sample_format(pwfx: *const WAVEFORMATEX) -> SampleFormat {
    // mmreg.h tags; the windows crate only exports WAVE_FORMAT_PCM (as u32).
    const WAVE_FORMAT_PCM: u16 = 0x0001;
    const WAVE_FORMAT_IEEE_FLOAT: u16 = 0x0003;
    const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;
    // ksmedia.h KSDATAFORMAT_SUBTYPE_* GUIDs.
    const SUBTYPE_PCM: windows_core::GUID = windows_core::GUID::from_values(
        0x00000001,
        0x0000,
        0x0010,
        [0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71],
    );
    const SUBTYPE_IEEE_FLOAT: windows_core::GUID = windows_core::GUID::from_values(
        0x00000003,
        0x0000,
        0x0010,
        [0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71],
    );

    let (tag, bits) = unsafe { ((*pwfx).wFormatTag, (*pwfx).wBitsPerSample) };
    match tag {
        WAVE_FORMAT_PCM if bits == 16 => SampleFormat::Pcm16,
        WAVE_FORMAT_IEEE_FLOAT if bits == 32 => SampleFormat::Float32,
        WAVE_FORMAT_EXTENSIBLE => {
            // The real format hides in the SubFormat GUID that follows the
            // WAVEFORMATEX header inside a WAVEFORMATEXTENSIBLE.
            let ext: WAVEFORMATEXTENSIBLE = unsafe { *(pwfx as *const WAVEFORMATEXTENSIBLE) };
            // Copy the GUID out by value: the struct is packed, so a
            // reference to the field would be unaligned.
            let sub_format = ext.SubFormat;
            if sub_format == SUBTYPE_PCM && bits == 16 {
                SampleFormat::Pcm16
            } else if sub_format == SUBTYPE_IEEE_FLOAT && bits == 32 {
                SampleFormat::Float32
            } else {
                SampleFormat::Undecodable
            }
        }
        _ => SampleFormat::Undecodable,
    }
}

#[cfg(target_os = "windows")]
fn run_wasapi_loopback(worker: Arc<WorkerFlags>, proxy: EventLoopProxy<UserEvent>) {
    // WASAPI capture runs entirely inside `capture_session`, so every COM
    // interface wrapper (enumerator, device, clients) is `Release()`d when it
    // returns — strictly before `CoUninitialize()` tears down the apartment.
    // A failed setup must not latch the meter dead: mark the worker as gone so
    // the next `set_active(true)` retries, and surface one silence event so
    // the UI decays to zero instead of freezing on the last waveform.
    let started = capture_session(&worker, &proxy);
    worker.alive.store(false, Ordering::Relaxed);
    if !started {
        let _ = proxy.send_event(UserEvent::AudioBands([0.0; BAND_COUNT]));
    }
}

/// Runs one WASAPI loopback session; returns `true` iff capture started and ran
/// until stopped. Every COM wrapper lives inside the `'com` block so all
/// `Release()` calls happen before `CoUninitialize()` at the bottom.
#[cfg(target_os = "windows")]
fn capture_session(worker: &Arc<WorkerFlags>, proxy: &EventLoopProxy<UserEvent>) -> bool {
    use std::time::{Duration, Instant};

    unsafe {
        // Only uninitialize what we initialized: check the HRESULT and bail
        // without touching COM if it failed.
        let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        if hr.is_err() {
            return false;
        }

        let started = 'com: {
            let Ok(enumerator): windows_core::Result<IMMDeviceEnumerator> =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
            else {
                break 'com false;
            };

            let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole) else {
                break 'com false;
            };

            let Ok(audio_client) = device.Activate::<IAudioClient>(CLSCTX_ALL, None) else {
                break 'com false;
            };

            let Ok(pwfx) = audio_client.GetMixFormat() else {
                break 'com false;
            };
            let fmt: WAVEFORMATEX = *pwfx;
            let sample_rate = (fmt.nSamplesPerSec.max(8000)) as f32;
            let channels = (fmt.nChannels.max(1)) as usize;
            let sample_format = decode_sample_format(pwfx);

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
                break 'com false;
            }
            CoTaskMemFree(Some(pwfx as *const _));

            let Ok(capture_client) = audio_client.GetService::<IAudioCaptureClient>() else {
                break 'com false;
            };

            if audio_client.Start().is_err() {
                break 'com false;
            }

            let mut ring = [0.0f32; FFT_SIZE];
            let mut ring_pos = 0usize;
            let mut smoothed = [0.0f32; BAND_COUNT];
            let mut last_sent = [-1.0f32; BAND_COUNT];
            let mut last_send = Instant::now();

            while !worker.stop.load(Ordering::Relaxed) {
                let mut packet_len = capture_client.GetNextPacketSize().unwrap_or(0);
                while packet_len > 0 && !worker.stop.load(Ordering::Relaxed) {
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
                            match sample_format {
                                SampleFormat::Float32 => {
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
                                }
                                SampleFormat::Pcm16 => {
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
                                // Undecodable format: feed silence so the bands
                                // decay to zero instead of freezing on stale values.
                                SampleFormat::Undecodable => {
                                    write_silence(&mut ring, &mut ring_pos, n_frames);
                                }
                            }
                        } else {
                            write_silence(&mut ring, &mut ring_pos, n_frames);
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
            true
        };

        CoUninitialize();
        started
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sine placed exactly on an FFT bin must light up its own band.
    #[test]
    fn sine_tone_dominates_its_band() {
        // 48 kHz / 512 samples → 93.75 Hz per bin. 937.5 Hz is exactly bin 10
        // (ten whole cycles inside the window) and lands solely in band 3
        // (620–1500 Hz → bins 6..=16); every other band sees only leakage.
        let sample_rate = 48_000.0f32;
        let freq = 937.5f32;
        let mut samples = [0.0f32; FFT_SIZE];
        for (i, s) in samples.iter_mut().enumerate() {
            *s = (2.0 * std::f32::consts::PI * freq * (i as f32) / sample_rate).sin() * 0.9;
        }

        let mut smoothed = [0.0f32; BAND_COUNT];
        compute_bands(&samples, sample_rate, &mut smoothed);

        let (dominant, peak) = smoothed
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.partial_cmp(b.1).unwrap())
            .unwrap();
        assert_eq!(dominant, 3, "expected band 3 to dominate, got {smoothed:?}");
        assert!(*peak > 0.3, "band 3 should be clearly lit: {smoothed:?}");
        for (band, value) in smoothed.iter().enumerate() {
            if band != 3 {
                assert!(
                    *value < smoothed[3] * 0.5,
                    "neighbor band {band} too strong: {smoothed:?}"
                );
            }
        }
    }

    /// Quiet levels decay gently instead of snapping tick-to-tick, which keeps
    /// the waveform calm in low-volume passages.
    #[test]
    fn low_level_smoothing_damps_jitter() {
        let samples = [0.0f32; FFT_SIZE];
        let mut smoothed = [0.2f32; BAND_COUNT];
        compute_bands(&samples, 48_000.0, &mut smoothed);
        for (band, value) in smoothed.iter().enumerate() {
            assert!(
                (*value - 0.18).abs() < 1e-4,
                "band {band} should decay slowly at low level: {smoothed:?}"
            );
        }
    }

    /// Silent / undecodable packets must keep the ring in sync with real time
    /// and drive the window to zero.
    #[test]
    fn silence_write_advances_ring_in_lockstep() {
        // More than a full revolution: position advances by the remainder and
        // the whole ring is zeroed.
        let mut ring = [0.5f32; FFT_SIZE];
        let mut pos = 100usize;
        write_silence(&mut ring, &mut pos, FFT_SIZE * 2 + 5);
        assert_eq!(pos, 105);
        assert!(ring.iter().all(|&v| v == 0.0));

        // A short silent packet only clears the newest slots.
        let mut ring = [0.5f32; FFT_SIZE];
        let mut pos = 10usize;
        write_silence(&mut ring, &mut pos, 7);
        assert_eq!(pos, 17);
        assert_eq!(ring[16], 0.0);
        assert_eq!(ring[17], 0.5);
    }
}
