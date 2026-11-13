//! Feature 0x1B04 ReprogControls v4 — enumeration only (best effort).
//!
//! * fn 0 `getCount` → number of controls
//! * fn 1 `getCidInfo(index)` → `cid(u16), tid(u16), flags, pos, group,
//!   gmask, additionalFlags`
//!
//! Flag bits (Solaar `KEY_FLAG`): 0x01 mouse, 0x02 fn, 0x04 non-standard,
//! 0x08 fn-sensitive, 0x10 reprogrammable, 0x20 divertable, 0x40 persistently
//! divertable, 0x80 virtual. Diversion (fn 2/3) is intentionally not exposed.

use super::{be16, byte, call};
use crate::error::Result;
use crate::hidpp::Channel;

/// One control (button / key) description.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ControlInfo {
    pub index: u8,
    /// Control id.
    pub cid: u16,
    /// Task id (default function).
    pub tid: u16,
    pub flags: u8,
    pub position: u8,
    pub group: u8,
    pub group_mask: u8,
    pub additional_flags: u8,
}

impl ControlInfo {
    pub fn is_mouse_button(&self) -> bool {
        self.flags & 0x01 != 0
    }
    pub fn is_reprogrammable(&self) -> bool {
        self.flags & 0x10 != 0
    }
    pub fn is_divertable(&self) -> bool {
        self.flags & 0x20 != 0
    }
}

/// `getCount`.
pub fn count(ch: &mut Channel, idx: u8) -> Result<u8> {
    byte(&call(ch, idx, 0, &[])?, 0)
}

/// `getCidInfo(index)`.
pub fn control(ch: &mut Channel, idx: u8, index: u8) -> Result<ControlInfo> {
    let p = call(ch, idx, 1, &[index])?;
    Ok(ControlInfo {
        index,
        cid: be16(&p, 0)?,
        tid: be16(&p, 2)?,
        flags: byte(&p, 4)?,
        position: byte(&p, 5)?,
        group: byte(&p, 6)?,
        group_mask: byte(&p, 7)?,
        additional_flags: p.get(8).copied().unwrap_or(0),
    })
}

/// All controls.
pub fn all(ch: &mut Channel, idx: u8) -> Result<Vec<ControlInfo>> {
    let n = count(ch, idx)?;
    (0..n).map(|i| control(ch, idx, i)).collect()
}
