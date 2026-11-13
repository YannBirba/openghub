//! Feature 0x8070 ColorLedEffects (+ the 11-byte LED effect encoding shared
//! with onboard profiles).
//!
//! The G502 HERO (046d:c08b, firmware U1 27.03.B0010) exposes **0x8070 v3**,
//! not 0x8071 — confirmed by a read-only probe of the real device
//! (`docs/evidence/g502-probe.md`). Its two zones (PRIMARY, LOGO) report the
//! effect ids `[0x00, 0x01, 0x0A, 0x03]`, i.e. Off, Fixed, **Breathing**
//! (0x0A) and **Cycle** (0x03) per libratbag `HIDPP20_COLOR_LED_ZONE_EFFECT_*`
//! and Solaar `LEDEffects` (G HUB merely lists them as OFF, FIXED, CYCLE,
//! BREATHING). Effects are therefore always resolved by id → index through
//! `getZoneEffectInfo`, never by assuming index == id.
//!
//! `getZoneEffect` (fn 14) is only usable when `getInfo` ext caps bit 0 is set
//! (libratbag `HIDPP20_COLOR_LED_INFO_EXT_CAP_HAS_ZONE_EFFECT`, Solaar
//! `readable`). On the G502 HERO the current effect could not be read back,
//! so [`crate::Device`] falls back to the last effect it set, or to the
//! active onboard profile's LEDs in onboard mode.
//!
//! Functions (libratbag `CMD_COLOR_LED_EFFECTS_*`, Solaar `LEDEffectsInfo`):
//! * fn 0  `getInfo` → `zoneCount, nvCaps (u16), extCaps (u16)`
//! * fn 1  `getZoneInfo(zone)` → `zone, location (u16), effectCount, persistencyCaps`
//! * fn 2  `getZoneEffectInfo(zone, effectIndex)` → `zone, index, effectId (u16), caps (u16), period (u16)`
//! * fn 3  `setZoneEffect(zone, effectIndex, params[10], persistence)`
//! * fn 14 `getZoneEffect(zone)` → `zone, effectIndex, params[10]` (when extCaps bit 0)
//!
//! `setZoneEffect` takes the *index* of the effect in the zone's list (Solaar
//! `LEDZoneInfo.to_command`), while onboard profiles store the effect *id*.
//! Parameter layouts (offsets inside the 10 parameter bytes), from libratbag
//! `struct hidpp20_internal_led` and Solaar `LEDEffects`:
//! * Fixed (0x01): `r g b ramp`
//! * Cycle (0x03): `_ _ _ _ _ period(u16 BE) intensity`
//! * Breathing (0x0A): `r g b period(u16 BE) waveform intensity`
//!
//! Intensity is 1..=100 %, 0 meaning 100 %.

use super::{be16, byte, call};
use crate::error::{Error, Result};
use crate::hidpp::Channel;

/// Effect ids (feature 0x8070 / onboard profile LED mode byte).
pub mod effect_id {
    pub const OFF: u8 = 0x00;
    pub const FIXED: u8 = 0x01;
    pub const PULSE: u8 = 0x02;
    pub const CYCLE: u8 = 0x03;
    pub const WAVE: u8 = 0x04;
    pub const STARLIGHT: u8 = 0x05;
    pub const LIGHT_ON_PRESS: u8 = 0x06;
    pub const AUDIO_VISUALIZER: u8 = 0x07;
    pub const BOOT_UP: u8 = 0x08;
    pub const DEMO: u8 = 0x09;
    pub const BREATHING: u8 = 0x0A;
    pub const RIPPLE: u8 = 0x0B;
    pub const CUSTOM: u8 = 0x0C;
}

/// Ramp byte of the Fixed effect (byte 3 of the parameters). Values from
/// Solaar `LedRampChoice` (`Default=0, Yes=1, No=2`). The real G502 HERO in
/// G HUB host mode reports `NO` (instant colour change).
pub mod ramp {
    pub const DEFAULT: u8 = 0;
    pub const YES: u8 = 1;
    pub const NO: u8 = 2;
}

/// 24-bit colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }
    /// `#RRGGBB`.
    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
}

/// A LED effect with decoded parameters. Anything this crate does not model
/// (or that carries unexpected bytes) is kept verbatim in [`LedEffect::Raw`],
/// so decode → encode is always lossless.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum LedEffect {
    Off,
    Fixed {
        color: Rgb,
    },
    /// Colour cycle. `intensity` 1..=100, 0 = 100 %.
    Cycle {
        period_ms: u16,
        intensity: u8,
    },
    /// Breathing. `waveform` 0 = default; `intensity` 1..=100, 0 = 100 %.
    Breathing {
        color: Rgb,
        period_ms: u16,
        waveform: u8,
        intensity: u8,
    },
    Raw {
        effect_id: u8,
        params: [u8; 10],
    },
}

