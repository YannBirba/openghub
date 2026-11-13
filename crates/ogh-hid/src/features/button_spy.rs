//! Feature 0x8110 MouseButtonSpy — raw button events and the host-mode
//! button mapping of Logitech gaming mice (the G502 HERO has it, not 0x1B04).
//!
//! Functions (sources: the public description of the feature in Clément
//! Vuchener's `hidpp` project, `src/libhidpp/hidpp20/IMouseButtonSpy.h`, and
//! the hardware reports collected by the OpenLogi project, PRs #1350 and
//! #2179 — facts only, no code was copied):
//!
//! | fn | name | parameters → reply |
//! |----|------|--------------------|
//! | 0 | `getMouseButtonCount` | → `count` |
//! | 1 | `startMouseButtonSpy` | — |
//! | 2 | `stopMouseButtonSpy` | — |
//! | 3 | `getMouseButtonMapping` | → one code per button (16 bytes) |
//! | 4 | `setMouseButtonMapping` | one code per button (16 bytes) → — |
//!
//! * Event 0 (`mouseButtonEvent`, a notification: software id 0): the state
//!   of up to 16 buttons as a big-endian `u16`, bit *n* = button *n*
//!   (bit 0 = primary). It reports the *physical* buttons whatever the
//!   mapping says.
//! * A mapping code is the HID button the physical button reports as
//!   (`1..=16`); `0` disables the button for the normal HID mouse report
//!   while the spy keeps reporting it. The mapping only takes effect in host
//!   mode (0x8100 `setOnboardMode(host)`) and is volatile: it resets when
//!   the mouse powers off.
//!
//! See `docs/hidpp-buttons.md` for what is verified and what is assumed.

use super::{byte, call};
use crate::error::{Error, Result};
use crate::hidpp::{Channel, Report};

/// Maximum number of buttons the feature can describe.
pub const MAX_BUTTONS: usize = 16;

/// Function ids.
pub mod func {
    pub const GET_BUTTON_COUNT: u8 = 0;
    pub const START_SPY: u8 = 1;
    pub const STOP_SPY: u8 = 2;
    pub const GET_MAPPING: u8 = 3;
    pub const SET_MAPPING: u8 = 4;
}

/// Event id of the button notification.
pub const EVENT_BUTTONS: u8 = 0;

/// Pressed state of up to 16 buttons (bit *n* = button *n*, 0-based).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct ButtonMask(pub u16);

impl ButtonMask {
    /// No button pressed.
    pub const NONE: Self = Self(0);

    /// Whether 0-based button `index` is pressed.
    pub fn is_pressed(self, index: u8) -> bool {
        index < 16 && self.0 & (1 << index) != 0
    }

    /// Copy with button `index` pressed (`down`) or released.
    #[must_use]
    pub fn with(self, index: u8, down: bool) -> Self {
        if index >= 16 {
            return self;
        }
        if down {
            Self(self.0 | (1 << index))
        } else {
            Self(self.0 & !(1 << index))
        }
    }

    /// Buttons whose state differs from `prev`: `(index, now pressed)`, in
    /// ascending index order.
    pub fn changes_since(self, prev: Self) -> impl Iterator<Item = (u8, bool)> {
        let diff = self.0 ^ prev.0;
        (0..16u8)
            .filter(move |i| diff & (1 << i) != 0)
            .map(move |i| (i, self.is_pressed(i)))
    }

    /// Big-endian wire form.
    pub fn to_bytes(self) -> [u8; 2] {
        self.0.to_be_bytes()
    }
}

/// One mapping code per physical button (`0` = disabled for HID).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ButtonMapping(pub [u8; MAX_BUTTONS]);

impl ButtonMapping {
    /// Identity mapping of `count` buttons (button *n* → code *n + 1*),
    /// the state observed on devices nobody remapped.
    pub fn identity(count: u8) -> Self {
        let mut m = [0u8; MAX_BUTTONS];
        for (i, c) in m.iter_mut().enumerate().take(usize::from(count)) {
            // i < 16: always fits.
            *c = u8::try_from(i + 1).unwrap_or(0);
        }
        Self(m)
    }

    /// Code of 0-based button `index`.
    pub fn code(&self, index: u8) -> u8 {
        self.0.get(usize::from(index)).copied().unwrap_or(0)
    }

    /// Sets the code of a button (ignored for `index >= 16`).
    pub fn set(&mut self, index: u8, code: u8) {
        if let Some(c) = self.0.get_mut(usize::from(index)) {
            *c = code;
        }
    }

