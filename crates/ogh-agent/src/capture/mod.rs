//! Live inputs of the lighting effects: the screen (F-LGT-09, screen
//! sampler) and the system sound (F-LGT-10, audio visualizer).
//!
//! Capture runs on its own thread, only while an effect needs it (see
//! [`hub`]): the first device playing a screen sampler starts the screen
//! thread, the last one to stop ends it; the same for the sound. Sources
//! are traits so tests and previews can feed simulated pictures and sound
//! ([`CaptureSources`]).
//!
//! Platforms:
//! * screen: Windows DXGI Desktop Duplication of the primary output
//!   (`dxgi.rs`); Linux X11 through MIT-SHM (`ogh_input::screen`);
//!   HYPOTHESIS: a Wayland session cannot be read without the desktop
//!   portal, which Open G HUB does not use: refused;
//! * sound: Windows WASAPI loopback of the default output (`wasapi.rs`);
//!   Linux PulseAudio's `parec` on the default monitor (`parec.rs`, the
//!   same tools as `crate::audio`), refused when it is missing.

use std::fmt;
use std::sync::Arc;

pub mod audio;
pub(crate) mod hub;
pub mod screen;

#[cfg(windows)]
mod dxgi;
#[cfg(target_os = "linux")]
mod parec;
#[cfg(windows)]
mod wasapi;

/// A horizontal run of screen pixels: row `y`, columns `x0..x1`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Run {
    /// Row.
    pub y: u32,
    /// First column.
    pub x0: u32,
    /// Column after the last one.
    pub x1: u32,
}

/// A picture of the screen, read in runs of pixels. A source is opened
/// and used on its capture thread (never sent between threads).
pub trait ScreenSource {
    /// Screen size, pixels.
    fn size(&self) -> (u32, u32);
    /// Reads `runs` of the current picture: `each(i, pixels)` receives run
    /// `i` as 4 bytes per pixel, blue, green, red, unused. `Ok(false)`:
    /// the picture has not changed since the last call (nothing read).
    /// An error ends the capture.
    fn read(&mut self, runs: &[Run], each: &mut dyn FnMut(usize, &[u8])) -> Result<bool, String>;
}

/// The system sound, mixed to one channel, opened and used on its
/// capture thread.
pub trait AudioSource {
    /// Samples per second.
    fn sample_rate(&self) -> u32;
    /// Writes the samples available (−1..1) to `out`, waiting a little
    /// (tens of milliseconds) when there are none; returns how many. An
    /// error ends the capture.
    fn read(&mut self, out: &mut [f32]) -> Result<usize, String>;
}

/// Opens a screen source.
pub type ScreenFactory = Arc<dyn Fn() -> Result<Box<dyn ScreenSource>, String> + Send + Sync>;
/// Opens a sound source.
pub type AudioFactory = Arc<dyn Fn() -> Result<Box<dyn AudioSource>, String> + Send + Sync>;

/// Where the live inputs come from: `None` is the platform's capture.
#[derive(Clone, Default)]
pub struct CaptureSources {
    /// Screen.
    pub screen: Option<ScreenFactory>,
    /// Sound.
    pub audio: Option<AudioFactory>,
}

impl fmt::Debug for CaptureSources {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = |custom: bool| if custom { "custom" } else { "platform" };
        f.debug_struct("CaptureSources")
            .field("screen", &kind(self.screen.is_some()))
            .field("audio", &kind(self.audio.is_some()))
            .finish()
    }
}

impl CaptureSources {
    pub(crate) fn open_screen(&self) -> Result<Box<dyn ScreenSource>, String> {
        match &self.screen {
            Some(open) => open(),
            None => platform_screen(),
        }
    }

    pub(crate) fn open_audio(&self) -> Result<Box<dyn AudioSource>, String> {
        match &self.audio {
            Some(open) => open(),
            None => platform_audio(),
        }
    }
}

/// The platform's screen capture.
pub fn platform_screen() -> Result<Box<dyn ScreenSource>, String> {
    #[cfg(windows)]
    {
        dxgi::Duplication::open().map(|d| Box::new(d) as Box<dyn ScreenSource>)
    }
    #[cfg(target_os = "linux")]
    {
        if std::env::var_os("WAYLAND_DISPLAY").is_some()
            || std::env::var("XDG_SESSION_TYPE").is_ok_and(|t| t.eq_ignore_ascii_case("wayland"))
        {
            return Err("screen capture is not available in a Wayland session \
                        (HYPOTHESIS: only the desktop portal could read it)"
                .into());
        }
        ogh_input::screen::X11Screen::open().map(|s| Box::new(X11(s)) as Box<dyn ScreenSource>)
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        Err("screen capture is not available on this system".into())
    }
}

/// The platform's sound capture.
pub fn platform_audio() -> Result<Box<dyn AudioSource>, String> {
    #[cfg(windows)]
    {
        wasapi::Loopback::open().map(|l| Box::new(l) as Box<dyn AudioSource>)
    }
    #[cfg(target_os = "linux")]
    {
        parec::Parec::open().map(|p| Box::new(p) as Box<dyn AudioSource>)
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        Err("sound capture is not available on this system".into())
    }
}

#[cfg(target_os = "linux")]
struct X11(ogh_input::screen::X11Screen);

#[cfg(target_os = "linux")]
impl ScreenSource for X11 {
    fn size(&self) -> (u32, u32) {
        self.0.size()
    }

    fn read(&mut self, runs: &[Run], each: &mut dyn FnMut(usize, &[u8])) -> Result<bool, String> {
        self.0.read(runs.len(), |i| (runs[i].y, runs[i].x0, runs[i].x1), each).map(|()| true)
    }
}