impl LedEffect {
    /// Effect id (onboard-profile mode byte / 0x8070 effect id).
    pub fn effect_id(&self) -> u8 {
        match self {
            Self::Off => effect_id::OFF,
            Self::Fixed { .. } => effect_id::FIXED,
            Self::Cycle { .. } => effect_id::CYCLE,
            Self::Breathing { .. } => effect_id::BREATHING,
            Self::Raw { effect_id, .. } => *effect_id,
        }
    }

    /// The 10 parameter bytes.
    pub fn params(&self) -> [u8; 10] {
        let mut p = [0u8; 10];
        match *self {
            Self::Off => {}
            Self::Fixed { color } => p[..3].copy_from_slice(&[color.r, color.g, color.b]),
            Self::Cycle {
                period_ms,
                intensity,
            } => {
                p[5..7].copy_from_slice(&period_ms.to_be_bytes());
                p[7] = intensity;
            }
            Self::Breathing {
                color,
                period_ms,
                waveform,
                intensity,
            } => {
                p[..3].copy_from_slice(&[color.r, color.g, color.b]);
                p[3..5].copy_from_slice(&period_ms.to_be_bytes());
                p[5] = waveform;
                p[6] = intensity;
            }
            Self::Raw { params, .. } => p = params,
        }
        p
    }

    /// Parameters with an explicit ramp byte (only meaningful for `Fixed`;
    /// other effects are returned unchanged).
    pub fn with_ramp(&self, ramp: u8) -> [u8; 10] {
        let mut p = self.params();
        if matches!(self, Self::Fixed { .. }) {
            p[3] = ramp;
        }
        p
    }

    /// Decodes an effect id + 10 parameter bytes (shorter input is zero-padded).
    pub fn decode(id: u8, params: &[u8]) -> Self {
        let mut p = [0u8; 10];
        let n = params.len().min(10);
        p[..n].copy_from_slice(&params[..n]);
        let zero = |r: std::ops::Range<usize>| p[r].iter().all(|b| *b == 0);
        let rgb = Rgb::new(p[0], p[1], p[2]);
        let decoded = match id {
            effect_id::OFF if zero(0..10) => Some(Self::Off),
            // byte 3 is the ramp (see [`ramp`]); it is not part of `Fixed`.
            effect_id::FIXED if zero(4..10) => Some(Self::Fixed { color: rgb }),
            effect_id::CYCLE if zero(0..5) && zero(8..10) => Some(Self::Cycle {
                period_ms: u16::from_be_bytes([p[5], p[6]]),
                intensity: p[7],
            }),
            effect_id::BREATHING if zero(7..10) => Some(Self::Breathing {
                color: rgb,
                period_ms: u16::from_be_bytes([p[3], p[4]]),
                waveform: p[5],
                intensity: p[6],
            }),
            _ => None,
        };
        decoded.unwrap_or(Self::Raw {
            effect_id: id,
            params: p,
        })
    }

    /// 11-byte form used in onboard profiles: `id, params[10]`.
    pub fn to_bytes(&self) -> [u8; 11] {
        let mut out = [0u8; 11];
        out[0] = self.effect_id();
        out[1..].copy_from_slice(&self.params());
        out
    }

    /// Parses the 11-byte onboard-profile form.
    pub fn from_bytes(b: &[u8; 11]) -> Self {
        Self::decode(b[0], &b[1..])
    }
}

/// Zone location codes (libratbag `enum hidpp20_color_led_location`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ZoneLocation {
    Undefined,
    Primary,
    Logo,
    Left,
    Right,
    Combined,
    PrimaryN(u8),
    Other(u16),
}

impl From<u16> for ZoneLocation {
    fn from(v: u16) -> Self {
        match v {
            0 => Self::Undefined,
            1 => Self::Primary,
            2 => Self::Logo,
            3 => Self::Left,
            4 => Self::Right,
            5 => Self::Combined,
            6..=11 => Self::PrimaryN((v - 5) as u8),
            o => Self::Other(o),
        }
    }
}

impl From<ZoneLocation> for u16 {
    fn from(l: ZoneLocation) -> u16 {
        match l {
            ZoneLocation::Undefined => 0,
            ZoneLocation::Primary => 1,
            ZoneLocation::Logo => 2,
            ZoneLocation::Left => 3,
            ZoneLocation::Right => 4,
            ZoneLocation::Combined => 5,
            ZoneLocation::PrimaryN(n) => 5 + u16::from(n),
            ZoneLocation::Other(o) => o,
        }
    }
}

/// `getInfo` reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LedInfo {
    pub zone_count: u8,
    pub nv_caps: u16,
    pub ext_caps: u16,
}

impl LedInfo {
    /// `getZoneEffect` (fn 14) is *advertised*. Note: the real G502 HERO
    /// (0x8070 v3, ext caps 0) answers fn 14 correctly anyway, so callers
    /// should simply try it and fall back on error.
    pub fn can_read_effect(&self) -> bool {
        self.ext_caps & 0x01 != 0
    }
}

