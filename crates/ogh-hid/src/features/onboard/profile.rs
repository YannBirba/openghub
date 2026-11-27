//! Onboard profile sector format ("G402 memory model", profile formats 1–5).
//!
//! Byte layout (libratbag `union hidpp20_internal_profile`, Solaar
//! `OnboardProfile.from_bytes`); multi-byte fields are little endian except
//! inside LED effects and button bindings:
//!
//! ```text
//!   0      report rate (period in ms)
//!   1      default DPI index      2  shift ("sniper") DPI index
//!   3..13  5 × DPI (u16 LE)
//!  13..16  profile / DPI indicator colour (RGB)
//!  16      power mode             17 angle snapping
//!  18..20  write counter (u16 LE) 20..28 reserved
//!  28..30  power-save timeout     30..32 power-off timeout (u16 LE)
//!  32..96  16 × button binding (4 bytes)
//!  96..160 16 × G-Shift button binding
//! 160..208 name, UTF-16LE, 24 code units (all 0xFF = no name)
//! 208..230 2 × LED effect (11 bytes)   230..252 2 × alternate LED effect
//! 252..N-2 unused / device specific (kept verbatim)
//! N-2..N   CRC-16/CCITT (big endian) of bytes 0..N-2
//! ```
//!
//! Button binding (Solaar `Button`, libratbag `hidpp20_button_binding`):
//! high nibble of byte 0 = behaviour: `0x0` macro (12-bit sector + u16 BE
//! offset), `0x8` send HID (`80 01 mask(u16 BE)` mouse buttons, `80 02 mod key`,
//! `80 03 usage(u16 BE)` consumer), `0x9` special function (`90 fn FF data`),
//! `FF FF FF FF` disabled.

use super::super::color_led::{LedEffect, Rgb};
use crate::crc;
use crate::error::{Error, Result};

/// Number of DPI levels in a profile.
pub const DPI_LEVELS: usize = 5;
/// Number of button slots stored per layer.
pub const BUTTON_SLOTS: usize = 16;
/// Number of LED effects per layer.
pub const LED_SLOTS: usize = 2;
/// Bytes used by the known part of the layout (before the tail and CRC).
pub const KNOWN_LEN: usize = 252;
/// Minimum sector size able to hold a profile.
pub const MIN_SECTOR_SIZE: usize = KNOWN_LEN + 2;

const OFF_DPI: usize = 3;
const OFF_COLOR: usize = 13;
const OFF_BUTTONS: usize = 32;
const OFF_GSHIFT: usize = 96;
const OFF_NAME: usize = 160;
const NAME_LEN: usize = 48;
const OFF_LEDS: usize = 208;
const OFF_ALT_LEDS: usize = 230;

/// Special functions (behaviour 0x9), libratbag `HIDPP20_BUTTON_SPECIAL_*`,
/// Solaar `ButtonFunctions`.
pub mod special {
    pub const NO_ACTION: u8 = 0x00;
    pub const TILT_LEFT: u8 = 0x01;
    pub const TILT_RIGHT: u8 = 0x02;
    pub const NEXT_DPI: u8 = 0x03;
    pub const PREV_DPI: u8 = 0x04;
    pub const CYCLE_DPI: u8 = 0x05;
    pub const DEFAULT_DPI: u8 = 0x06;
    pub const SHIFT_DPI: u8 = 0x07;
    pub const NEXT_PROFILE: u8 = 0x08;
    pub const PREV_PROFILE: u8 = 0x09;
    pub const CYCLE_PROFILE: u8 = 0x0A;
    pub const G_SHIFT: u8 = 0x0B;
    pub const BATTERY_STATUS: u8 = 0x0C;
    pub const PROFILE_SELECT: u8 = 0x0D;
    pub const MODE_SWITCH: u8 = 0x0E;
    pub const HOST_BUTTON: u8 = 0x0F;
    pub const SCROLL_DOWN: u8 = 0x10;
    pub const SCROLL_UP: u8 = 0x11;

