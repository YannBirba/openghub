//! Headsets driven at fixed HID++ 2.0 feature indexes, as published by the
//! free software project HeadsetControl (<https://github.com/Sapd/HeadsetControl>,
//! `lib/devices/logitech_g535.hpp` and `protocols/hidpp_protocol.hpp`,
//! commit `9debdaa`).
//!
//! HeadsetControl does not look these features up through the root
//! feature: it writes long reports `11 FF <index> <function|swId> <params>`
//! (zero-padded to 20 bytes) to an index fixed per product id. Only what it
//! publishes is modelled here:
//!
//! * G535 (`046d:0ac4`): sidetone `04 1d <level>`, i.e. feature index 4,
//!   function 1, `level` 0–100 (its 0–128 user range mapped to 0–100); the
//!   reply echoes the level in its first parameter byte, which
//!   HeadsetControl checks.
//!
//! The sidetone cannot be read back (HeadsetControl has no getter).
//! G HUB's agent names a HID++ `feature_8300_sidetone`; HYPOTHESIS: that is
//! the feature behind index 4, but the headset's feature table is not
//! published, so it is never looked up by id here.

use crate::error::{Error, Result};
use crate::hidpp::Channel;

/// Product id of the G535 (HeadsetControl `LogitechG535::getProductIds`).
pub const G535_PID: u16 = 0x0AC4;

/// A sidetone setter at a fixed feature index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sidetone {
    /// Feature index.
    pub index: u8,
    /// Function number (high nibble of the function byte).
    pub function: u8,
    /// Device level of the loudest sidetone (0 is off).
    pub max: u8,
}

impl Sidetone {
    /// Device level of a G HUB gain (`0.0`–`1.0`, clamped), rounded.
    pub fn level_of_gain(self, gain: f32) -> u8 {
        let g = if gain.is_finite() { gain.clamp(0.0, 1.0) } else { 0.0 };
        // In range by the clamp: 0 ≤ g × max ≤ 255.
        (g * f32::from(self.max)).round() as u8
    }

    /// G HUB gain of a device level.
    pub fn gain_of_level(self, level: u8) -> f32 {
        if self.max == 0 {
            return 0.0;
        }
        f32::from(level.min(self.max)) / f32::from(self.max)
    }
}

/// A headset model of HeadsetControl.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Model {
    /// USB product ids.
    pub pids: &'static [u16],
    /// HeadsetControl's device name.
    pub name: &'static str,
    /// Model id announced to the renderer. HYPOTHESIS: G HUB's own id for
    /// it is not known (it comes from G HUB's online depot).
    pub model_id: &'static str,
    /// Sidetone, when published.
    pub sidetone: Option<Sidetone>,
}

/// Models whose commands HeadsetControl publishes with their reply (the
/// G633 / G933 family is left out: its sidetone is written without reading
/// any reply, so a request here could not be matched).
pub const MODELS: &[Model] = &[Model {
    pids: &[G535_PID],
    name: "Logitech G535",
    model_id: "g535",
    sidetone: Some(Sidetone { index: 0x04, function: 1, max: 100 }),
}];

/// Model of a product id.
pub fn model(pid: u16) -> Option<&'static Model> {
    MODELS.iter().find(|m| m.pids.contains(&pid))
}

/// Parameters of a sidetone request: the level, zero-padded to the 16
/// parameter bytes of a long report, like HeadsetControl's frame.
pub fn sidetone_params(level: u8) -> [u8; 16] {
    let mut p = [0u8; 16];
    p[0] = level;
    p
}

/// Sets the sidetone to `level` (`0..=max`) and checks the echoed level.
pub fn set_sidetone(ch: &mut Channel, s: Sidetone, level: u8) -> Result<u8> {
    if level > s.max {
        return Err(Error::InvalidArgument(format!("sidetone level {level} above {}", s.max)));
    }
    let reply = ch.request(s.index, s.function, &sidetone_params(level))?;
    match reply.params().first() {
        Some(&echo) if echo == level => Ok(level),
        echo => Err(Error::Protocol(format!("sidetone: level {level} not echoed ({echo:?})"))),
    }
}

#[cfg(test)]
mod tests {
    use super::{model, sidetone_params, G535_PID};

    #[test]
    fn g535_sidetone_matches_headsetcontrol() {
        let m = model(G535_PID).expect("G535");
        let s = m.sidetone.expect("sidetone");
        // `04 1d <level>`: index 4, function 1 (the low nibble is the sw id).
        assert_eq!((s.index, s.function, s.max), (0x04, 1, 100));
        assert_eq!(sidetone_params(37)[..2], [37, 0]);
        assert_eq!(sidetone_params(37).len(), 16, "long report, as HeadsetControl");
        assert!(model(0xC08B).is_none(), "a mouse is not a headset");
    }

    #[test]
    fn gains_map_to_levels() {
        let s = model(G535_PID).and_then(|m| m.sidetone).unwrap();
        assert_eq!(s.level_of_gain(0.0), 0);
        assert_eq!(s.level_of_gain(0.5), 50);
        assert_eq!(s.level_of_gain(0.004), 0);
        assert_eq!(s.level_of_gain(2.0), 100, "clamped");
        assert_eq!(s.level_of_gain(f32::NAN), 0);
        assert!((s.gain_of_level(25) - 0.25).abs() < 1e-6);
        assert!((s.gain_of_level(200) - 1.0).abs() < 1e-6);
    }
}