/// `getZoneInfo` reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ZoneInfo {
    pub index: u8,
    pub location: ZoneLocation,
    pub effect_count: u8,
    pub persistency_caps: u8,
}

/// `getZoneEffectInfo` reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EffectInfo {
    pub zone: u8,
    pub index: u8,
    pub effect_id: u16,
    pub capabilities: u16,
    pub period: u16,
}

/// `getInfo`.
pub fn info(ch: &mut Channel, idx: u8) -> Result<LedInfo> {
    let p = call(ch, idx, 0, &[])?;
    Ok(LedInfo {
        zone_count: byte(&p, 0)?,
        nv_caps: be16(&p, 1)?,
        ext_caps: be16(&p, 3)?,
    })
}

/// `getZoneInfo`.
pub fn zone_info(ch: &mut Channel, idx: u8, zone: u8) -> Result<ZoneInfo> {
    let p = call(ch, idx, 1, &[zone])?;
    Ok(ZoneInfo {
        index: byte(&p, 0)?,
        location: be16(&p, 1)?.into(),
        effect_count: byte(&p, 3)?,
        persistency_caps: byte(&p, 4)?,
    })
}

/// `getZoneEffectInfo`.
pub fn effect_info(ch: &mut Channel, idx: u8, zone: u8, effect_index: u8) -> Result<EffectInfo> {
    let p = call(ch, idx, 2, &[zone, effect_index])?;
    Ok(EffectInfo {
        zone: byte(&p, 0)?,
        index: byte(&p, 1)?,
        effect_id: be16(&p, 2)?,
        capabilities: be16(&p, 4)?,
        period: be16(&p, 6)?,
    })
}

/// `setZoneEffect`. `persist = true` asks the device to also store the effect
/// in non-volatile memory (byte 12 = 1, as libratbag does).
pub fn set_zone_effect(
    ch: &mut Channel,
    idx: u8,
    zone: u8,
    effect_index: u8,
    params: &[u8; 10],
    persist: bool,
) -> Result<()> {
    let mut p = [0u8; 13];
    p[0] = zone;
    p[1] = effect_index;
    p[2..12].copy_from_slice(params);
    p[12] = u8::from(persist);
    call(ch, idx, 3, &p).map(|_| ())
}

/// `getZoneEffect` → `(effect index, params)`.
pub fn get_zone_effect(ch: &mut Channel, idx: u8, zone: u8) -> Result<(u8, [u8; 10])> {
    let p = call(ch, idx, 14, &[zone])?;
    if byte(&p, 0)? != zone {
        return Err(Error::Protocol(
            "getZoneEffect answered for another zone".into(),
        ));
    }
    let mut params = [0u8; 10];
    let src = p.get(2..12).unwrap_or_default();
    params[..src.len()].copy_from_slice(src);
    Ok((byte(&p, 1)?, params))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_decode_known() {
        let cases = [
            LedEffect::Off,
            LedEffect::Fixed {
                color: Rgb::new(0, 0xAA, 0xFF),
            },
            LedEffect::Cycle {
                period_ms: 10_000,
                intensity: 100,
            },
            LedEffect::Breathing {
                color: Rgb::new(1, 2, 3),
                period_ms: 3000,
                waveform: 0,
                intensity: 0,
            },
        ];
        for c in cases {
            let b = c.to_bytes();
            assert_eq!(LedEffect::from_bytes(&b), c);
        }
        let b = LedEffect::Cycle {
            period_ms: 0x1388,
            intensity: 0x64,
        }
        .to_bytes();
        assert_eq!(b, [3, 0, 0, 0, 0, 0, 0x13, 0x88, 0x64, 0, 0]);
    }

    #[test]
    fn unknown_bytes_are_preserved() {
        let raw = [0xFF; 11];
        let e = LedEffect::from_bytes(&raw);
        assert!(matches!(
            e,
            LedEffect::Raw {
                effect_id: 0xFF,
                ..
            }
        ));
        assert_eq!(e.to_bytes(), raw);
        // fixed with a ramp byte decodes as Fixed (the ramp is not modelled)
        let raw = [1, 0x2D, 0x7D, 0x99, ramp::NO, 0, 0, 0, 0, 0, 0];
        assert_eq!(
            LedEffect::from_bytes(&raw),
            LedEffect::Fixed {
                color: Rgb::new(0x2D, 0x7D, 0x99)
            }
        );
        assert_eq!(
            LedEffect::Fixed {
                color: Rgb::new(0x2D, 0x7D, 0x99)
            }
            .with_ramp(ramp::NO),
            [0x2D, 0x7D, 0x99, 2, 0, 0, 0, 0, 0, 0]
        );
        // anything else non-zero stays raw (lossless)
        let raw = [1, 9, 9, 9, 2, 1, 0, 0, 0, 0, 0];
        assert_eq!(LedEffect::from_bytes(&raw).to_bytes(), raw);
    }

    #[test]
    fn locations() {
        for v in 0u16..14 {
            assert_eq!(u16::from(ZoneLocation::from(v)), v);
        }
    }
}
