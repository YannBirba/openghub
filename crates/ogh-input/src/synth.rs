//! Synthetic input events and their emitters.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::keymap::ConsumerKey;
use crate::Result;

/// Mouse button, numbered like G HUB's `MOUSE` macros (`hidUsage` 1–5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MouseButton {
    /// Button 1, primary click.
    Left,
    /// Button 2, secondary click.
    Right,
    /// Button 3, middle click.
    Middle,
    /// Button 4, back (`XBUTTON1`).
    Back,
    /// Button 5, forward (`XBUTTON2`).
    Forward,
}

impl MouseButton {
    /// From the G HUB button number (1 = primary).
    pub fn from_number(n: u32) -> Option<Self> {
        Some(match n {
            1 => Self::Left,
            2 => Self::Right,
            3 => Self::Middle,
            4 => Self::Back,
            5 => Self::Forward,
            _ => return None,
        })
    }

    /// G HUB button number.
    pub fn number(self) -> u32 {
        match self {
            Self::Left => 1,
            Self::Right => 2,
            Self::Middle => 3,
            Self::Back => 4,
            Self::Forward => 5,
        }
    }
}

/// Wheel axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WheelAxis {
    /// Vertical wheel (positive = away from the user / up).
    Vertical,
    /// Horizontal wheel / tilt (positive = right).
    Horizontal,
}

/// One synthetic input event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InputEvent {
    /// Keyboard key (USB HID usage, keyboard page 0x07).
    Key {
        /// HID usage.
        usage: u16,
        /// Pressed (`true`) or released.
        down: bool,
    },
    /// Media / consumer-control key.
    Consumer {
        /// Key.
        key: ConsumerKey,
        /// Pressed (`true`) or released.
        down: bool,
    },
    /// Mouse button.
    MouseButton {
        /// Button.
        button: MouseButton,
        /// Pressed (`true`) or released.
        down: bool,
    },
    /// Wheel notches.
    Wheel {
        /// Axis.
        axis: WheelAxis,
        /// Signed number of notches.
        clicks: i32,
    },
    /// A character typed whatever the keyboard layout (macro text steps).
    Char {
        /// Character.
        ch: char,
        /// Pressed (`true`) or released.
        down: bool,
    },
    /// Relative pointer motion in mickeys (Lua `MoveMouseRelative`).
    MouseMove {
        /// Right is positive.
        dx: i32,
        /// Down is positive.
        dy: i32,
    },
    /// Absolute pointer position (Lua `MoveMouseTo` / `MoveMouseToVirtual`),
    /// 0–65535 on each axis.
    MouseMoveTo {
        /// 0 = left edge, 65535 = right edge.
        x: u16,
        /// 0 = top edge, 65535 = bottom edge.
        y: u16,
        /// Over the whole desktop (all screens) instead of the primary one.
        all_screens: bool,
    },
}

impl InputEvent {
    /// Key-down / key-up event.
    pub fn key(usage: u16, down: bool) -> Self {
        Self::Key { usage, down }
    }

    /// Mouse button event.
    pub fn button(button: MouseButton, down: bool) -> Self {
        Self::MouseButton { button, down }
    }

    /// The matching release event for a press (`None` for releases and
    /// wheel events).
    pub fn release_of(&self) -> Option<Self> {
        match *self {
            Self::Key { usage, down: true } => Some(Self::Key { usage, down: false }),
            Self::Consumer { key, down: true } => Some(Self::Consumer { key, down: false }),
            Self::Char { ch, down: true } => Some(Self::Char { ch, down: false }),
            Self::MouseButton { button, down: true } => Some(Self::MouseButton {
                button,
                down: false,
            }),
            _ => None,
        }
    }
}

/// Something able to inject input events into the operating system.
pub trait InputSynth: Send {
    /// Emits one event.
    fn send(&mut self, event: InputEvent) -> Result<()>;
}

impl<T: InputSynth + ?Sized> InputSynth for Box<T> {
    fn send(&mut self, event: InputEvent) -> Result<()> {
        (**self).send(event)
    }
}

/// Drops every event (platforms without an injector yet).
#[derive(Debug, Clone, Copy, Default)]
pub struct NullSynth;

impl InputSynth for NullSynth {
    fn send(&mut self, event: InputEvent) -> Result<()> {
        tracing::trace!(?event, "input synthesis not available: event dropped");
        Ok(())
    }
}

/// An event captured by [`RecordingSynth`], with its emission time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordedEvent {
    /// Event.
    pub event: InputEvent,
    /// When it was sent.
    pub at: Instant,
}

/// Records events instead of injecting them (tests, dry runs).
///
/// Clones share the same log, so keep one clone to inspect what a
/// [`crate::MacroPlayer`] emitted.
#[derive(Debug, Clone, Default)]
pub struct RecordingSynth {
    log: Arc<Mutex<Vec<RecordedEvent>>>,
}

impl RecordingSynth {
    /// Empty recorder.
    pub fn new() -> Self {
        Self::default()
    }

    /// Recorded events with timestamps.
    pub fn recorded(&self) -> Vec<RecordedEvent> {
        self.log.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Recorded events without timestamps.
    pub fn events(&self) -> Vec<InputEvent> {
        self.recorded().into_iter().map(|r| r.event).collect()
    }

    /// Forgets everything recorded so far.
    pub fn clear(&self) {
        self.log.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
}

impl InputSynth for RecordingSynth {
    fn send(&mut self, event: InputEvent) -> Result<()> {
        self.log
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(RecordedEvent {
                event,
                at: Instant::now(),
            });
        Ok(())
    }
}

/// The injector of the current platform: `SendInput` on Windows,
/// `CGEventPost` on macOS, uinput on Linux — or [`NullSynth`] when the OS
/// refuses (no `/dev/uinput` access, unsupported OS).
pub fn platform_synth() -> Box<dyn InputSynth> {
    #[cfg(windows)]
    {
        Box::new(crate::windows::SendInputSynth::new())
    }
    #[cfg(target_os = "macos")]
    {
        Box::new(crate::macos::CgEventSynth::new())
    }
    #[cfg(target_os = "linux")]
    {
        match crate::linux::UinputSynth::open() {
            Ok(s) => Box::new(s),
            Err(e) => {
                tracing::warn!("uinput unavailable ({e}): macros will not produce input");
                Box::new(NullSynth)
            }
        }
    }
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    {
        Box::new(NullSynth)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_round_trip() {
        for n in 1..=5 {
            assert_eq!(
                MouseButton::from_number(n).map(MouseButton::number),
                Some(n)
            );
        }
        assert_eq!(MouseButton::from_number(0), None);
        assert_eq!(MouseButton::from_number(6), None);
    }

    #[test]
    fn release_of_press() {
        assert_eq!(
            InputEvent::key(4, true).release_of(),
            Some(InputEvent::key(4, false))
        );
        assert_eq!(InputEvent::key(4, false).release_of(), None);
        let w = InputEvent::Wheel {
            axis: WheelAxis::Vertical,
            clicks: 1,
        };
        assert_eq!(w.release_of(), None);
    }

    #[test]
    fn recorder_shares_log() {
        let rec = RecordingSynth::new();
        let mut a = rec.clone();
        a.send(InputEvent::key(4, true)).unwrap();
        NullSynth.send(InputEvent::key(4, true)).unwrap();
        assert_eq!(rec.events(), vec![InputEvent::key(4, true)]);
        rec.clear();
        assert!(rec.recorded().is_empty());
    }
}
