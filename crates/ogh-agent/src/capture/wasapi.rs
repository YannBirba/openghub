//! System sound on Windows (F-LGT-10): WASAPI loopback capture of the
//! default output in shared mode, mixed down to one channel. Packets are
//! converted straight into the caller's buffer: nothing is allocated per
//! read.

use std::time::Duration;

use windows::core::GUID;
use windows::Win32::Media::Audio::{
    eConsole, eRender, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator,
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, WAVEFORMATEX,
    WAVEFORMATEXTENSIBLE,
};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED};

/// `WAVE_FORMAT_IEEE_FLOAT`.
const FORMAT_FLOAT: u16 = 3;
/// `WAVE_FORMAT_EXTENSIBLE`.
const FORMAT_EXTENSIBLE: u16 = 0xFFFE;
/// `KSDATAFORMAT_SUBTYPE_IEEE_FLOAT`.
const SUBTYPE_FLOAT: GUID = GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);
/// Shared buffer asked of the engine, 100 ns units (200 ms).
const BUFFER_HNS: i64 = 2_000_000;
/// Wait when no packet is ready.
const IDLE: Duration = Duration::from_millis(10);

#[derive(Clone, Copy)]
enum Sample {
    F32,
    I16,
}

pub(super) struct Loopback {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    channels: usize,
    rate: u32,
    sample: Sample,
}

fn err(what: &str, e: windows::core::Error) -> String {
    format!("WASAPI {what}: {e}")
}

impl Loopback {
    pub(super) fn open() -> Result<Self, String> {
        // SAFETY: COM calls on this (capture) thread; the mix format is
        // read unaligned (packed) and freed with the COM allocator.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(|e| err("devices", e))?;
            let device = devices.GetDefaultAudioEndpoint(eRender, eConsole).map_err(|e| err("default output", e))?;
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None).map_err(|e| err("client", e))?;
            let format = client.GetMixFormat().map_err(|e| err("mix format", e))?;
            let f: WAVEFORMATEX = format.read_unaligned();
            let float = match f.wFormatTag {
                FORMAT_FLOAT => true,
                FORMAT_EXTENSIBLE => {
                    let x: WAVEFORMATEXTENSIBLE = format.cast::<WAVEFORMATEXTENSIBLE>().read_unaligned();
                    let sub = x.SubFormat;
                    sub == SUBTYPE_FLOAT
                }
                _ => false,
            };
            let sample = match (float, f.wBitsPerSample) {
                (true, 32) => Some(Sample::F32),
                (false, 16) => Some(Sample::I16),
                _ => None,
            };
            let (channels, rate, bits) = (usize::from(f.nChannels.max(1)), f.nSamplesPerSec, f.wBitsPerSample);
            let init = client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, BUFFER_HNS, 0, format, None);
            CoTaskMemFree(Some(format.cast()));
            let sample = sample.ok_or_else(|| format!("WASAPI: unsupported mix format ({bits} bits)"))?;
            init.map_err(|e| err("loopback", e))?;
            let capture: IAudioCaptureClient = client.GetService().map_err(|e| err("capture", e))?;
            client.Start().map_err(|e| err("start", e))?;
            Ok(Self { client, capture, channels, rate, sample })
        }
    }
}

impl super::AudioSource for Loopback {
    fn sample_rate(&self) -> u32 {
        self.rate
    }

    fn read(&mut self, out: &mut [f32]) -> Result<usize, String> {
        let mut n = 0;
        // SAFETY: the packet holds `frames × channels` samples of the mix
        // format; it is released before the next one is taken.
        unsafe {
            while n < out.len() {
                if self.capture.GetNextPacketSize().map_err(|e| err("packet", e))? == 0 {
                    break;
                }
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
                self.capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None).map_err(|e| err("buffer", e))?;
                // A packet larger than the room left is cut.
                let take = (frames as usize).min(out.len() - n);
                let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null();
                let ch = self.channels;
                for (i, o) in out[n..n + take].iter_mut().enumerate() {
                    *o = if silent {
                        0.0
                    } else {
                        let mut sum = 0.0;
                        for c in 0..ch {
                            sum += match self.sample {
                                Sample::F32 => data.cast::<f32>().add(i * ch + c).read_unaligned(),
                                Sample::I16 => f32::from(data.cast::<i16>().add(i * ch + c).read_unaligned()) / 32768.0,
                            };
                        }
                        sum / ch as f32
                    };
                }
                n += take;
                self.capture.ReleaseBuffer(frames).map_err(|e| err("release", e))?;
            }
        }
        if n == 0 {
            std::thread::sleep(IDLE);
        }
        Ok(n)
    }
}

impl Drop for Loopback {
    fn drop(&mut self) {
        // SAFETY: stops the stream started in `open`.
        let _ = unsafe { self.client.Stop() };
    }
}