    /// User-facing label (wording close to G HUB's assignment names).
    pub fn label(code: u8) -> &'static str {
        match code {
            NO_ACTION => "Disabled",
            TILT_LEFT => "Scroll Left",
            TILT_RIGHT => "Scroll Right",
            NEXT_DPI => "DPI Up",
            PREV_DPI => "DPI Down",
            CYCLE_DPI => "DPI Cycle",
            DEFAULT_DPI => "DPI Default",
            SHIFT_DPI => "DPI Shift",
            NEXT_PROFILE => "Next Profile",
            PREV_PROFILE => "Previous Profile",
            CYCLE_PROFILE => "Profile Cycle",
            G_SHIFT => "G-Shift",
            BATTERY_STATUS => "Battery Status",
            PROFILE_SELECT => "Profile Select",
            MODE_SWITCH => "Mode Switch",
            HOST_BUTTON => "Host Switch",
            SCROLL_DOWN => "Scroll Down",
            SCROLL_UP => "Scroll Up",
            _ => "Unknown function",
        }
    }

    /// Name of a special function code.
    pub fn name(code: u8) -> &'static str {
        match code {
            NO_ACTION => "NoAction",
            TILT_LEFT => "TiltLeft",
            TILT_RIGHT => "TiltRight",
            NEXT_DPI => "NextDpi",
            PREV_DPI => "PreviousDpi",
            CYCLE_DPI => "CycleDpi",
            DEFAULT_DPI => "DefaultDpi",
            SHIFT_DPI => "ShiftDpi",
            NEXT_PROFILE => "NextProfile",
            PREV_PROFILE => "PreviousProfile",
            CYCLE_PROFILE => "CycleProfile",
            G_SHIFT => "GShift",
            BATTERY_STATUS => "BatteryStatus",
            PROFILE_SELECT => "ProfileSelect",
            MODE_SWITCH => "ModeSwitch",
            HOST_BUTTON => "HostButton",
            SCROLL_DOWN => "ScrollDown",
            SCROLL_UP => "ScrollUp",
            _ => "Unknown",
        }
    }
}

/// One button binding (4 bytes on the wire).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ButtonBinding {
    /// `FF FF FF FF`.
    Disabled,
    /// Mouse button bitmask (bit 0 = button 1 / left).
    MouseButtons(u16),
    /// Keyboard key (HID usage on page 0x07) with modifier bitmask.
    Key { modifiers: u8, key: u8 },
    /// Consumer-control usage (page 0x0C).
    Consumer(u16),
    /// Special function (see [`special`]); `data` is e.g. a profile number.
    Special { function: u8, data: u8 },
    /// Onboard macro at `sector:offset`.
    Macro { sector: u16, offset: u16 },
    /// Anything else, kept verbatim.
    Raw([u8; 4]),
}

impl ButtonBinding {
    /// Mouse button `n` (1-based).
    pub fn mouse_button(n: u8) -> Self {
        Self::MouseButtons(
            1u16.checked_shl(u32::from(n.saturating_sub(1)))
                .unwrap_or(0),
        )
    }

    /// User-facing description, e.g. `Back`, `Key Ctrl+F5`, `DPI Shift`,
    /// `Macro @6:0x42`.
    pub fn describe(&self) -> String {
        match *self {
            Self::Disabled => "Disabled".into(),
            Self::MouseButtons(m) => crate::names::mouse_buttons_name(m),
            Self::Key { modifiers, key } => {
                format!("Key {}", crate::names::key_combo(modifiers, key))
            }
            Self::Consumer(u) => crate::names::consumer_name(u),
            Self::Special { function, data } => match function {
                special::PROFILE_SELECT => format!("Profile {data}"),
                f => special::label(f).to_string(),
            },
            Self::Macro { sector, offset } => format!("Macro @{sector}:0x{offset:02X}"),
            Self::Raw(b) => format!("Raw {b:02X?}"),
        }
    }

