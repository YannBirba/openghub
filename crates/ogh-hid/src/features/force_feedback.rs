//! Feature 0x8123 ForceFeedback of racing wheels (G920, G923 for Xbox):
//! effect slots, operating range ("aperture") and global gain.
//!
//! Source: the Linux kernel's `drivers/hid/hid-logitech-hidpp.c`
//! (`HIDPP_PAGE_G920_FORCE_FEEDBACK`, `HIDPP_FF_*`, `g920_get_config`,
//! `hidpp_ff_set_autocenter`, `hidpp_ff_range_store`,
//! `hidpp_ff_set_gain`):
//!
//! * fn 0 `getInfo` → `slots` (byte 0; one slot is reserved);
//! * fn 1 `resetAll`;
//! * fn 2 `downloadEffect(slot, type | 0x80 autostart, delay, duration,
//!   coefficients…)` → `slot` (byte 0; slot 0 asks for a new one);
//! * fn 4 `destroyEffect(slot)`;
//! * fn 5 `getAperture` → range in degrees (big-endian `u16`);
//! * fn 6 `setAperture(range)` (the kernel clamps to 180–900);
//! * fn 7 `getGlobalGains` → `gain, boost` (big-endian `u16` each);
//! * fn 8 `setGlobalGains(gain, boost)`.
//!
//! The centering spring is the kernel's autocenter: a spring effect
//! (type 6) downloaded with autostart, both coefficients and saturations
//! derived from one 16-bit magnitude, zero deadband and centre.

use super::{be16, byte, call};
use crate::error::Result;
use crate::hidpp::Channel;

/// Function numbers.
pub mod function {
    pub const GET_INFO: u8 = 0;
    pub const RESET_ALL: u8 = 1;
    pub const DOWNLOAD_EFFECT: u8 = 2;
    pub const DESTROY_EFFECT: u8 = 4;
    pub const GET_APERTURE: u8 = 5;
    pub const SET_APERTURE: u8 = 6;
    pub const GET_GLOBAL_GAINS: u8 = 7;
    pub const SET_GLOBAL_GAINS: u8 = 8;
}

/// Spring effect type (`HIDPP_FF_EFFECT_SPRING`).
pub const EFFECT_SPRING: u8 = 0x06;
/// Effect starts once downloaded (`HIDPP_FF_EFFECT_AUTOSTART`).
pub const EFFECT_AUTOSTART: u8 = 0x80;
/// Parameter count of the autocenter spring
/// (`HIDPP_AUTOCENTER_PARAMS_LENGTH`).
pub const AUTOCENTER_PARAMS: usize = 18;
/// Smallest operating range the kernel accepts (degrees).
pub const MIN_RANGE: u16 = 180;
/// Largest operating range the kernel accepts (degrees).
pub const MAX_RANGE: u16 = 900;
/// USB product ids the kernel drives through this feature
/// (`HIDPP_QUIRK_CLASS_G920`): G920 Driving Force, G923 for Xbox. Nothing
/// is written to another device announcing it.
pub const KERNEL_PIDS: [u16; 2] = [0xC262, 0xC26E];

/// Whether this module drives a device of product id `pid`.
pub fn supported_pid(pid: u16) -> bool {
    KERNEL_PIDS.contains(&pid)
}

/// State read by [`probe`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct State {
    /// Effect slots, the reserved one included.
    pub slots: u8,
    /// Operating range in degrees.
    pub range: u16,
    /// Global gain (`0xFFFF` = full).
    pub gain: u16,
}

/// `setAperture` parameters, `range` clamped as the kernel does.
pub fn aperture_params(range: u16) -> [u8; 2] {
    range.clamp(MIN_RANGE, MAX_RANGE).to_be_bytes()
}

/// `setGlobalGains` parameters (`boost` 0 as the kernel).
pub fn gain_params(gain: u16) -> [u8; 4] {
    let [hi, lo] = gain.to_be_bytes();
    [hi, lo, 0, 0]
}

