//! Wireless receivers (Unifying, LIGHTSPEED, Bolt): HID++ 1.0 side.
//!
//! * Device connection notification, sub-id `0x41`, sent by the receiver at
//!   the device's index when a paired device connects or disconnects:
//!   `address` = protocol type, `params[0]` = flags (bit 6 set: link *not*
//!   established), `params[1..3]` = wireless product id (little endian).
//! * Register `0x00` (notification flags, 3 bytes): bit `0x000100` turns
//!   the wireless notifications on.
//!
//! Layouts as in Solaar (`hidpp10_constants.py`, `notifications.py`) and
//! the Unifying receiver specification.

use crate::error::Result;
use crate::hidpp::report::{Report, ReportKind};
use crate::hidpp::Channel;

/// HID++ 1.0 sub-id of the device connection notification.
pub const DEVICE_CONNECTION: u8 = 0x41;
/// HID++ 1.0 `SET_REGISTER` (short).
const SET_REGISTER: u8 = 0x80;
/// Notification flags register.
const REG_NOTIFICATIONS: u8 = 0x00;
/// Index of the receiver itself.
pub const RECEIVER_INDEX: u8 = 0xFF;

/// A device connected or disconnected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Connection {
    /// Device index (1–6).
    pub index: u8,
    /// Link established.
    pub connected: bool,
    /// Wireless product id.
    pub wpid: u16,
}

/// The connection event carried by an input report, if it is one.
pub fn connection(raw: &[u8]) -> Option<Connection> {
    let r = Report::decode(raw).ok()?;
    if r.sub_id != DEVICE_CONNECTION || !(1..=6).contains(&r.device_index) {
        return None;
    }
    let p = r.params();
    let flags = *p.first()?;
    let wpid = u16::from_le_bytes([*p.get(1)?, *p.get(2)?]);
    Some(Connection { index: r.device_index, connected: flags & 0x40 == 0, wpid })
}

/// Turns the receiver's wireless (connection) notifications on. Writes a
/// receiver register only: nothing is stored in the paired devices.
pub fn enable_connection_notifications(ch: &mut Channel) -> Result<()> {
    let saved = ch.device_index();
    ch.set_device_index(RECEIVER_INDEX);
    let req = Report::new(ReportKind::Short, RECEIVER_INDEX, SET_REGISTER, REG_NOTIFICATIONS, &[0x00, 0x01, 0x00]);
    let r = req.and_then(|req| ch.transact(&req));
    ch.set_device_index(saved);
    r.map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connection_notifications() {
        // LIGHTSPEED device at index 2 connected, wpid 0x407F.
        let on = [0x10, 0x02, 0x41, 0x0C, 0x00, 0x7F, 0x40];
        assert_eq!(connection(&on), Some(Connection { index: 2, connected: true, wpid: 0x407F }));
        let off = [0x10, 0x02, 0x41, 0x0C, 0x40, 0x7F, 0x40];
        assert_eq!(connection(&off).map(|c| c.connected), Some(false));
        // Other reports are not connection events.
        assert_eq!(connection(&[0x10, 0xFF, 0x41, 0, 0, 0, 0]), None);
        assert_eq!(connection(&[0x10, 0x02, 0x40, 0, 0, 0, 0]), None);
        assert_eq!(connection(&[0x02, 0x00]), None);
    }
}
