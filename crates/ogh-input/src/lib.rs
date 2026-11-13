//! Input side of Open G HUB: macro playback and foreground-process watching.
//!
//! * [`InputSynth`] emits synthetic keyboard / mouse / media events. The
//!   Windows implementation ([`SendInputSynth`], `cfg(windows)`) uses
//!   `SendInput`; [`RecordingSynth`] records events for tests and
//!   [`NullSynth`] drops them (platforms without an injector yet).
//! * [`MacroPlayer`] executes `ogh-model` macros (keystrokes, mouse buttons,
//!   wheel, media keys and recorded sequences with delays, repeat / toggle
//!   modes and `interruptible` blocks) on an [`InputSynth`].
//! * [`ForegroundWatcher`] reports the executable of the foreground window,
//!   which drives automatic profile switching; [`ForegroundPoller`] polls it
//!   (every 500 ms by default) on a background thread and reports changes.
//! * [`keymap`] maps USB HID usages (keyboard page 0x07, consumer page 0x0C)
//!   to Windows virtual-key and set-1 scan codes. The table was written from
//!   the public *USB HID Usage Tables* and Microsoft's public *Keyboard Scan
//!   Code Specification*.
//!
//! Everything here is synchronous and runtime agnostic (std threads), so the
//! agent can drive it from tokio without this crate depending on it.

#![warn(missing_docs)]

mod error;
pub mod foreground;
pub mod keymap;
pub mod player;
pub mod synth;
#[cfg(windows)]
mod windows;

pub use error::InputError;
pub use foreground::{
    platform_watcher, ForegroundPoller, ForegroundProcess, ForegroundWatcher,
    ManualForegroundWatcher, NoopForegroundWatcher, DEFAULT_POLL_INTERVAL,
};
pub use keymap::{ConsumerKey, WinKey};
pub use player::{MacroPlayer, PlaybackTiming, DEFAULT_DELAY_MS};
pub use synth::{
    platform_synth, InputEvent, InputSynth, MouseButton, NullSynth, RecordedEvent, RecordingSynth,
    WheelAxis,
};
#[cfg(windows)]
pub use windows::{SendInputSynth, WindowsForegroundWatcher};

/// Result alias of this crate.
pub type Result<T, E = InputError> = std::result::Result<T, E>;
