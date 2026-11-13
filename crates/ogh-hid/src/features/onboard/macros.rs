//! Onboard macros (macro format 1), read-only decoding.
//!
//! A button bound to behaviour `0x0` points at `sector:offset` in onboard
//! memory, where a byte-coded macro starts. Opcodes and sizes come from
//! libratbag (`hidpp20.h`, `HIDPP20_MACRO_*`, `hidpp20_onboard_profiles_macro_next`):
//!
//! | opcode | size | meaning |
//! |---|---|---|
//! | `00` | 1 | no-op (one macro step) |
//! | `01` / `02` / `03` | 1 | wait for release / repeat while pressed / repeat until cancelled |
//! | `20` / `21` | 2 | wheel / horizontal pan (signed delta) |
//! | `40` | 3 | delay, ms (u16 BE) |
//! | `41` / `42` | 3 | mouse buttons down / up (u16 BE bitmask) |
//! | `43` / `44` | 3 | key press / release (`modifiers, key`) |
//! | `45` / `46` | 3 | consumer usage down / up (u16 BE) |
//! | `60` | 3 | jump (`offset, sector`) |
//! | `61` | 5 | pointer move (`x, y`, i16 BE) |
//! | `FF` | 1 | end |
//!
//! Sizes of `0x20`, `0x41/0x42`, `0x45/0x46` and `0x61` follow the size class
//! encoded in the opcode's high bits (`0x2x` = 2, `0x4x` = 3 bytes); libratbag
//! only decodes `00/40/43/44/60/FF`. Treat those as *likely*, not verified.
//! G HUB stores the macros of onboard profiles right after the profile
//! sectors (sector 6 on the G502 HERO, observed `0x6:0x0` and `0x6:0x42`).

use super::read_sector;
use crate::error::Result;
use crate::hidpp::Channel;
use crate::names;

/// One decoded macro item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum MacroItem {
    Noop,
    WaitForRelease,
    RepeatWhilePressed,
    RepeatUntilCancelled,
    Wheel(i8),
    HorizontalPan(i8),
    Delay(u16),
    ButtonsDown(u16),
    ButtonsUp(u16),
    KeyDown {
        modifiers: u8,
        key: u8,
    },
    KeyUp {
        modifiers: u8,
        key: u8,
    },
    ConsumerDown(u16),
    ConsumerUp(u16),
    Jump {
        sector: u16,
        offset: u16,
    },
    Move {
        x: i16,
        y: i16,
    },
    End,
    /// Unknown opcode: decoding stops here.
    Unknown(u8),
}

impl MacroItem {
    /// Encoded size in bytes (unknown opcodes count as 1).
    pub fn size(&self) -> usize {
        match self {
            Self::Noop
            | Self::WaitForRelease
            | Self::RepeatWhilePressed
            | Self::RepeatUntilCancelled
            | Self::End
            | Self::Unknown(_) => 1,
            Self::Wheel(_) | Self::HorizontalPan(_) => 2,
            Self::Move { .. } => 5,
            _ => 3,
        }
    }

    /// Encodes the item.
    pub fn encode(&self) -> Vec<u8> {
        let w = |op: u8, v: u16| {
            let [h, l] = v.to_be_bytes();
            vec![op, h, l]
        };
        match *self {
            Self::Noop => vec![0x00],
            Self::WaitForRelease => vec![0x01],
            Self::RepeatWhilePressed => vec![0x02],
            Self::RepeatUntilCancelled => vec![0x03],
            Self::Wheel(d) => vec![0x20, d.to_be_bytes()[0]],
            Self::HorizontalPan(d) => vec![0x21, d.to_be_bytes()[0]],
            Self::Delay(ms) => w(0x40, ms),
            Self::ButtonsDown(m) => w(0x41, m),
            Self::ButtonsUp(m) => w(0x42, m),
            Self::KeyDown { modifiers, key } => vec![0x43, modifiers, key],
            Self::KeyUp { modifiers, key } => vec![0x44, modifiers, key],
            Self::ConsumerDown(u) => w(0x45, u),
            Self::ConsumerUp(u) => w(0x46, u),
            Self::Jump { sector, offset } => {
                vec![0x60, (offset & 0xFF) as u8, (sector & 0xFF) as u8]
            }
            Self::Move { x, y } => {
                let [xh, xl] = x.to_be_bytes();
                let [yh, yl] = y.to_be_bytes();
                vec![0x61, xh, xl, yh, yl]
            }
            Self::End => vec![0xFF],
            Self::Unknown(op) => vec![op],
        }
    }

    /// Short human description ("↓Ctrl+C", "50 ms", …).
    pub fn describe(&self) -> String {
        match *self {
            Self::Noop => "·".into(),
            Self::WaitForRelease => "[wait release]".into(),
            Self::RepeatWhilePressed => "[repeat while held]".into(),
            Self::RepeatUntilCancelled => "[repeat until cancelled]".into(),
            Self::Wheel(d) => format!("wheel {d:+}"),
            Self::HorizontalPan(d) => format!("pan {d:+}"),
            Self::Delay(ms) => format!("{ms} ms"),
            Self::ButtonsDown(m) => format!("↓{}", names::mouse_buttons_name(m)),
            Self::ButtonsUp(m) => format!("↑{}", names::mouse_buttons_name(m)),
            Self::KeyDown { modifiers, key } => format!("↓{}", names::key_combo(modifiers, key)),
            Self::KeyUp { modifiers, key } => format!("↑{}", names::key_combo(modifiers, key)),
            Self::ConsumerDown(u) => format!("↓{}", names::consumer_name(u)),
            Self::ConsumerUp(u) => format!("↑{}", names::consumer_name(u)),
            Self::Jump { sector, offset } => format!("→{sector:#x}:{offset:#x}"),
            Self::Move { x, y } => format!("move {x:+},{y:+}"),
            Self::End => "end".into(),
            Self::Unknown(op) => format!("?{op:02X}"),
        }
    }
}

