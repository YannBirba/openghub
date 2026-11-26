//! Wireless receivers (Unifying, LIGHTSPEED, Bolt): HID++ 1.0 side.
//!
//! * Device connection notification, sub-id `0x41`, sent by the receiver at
//!   the device's index when a paired device connects or disconnects:
//!   `address` = protocol type, `params[0]` = flags (bit 6 set: link *not*
//!   established), `params[1..3]` = wireless product id (little endian).
//! * Register `0x00` (notification flags, 3 bytes): bit `0x000100` turns
//!   the wireless notifications on.
//! * Register `0xB2` (pairing, F-PAI-04): `[action, device, timeout]`,
//!   action `0x01` opens the pairing lock for `timeout` seconds, `0x02`
//!   closes it, `0x03` unpairs the device at index `device`.
//! * Lock status notification, sub-id `0x4A`, at the receiver index:
//!   `address` bit 0 = lock open, `params[0]` = error (`0` none, `1`
//!   timeout, `2` unsupported device, `3` too many devices, `6` connection
//!   sequence timeout).
//! * Device unpaired notification, sub-id `0x40`, at the device's index.
//!
//! Bolt receivers (`0xC548`) pair through other registers (`0xC1`, with a
//! passkey): not handled here.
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
/// HID++ 1.0 sub-id of the pairing lock status notification.
pub const LOCK_STATUS: u8 = 0x4A;
/// HID++ 1.0 sub-id of the device unpaired notification.
pub const DEVICE_UNPAIRED: u8 = 0x40;
/// Pairing register.
const REG_PAIRING: u8 = 0xB2;
/// Longest pairing window the register takes, in seconds.
pub const PAIRING_TIMEOUT_MAX: u8 = 60;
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

/// Pairing lock status (`0x4A`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LockStatus {
    /// The receiver accepts a new device.
    pub open: bool,
    /// Error code of the closed lock (`0` = none).
    pub error: u8,
}

/// Outcome of a pairing lock error code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PairingError {
    Timeout,
    Unsupported,
    TooManyDevices,
    Other(u8),
}

impl PairingError {
    pub fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => None,
            1 | 6 => Some(Self::Timeout),
            2 => Some(Self::Unsupported),
            3 => Some(Self::TooManyDevices),
            c => Some(Self::Other(c)),
        }
    }
}

/// Receiver events carried by an input report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Connection(Connection),
    Lock(LockStatus),
    /// The device at this index was unpaired.
    Unpaired(u8),
}

/// The receiver event carried by an input report, if it is one.
pub fn event(raw: &[u8]) -> Option<Event> {
    if let Some(c) = connection(raw) {
        return Some(Event::Connection(c));
    }
    let r = Report::decode(raw).ok()?;
    match r.sub_id {
        LOCK_STATUS if r.device_index == RECEIVER_INDEX => {
            let p = r.params();
            Some(Event::Lock(LockStatus { open: r.address & 0x01 != 0, error: p.first().copied().unwrap_or(0) }))
        }
        DEVICE_UNPAIRED if (1..=6).contains(&r.device_index) => Some(Event::Unpaired(r.device_index)),
        _ => None,
    }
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

fn write_pairing(ch: &mut Channel, action: u8, device: u8, timeout: u8) -> Result<()> {
    let saved = ch.device_index();
    ch.set_device_index(RECEIVER_INDEX);
    let req = Report::new(ReportKind::Short, RECEIVER_INDEX, SET_REGISTER, REG_PAIRING, &[action, device, timeout]);
    let r = req.and_then(|req| ch.transact(&req));
    ch.set_device_index(saved);
    r.map(|_| ())
}

/// Opens the pairing lock for `timeout_s` seconds (1 to
/// [`PAIRING_TIMEOUT_MAX`]): the next device switched on in pairing mode
/// takes a free slot. The outcome comes as [`Event::Lock`] then
/// [`Event::Connection`].
pub fn start_pairing(ch: &mut Channel, timeout_s: u8) -> Result<()> {
    write_pairing(ch, 0x01, 0x00, timeout_s.clamp(1, PAIRING_TIMEOUT_MAX))
}

/// Closes the pairing lock.
pub fn stop_pairing(ch: &mut Channel) -> Result<()> {
    write_pairing(ch, 0x02, 0x00, 0x00)
}

/// Unpairs the device at `index` (1–6).
pub fn unpair(ch: &mut Channel, index: u8) -> Result<()> {
    if !(1..=6).contains(&index) {
        return Err(crate::error::Error::InvalidArgument(format!("no receiver slot {index}")));
    }
    write_pairing(ch, 0x03, index, 0x00)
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

    #[test]
    fn lock_and_unpair_notifications() {
        let open = [0x10, 0xFF, 0x4A, 0x01, 0x00, 0x00, 0x00];
        assert_eq!(event(&open), Some(Event::Lock(LockStatus { open: true, error: 0 })));
        let timeout = [0x10, 0xFF, 0x4A, 0x00, 0x01, 0x00, 0x00];
        assert_eq!(event(&timeout), Some(Event::Lock(LockStatus { open: false, error: 1 })));
        assert_eq!(PairingError::from_code(1), Some(PairingError::Timeout));
        assert_eq!(PairingError::from_code(0), None);
        assert_eq!(event(&[0x10, 0x03, 0x40, 0x02, 0, 0, 0]), Some(Event::Unpaired(3)));
        assert!(matches!(event(&[0x10, 0x02, 0x41, 0x0C, 0x00, 0x7F, 0x40]), Some(Event::Connection(_))));
    }
}