    /// Decodes 4 bytes (lossless: unexpected forms become [`ButtonBinding::Raw`]).
    pub fn decode(b: [u8; 4]) -> Self {
        match b {
            [0xFF, 0xFF, 0xFF, 0xFF] => Self::Disabled,
            [0x80, 0x01, h, l] => Self::MouseButtons(u16::from_be_bytes([h, l])),
            [0x80, 0x02, modifiers, key] => Self::Key { modifiers, key },
            [0x80, 0x03, h, l] => Self::Consumer(u16::from_be_bytes([h, l])),
            [0x90, function, 0xFF, data] => Self::Special { function, data },
            [b0, b1, h, l] if b0 >> 4 == 0 => Self::Macro {
                sector: (u16::from(b0 & 0x0F) << 8) | u16::from(b1),
                offset: u16::from_be_bytes([h, l]),
            },
            other => Self::Raw(other),
        }
    }

    /// Encodes to 4 bytes.
    pub fn encode(&self) -> [u8; 4] {
        match *self {
            Self::Disabled => [0xFF; 4],
            Self::MouseButtons(m) => {
                let [h, l] = m.to_be_bytes();
                [0x80, 0x01, h, l]
            }
            Self::Key { modifiers, key } => [0x80, 0x02, modifiers, key],
            Self::Consumer(u) => {
                let [h, l] = u.to_be_bytes();
                [0x80, 0x03, h, l]
            }
            Self::Special { function, data } => [0x90, function, 0xFF, data],
            Self::Macro { sector, offset } => {
                let [h, l] = offset.to_be_bytes();
                [((sector >> 8) & 0x0F) as u8, (sector & 0xFF) as u8, h, l]
            }
            Self::Raw(b) => b,
        }
    }
}

/// A decoded onboard profile.
///
/// Equality ignores the private cache of the original name bytes and the
/// 0xFF padding of `tail`.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct OnboardProfile {
    /// Report period in ms (1 = 1000 Hz).
    pub report_rate_ms: u8,
    pub default_dpi_index: u8,
    pub shift_dpi_index: u8,
    pub dpi: [u16; DPI_LEVELS],
    pub color: Rgb,
    pub power_mode: u8,
    pub angle_snapping: u8,
    pub write_count: u16,
    pub reserved: [u8; 8],
    pub powersave_timeout: u16,
    pub poweroff_timeout: u16,
    /// 16 slots; devices use the first `button_count` ones.
    pub buttons: Vec<ButtonBinding>,
    /// G-Shift layer, 16 slots.
    pub gshift_buttons: Vec<ButtonBinding>,
    /// `None` when the name area is blank (all 0xFF).
    pub name: Option<String>,
    pub leds: [LedEffect; LED_SLOTS],
    pub alt_leds: [LedEffect; LED_SLOTS],
    /// Bytes between the known layout and the CRC, kept verbatim.
    pub tail: Vec<u8>,
    /// Original name bytes, reused when `name` is unchanged (lossless writes).
    #[serde(skip)]
    name_raw: Vec<u8>,
    /// Original LED bytes (208..252), reused for unchanged effects so that
    /// unmodelled bytes such as the Fixed ramp survive a rewrite.
    #[serde(skip)]
    leds_raw: Vec<u8>,
}

impl PartialEq for OnboardProfile {
    fn eq(&self, o: &Self) -> bool {
        self.report_rate_ms == o.report_rate_ms
            && self.default_dpi_index == o.default_dpi_index
            && self.shift_dpi_index == o.shift_dpi_index
            && self.dpi == o.dpi
            && self.color == o.color
            && self.power_mode == o.power_mode
            && self.angle_snapping == o.angle_snapping
            && self.write_count == o.write_count
            && self.reserved == o.reserved
            && self.powersave_timeout == o.powersave_timeout
            && self.poweroff_timeout == o.poweroff_timeout
            && self.buttons == o.buttons
            && self.gshift_buttons == o.gshift_buttons
            && self.name == o.name
            && self.leds == o.leds
            && self.alt_leds == o.alt_leds
            && trim_ff(&self.tail) == trim_ff(&o.tail)
    }
}

/// The tail is padded with 0xFF on write, so padding is not significant.
fn trim_ff(b: &[u8]) -> &[u8] {
    let end = b.iter().rposition(|x| *x != 0xFF).map_or(0, |i| i + 1);
    &b[..end]
}

