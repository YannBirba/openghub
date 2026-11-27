//! Features 0x1814 ChangeHost and 0x1815 HostsInfo: the hosts (computers,
//! phones) a multi-host device is paired with.
//!
//! * 0x1814: fn 0 `getHostInfo` → `hostCount, currentHost, flags` (G HUB's
//!   agent: `Feature1814ChangeHost::GetHostInfo(*nbHost, *currHost,
//!   *flags)`; Solaar `ChangeHost` reads the first two bytes).
//! * 0x1815: fn 0 `getFeatureInfo` → `capabilityMask, -, hostCount,
//!   currentHost` (G HUB: `GetFeatureInfos(*capabilityMask, *nbHost,
//!   *currHost)`); fn 1 `getHostInfo(host)` → `host, status, busType,
//!   pages, nameLength, nameMaxLength`; fn 3 `getHostFriendlyName(host,
//!   byteIndex)` → `host, byteIndex, name[14]` (Solaar `get_host_names`:
//!   capability bit 0 = names readable, bit 1 = names writable).
//!
//! HYPOTHESES: byte 2 of `getHostInfo` is the bus type with G HUB's
//! `devices.HostInfo.BusType` numbering (0 invalid, 1 eQuad, 2 USB, 3
//! Bluetooth, 4 BLE; Solaar skips it); fn 6 is `deleteHost(host)` and
//! capability bit 3 announces it (Solaar does not forget hosts; the order
//! of functions 0–4 matches its calls, the rest follows Logitech's x1815
//! function list as recalled, not observed).

use super::{byte, call};
use crate::error::Result;
use crate::hidpp::Channel;

/// `capabilityMask` bits of 0x1815 `getFeatureInfo`.
pub mod caps {
    /// Host names can be read (Solaar).
    pub const NAMES: u8 = 0x01;
    /// Host names can be written (Solaar).
    pub const SET_NAME: u8 = 0x02;
    /// Hosts can be forgotten (HYPOTHESIS, see the module docs).
    pub const DELETE: u8 = 0x08;
}

/// Name bytes carried by one `getHostFriendlyName` reply.
pub const NAME_CHUNK: u8 = 14;
/// 0x1815 `deleteHost` (HYPOTHESIS, see the module docs).
pub const FN_DELETE_HOST: u8 = 6;

/// How a host is reached (G HUB's `devices.HostInfo.BusType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Bus {
    #[default]
    Invalid,
    /// LIGHTSPEED / Unifying receiver.
    Equad,
    Usb,
    Bluetooth,
    Ble,
}

impl Bus {
    /// Bus of a `getHostInfo` byte (unknown values: [`Bus::Invalid`]).
    pub fn from_byte(b: u8) -> Self {
        match b {
            1 => Self::Equad,
            2 => Self::Usb,
            3 => Self::Bluetooth,
            4 => Self::Ble,
            _ => Self::Invalid,
        }
    }

    /// G HUB's enum name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Invalid => "INVALID",
            Self::Equad => "EQUAD",
            Self::Usb => "USB",
            Self::Bluetooth => "BT",
            Self::Ble => "BLE",
        }
    }

    /// Bluetooth (classic or low energy).
    pub fn is_bluetooth(self) -> bool {
        matches!(self, Self::Bluetooth | Self::Ble)
    }
}

/// Host count and current host.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Summary {
    /// 0x1815 capability mask ([`caps`]); 0 with 0x1814 only.
    pub capabilities: u8,
    pub count: u8,
    /// Host in use (0-based).
    pub current: u8,
}

/// One host slot.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Host {
    /// 0-based slot.
    pub index: u8,
    /// A host is paired in the slot.
    pub paired: bool,
    pub bus: Bus,
    /// Friendly name (empty when unknown).
    pub name: String,
}

/// `getHostInfo` fields besides the name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostInfo {
    pub index: u8,
    pub paired: bool,
    pub bus: Bus,
    pub name_len: u8,
}

/// Decodes 0x1815 `getFeatureInfo`.
pub fn parse_summary(p: &[u8]) -> Result<Summary> {
    Ok(Summary { capabilities: byte(p, 0)?, count: byte(p, 2)?, current: byte(p, 3)? })
}

