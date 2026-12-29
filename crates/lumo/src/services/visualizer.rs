//! Lazy WASAPI loopback audio visualizer.
//!
//! Runs only while `settings.music_visualizer` is on, media is playing, an
//! equalizer surface is visible, and the PC isn't locked / display off / on
//! battery saver / fullscreen-hidden / aside. Dropping [`Visualizer`] wakes
//! the worker immediately, stops `IAudioClient`, releases all COM objects,
//! and joins the thread — zero CPU or handles at rest.

use crate::events::{AppEvent, EventSink};
use lumo_core::spectrum::{SpectrumAnalyzer, BANDS};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::core::{GUID, Result};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_E_DEVICE_INVALIDATED, AUDCLNT_SHAREMODE_SHARED,
    AUDCLNT_STREAMFLAGS_LOOPBACK, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator,
    MMDeviceEnumerator, WAVEFORMATEX, WAVEFORMATEXTENSIBLE, eConsole, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize,
};

const WAVE_FORMAT_PCM_TAG: u16 = 0x0001;
const WAVE_FORMAT_IEEE_FLOAT_TAG: u16 = 0x0003;
const WAVE_FORMAT_EXTENSIBLE_TAG: u16 = 0xFFFE;
const SUBTYPE_IEEE_FLOAT: GUID = GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);
const SUBTYPE_PCM: GUID = GUID::from_u128(0x00000001_0000_0010_8000_00aa00389b71);

/// 40 ms shared-mode loopback buffer in 100-ns units.
const BUFFER_DURATION_100NS: i64 = 400_000;
/// Threshold below which spectrum updates are suppressed to avoid idle wakes.
const SEND_EPS: f32 = 0.008;

pub struct Visualizer {
    stop: Arc<(Mutex<bool>, Condvar)>,
    thread: Option<JoinHandle<()>>,
}

impl Visualizer {
    pub fn start(sink: EventSink) -> Result<Self> {
        let stop = Arc::new((Mutex::new(false), Condvar::new()));
        let stop_bg = Arc::clone(&stop);
        let thread = std::thread::Builder::new()
            .name("lumo-visualizer".into())
            .spawn(move || worker(sink, stop_bg))
            .map_err(|e| windows::core::Error::new(E_FAIL, format!("visualizer thread: {e}")))?;
        Ok(Self { stop, thread: Some(thread) })
    }
}