impl Eq for OnboardProfile {}

fn decode_name(raw: &[u8]) -> Option<String> {
    if raw.iter().all(|b| *b == 0xFF) {
        return None;
    }
    let units: Vec<u16> = raw
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|u| *u != 0 && *u != 0xFFFF)
        .collect();
    Some(String::from_utf16_lossy(&units))
}

fn encode_name(name: &Option<String>) -> Vec<u8> {
    match name {
        None => vec![0xFF; NAME_LEN],
        Some(s) => {
            let mut out = Vec::with_capacity(NAME_LEN);
            for u in s.encode_utf16().take(NAME_LEN / 2) {
                out.extend_from_slice(&u.to_le_bytes());
            }
            out.resize(NAME_LEN, 0);
            out
        }
    }
}

fn le16(d: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([d[i], d[i + 1]])
}

fn bindings(d: &[u8], off: usize) -> Vec<ButtonBinding> {
    (0..BUTTON_SLOTS)
        .map(|i| {
            let o = off + 4 * i;
            ButtonBinding::decode([d[o], d[o + 1], d[o + 2], d[o + 3]])
        })
        .collect()
}

fn led(d: &[u8], off: usize) -> LedEffect {
    let mut b = [0u8; 11];
    b.copy_from_slice(&d[off..off + 11]);
    LedEffect::from_bytes(&b)
}

impl OnboardProfile {
    /// Parses a full sector, verifying its CRC.
    pub fn parse(sector: &[u8]) -> Result<Self> {
        crc::check_sector(sector).map_err(|(stored, computed)| Error::Crc { stored, computed })?;
        Self::parse_unchecked(sector)
    }

    /// Parses a full sector without checking the CRC.
    pub fn parse_unchecked(d: &[u8]) -> Result<Self> {
        if d.len() < MIN_SECTOR_SIZE {
            return Err(Error::Protocol(format!(
                "profile sector too small: {} < {MIN_SECTOR_SIZE}",
                d.len()
            )));
        }
        let mut dpi = [0u16; DPI_LEVELS];
        for (i, v) in dpi.iter_mut().enumerate() {
            *v = le16(d, OFF_DPI + 2 * i);
        }
        let mut reserved = [0u8; 8];
        reserved.copy_from_slice(&d[20..28]);
        let name_raw = d[OFF_NAME..OFF_NAME + NAME_LEN].to_vec();
        Ok(Self {
            report_rate_ms: d[0],
            default_dpi_index: d[1],
            shift_dpi_index: d[2],
            dpi,
            color: Rgb::new(d[OFF_COLOR], d[OFF_COLOR + 1], d[OFF_COLOR + 2]),
            power_mode: d[16],
            angle_snapping: d[17],
            write_count: le16(d, 18),
            reserved,
            powersave_timeout: le16(d, 28),
            poweroff_timeout: le16(d, 30),
            buttons: bindings(d, OFF_BUTTONS),
            gshift_buttons: bindings(d, OFF_GSHIFT),
            name: decode_name(&name_raw),
            leds: [led(d, OFF_LEDS), led(d, OFF_LEDS + 11)],
            alt_leds: [led(d, OFF_ALT_LEDS), led(d, OFF_ALT_LEDS + 11)],
            tail: d[KNOWN_LEN..d.len() - 2].to_vec(),
            name_raw,
            leds_raw: d[OFF_LEDS..KNOWN_LEN].to_vec(),
        })
    }