/// Decodes 0x1814 `getHostInfo`.
pub fn parse_change_host(p: &[u8]) -> Result<Summary> {
    Ok(Summary { capabilities: 0, count: byte(p, 0)?, current: byte(p, 1)? })
}

/// Decodes 0x1815 `getHostInfo`.
pub fn parse_host_info(p: &[u8]) -> Result<HostInfo> {
    Ok(HostInfo {
        index: byte(p, 0)?,
        paired: byte(p, 1)? != 0,
        bus: Bus::from_byte(byte(p, 2)?),
        name_len: byte(p, 4)?,
    })
}

/// Name bytes of a `getHostFriendlyName` reply, `left` bytes still due.
pub fn name_chunk(p: &[u8], left: u8) -> &[u8] {
    let n = usize::from(left.min(NAME_CHUNK));
    p.get(2..2 + n).unwrap_or(&[])
}

/// 0x1815 `getFeatureInfo`.
pub fn summary(ch: &mut Channel, idx: u8) -> Result<Summary> {
    parse_summary(call(ch, idx, 0, &[])?.params())
}

/// 0x1814 `getHostInfo`.
pub fn change_host_summary(ch: &mut Channel, idx: u8) -> Result<Summary> {
    parse_change_host(call(ch, idx, 0, &[])?.params())
}

/// Slot `host` of 0x1815, with its name when `names` (capability
/// [`caps::NAMES`]).
pub fn host(ch: &mut Channel, idx: u8, host: u8, names: bool) -> Result<Host> {
    let info = parse_host_info(call(ch, idx, 1, &[host])?.params())?;
    let mut raw = Vec::new();
    if names && info.paired {
        raw.reserve_exact(usize::from(info.name_len));
        let mut at = 0u8;
        while at < info.name_len {
            let r = call(ch, idx, 3, &[host, at])?;
            let chunk = name_chunk(r.params(), info.name_len - at);
            if chunk.is_empty() {
                break;
            }
            raw.extend_from_slice(chunk);
            at = at.saturating_add(NAME_CHUNK);
        }
    }
    let end = raw.iter().position(|b| *b == 0).unwrap_or(raw.len());
    raw.truncate(end);
    let name = String::from_utf8(raw).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());
    Ok(Host { index: info.index, paired: info.paired, bus: info.bus, name })
}

/// 0x1815 `deleteHost` (HYPOTHESIS, see the module docs).
pub fn delete(ch: &mut Channel, idx: u8, host: u8) -> Result<()> {
    call(ch, idx, FN_DELETE_HOST, &[host]).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::{name_chunk, parse_change_host, parse_host_info, parse_summary, Bus, HostInfo, Summary};

    #[test]
    fn decodes_the_replies() {
        assert_eq!(parse_summary(&[0x0B, 0, 3, 1]).unwrap(), Summary { capabilities: 0x0B, count: 3, current: 1 });
        assert_eq!(parse_change_host(&[2, 0, 0x01]).unwrap(), Summary { capabilities: 0, count: 2, current: 0 });
        assert_eq!(
            parse_host_info(&[1, 1, 4, 1, 9, 24]).unwrap(),
            HostInfo { index: 1, paired: true, bus: Bus::Ble, name_len: 9 }
        );
        assert!(parse_host_info(&[1, 1]).is_err(), "short reply");
        assert!(parse_summary(&[0]).is_err());
    }

    #[test]
    fn bus_types_and_name_chunks() {
        assert_eq!(Bus::from_byte(1).name(), "EQUAD");
        assert_eq!(Bus::from_byte(3).name(), "BT");
        assert_eq!(Bus::from_byte(9), Bus::Invalid);
        assert!(Bus::Ble.is_bluetooth() && !Bus::Equad.is_bluetooth());
        let mut reply = [0u8; 16];
        reply[2..16].copy_from_slice(b"Desktop-PC-012");
        assert_eq!(name_chunk(&reply, 20), b"Desktop-PC-012");
        assert_eq!(name_chunk(&reply, 4), b"Desk");
        assert_eq!(name_chunk(&reply[..3], 4), b"", "short reply");
    }
}