impl Drop for Visualizer {
    fn drop(&mut self) {
        {
            let mut flag = self.stop.0.lock().unwrap_or_else(|e| e.into_inner());
            *flag = true;
            self.stop.1.notify_all();
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct ComGuard(bool);

impl ComGuard {
    fn enter_mta() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Self(hr.is_ok())
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

#[derive(Clone, Copy)]
enum SampleFormat {
    Float32,
    Pcm16,
    Pcm24,
    Pcm32,
}

struct StreamFormat {
    sample_rate: u32,
    channels: usize,
    bytes_per_frame: usize,
    sample: SampleFormat,
}

struct Loopback {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    fmt: StreamFormat,
}

impl Drop for Loopback {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
        }
    }
}

fn parse_format(ptr: *const WAVEFORMATEX) -> Option<StreamFormat> {
    let wf = unsafe { ptr.as_ref()? };
    let channels = wf.nChannels as usize;
    let sample_rate = wf.nSamplesPerSec;
    let bits = wf.wBitsPerSample;
    let tag = wf.wFormatTag;
    if channels == 0 || sample_rate == 0 {
        return None;
    }
    let sample = if tag == WAVE_FORMAT_IEEE_FLOAT_TAG && bits == 32 {
        SampleFormat::Float32
    } else if tag == WAVE_FORMAT_PCM_TAG {
        match bits {
            16 => SampleFormat::Pcm16,
            24 => SampleFormat::Pcm24,
            32 => SampleFormat::Pcm32,
            _ => return None,
        }
    } else if tag == WAVE_FORMAT_EXTENSIBLE_TAG {
        let ext = unsafe { &*(ptr as *const WAVEFORMATEXTENSIBLE) };
        let sub = unsafe { std::ptr::addr_of!(ext.SubFormat).read_unaligned() };
        if sub == SUBTYPE_IEEE_FLOAT && bits == 32 {
            SampleFormat::Float32
        } else if sub == SUBTYPE_PCM {
            match bits {
                16 => SampleFormat::Pcm16,
                24 => SampleFormat::Pcm24,
                32 => SampleFormat::Pcm32,
                _ => return None,
            }
        } else {
            return None;
        }
    } else {
        return None;
    };
    let bytes_per_sample = (bits as usize) / 8;
    let bytes_per_frame = wf.nBlockAlign as usize;
    if bytes_per_frame < channels * bytes_per_sample {
        return None;
    }
    Some(StreamFormat {
        sample_rate,
        channels,
        bytes_per_frame,
        sample,
    })
}

fn open_loopback(enumerator: &IMMDeviceEnumerator) -> Result<Loopback> {
    let device = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole)? };
    let client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None)? };
    let mix_ptr = unsafe { client.GetMixFormat()? };
    let fmt = parse_format(mix_ptr);
    let init_res = fmt.ok_or_else(|| windows::core::Error::new(E_FAIL, "unsupported audio mix format")).and_then(|fmt| {
        unsafe {
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK,
                BUFFER_DURATION_100NS,
                0,
                mix_ptr,
                None,
            )?;
        }
        Ok(fmt)
    });
    unsafe { CoTaskMemFree(Some(mix_ptr as *const _)) };
    let fmt = init_res?;
    let capture: IAudioCaptureClient = unsafe { client.GetService()? };
    unsafe { client.Start()? };
    Ok(Loopback { client, capture, fmt })
}

fn decode_mono(raw: &[u8], frames: usize, fmt: &StreamFormat, out: &mut Vec<f32>) {
    out.clear();
    out.reserve(frames);
    let inv_ch = 1.0 / fmt.channels as f32;
    for f in 0..frames {
        let base = f * fmt.bytes_per_frame;
        if base + fmt.bytes_per_frame > raw.len() {
            break;
        }
        let mut sum = 0.0f32;
        match fmt.sample {
            SampleFormat::Float32 => {
                for ch in 0..fmt.channels {
                    let o = base + ch * 4;
                    sum += f32::from_le_bytes([raw[o], raw[o + 1], raw[o + 2], raw[o + 3]]);
                }
            }
            SampleFormat::Pcm16 => {
                for ch in 0..fmt.channels {
                    let o = base + ch * 2;
                    sum += i16::from_le_bytes([raw[o], raw[o + 1]]) as f32 / 32_768.0;
                }
            }
            SampleFormat::Pcm24 => {
                for ch in 0..fmt.channels {
                    let o = base + ch * 3;
                    let v = ((raw[o] as i32) | ((raw[o + 1] as i32) << 8) | ((raw[o + 2] as i32) << 16)) << 8 >> 8;
                    sum += v as f32 / 8_388_608.0;
                }
            }
            SampleFormat::Pcm32 => {
                for ch in 0..fmt.channels {
                    let o = base + ch * 4;
                    sum += i32::from_le_bytes([raw[o], raw[o + 1], raw[o + 2], raw[o + 3]]) as f32 / 2_147_483_648.0;
                }
            }
        }
        out.push(sum * inv_ch);
    }
}

fn wait_stop(stop: &(Mutex<bool>, Condvar), dur: Duration) -> bool {
    let guard = stop.0.lock().unwrap_or_else(|e| e.into_inner());
    if *guard {
        return true;
    }
    let (guard, _) = stop.1.wait_timeout(guard, dur).unwrap_or_else(|e| e.into_inner());
    *guard
}