/// Decodes one item at `data[i..]`; `None` when truncated.
pub fn decode_item(data: &[u8], i: usize) -> Option<MacroItem> {
    let op = *data.get(i)?;
    let u = |k: usize| -> Option<u16> {
        Some(u16::from_be_bytes([
            *data.get(i + k)?,
            *data.get(i + k + 1)?,
        ]))
    };
    let b = |k: usize| data.get(i + k).copied();
    Some(match op {
        0x00 => MacroItem::Noop,
        0x01 => MacroItem::WaitForRelease,
        0x02 => MacroItem::RepeatWhilePressed,
        0x03 => MacroItem::RepeatUntilCancelled,
        0x20 => MacroItem::Wheel(i8::from_be_bytes([b(1)?])),
        0x21 => MacroItem::HorizontalPan(i8::from_be_bytes([b(1)?])),
        0x40 => MacroItem::Delay(u(1)?),
        0x41 => MacroItem::ButtonsDown(u(1)?),
        0x42 => MacroItem::ButtonsUp(u(1)?),
        0x43 => MacroItem::KeyDown {
            modifiers: b(1)?,
            key: b(2)?,
        },
        0x44 => MacroItem::KeyUp {
            modifiers: b(1)?,
            key: b(2)?,
        },
        0x45 => MacroItem::ConsumerDown(u(1)?),
        0x46 => MacroItem::ConsumerUp(u(1)?),
        0x60 => MacroItem::Jump {
            offset: u16::from(b(1)?),
            sector: u16::from(b(2)?),
        },
        0x61 => MacroItem::Move {
            x: u(1)? as i16,
            y: u(3)? as i16,
        },
        0xFF => MacroItem::End,
        other => MacroItem::Unknown(other),
    })
}

/// Result of decoding inside one sector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Continuation {
    /// `End` or unknown opcode reached.
    Done,
    /// A jump to another location.
    Jump { sector: u16, offset: u16 },
    /// Ran into the end of the usable sector area (before the CRC).
    SectorEnd,
}

/// Decodes items from `body` (sector without CRC) starting at `start`.
pub fn decode_in_sector(
    body: &[u8],
    start: usize,
    out: &mut Vec<MacroItem>,
    limit: usize,
) -> Continuation {
    let mut i = start;
    while out.len() < limit {
        let Some(item) = decode_item(body, i) else {
            return Continuation::SectorEnd;
        };
        match item {
            MacroItem::Jump { sector, offset } => return Continuation::Jump { sector, offset },
            MacroItem::End | MacroItem::Unknown(_) => {
                out.push(item);
                return Continuation::Done;
            }
            _ => {}
        }
        out.push(item);
        i += item.size();
    }
    Continuation::Done
}

/// Reads and decodes the macro at `sector:offset` (read-only; follows jumps
/// and sector overflow up to a few times).
pub fn read_macro(
    ch: &mut Channel,
    idx: u8,
    sector_size: u16,
    sector: u16,
    offset: u16,
) -> Result<Vec<MacroItem>> {
    const MAX_ITEMS: usize = 512;
    let mut items = Vec::new();
    let (mut s, mut o) = (sector, usize::from(offset));
    for _ in 0..8 {
        let data = read_sector(ch, idx, s, sector_size)?;
        let body = &data[..data.len().saturating_sub(2)];
        match decode_in_sector(body, o, &mut items, MAX_ITEMS) {
            Continuation::Done => return Ok(items),
            Continuation::Jump { sector, offset } => {
                s = sector;
                o = usize::from(offset);
            }
            Continuation::SectorEnd => {
                s += 1;
                o = 0;
            }
        }
    }
    Ok(items)
}

/// One-line description of a macro.
pub fn describe(items: &[MacroItem]) -> String {
    items
        .iter()
        .filter(|i| !matches!(i, MacroItem::End))
        .map(MacroItem::describe)
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_describe() {
        let items = vec![
            MacroItem::KeyDown {
                modifiers: 1,
                key: 0x06,
            },
            MacroItem::Delay(50),
            MacroItem::KeyUp {
                modifiers: 1,
                key: 0x06,
            },
            MacroItem::ButtonsDown(1),
            MacroItem::ButtonsUp(1),
            MacroItem::Wheel(-1),
            MacroItem::Move { x: -5, y: 300 },
            MacroItem::ConsumerDown(0xE9),
            MacroItem::End,
        ];
        let bytes: Vec<u8> = items.iter().flat_map(|i| i.encode()).collect();
        let mut out = Vec::new();
        assert_eq!(
            decode_in_sector(&bytes, 0, &mut out, 100),
            Continuation::Done
        );
        assert_eq!(out, items);
        assert_eq!(describe(&out[..3]), "↓Ctrl+C 50 ms ↑Ctrl+C");
    }

    #[test]
    fn jump_and_overflow() {
        let mut out = Vec::new();
        let body = [0x40, 0x00, 0x0A, 0x60, 0x10, 0x07];
        assert_eq!(
            decode_in_sector(&body, 0, &mut out, 10),
            Continuation::Jump {
                sector: 7,
                offset: 0x10
            }
        );
        let mut out = Vec::new();
        assert_eq!(
            decode_in_sector(&[0x00, 0x40, 0x00], 0, &mut out, 10),
            Continuation::SectorEnd
        );
    }
}