/// `downloadEffect` parameters of the autocenter spring in `slot` (0: a
/// new slot) for `magnitude` (0 = no centering force), byte for byte as
/// `hidpp_ff_set_autocenter`.
pub fn autocenter_params(slot: u8, magnitude: u16) -> [u8; AUTOCENTER_PARAMS] {
    let mut p = [0u8; AUTOCENTER_PARAMS];
    p[0] = slot;
    p[1] = EFFECT_SPRING | EFFECT_AUTOSTART;
    // Coefficients (bytes 8–9 and 14–15) and saturations (6–7, 16–17).
    let [ch, cl] = (magnitude >> 3).to_be_bytes();
    let [sh, sl] = (magnitude >> 1).to_be_bytes();
    (p[8], p[9], p[14], p[15]) = (ch, cl, ch, cl);
    (p[6], p[7], p[16], p[17]) = (sh, sl, sh, sl);
    p
}

/// Magnitude carried by autocenter parameters (inverse of
/// [`autocenter_params`], to the lowest bit).
pub fn autocenter_magnitude(p: &[u8]) -> Result<u16> {
    Ok(be16(p, 6)? << 1)
}

/// Reads slots, range and gain.
pub fn probe(ch: &mut Channel, idx: u8) -> Result<State> {
    let slots = byte(&call(ch, idx, function::GET_INFO, &[])?, 0)?;
    let range = be16(&call(ch, idx, function::GET_APERTURE, &[])?, 0)?;
    let gain = be16(&call(ch, idx, function::GET_GLOBAL_GAINS, &[])?, 0)?;
    Ok(State { slots, range, gain })
}

/// Sets the operating range; returns the range read back.
pub fn set_range(ch: &mut Channel, idx: u8, range: u16) -> Result<u16> {
    call(ch, idx, function::SET_APERTURE, &aperture_params(range))?;
    be16(&call(ch, idx, function::GET_APERTURE, &[])?, 0)
}

/// Sets the global gain.
pub fn set_gain(ch: &mut Channel, idx: u8, gain: u16) -> Result<()> {
    call(ch, idx, function::SET_GLOBAL_GAINS, &gain_params(gain)).map(|_| ())
}

/// Downloads (or replaces, `slot` ≠ 0) the autocenter spring; returns
/// the slot the device gave it.
pub fn set_autocenter(ch: &mut Channel, idx: u8, slot: u8, magnitude: u16) -> Result<u8> {
    byte(&call(ch, idx, function::DOWNLOAD_EFFECT, &autocenter_params(slot, magnitude))?, 0)
}

/// Frees the effect in `slot` (`destroyEffect`, as the kernel's
/// `hidpp_ff_erase_effect`).
pub fn destroy_effect(ch: &mut Channel, idx: u8, slot: u8) -> Result<()> {
    call(ch, idx, function::DESTROY_EFFECT, &[slot]).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::{
        aperture_params, autocenter_magnitude, autocenter_params, gain_params, supported_pid, AUTOCENTER_PARAMS,
    };

    #[test]
    fn only_the_kernel_wheels() {
        assert!(supported_pid(0xC262) && supported_pid(0xC26E));
        assert!(!supported_pid(0xC266), "G923 for PlayStation: not HID++ in the kernel");
        assert!(!supported_pid(0xC08B));
    }

    #[test]
    fn range_is_clamped_like_the_kernel() {
        assert_eq!(aperture_params(900), [0x03, 0x84]);
        assert_eq!(aperture_params(100), [0x00, 0xB4]);
        assert_eq!(aperture_params(1080), [0x03, 0x84]);
        assert_eq!(gain_params(0xFFFF), [0xFF, 0xFF, 0, 0]);
    }

    #[test]
    fn autocenter_matches_hidpp_ff_set_autocenter() {
        let p = autocenter_params(3, 0x4000);
        assert_eq!(p.len(), AUTOCENTER_PARAMS);
        assert_eq!(p[0], 3);
        assert_eq!(p[1], 0x86);
        assert_eq!(&p[2..6], &[0, 0, 0, 0], "no delay nor duration");
        // magnitude >> 9, (magnitude >> 1) & 255 / magnitude >> 11, (magnitude >> 3) & 255
        assert_eq!(&p[6..10], &[0x20, 0x00, 0x08, 0x00]);
        assert_eq!(&p[10..14], &[0, 0, 0, 0], "no deadband nor centre");
        assert_eq!(&p[14..18], &[0x08, 0x00, 0x20, 0x00]);
        assert_eq!(autocenter_magnitude(&p).unwrap(), 0x4000);
        assert_eq!(autocenter_params(0, 0)[6..], [0; 12]);
    }
}
