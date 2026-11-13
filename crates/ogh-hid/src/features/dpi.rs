//! Feature 0x2201 AdjustableDPI.
//!
//! * fn 0 `getSensorCount` → `count`
//! * fn 1 `getSensorDpiList(sensor)` → `sensor, list of u16 BE …, 0`. A value
//!   whose top three bits are `111` (`>= 0xE000`) is not a DPI but a *step*
//!   (`value & 0x1FFF`) meaning "every DPI from the previous to the next value
//!   in steps of N". G502 HERO: `0x0064, 0xE032, 0x6400` = 100..25600 step 50.
//! * fn 2 `getSensorDpi(sensor)` → `sensor, dpi (u16), defaultDpi (u16)`
//! * fn 3 `setSensorDpi(sensor, dpi)` → `sensor, dpi`
//!
//! Sources: HID++ 2.0 feature doc x2201; libratbag
//! `hidpp20_adjustable_dpi_get_dpi_list`; Solaar `AdjustableDpi` setting.

use super::{be16, byte, call};
use crate::error::{Error, Result};
use crate::hidpp::Channel;

/// Step marker prefix in DPI lists.
pub const STEP_MARKER: u16 = 0xE000;

/// One item of a sensor DPI list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum DpiListEntry {
    /// A single supported value.
    Value(u16),
    /// Every value `min, min+step, …, max`.
    Range { min: u16, max: u16, step: u16 },
}

/// Supported DPI values of a sensor.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct DpiList {
    pub entries: Vec<DpiListEntry>,
}

impl DpiList {
    /// Decodes the u16 BE list (after the sensor index byte), stopping at 0.
    pub fn decode(p: &[u8]) -> Result<Self> {
        let mut raw = Vec::new();
        for c in p.as_chunks::<2>().0 {
            let v = u16::from_be_bytes([c[0], c[1]]);
            if v == 0 {
                break;
            }
            raw.push(v);
        }
        let mut entries: Vec<DpiListEntry> = Vec::new();
        let mut i = 0;
        while i < raw.len() {
            let v = raw[i];
            if v >= STEP_MARKER {
                let step = v & 0x1FFF;
                let min = match entries.pop() {
                    Some(DpiListEntry::Value(m)) => m,
                    _ => return Err(Error::Protocol("DPI step without lower bound".into())),
                };
                let max = *raw
                    .get(i + 1)
                    .filter(|m| **m < STEP_MARKER)
                    .ok_or_else(|| Error::Protocol("DPI step without upper bound".into()))?;
                if step == 0 || max < min {
                    return Err(Error::Protocol(format!(
                        "invalid DPI range {min}..{max} step {step}"
                    )));
                }
                entries.push(DpiListEntry::Range { min, max, step });
                i += 2;
            } else {
                entries.push(DpiListEntry::Value(v));
                i += 1;
            }
        }
        Ok(Self { entries })
    }

