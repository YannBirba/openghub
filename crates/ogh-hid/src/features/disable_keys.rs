//! Feature 0x4521 KeyboardDisableKeys: a fixed set of keys (Caps Lock,
//! Num Lock, Scroll Lock, Insert, Windows) the keyboard can ignore, one
//! bit each.
//!
//! * fn 0 `getCapabilities` → bitmap of the keys this keyboard can disable;
//! * fn 1 `getDisabledKeys` → bitmap of the keys disabled now;
//! * fn 2 `setDisabledKeys(bitmap)`.
//!
//! Sources: Solaar `settings_templates.py` (`DisableKeyboardKeys`: read fn
//! 0x10, write fn 0x20, capabilities from fn 0x00 byte 0) and
//! `special_keys.py` (`DISABLE`: Caps_Lock 0x01, Num_Lock 0x02,
//! Scroll_Lock 0x04, Insert 0x08, Win 0x10).
//!
//! G HUB names keys by HID usage (`keyboard.DisableKeys.hidUsages`); the
//! bits map to the usages of the HID Usage Tables (keyboard page 0x07).
//! HYPOTHESIS: the Windows bit is reported as Left GUI (0xE3).

use super::{byte, call};
use crate::error::{Error, Result};
use crate::hidpp::Channel;

/// `(bit, HID usage)` of each key, in bit order.
pub const KEYS: [(u8, u8); 5] = [
    (0x01, 0x39), // Caps Lock
    (0x02, 0x53), // Num Lock
    (0x04, 0x47), // Scroll Lock
    (0x08, 0x49), // Insert
    (0x10, 0xE3), // Windows (Left GUI)
];

/// HID usages of the keys set in `mask`, in bit order.
pub fn usages(mask: u8) -> impl Iterator<Item = u8> {
    KEYS.into_iter().filter(move |(bit, _)| mask & bit != 0).map(|(_, u)| u)
}

/// Bit of a HID usage, if the feature knows the key.
pub fn bit_of(usage: u32) -> Option<u8> {
    KEYS.into_iter().find(|(_, u)| u32::from(*u) == usage).map(|(b, _)| b)
}

/// Bitmap of `usages`, refusing a key outside `capabilities`.
pub fn mask_of(usages: impl IntoIterator<Item = u32>, capabilities: u8) -> Result<u8> {
    usages.into_iter().try_fold(0u8, |m, u| match bit_of(u) {
        Some(b) if capabilities & b != 0 => Ok(m | b),
        _ => Err(Error::InvalidArgument(format!("key 0x{u:02X} cannot be disabled"))),
    })
}

/// `getCapabilities`.
pub fn capabilities(ch: &mut Channel, idx: u8) -> Result<u8> {
    byte(call(ch, idx, 0, &[])?.params(), 0)
}

/// `getDisabledKeys`.
pub fn disabled(ch: &mut Channel, idx: u8) -> Result<u8> {
    byte(call(ch, idx, 1, &[])?.params(), 0)
}

/// `setDisabledKeys`.
pub fn set_disabled(ch: &mut Channel, idx: u8, mask: u8) -> Result<()> {
    call(ch, idx, 2, &[mask]).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::{bit_of, mask_of, usages};

    #[test]
    fn bits_map_to_usages() {
        assert_eq!(usages(0x1F).collect::<Vec<_>>(), vec![0x39, 0x53, 0x47, 0x49, 0xE3]);
        assert_eq!(usages(0x11).collect::<Vec<_>>(), vec![0x39, 0xE3]);
        assert_eq!(usages(0).count(), 0);
        assert_eq!(bit_of(0xE3), Some(0x10));
        assert_eq!(bit_of(0x04), None);
    }

    #[test]
    fn masks_respect_capabilities() {
        assert_eq!(mask_of([0x39, 0xE3], 0x1F).unwrap(), 0x11);
        assert_eq!(mask_of([], 0x1F).unwrap(), 0);
        assert!(mask_of([0xE3], 0x0F).is_err(), "not disableable on this keyboard");
        assert!(mask_of([0x04], 0x1F).is_err(), "unknown key");
    }
}
