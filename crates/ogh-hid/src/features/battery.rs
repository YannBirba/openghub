//! Battery of wireless devices, from whichever HID++ 2.0 feature the device
//! has (newest first):
//!
//! * 0x1004 UnifiedBattery: fn 0 `getCapabilities` → `levels, flags` (bit 1:
//!   state of charge in % supported); fn 1 `getStatus` → `stateOfCharge %,
//!   level (bit 0 critical, 1 low, 2 good, 3 full), chargingStatus (0
//!   discharging, 1 charging, 2 slow, 3 complete, 4 error), externalPower`;
//! * 0x1000 BatteryUnifiedLevelStatus: fn 0 `getBatteryLevelStatus` →
//!   `level %, next level %, status (0 discharging, 1 recharging, 2 almost
//!   full, 3 full, 4 slow recharge, 5 invalid battery, 6 thermal error)`;
//! * 0x1001 BatteryVoltage: fn 0 `getBatteryInfo` → `voltage mV (u16),
//!   flags` (bit 7: external power; bits 0–2 when powered: 0 charging, 1
//!   full, 2 slow, other: error); the percentage comes from a Li-ion
//!   discharge curve.
//!
//! Layouts as in Solaar (`hidpp20.py`) and libratbag.

use super::{byte, call, ids};
use crate::error::Result;
use crate::hidpp::Channel;

/// Charging state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Charge {
    Discharging,
    Charging,
    /// Charged (still on external power).
    Full,
    /// Charging failed (invalid battery, thermal error…).
    Error,
}

/// A battery reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Battery {
    /// Charge in percent, when the device reports or allows estimating it.
    pub percent: Option<u8>,
    /// The device reports the level as critical.
    pub critical: bool,
    pub charge: Charge,
}

/// Li-ion discharge curve `(mV, %)` used for 0x1001 (descending voltage).
const CURVE: [(u16, u8); 13] = [
    (4186, 100),
    (4067, 90),
    (3989, 80),
    (3922, 70),
    (3859, 60),
    (3811, 50),
    (3778, 40),
    (3751, 30),
    (3717, 20),
    (3671, 10),
    (3646, 5),
    (3579, 2),
    (3500, 0),
];

/// Estimated charge of a cell at `mv` millivolts (linear between points).
pub fn percent_of_voltage(mv: u16) -> u8 {
    if mv >= CURVE[0].0 {
        return 100;
    }
    for w in CURVE.windows(2) {
        let ((hv, hp), (lv, lp)) = (w[0], w[1]);
        if mv >= lv {
            let span = u32::from(hv - lv);
            let up = u32::from(mv - lv) * u32::from(hp - lp);
            return lp + u8::try_from((up + span / 2) / span).unwrap_or(0);
        }
    }
    0
}

/// Reads the battery through `feature` (one of [`ids::UNIFIED_BATTERY`],
/// [`ids::BATTERY_STATUS`], [`ids::BATTERY_VOLTAGE`]) at index `idx`.
pub fn read(ch: &mut Channel, feature: u16, idx: u8) -> Result<Battery> {
    match feature {
        ids::UNIFIED_BATTERY => {
            let caps = call(ch, idx, 0, &[])?;
            let soc_supported = byte(caps.params(), 1)? & 0x02 != 0;
            let r = call(ch, idx, 1, &[])?;
            let p = r.params();
            let (soc, level, status) = (byte(p, 0)?, byte(p, 1)?, byte(p, 2)?);
            let percent = if soc_supported {
                Some(soc.min(100))
            } else {
                // Levels only: full 100, good 50, low 20, critical 5.
                [(0x08, 100), (0x04, 50), (0x02, 20), (0x01, 5)].iter().find(|(b, _)| level & b != 0).map(|&(_, p)| p)
            };
            let charge = match status {
                0 => Charge::Discharging,
                1 | 2 => Charge::Charging,
                3 => Charge::Full,
                _ => Charge::Error,
            };
            Ok(Battery { percent, critical: level & 0x01 != 0, charge })
        }
        ids::BATTERY_STATUS => {
            let r = call(ch, idx, 0, &[])?;
            let p = r.params();
            let (level, status) = (byte(p, 0)?, byte(p, 2)?);
            let charge = match status {
                0 => Charge::Discharging,
                1 | 2 | 4 => Charge::Charging,
                3 => Charge::Full,
                _ => Charge::Error,
            };
            let percent = (level > 0 || charge == Charge::Discharging).then_some(level.min(100));
            Ok(Battery { percent, critical: level > 0 && level <= 5, charge })
        }
        _ => {
            let r = call(ch, idx, 0, &[])?;
            let p = r.params();
            let mv = u16::from_be_bytes([byte(p, 0)?, byte(p, 1)?]);
            let flags = byte(p, 2)?;
            let charge = if flags & 0x80 == 0 {
                Charge::Discharging
            } else {
                match flags & 0x07 {
                    0 | 2 => Charge::Charging,
                    1 => Charge::Full,
                    _ => Charge::Error,
                }
            };
            let percent = percent_of_voltage(mv);
            Ok(Battery { percent: Some(percent), critical: percent <= 5, charge })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::percent_of_voltage;

    #[test]
    fn voltage_curve() {
        assert_eq!(percent_of_voltage(4300), 100);
        assert_eq!(percent_of_voltage(4186), 100);
        assert_eq!(percent_of_voltage(3811), 50);
        assert_eq!(percent_of_voltage(3835), 55);
        assert_eq!(percent_of_voltage(3500), 0);
        assert_eq!(percent_of_voltage(3000), 0);
        let mut last = 0;
        for mv in (3400..4300).step_by(7) {
            let p = percent_of_voltage(mv);
            assert!(p >= last, "monotonic at {mv}");
            last = p;
        }
    }
}
