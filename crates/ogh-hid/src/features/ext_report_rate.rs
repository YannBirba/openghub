//! Feature 0x8061 ExtendedAdjustableReportRate (125 Hz – 8 kHz, per
//! connection type).
//!
//! * fn 0 `getDeviceCapabilities(connectionType)` → byte 1: rate mask of
//!   that connection (bit *n* = [`RATES_HZ`]\[n\]).
//! * fn 1 `getActualReportRateList()` → byte 1: rate mask usable on the
//!   connection in use now (e.g. without the rates a receiver cannot carry).
//! * fn 2 `getReportRate(connectionType)` → byte 0: rate code.
//! * fn 3 `setReportRate(code)`: applies to the connection in use now.
//!
//! Connection types: 0 wired USB, 1 Logitech gaming wireless. Rate codes:
//! 0 = 125 Hz … 6 = 8000 Hz.
//!
//! Sources: Solaar `ExtendedReportRate` setting (`settings_templates.py`:
//! fn 1 list, fn 2 read, fn 3 write, codes 8 ms … 125 µs) and the public
//! OpenLogi description of x8061 (byte 1 holds the mask, connection type
//! argument of fn 0 / fn 2). HYPOTHESIS: byte 0 of the fn 0 / fn 1 replies
//! carries no rate (not observed on a device here).

use super::{byte, call};
use crate::error::{Error, Result};
use crate::hidpp::Channel;

/// Rate of each code (index = code = mask bit).
pub const RATES_HZ: [u32; 7] = [125, 250, 500, 1000, 2000, 4000, 8000];

/// Connection type argument of fn 0 / fn 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionType {
    Wired = 0,
    Wireless = 1,
}

/// Rates (Hz, descending like the 0x8060 list) of a mask.
pub fn rates_from_mask(mask: u8) -> Vec<u32> {
    RATES_HZ
        .iter()
        .enumerate()
        .rev()
        .filter(|(bit, _)| mask & (1 << bit) != 0)
        .map(|(_, hz)| *hz)
        .collect()
}

/// Mask of rates (unknown rates are ignored).
pub fn mask_from_rates(rates: &[u32]) -> u8 {
    rates
        .iter()
        .filter_map(|hz| code_of(*hz).ok())
        .fold(0, |acc, code| acc | (1 << code))
}

/// Rate code of `hz`.
pub fn code_of(hz: u32) -> Result<u8> {
    RATES_HZ
        .iter()
        .position(|r| *r == hz)
        .and_then(|i| u8::try_from(i).ok())
        .ok_or_else(|| Error::InvalidArgument(format!("unsupported report rate {hz} Hz")))
}

/// Rate of a code.
pub fn hz_of(code: u8) -> Result<u32> {
    RATES_HZ
        .get(usize::from(code))
        .copied()
        .ok_or_else(|| Error::Protocol(format!("unknown report rate code {code}")))
}

/// `getDeviceCapabilities(connectionType)` → rates (Hz, descending).
pub fn capabilities(ch: &mut Channel, idx: u8, conn: ConnectionType) -> Result<Vec<u32>> {
    Ok(rates_from_mask(byte(&call(ch, idx, 0, &[conn as u8])?, 1)?))
}

/// `getActualReportRateList()` → rates usable on the current connection.
pub fn actual_rates(ch: &mut Channel, idx: u8) -> Result<Vec<u32>> {
    Ok(rates_from_mask(byte(&call(ch, idx, 1, &[])?, 1)?))
}

/// `getReportRate(connectionType)` → Hz.
pub fn get_rate(ch: &mut Channel, idx: u8, conn: ConnectionType) -> Result<u32> {
    hz_of(byte(&call(ch, idx, 2, &[conn as u8])?, 0)?)
}

/// `setReportRate(code)` on the current connection.
pub fn set_rate(ch: &mut Channel, idx: u8, hz: u32) -> Result<()> {
    call(ch, idx, 3, &[code_of(hz)?]).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_and_codes() {
        assert_eq!(rates_from_mask(0x0F), vec![1000, 500, 250, 125]);
        assert_eq!(rates_from_mask(0x7F), vec![8000, 4000, 2000, 1000, 500, 250, 125]);
        // Bit 7 is not a rate.
        assert_eq!(rates_from_mask(0x80 | 0x18), vec![2000, 1000]);
        assert_eq!(mask_from_rates(&[8000, 1000, 125]), 0x49);
        assert_eq!(mask_from_rates(&[333]), 0);
        assert_eq!(code_of(125).unwrap(), 0);
        assert_eq!(code_of(2000).unwrap(), 4);
        assert_eq!(code_of(8000).unwrap(), 6);
        assert!(code_of(300).is_err());
        assert_eq!(hz_of(3).unwrap(), 1000);
        assert!(hz_of(7).is_err());
        assert_eq!(ConnectionType::Wireless as u8, 1);
    }
}
