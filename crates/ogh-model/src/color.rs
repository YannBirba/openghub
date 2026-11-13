//! Colours as used by lighting effects and palettes.

use serde::{Deserialize, Serialize};

/// RGBA colour with components in `[0, 1]`.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Rgba {
    /// Red.
    #[serde(serialize_with = "crate::num::f64_whole")]
    pub red: f64,
    /// Green.
    #[serde(serialize_with = "crate::num::f64_whole")]
    pub green: f64,
    /// Blue.
    #[serde(serialize_with = "crate::num::f64_whole")]
    pub blue: f64,
    /// Alpha.
    #[serde(serialize_with = "crate::num::f64_whole")]
    pub alpha: f64,
}

/// A colour: either `{"hex": "#RRGGBB"}` or `{"rgba": {...}}`, plus an optional
/// palette `tag`. Both forms are observed (cards use `hex`, device state and
/// onboard profiles use `rgba`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Color {
    /// `#RRGGBB` form.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hex: Option<String>,
    /// Normalised RGBA form.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rgba: Option<Rgba>,
    /// Palette tag (often empty).
    pub tag: String,
}

/// Parses `#RRGGBB` (case-insensitive, `#` optional).
pub fn parse_hex(hex: &str) -> Option<[u8; 3]> {
    let h = hex.strip_prefix('#').unwrap_or(hex);
    if h.len() != 6 || !h.is_ascii() {
        return None;
    }
    let c = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    Some([c(0)?, c(2)?, c(4)?])
}

fn unit_to_u8(v: f64) -> u8 {
    // Clamped to [0, 255] before the conversion, so the cast cannot truncate.
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

impl Color {
    /// Colour from 8-bit components, in `hex` form (lower-case, as G HUB writes it).
    pub fn from_rgb8(r: u8, g: u8, b: u8) -> Self {
        Self {
            hex: Some(format!("#{r:02x}{g:02x}{b:02x}")),
            rgba: None,
            tag: String::new(),
        }
    }

    /// 8-bit RGB value. `hex` wins when both forms are present.
    pub fn to_rgb8(&self) -> Option<[u8; 3]> {
        if let Some(h) = &self.hex {
            return parse_hex(h);
        }
        self.rgba
            .map(|c| [unit_to_u8(c.red), unit_to_u8(c.green), unit_to_u8(c.blue)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_and_rgba() {
        assert_eq!(parse_hex("#00d0ff"), Some([0, 0xd0, 0xff]));
        assert_eq!(parse_hex("FF009E"), Some([0xff, 0, 0x9e]));
        assert_eq!(parse_hex("#12345"), None);
        assert_eq!(parse_hex("#gg0000"), None);
        let c = Color::from_rgb8(0, 0xd0, 0xff);
        assert_eq!(c.hex.as_deref(), Some("#00d0ff"));
        assert_eq!(c.to_rgb8(), Some([0, 0xd0, 0xff]));
        let r = Color {
            rgba: Some(Rgba {
                red: 0.0,
                green: 1.0,
                blue: 0.6,
                alpha: 1.0,
            }),
            ..Default::default()
        };
        assert_eq!(r.to_rgb8(), Some([0, 255, 153]));
        assert_eq!(Color::default().to_rgb8(), None);
    }
}