    /// Serializes to a sector of `sector_size` bytes with a valid CRC.
    pub fn to_sector(&self, sector_size: usize) -> Result<Vec<u8>> {
        if sector_size < MIN_SECTOR_SIZE {
            return Err(Error::InvalidArgument(format!(
                "sector size {sector_size} < {MIN_SECTOR_SIZE}"
            )));
        }
        if self.buttons.len() > BUTTON_SLOTS || self.gshift_buttons.len() > BUTTON_SLOTS {
            return Err(Error::InvalidArgument(
                "more than 16 button bindings".into(),
            ));
        }
        let mut d = vec![0xFFu8; sector_size];
        d[0] = self.report_rate_ms;
        d[1] = self.default_dpi_index;
        d[2] = self.shift_dpi_index;
        for (i, v) in self.dpi.iter().enumerate() {
            d[OFF_DPI + 2 * i..OFF_DPI + 2 * i + 2].copy_from_slice(&v.to_le_bytes());
        }
        d[OFF_COLOR..OFF_COLOR + 3].copy_from_slice(&[self.color.r, self.color.g, self.color.b]);
        d[16] = self.power_mode;
        d[17] = self.angle_snapping;
        d[18..20].copy_from_slice(&self.write_count.to_le_bytes());
        d[20..28].copy_from_slice(&self.reserved);
        d[28..30].copy_from_slice(&self.powersave_timeout.to_le_bytes());
        d[30..32].copy_from_slice(&self.poweroff_timeout.to_le_bytes());
        for (layer, off) in [
            (&self.buttons, OFF_BUTTONS),
            (&self.gshift_buttons, OFF_GSHIFT),
        ] {
            for (i, b) in layer.iter().enumerate() {
                d[off + 4 * i..off + 4 * i + 4].copy_from_slice(&b.encode());
            }
        }
        let name = if decode_name(&self.name_raw) == self.name && self.name_raw.len() == NAME_LEN {
            self.name_raw.clone()
        } else {
            encode_name(&self.name)
        };
        d[OFF_NAME..OFF_NAME + NAME_LEN].copy_from_slice(&name);
        for (slot, e) in self.leds.iter().chain(self.alt_leds.iter()).enumerate() {
            let off = OFF_LEDS + 11 * slot;
            let raw = self
                .leds_raw
                .get(11 * slot..11 * slot + 11)
                .and_then(|r| <[u8; 11]>::try_from(r).ok())
                .filter(|r| LedEffect::from_bytes(r) == *e);
            d[off..off + 11].copy_from_slice(&raw.unwrap_or_else(|| e.to_bytes()));
        }
        let tail_room = sector_size - 2 - KNOWN_LEN;
        let n = self.tail.len().min(tail_room);
        d[KNOWN_LEN..KNOWN_LEN + n].copy_from_slice(&self.tail[..n]);
        crc::seal_sector(&mut d);
        Ok(d)
    }

    /// Sets the effect of LED slot `slot` (the device's `slot`-th lighting
    /// zone). The profile holds [`LED_SLOTS`] effects: any other slot does
    /// not fit and is refused with [`Error::TooLarge`], the profile being
    /// left unchanged.
    pub fn set_led(&mut self, slot: usize, effect: LedEffect) -> Result<()> {
        let led = self.leds.get_mut(slot).ok_or_else(|| {
            Error::TooLarge(format!("LED effect {slot}: a profile holds {LED_SLOTS}"))
        })?;
        *led = effect;
        Ok(())
    }

    /// Report rate in Hz.
    pub fn report_rate_hz(&self) -> u32 {
        1000 / u32::from(self.report_rate_ms.max(1))
    }