fn worker(sink: EventSink, stop: Arc<(Mutex<bool>, Condvar)>) {
    let com = ComGuard::enter_mta();
    if !com.0 {
        return;
    }
    let enumerator: IMMDeviceEnumerator = match unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) } {
        Ok(e) => e,
        Err(e) => {
            crate::pwarn!("visualizer: MMDeviceEnumerator unavailable ({e})");
            return;
        }
    };

    let mut loopback: Option<Loopback> = None;
    let mut analyzer = SpectrumAnalyzer::new(48_000);
    let mut mono: Vec<f32> = Vec::with_capacity(2048);
    let mut last_sent: Option<[f32; BANDS]> = None;
    let mut last_tick = Instant::now();

    loop {
        if loopback.is_none() {
            match open_loopback(&enumerator) {
                Ok(lb) => {
                    analyzer = SpectrumAnalyzer::new(lb.fmt.sample_rate);
                    loopback = Some(lb);
                }
                Err(_) => {
                    // Retry gently when no render endpoint is available.
                    if wait_stop(&stop, Duration::from_millis(250)) {
                        break;
                    }
                    continue;
                }
            }
        }

        // 16 ms (~60 Hz) matches the equalizer's ambient frame cadence; stops
        // immediately when playback pauses, the island hides, or disabled.
        if wait_stop(&stop, Duration::from_millis(16)) {
            break;
        }

        let now = Instant::now();
        let dt = now.duration_since(last_tick).as_secs_f32().clamp(0.004, 0.25);
        last_tick = now;

        let mut got_audio = false;
        let mut invalidated = false;

        if let Some(lb) = loopback.as_ref() {
            loop {
                let packet_frames = match unsafe { lb.capture.GetNextPacketSize() } {
                    Ok(n) => n,
                    Err(e) if e.code() == AUDCLNT_E_DEVICE_INVALIDATED => {
                        invalidated = true;
                        break;
                    }
                    Err(_) => break,
                };
                if packet_frames == 0 {
                    break;
                }
                let mut data_ptr = std::ptr::null_mut();
                let mut num_frames = 0u32;
                let mut flags = 0u32;
                let res = unsafe { lb.capture.GetBuffer(&mut data_ptr, &mut num_frames, &mut flags, None, None) };
                if let Err(e) = res {
                    if e.code() == AUDCLNT_E_DEVICE_INVALIDATED {
                        invalidated = true;
                    }
                    break;
                }
                let frames = num_frames as usize;
                if frames > 0 {
                    if (flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32) != 0 || data_ptr.is_null() {
                        mono.clear();
                        mono.resize(frames, 0.0);
                        analyzer.push_mono(&mono);
                    } else {
                        let byte_len = frames * lb.fmt.bytes_per_frame;
                        let slice = unsafe { std::slice::from_raw_parts(data_ptr, byte_len) };
                        decode_mono(slice, frames, &lb.fmt, &mut mono);
                        analyzer.push_mono(&mono);
                        got_audio = true;
                    }
                }
                let _ = unsafe { lb.capture.ReleaseBuffer(num_frames) };
            }
        }

        if invalidated {
            loopback = None;
            continue;
        }

        let bands = if got_audio {
            analyzer.compute(dt)
        } else {
            analyzer.decay_silence(dt)
        };

        let should_send = match last_sent {
            None => true,
            Some(prev) => bands.iter().zip(prev.iter()).any(|(a, b)| (a - b).abs() >= SEND_EPS),
        };
        if should_send {
            last_sent = Some(bands);
            sink.send(AppEvent::Spectrum(bands));
        }
    }
    // `loopback` drops first (stops IAudioClient), then `enumerator`, then `com`.
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::SendHwnd;
    use std::sync::mpsc;
    use windows::Win32::Foundation::HWND;

    #[test]
    #[ignore = "requires a Windows audio device"]
    fn wasapi_loopback_starts_and_stops_cleanly() {
        let (tx, _rx) = mpsc::channel();
        let sink = EventSink::new(tx, SendHwnd::new(HWND::default()));
        let vis = Visualizer::start(sink).unwrap();
        std::thread::sleep(Duration::from_millis(80));
        drop(vis);
    }
}
