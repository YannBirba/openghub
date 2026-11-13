//! Feature 0x8060 AdjustableReportRate.
//!
//! * fn 0 `getReportRateList` → bitmap byte: bit *n* set ⇒ a period of
//!   *n+1* ms is supported (0x8B = 1, 2, 4, 8 ms = 1000/500/250/125 Hz).
//! * fn 1 `getReportRate` → period in ms.
//! * fn 2 `setReportRate(ms)`.
//!
//! Sources: HID++ 2.0 feature doc x8060; libratbag
//! `hidpp20_adjustable_report_rate_*`; Solaar `ReportRate` setting.

use super::{byte, call};
use crate::error::{Error, Result};
use crate::hidpp::Channel;

/// Converts the bitmap into supported periods in ms (ascending).
pub fn periods_from_bitmap(bitmap: u8) -> Vec<u8> {
    (0..8u8)
        .filter(|b| bitmap & (1 << b) != 0)
        .map(|b| b + 1)
        .collect()
}

/// Converts periods (ms) into the bitmap.
pub fn bitmap_from_periods(periods: &[u8]) -> u8 {
    periods
        .iter()
        .filter(|p| (1..=8).contains(*p))
        .fold(0, |acc, p| acc | (1 << (p - 1)))
}

/// Hz → period in ms (`1000 / hz`), only for exact divisors.
pub fn hz_to_ms(hz: u32) -> Result<u8> {
    if hz == 0 || 1000 % hz != 0 || 1000 / hz > 255 {
        return Err(Error::InvalidArgument(format!(
            "unsupported report rate {hz} Hz"
        )));
    }
    u8::try_from(1000 / hz).map_err(|_| Error::InvalidArgument(format!("{hz} Hz")))
}

/// Period in ms → Hz.
pub fn ms_to_hz(ms: u8) -> u32 {
    1000 / u32::from(ms.max(1))
}

/// `getReportRateList` → supported periods in ms.
pub fn supported_periods(ch: &mut Channel, idx: u8) -> Result<Vec<u8>> {
    Ok(periods_from_bitmap(byte(&call(ch, idx, 0, &[])?, 0)?))
}

/// `getReportRate` → period in ms.
pub fn get_period(ch: &mut Channel, idx: u8) -> Result<u8> {
    byte(&call(ch, idx, 1, &[])?, 0)
}

/// `setReportRate(ms)`.
pub fn set_period(ch: &mut Channel, idx: u8, ms: u8) -> Result<()> {
    call(ch, idx, 2, &[ms]).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bitmap() {
        assert_eq!(periods_from_bitmap(0x8B), vec![1, 2, 4, 8]);
        assert_eq!(bitmap_from_periods(&[1, 2, 4, 8]), 0x8B);
        assert_eq!(hz_to_ms(1000).unwrap(), 1);
        assert_eq!(hz_to_ms(125).unwrap(), 8);
        assert!(hz_to_ms(300).is_err());
        assert_eq!(ms_to_hz(2), 500);
    }
}
