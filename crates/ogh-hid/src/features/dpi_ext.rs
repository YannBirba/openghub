//! Feature 0x2202 ExtendedAdjustableDPI: separate X / Y DPI and lift-off
//! distance (LOD).
//!
//! G HUB's agent has a `Feature2202ExtendedAdjustableDPI` class (strings of
//! `agent.exe`); its wire format was not observed (the G502 HERO only has
//! 0x2201). HYPOTHESIS: the layout below follows Solaar's
//! `ExtendedAdjustableDpi` setting (`settings_templates.py`):
//!
//! * fn 0 `getSensorCount` → `count`
//! * fn 1 `getSensorCapabilities(sensor)` → `sensor, numDpiLevels, flags`;
//!   flags bit 0 = separate Y DPI, bit 1 = LOD supported.
//! * fn 2 `getSensorDpiRanges(sensor, direction, page)` →
//!   `sensor, direction, page, list of u16 BE …, 0`, in the 0x2201 list
//!   format (step markers `>= 0xE000`); `direction` 0 = X, 1 = Y. Pages
//!   are read until the list holds its `0` terminator.
//! * fn 5 `getSensorDpiParameters(sensor)` →
//!   `sensor, dpiX, defaultDpiX, dpiY, defaultDpiY, lod` (u16 BE, lod u8).
//! * fn 6 `setSensorDpiParameters(sensor, dpiX, dpiY, lod)` → echo.
//!
//! LOD on the wire: 0 low, 1 medium, 2 high. G HUB's cards number them
//! 1..=3 (`ADVANCED_DPI_CANVAS_ADVANCED_LOD_VALUE_<lod-1>`); see
//! [`lod_from_card`] / [`lod_to_card`].

use super::dpi::DpiList;
use super::{be16, byte, call};
use crate::error::{Error, Result};
use crate::hidpp::Channel;

/// `direction` of `getSensorDpiRanges`.
pub const DIRECTION_X: u8 = 0;
/// `direction` of `getSensorDpiRanges`.
pub const DIRECTION_Y: u8 = 1;
/// Highest LOD wire value (high).
pub const LOD_MAX: u8 = 2;
/// Most `getSensorDpiRanges` pages read before giving up.
const MAX_PAGES: u8 = 16;

/// `getSensorCapabilities`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct ExtDpiCapabilities {
    /// Number of DPI levels the sensor handles (informative).
    pub dpi_levels: u8,
    /// X and Y can differ.
    pub separate_y: bool,
    /// Lift-off distance can be set.
    pub lod: bool,
}

impl ExtDpiCapabilities {
    /// Decodes the reply (`sensor, numDpiLevels, flags`).
    pub fn decode(p: &[u8]) -> Result<Self> {
        let flags = byte(p, 2)?;
        Ok(Self {
            dpi_levels: byte(p, 1)?,
            separate_y: flags & 0x01 != 0,
            lod: flags & 0x02 != 0,
        })
    }

    /// Encodes the reply for `sensor` (simulator).
    pub fn encode(&self, sensor: u8) -> Vec<u8> {
        let flags = u8::from(self.separate_y) | (u8::from(self.lod) << 1);
        vec![sensor, self.dpi_levels, flags]
    }
}

/// X / Y DPI and LOD of a sensor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct DpiParameters {
    pub x: u16,
    pub y: u16,
    /// Wire value, `0..=LOD_MAX`.
    pub lod: u8,
}

/// `getSensorDpiParameters` reply: current and default values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct SensorDpiParameters {
    pub current: DpiParameters,
    /// Default X / Y (LOD has no default in the reply).
    pub default_x: u16,
    pub default_y: u16,
}

impl SensorDpiParameters {
    /// Decodes `sensor, dpiX, defaultX, dpiY, defaultY, lod`.
    pub fn decode(p: &[u8]) -> Result<Self> {
        Ok(Self {
            current: DpiParameters {
                x: be16(p, 1)?,
                y: be16(p, 5)?,
                lod: byte(p, 9)?,
            },
            default_x: be16(p, 3)?,
            default_y: be16(p, 7)?,
        })
    }

    /// Encodes the reply for `sensor` (simulator).
    pub fn encode(&self, sensor: u8) -> Vec<u8> {
        let mut v = vec![sensor];
        for w in [self.current.x, self.default_x, self.current.y, self.default_y] {
            v.extend_from_slice(&w.to_be_bytes());
        }
        v.push(self.current.lod);
        v
    }
}

/// Parameters of `setSensorDpiParameters` (also its echoed reply).
pub fn encode_set(sensor: u8, p: DpiParameters) -> Vec<u8> {
    let [xh, xl] = p.x.to_be_bytes();
    let [yh, yl] = p.y.to_be_bytes();
    vec![sensor, xh, xl, yh, yl, p.lod]
}

