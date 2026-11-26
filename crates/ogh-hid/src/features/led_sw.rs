//! Feature 0x1300 LedSwControl: the non-RGB LEDs of a device (the DPI
//! level LEDs of the G502 HERO). G HUB's agent drives it from its
//! `Feature1300LEDControl` class; the function order below is the order of
//! that class's methods in lghub_agent.exe (its error strings run
//! GetLEDCount, GetLEDInfo, HasSWControl, SetSWControl, GetLEDState,
//! SetLEDState, GetNvConfig, SetNvConfig).
//!
//! Only the read functions are used by [`probe`]; parameter layouts are
//! recorded raw until observed on a device.

use super::call;
use crate::error::Result;
use crate::hidpp::Channel;

/// Function numbers.
pub mod function {
    /// `getLedCount() → count`
    pub const GET_LED_COUNT: u8 = 0;
    /// `getLedInfo(index) → index, type, …`
    pub const GET_LED_INFO: u8 = 1;
    /// `getSwControl() → enabled`
    pub const GET_SW_CONTROL: u8 = 2;
    /// `setSwControl(enabled)`
    pub const SET_SW_CONTROL: u8 = 3;
    /// `getLedState(index) → index, mode, params`
    pub const GET_LED_STATE: u8 = 4;
    /// `setLedState(index, mode, params)`
    pub const SET_LED_STATE: u8 = 5;
    /// `getNvConfig(index) → index, config`
    pub const GET_NV_CONFIG: u8 = 6;
    /// `setNvConfig(index, config)`
    pub const SET_NV_CONFIG: u8 = 7;
}

/// Raw replies of every read function, for one device.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Probe {
    /// `getLedCount` reply.
    pub count: Vec<u8>,
    /// `getSwControl` reply.
    pub sw_control: Vec<u8>,
    /// `(getLedInfo, getLedState, getNvConfig)` replies per LED.
    pub leds: Vec<(Vec<u8>, Vec<u8>, Vec<u8>)>,
}

/// Reads everything the feature reports (no write).
pub fn probe(ch: &mut Channel, idx: u8) -> Result<Probe> {
    use function::*;
    let count = call(ch, idx, GET_LED_COUNT, &[])?.params().to_vec();
    let sw_control = call(ch, idx, GET_SW_CONTROL, &[])?.params().to_vec();
    let n = count.first().copied().unwrap_or(0).min(16);
    let mut leds = Vec::with_capacity(usize::from(n));
    for i in 0..n {
        let read = |ch: &mut Channel, f| call(ch, idx, f, &[i]).map(|r| r.params().to_vec()).unwrap_or_default();
        leds.push((read(ch, GET_LED_INFO), read(ch, GET_LED_STATE), read(ch, GET_NV_CONFIG)));
    }
    Ok(Probe { count, sw_control, leds })
}

/// NV configuration modes (bit values; `getLedInfo` byte 5 lists the
/// supported ones). The names are G HUB's (`AlwaysOff`, `AlwaysOn`,
/// `OnThenOff`, in that order); the real G502 HERO reports caps 0x07 for
/// its DPI LEDs and 0x04 while G HUB's "DPI always on" is off.
pub mod nv {
    /// LEDs never lit.
    pub const ALWAYS_OFF: u8 = 0x01;
    /// LEDs always lit (the DPI level stays shown).
    pub const ALWAYS_ON: u8 = 0x02;
    /// Lit on a change, then off.
    pub const ON_THEN_OFF: u8 = 0x04;
}

/// `getLedInfo` reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LedInfo {
    /// LED index.
    pub index: u8,
    /// LED type (raw).
    pub kind: u8,
    /// Supported NV modes ([`nv`] bits).
    pub nv_caps: u8,
}

/// Number of LEDs.
pub fn count(ch: &mut Channel, idx: u8) -> Result<u8> {
    super::byte(call(ch, idx, function::GET_LED_COUNT, &[])?.params(), 0)
}

/// Description of LED `led`.
pub fn info(ch: &mut Channel, idx: u8, led: u8) -> Result<LedInfo> {
    let r = call(ch, idx, function::GET_LED_INFO, &[led])?;
    let p = r.params();
    Ok(LedInfo { index: super::byte(p, 0)?, kind: super::byte(p, 1)?, nv_caps: super::byte(p, 5)? })
}

/// NV mode of LED `led`.
pub fn nv_config(ch: &mut Channel, idx: u8, led: u8) -> Result<u8> {
    super::byte(call(ch, idx, function::GET_NV_CONFIG, &[led])?.params(), 1)
}

/// Sets the NV mode of LED `led` (stored by the device).
pub fn set_nv_config(ch: &mut Channel, idx: u8, led: u8, mode: u8) -> Result<()> {
    call(ch, idx, function::SET_NV_CONFIG, &[led, mode]).map(|_| ())
}

/// The DPI-level LEDs: the LED that can be either always on or lit on a
/// change only.
pub fn dpi_led(ch: &mut Channel, idx: u8) -> Result<Option<u8>> {
    let wanted = nv::ALWAYS_ON | nv::ON_THEN_OFF;
    for led in 0..count(ch, idx)?.min(16) {
        if info(ch, idx, led)?.nv_caps & wanted == wanted {
            return Ok(Some(led));
        }
    }
    Ok(None)
}