    /// Encodes back to the wire form (without sensor index, with 0 terminator).
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for e in &self.entries {
            match *e {
                DpiListEntry::Value(v) => out.extend_from_slice(&v.to_be_bytes()),
                DpiListEntry::Range { min, max, step } => {
                    out.extend_from_slice(&min.to_be_bytes());
                    out.extend_from_slice(&(STEP_MARKER | (step & 0x1FFF)).to_be_bytes());
                    out.extend_from_slice(&max.to_be_bytes());
                }
            }
        }
        out.extend_from_slice(&[0, 0]);
        out
    }

    /// Whether `dpi` is exactly supported.
    pub fn contains(&self, dpi: u16) -> bool {
        self.entries.iter().any(|e| match *e {
            DpiListEntry::Value(v) => v == dpi,
            DpiListEntry::Range { min, max, step } => {
                dpi >= min && dpi <= max && (dpi - min).is_multiple_of(step)
            }
        })
    }

    /// Lowest supported value.
    pub fn min(&self) -> Option<u16> {
        self.entries
            .iter()
            .map(|e| match *e {
                DpiListEntry::Value(v) => v,
                DpiListEntry::Range { min, .. } => min,
            })
            .min()
    }

    /// Highest supported value.
    pub fn max(&self) -> Option<u16> {
        self.entries
            .iter()
            .map(|e| match *e {
                DpiListEntry::Value(v) => v,
                DpiListEntry::Range { max, .. } => max,
            })
            .max()
    }

    /// Step of the first range, if any.
    pub fn step(&self) -> Option<u16> {
        self.entries.iter().find_map(|e| match *e {
            DpiListEntry::Range { step, .. } => Some(step),
            DpiListEntry::Value(_) => None,
        })
    }

    /// Closest supported value to `dpi`.
    pub fn snap(&self, dpi: u16) -> Option<u16> {
        self.entries
            .iter()
            .map(|e| match *e {
                DpiListEntry::Value(v) => v,
                DpiListEntry::Range { min, max, step } => {
                    let c = dpi.clamp(min, max);
                    let k = (c - min + step / 2) / step;
                    min.saturating_add(k.saturating_mul(step)).min(max)
                }
            })
            .min_by_key(|v| v.abs_diff(dpi))
    }
}

/// Current / default DPI of a sensor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SensorDpi {
    pub current: u16,
    /// `0` when the firmware does not report it.
    pub default: u16,
}

/// `getSensorCount`.
pub fn sensor_count(ch: &mut Channel, idx: u8) -> Result<u8> {
    byte(&call(ch, idx, 0, &[])?, 0)
}

/// `getSensorDpiList`.
pub fn dpi_list(ch: &mut Channel, idx: u8, sensor: u8) -> Result<DpiList> {
    let p = call(ch, idx, 1, &[sensor])?;
    DpiList::decode(p.get(1..).unwrap_or_default())
}

/// `getSensorDpi`.
pub fn get_dpi(ch: &mut Channel, idx: u8, sensor: u8) -> Result<SensorDpi> {
    let p = call(ch, idx, 2, &[sensor])?;
    Ok(SensorDpi {
        current: be16(&p, 1)?,
        default: be16(&p, 3).unwrap_or(0),
    })
}

/// `setSensorDpi`; returns the value echoed by the device.
pub fn set_dpi(ch: &mut Channel, idx: u8, sensor: u8, dpi: u16) -> Result<u16> {
    let [h, l] = dpi.to_be_bytes();
    let p = call(ch, idx, 3, &[sensor, h, l])?;
    be16(&p, 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn g502_list() {
        let raw = [0x00, 0x64, 0xE0, 0x32, 0x64, 0x00, 0x00, 0x00, 0xAA];
        let l = DpiList::decode(&raw).unwrap();
        assert_eq!(
            l.entries,
            vec![DpiListEntry::Range {
                min: 100,
                max: 25600,
                step: 50
            }]
        );
        assert_eq!(
            (l.min(), l.max(), l.step()),
            (Some(100), Some(25600), Some(50))
        );
        assert!(l.contains(1600) && l.contains(25600) && !l.contains(1625) && !l.contains(50));
        assert_eq!(l.snap(1624), Some(1600));
        assert_eq!(l.snap(1626), Some(1650));
        assert_eq!(l.snap(60000), Some(25600));
        assert_eq!(&l.encode()[..], &raw[..8]);
    }

    #[test]
    fn discrete_list_and_errors() {
        let l = DpiList::decode(&[0x01, 0x90, 0x03, 0x20, 0x06, 0x40, 0, 0]).unwrap();
        assert_eq!(l.entries.len(), 3);
        assert_eq!(l.snap(700), Some(800));
        assert!(DpiList::decode(&[0xE0, 0x32, 0x64, 0x00]).is_err());
        assert!(DpiList::decode(&[0x00, 0x64, 0xE0, 0x32]).is_err());
    }
}