/// Decodes `sensor, dpiX, dpiY, lod` (the set request / its echo).
pub fn decode_set(p: &[u8]) -> Result<DpiParameters> {
    Ok(DpiParameters {
        x: be16(p, 1)?,
        y: be16(p, 3)?,
        lod: byte(p, 5)?,
    })
}

/// LOD of a G HUB card (`1..=3`) to the wire value (`0..=2`), clamped.
pub fn lod_from_card(lod: u32) -> u8 {
    u8::try_from(lod.clamp(1, u32::from(LOD_MAX) + 1) - 1).unwrap_or(0)
}

/// Wire LOD to G HUB's card numbering.
pub fn lod_to_card(lod: u8) -> u32 {
    u32::from(lod.min(LOD_MAX)) + 1
}

/// `getSensorCount`.
pub fn sensor_count(ch: &mut Channel, idx: u8) -> Result<u8> {
    byte(&call(ch, idx, 0, &[])?, 0)
}

/// `getSensorCapabilities`.
pub fn capabilities(ch: &mut Channel, idx: u8, sensor: u8) -> Result<ExtDpiCapabilities> {
    ExtDpiCapabilities::decode(&call(ch, idx, 1, &[sensor])?)
}

/// `getSensorDpiRanges` for one direction, all pages.
pub fn dpi_ranges(ch: &mut Channel, idx: u8, sensor: u8, direction: u8) -> Result<DpiList> {
    let mut raw = Vec::new();
    for page in 0..MAX_PAGES {
        let p = call(ch, idx, 2, &[sensor, direction, page])?;
        let chunk = p.get(3..).unwrap_or_default();
        raw.extend_from_slice(&chunk[..chunk.len() & !1]);
        if raw.as_chunks::<2>().0.contains(&[0, 0]) {
            return DpiList::decode(&raw);
        }
    }
    Err(Error::Protocol("DPI range list without terminator".into()))
}

/// `getSensorDpiParameters`.
pub fn get_parameters(ch: &mut Channel, idx: u8, sensor: u8) -> Result<SensorDpiParameters> {
    SensorDpiParameters::decode(&call(ch, idx, 5, &[sensor])?)
}

/// `setSensorDpiParameters`; returns the values echoed by the device.
pub fn set_parameters(ch: &mut Channel, idx: u8, sensor: u8, p: DpiParameters) -> Result<DpiParameters> {
    decode_set(&call(ch, idx, 6, &encode_set(sensor, p))?)
}

#[cfg(test)]
mod tests {
    use super::{
        decode_set, encode_set, lod_from_card, lod_to_card, DpiParameters, ExtDpiCapabilities,
        SensorDpiParameters,
    };

    #[test]
    fn capabilities_flags() {
        let c = ExtDpiCapabilities::decode(&[0, 5, 0x03]).unwrap();
        assert_eq!(c, ExtDpiCapabilities { dpi_levels: 5, separate_y: true, lod: true });
        assert_eq!(c.encode(0), vec![0, 5, 3]);
        let only_y = ExtDpiCapabilities::decode(&[0, 5, 0x01]).unwrap();
        assert!(only_y.separate_y && !only_y.lod);
        assert!(ExtDpiCapabilities::decode(&[0, 5]).is_err());
    }

    #[test]
    fn parameters_round_trip() {
        let p = SensorDpiParameters {
            current: DpiParameters { x: 1600, y: 800, lod: 2 },
            default_x: 1000,
            default_y: 1000,
        };
        let raw = p.encode(0);
        assert_eq!(raw, vec![0, 0x06, 0x40, 0x03, 0xE8, 0x03, 0x20, 0x03, 0xE8, 2]);
        assert_eq!(SensorDpiParameters::decode(&raw).unwrap(), p);
        assert!(SensorDpiParameters::decode(&raw[..9]).is_err());
    }

    #[test]
    fn set_request_layout() {
        let p = DpiParameters { x: 25600, y: 100, lod: 1 };
        let raw = encode_set(0, p);
        assert_eq!(raw, vec![0, 0x64, 0x00, 0x00, 0x64, 1]);
        assert_eq!(decode_set(&raw).unwrap(), p);
    }

    #[test]
    fn lod_numbering() {
        assert_eq!((lod_from_card(1), lod_from_card(2), lod_from_card(3)), (0, 1, 2));
        assert_eq!((lod_from_card(0), lod_from_card(9)), (0, 2));
        assert_eq!((lod_to_card(0), lod_to_card(2), lod_to_card(7)), (1, 3, 3));
    }
}
