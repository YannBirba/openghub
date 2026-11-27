//! System sound on Linux (F-LGT-10): PulseAudio's `parec` recording the
//! default output's monitor (`@DEFAULT_MONITOR@`, also served by
//! PipeWire's PulseAudio server), mono 32-bit float at 48 kHz on a pipe.
//!
//! HYPOTHESIS: G HUB's visualizer exists only on Windows; Open G HUB adds
//! no audio library, it relies on the same PulseAudio tools as its audio
//! actions (`crate::audio`). Without `parec` the effect is refused (its
//! zones keep the background colour).

use std::io::Read;
use std::process::{Child, ChildStdout, Command, Stdio};

/// Sample rate asked of `parec`.
const RATE: u32 = 48_000;

pub(super) struct Parec {
    child: Child,
    out: ChildStdout,
    bytes: [u8; 4096],
    /// Bytes of an incomplete sample kept from the last read.
    pending: usize,
}

impl Parec {
    pub(super) fn open() -> Result<Self, String> {
        let mut child = Command::new("parec")
            .args([
                "--raw",
                "--format=float32le",
                "--channels=1",
                "--latency-msec=20",
                "--device=@DEFAULT_MONITOR@",
            ])
            .arg(format!("--rate={RATE}"))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| {
                format!("`parec` (PulseAudio / PipeWire) is needed to hear the system sound: {e}")
            })?;
        let out = child.stdout.take().ok_or("parec: no output")?;
        Ok(Self { child, out, bytes: [0; 4096], pending: 0 })
    }
}

impl super::AudioSource for Parec {
    fn sample_rate(&self) -> u32 {
        RATE
    }

    fn read(&mut self, out: &mut [f32]) -> Result<usize, String> {
        let room = (out.len() * 4).min(self.bytes.len());
        if room <= self.pending {
            return Ok(0);
        }
        let n = self.out.read(&mut self.bytes[self.pending..room]).map_err(|e| format!("parec: {e}"))?;
        if n == 0 {
            return Err("parec stopped".into());
        }
        let total = self.pending + n;
        let samples = total / 4;
        for (o, b) in out.iter_mut().zip(self.bytes[..samples * 4].as_chunks::<4>().0) {
            *o = f32::from_le_bytes(*b);
        }
        self.pending = total - samples * 4;
        self.bytes.copy_within(samples * 4..total, 0);
        Ok(samples)
    }
}

impl Drop for Parec {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
