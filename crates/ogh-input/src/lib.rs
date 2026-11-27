//! Input side of Open G HUB: macro playback and foreground-process watching.
//!
//! * [`InputSynth`] emits synthetic keyboard / mouse / media events:
//!   `SendInputSynth` (Windows, `SendInput`), `UinputSynth` (Linux,
//!   `/dev/uinput`), `CgEventSynth` (macOS, `CGEventPost`);
//!   [`RecordingSynth`] records events for tests and [`NullSynth`] drops
//!   them (fallback when the OS refuses injection).
//! * [`MacroPlayer`] executes `ogh-model` macros (keystrokes, mouse buttons,
//!   wheel, media keys and recorded sequences with delays, repeat / toggle
//!   modes and `interruptible` blocks) on an [`InputSynth`].
//! * [`watch_foreground`] reports foreground-application changes, which
//!   drive automatic profile switching, with OS notifications where they
//!   exist (Windows WinEvent hook, X11 property events) and 1 s polling of a
//!   [`ForegroundWatcher`] otherwise (macOS).
//! * [`keymap`] maps USB HID usages (keyboard page 0x07, consumer page 0x0C)
//!   to Windows virtual-key / set-1 scan codes, Linux evdev codes and macOS
//!   virtual key codes. The table was written from
//!   the public *USB HID Usage Tables* and Microsoft's public *Keyboard Scan
//!   Code Specification*.
//!
//! * [`tray`] (feature `tray`) shows the agent's notification-area icon
//!   (Win32 `Shell_NotifyIconW`, Linux StatusNotifierItem, macOS
//!   `NSStatusItem`).
//!
//! Everything here is synchronous and runtime agnostic (std threads), so the
//! agent can drive it from tokio without this crate depending on it.

#![warn(missing_docs)]

mod error;
pub mod foreground;
pub mod idle;
pub mod input_state;
pub mod keymap;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
pub mod player;
/// Screen pixels on X11 (the agent's screen sampler, F-LGT-09).
#[cfg(target_os = "linux")]
pub mod screen;
#[cfg(all(target_os = "linux", feature = "tray"))]
mod gnome;
#[cfg(all(target_os = "linux", feature = "tray"))]
mod kwin;
pub mod session;
#[cfg(target_os = "linux")]
mod wm_ipc;
pub mod synth;
#[cfg(feature = "tray")]
pub mod tray;
#[cfg(windows)]
mod windows;

pub use error::InputError;
pub use foreground::{
    platform_watcher, watch_foreground, ForegroundCallback, ForegroundMonitor, ForegroundPoller,
    ForegroundProcess, ForegroundWatcher, ManualForegroundWatcher, NoopForegroundWatcher,
    DEFAULT_POLL_INTERVAL, FALLBACK_POLL_INTERVAL,
};
pub use keymap::{ConsumerKey, WinKey};
#[cfg(target_os = "linux")]
pub use linux::UinputSynth;
#[cfg(target_os = "macos")]
pub use macos::{CgEventSynth, MacForegroundWatcher};
pub use player::{EffectApplier, Launcher, MacroPlayer, PlaybackTiming, DEFAULT_DELAY_MS};
pub use synth::{
    platform_synth, InputEvent, InputSynth, MouseButton, NullSynth, RecordedEvent, RecordingSynth,
    WheelAxis,
};
#[cfg(windows)]
pub use windows::{SendInputSynth, WindowsForegroundWatcher};

/// Result alias of this crate.
pub type Result<T, E = InputError> = std::result::Result<T, E>;