    /// Buttons disabled for HID (code 0) among the first `count`.
    pub fn disabled(&self, count: u8) -> impl Iterator<Item = u8> + '_ {
        (0..count.min(16)).filter(|i| self.code(*i) == 0)
    }
}

/// `getMouseButtonCount`.
pub fn button_count(ch: &mut Channel, idx: u8) -> Result<u8> {
    byte(&call(ch, idx, func::GET_BUTTON_COUNT, &[])?, 0)
}

/// `startMouseButtonSpy`: the device starts sending button events.
pub fn start(ch: &mut Channel, idx: u8) -> Result<()> {
    call(ch, idx, func::START_SPY, &[]).map(|_| ())
}

/// `stopMouseButtonSpy`.
pub fn stop(ch: &mut Channel, idx: u8) -> Result<()> {
    call(ch, idx, func::STOP_SPY, &[]).map(|_| ())
}

/// `getMouseButtonMapping`.
pub fn get_mapping(ch: &mut Channel, idx: u8) -> Result<ButtonMapping> {
    let p = call(ch, idx, func::GET_MAPPING, &[])?;
    let mut m = [0u8; MAX_BUTTONS];
    let n = p.len().min(MAX_BUTTONS);
    m[..n].copy_from_slice(&p[..n]);
    Ok(ButtonMapping(m))
}

/// `setMouseButtonMapping`. Codes must be `0..=16`.
pub fn set_mapping(ch: &mut Channel, idx: u8, mapping: &ButtonMapping) -> Result<()> {
    if let Some(bad) = mapping.0.iter().find(|c| **c > 16) {
        return Err(Error::InvalidArgument(format!(
            "button mapping code {bad} out of 0..=16"
        )));
    }
    call(ch, idx, func::SET_MAPPING, &mapping.0).map(|_| ())
}

/// Decodes a button event of the feature at `feature_index`: a
/// notification (software id 0) of event 0. `None` for anything else.
pub fn parse_event(report: &Report, feature_index: u8) -> Option<ButtonMask> {
    (report.feature_index() == feature_index
        && report.sw_id() == 0
        && report.function() == EVENT_BUTTONS)
        .then(|| ButtonMask(u16::from_be_bytes([report[0], report[1]])))
}

/// Builds the notification a device sends for `mask` (simulator, tests).
pub fn event_report(device_index: u8, feature_index: u8, mask: ButtonMask) -> Report {
    let [hi, lo] = mask.to_bytes();
    // A long report with 2 parameter bytes always fits.
    Report::hidpp20(
        crate::hidpp::ReportKind::Long,
        device_index,
        feature_index,
        EVENT_BUTTONS,
        0,
        &[hi, lo],
    )
    .unwrap_or_else(|_| unreachable!("2 bytes fit in a long report"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_bits_and_changes() {
        let m = ButtonMask::NONE.with(0, true).with(5, true);
        assert_eq!(m.0, 0x0021);
        assert!(m.is_pressed(5) && !m.is_pressed(4) && !m.is_pressed(20));
        assert_eq!(m.to_bytes(), [0x00, 0x21]);
        let next = m.with(5, false).with(9, true);
        assert_eq!(
            next.changes_since(m).collect::<Vec<_>>(),
            vec![(5, false), (9, true)]
        );
        assert_eq!(m.with(16, true), m);
    }

    #[test]
    fn identity_mapping() {
        let id = ButtonMapping::identity(11);
        assert_eq!(&id.0[..12], &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 0]);
        let mut m = id;
        m.set(5, 0);
        m.set(30, 1);
        assert_eq!(m.disabled(11).collect::<Vec<_>>(), vec![5]);
        assert_eq!(m.code(5), 0);
        assert_eq!(m.code(99), 0);
    }

    #[test]
    fn event_round_trip() {
        let mask = ButtonMask(0x0120);
        let r = event_report(0xFF, 13, mask);
        let raw = r.encode();
        assert_eq!(&raw[..6], &[0x11, 0xFF, 13, 0x00, 0x01, 0x20]);
        let back = Report::decode(&raw).unwrap();
        assert_eq!(parse_event(&back, 13), Some(mask));
        assert_eq!(parse_event(&back, 12), None);
        // A reply (sw id != 0) is not an event.
        let reply = Report::hidpp20(crate::hidpp::ReportKind::Long, 0xFF, 13, 0, 3, &[1]).unwrap();
        assert_eq!(parse_event(&reply, 13), None);
    }
}