    /// A blank profile with sane defaults (all buttons disabled, LEDs off).
    pub fn blank() -> Self {
        Self {
            report_rate_ms: 1,
            default_dpi_index: 0,
            shift_dpi_index: 0,
            dpi: [800, 1600, 0, 0, 0],
            color: Rgb::default(),
            power_mode: 0,
            angle_snapping: 0,
            write_count: 0,
            reserved: [0xFF; 8],
            powersave_timeout: 0xFFFF,
            poweroff_timeout: 0xFFFF,
            buttons: vec![ButtonBinding::Disabled; BUTTON_SLOTS],
            gshift_buttons: vec![ButtonBinding::Disabled; BUTTON_SLOTS],
            name: None,
            leds: [LedEffect::Off; LED_SLOTS],
            alt_leds: [LedEffect::Off; LED_SLOTS],
            tail: Vec::new(),
            name_raw: Vec::new(),
            leds_raw: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_roundtrip() {
        let all = [
            ButtonBinding::Disabled,
            ButtonBinding::mouse_button(1),
            ButtonBinding::mouse_button(5),
            ButtonBinding::Key {
                modifiers: 0x01,
                key: 0x06,
            },
            ButtonBinding::Consumer(0x00E9),
            ButtonBinding::Special {
                function: special::G_SHIFT,
                data: 0,
            },
            ButtonBinding::Macro {
                sector: 0x0103,
                offset: 0x0040,
            },
            ButtonBinding::Raw([0x80, 0x00, 0x12, 0x34]),
        ];
        for b in all {
            assert_eq!(ButtonBinding::decode(b.encode()), b, "{b:?}");
        }
        assert_eq!(
            ButtonBinding::mouse_button(1).encode(),
            [0x80, 0x01, 0x00, 0x01]
        );
        assert_eq!(
            ButtonBinding::mouse_button(4).encode(),
            [0x80, 0x01, 0x00, 0x08]
        );
    }

    #[test]
    fn name_handling() {
        assert_eq!(decode_name(&[0xFF; 48]), None);
        let enc = encode_name(&Some("Jeu é".into()));
        assert_eq!(enc.len(), 48);
        assert_eq!(decode_name(&enc).as_deref(), Some("Jeu é"));
        let long = "x".repeat(40);
        assert_eq!(
            decode_name(&encode_name(&Some(long))).map(|s| s.len()),
            Some(24)
        );
    }

    #[test]
    fn blank_roundtrip_255_and_256() {
        for size in [255usize, 256] {
            let mut p = OnboardProfile::blank();
            p.name = Some("Test".into());
            let s = p.to_sector(size).unwrap();
            assert_eq!(s.len(), size);
            let q = OnboardProfile::parse(&s).unwrap();
            assert_eq!(q.to_sector(size).unwrap(), s);
            assert_eq!(q.name.as_deref(), Some("Test"));
        }
        assert!(OnboardProfile::blank().to_sector(200).is_err());
    }

    /// F-ONB-11: an effect for a zone beyond the profile's LED slots does
    /// not fit and leaves the profile as it was.
    #[test]
    fn led_beyond_the_slots_is_refused() {
        let mut p = OnboardProfile::blank();
        let red = LedEffect::Fixed { color: Rgb::new(255, 0, 0) };
        p.set_led(1, red).unwrap();
        assert_eq!(p.leds, [LedEffect::Off, red]);
        let before = p.clone();
        assert!(matches!(p.set_led(LED_SLOTS, red), Err(Error::TooLarge(_))));
        assert_eq!(p, before);
        let back = OnboardProfile::parse(&p.to_sector(255).unwrap()).unwrap();
        assert_eq!(back.leds, [LedEffect::Off, red], "stored in the sector");
    }

    #[test]
    fn crc_is_enforced() {
        let mut s = OnboardProfile::blank().to_sector(255).unwrap();
        s[5] ^= 0x40;
        assert!(matches!(OnboardProfile::parse(&s), Err(Error::Crc { .. })));
        assert!(OnboardProfile::parse_unchecked(&s).is_ok());
    }

    #[test]
    fn unchanged_led_ramp_preserved() {
        let mut s = OnboardProfile::blank().to_sector(256).unwrap();
        s[208..212].copy_from_slice(&[0x01, 0x2D, 0x7D, 0x99]);
        s[212] = 0x02; // ramp NO
        crc::seal_sector(&mut s);
        let mut p = OnboardProfile::parse(&s).unwrap();
        assert_eq!(p.to_sector(256).unwrap(), s);
        p.leds[0] = LedEffect::Off;
        assert_eq!(p.to_sector(256).unwrap()[208..219], [0; 11]);
    }

    #[test]
    fn unchanged_name_bytes_preserved() {
        let mut s = OnboardProfile::blank().to_sector(255).unwrap();
        // "AB" followed by 0xFFFF padding (not what we would write ourselves)
        s[160..164].copy_from_slice(&[b'A', 0, b'B', 0]);
        crc::seal_sector(&mut s);
        let p = OnboardProfile::parse(&s).unwrap();
        assert_eq!(p.name.as_deref(), Some("AB"));
        assert_eq!(p.to_sector(255).unwrap(), s);
    }
}
