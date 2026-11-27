//! Slot identifiers.
//!
//! Observed forms:
//! * button: `<prefix>_g<N>_m<M>` and `<prefix>_g<N>_m<M>_shifted` (G-Shift layer),
//!   `M` = M-state (key bank);
//! * device setting: `<prefix>_mouse_settings`, `<prefix>_lighting_setting_firmware`,
//!   `streamcam_camera_crop_settings`…;
//! * per-instance ("individuality"): `<deviceSignature>:<ATTRIBUTE>`, e.g.
//!   `CAMERA.streamcam.1.ABCD0001:CROP_SETTINGS`.

use std::fmt;
use std::str::FromStr;

/// Suffix of the G-Shift layer.
pub const SHIFTED_SUFFIX: &str = "_shifted";
/// Setting name of the mouse settings slot.
pub const MOUSE_SETTINGS_SETTING: &str = "mouse_settings";
/// Setting name of the firmware lighting slot.
pub const FIRMWARE_LIGHTING_SETTING: &str = "lighting_setting_firmware";
/// Setting name of a racing wheel's settings slot (G HUB's
/// `WHEEL_SETTINGS_POSTFIX`).
pub const WHEEL_SETTINGS_SETTING: &str = "wheel_settings";

/// A parsed slot id. `Display` gives back the canonical text and
/// `parse(s).to_string() == s` for every input.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SlotId {
    /// A button / G-key.
    Button {
        /// Device slot prefix (`g502hero`).
        prefix: String,
        /// Button number (`g<N>`).
        g: u32,
        /// M-state (`m<M>`, 1-based).
        m: u32,
        /// G-Shift layer.
        shifted: bool,
    },
    /// A device-wide setting `<prefix>_<setting>`.
    ///
    /// HYPOTHESIS: slot prefixes never contain `_` (true for every observed
    /// prefix), so the prefix ends at the first underscore.
    Setting {
        /// Device slot prefix.
        prefix: String,
        /// Setting name (`mouse_settings`).
        setting: String,
    },
    /// Per-instance slot `<signature>:<ATTRIBUTE>`.
    Instance {
        /// Device signature.
        signature: String,
        /// Card attribute.
        attribute: String,
    },
    /// Anything else.
    Other(String),
}

fn canonical_u32(s: &str) -> Option<u32> {
    let n: u32 = s.parse().ok()?;
    (n.to_string() == s).then_some(n)
}

fn parse_button(s: &str) -> Option<SlotId> {
    let (body, shifted) = match s.strip_suffix(SHIFTED_SUFFIX) {
        Some(b) => (b, true),
        None => (s, false),
    };
    let (rest, m) = body.rsplit_once("_m")?;
    let (prefix, g) = rest.rsplit_once("_g")?;
    if prefix.is_empty() {
        return None;
    }
    Some(SlotId::Button {
        prefix: prefix.to_owned(),
        g: canonical_u32(g)?,
        m: canonical_u32(m)?,
        shifted,
    })
}

impl SlotId {
    /// Parses a slot id (never fails, see [`SlotId::Other`]).
    pub fn parse(s: &str) -> Self {
        if let Some((signature, attribute)) = s.rsplit_once(':') {
            if !signature.is_empty() && !attribute.is_empty() {
                return SlotId::Instance {
                    signature: signature.to_owned(),
                    attribute: attribute.to_owned(),
                };
            }
        }
        if let Some(b) = parse_button(s) {
            return b;
        }
        match s.split_once('_') {
            Some((prefix, setting)) if !prefix.is_empty() && !setting.is_empty() => {
                SlotId::Setting {
                    prefix: prefix.to_owned(),
                    setting: setting.to_owned(),
                }
            }
            _ => SlotId::Other(s.to_owned()),
        }
    }

    /// Button slot.
    pub fn button(prefix: &str, g: u32, m: u32, shifted: bool) -> Self {
        SlotId::Button {
            prefix: prefix.to_owned(),
            g,
            m,
            shifted,
        }
    }

    /// `<prefix>_mouse_settings`.
    pub fn mouse_settings(prefix: &str) -> Self {
        SlotId::Setting {
            prefix: prefix.to_owned(),
            setting: MOUSE_SETTINGS_SETTING.to_owned(),
        }
    }

    /// `<prefix>_lighting_setting_firmware`.
    pub fn firmware_lighting(prefix: &str) -> Self {
        SlotId::Setting {
            prefix: prefix.to_owned(),
            setting: FIRMWARE_LIGHTING_SETTING.to_owned(),
        }
    }

    /// `<prefix>_wheel_settings`.
    pub fn wheel_settings(prefix: &str) -> Self {
        SlotId::Setting {
            prefix: prefix.to_owned(),
            setting: WHEEL_SETTINGS_SETTING.to_owned(),
        }
    }

    /// `<signature>:<attribute>`.
    pub fn instance(signature: &str, attribute: &str) -> Self {
        SlotId::Instance {
            signature: signature.to_owned(),
            attribute: attribute.to_owned(),
        }
    }

    /// Device prefix for button and setting slots.
    pub fn prefix(&self) -> Option<&str> {
        match self {
            SlotId::Button { prefix, .. } | SlotId::Setting { prefix, .. } => Some(prefix),
            _ => None,
        }
    }

    /// `true` for a G-Shift layer button.
    pub fn is_shifted(&self) -> bool {
        matches!(self, SlotId::Button { shifted: true, .. })
    }

    /// Same button on the other layer (`None` for non-button slots).
    pub fn with_shift(&self, shifted: bool) -> Option<Self> {
        match self {
            SlotId::Button { prefix, g, m, .. } => Some(SlotId::button(prefix, *g, *m, shifted)),
            _ => None,
        }
    }
}

impl fmt::Display for SlotId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SlotId::Button {
                prefix,
                g,
                m,
                shifted,
            } => {
                write!(f, "{prefix}_g{g}_m{m}")?;
                if *shifted {
                    f.write_str(SHIFTED_SUFFIX)?;
                }
                Ok(())
            }
            SlotId::Setting { prefix, setting } => write!(f, "{prefix}_{setting}"),
            SlotId::Instance {
                signature,
                attribute,
            } => write!(f, "{signature}:{attribute}"),
            SlotId::Other(s) => f.write_str(s),
        }
    }
}

impl FromStr for SlotId {
    type Err = std::convert::Infallible;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(SlotId::parse(s))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_observed_slots() {
        assert_eq!(
            SlotId::parse("g502hero_g5_m1_shifted"),
            SlotId::button("g502hero", 5, 1, true)
        );
        assert_eq!(
            SlotId::parse("g502hero_g10_m1"),
            SlotId::button("g502hero", 10, 1, false)
        );
        assert_eq!(
            SlotId::parse("g502hero_mouse_settings"),
            SlotId::mouse_settings("g502hero")
        );
        assert_eq!(
            SlotId::parse("g502hero_lighting_setting_firmware"),
            SlotId::firmware_lighting("g502hero")
        );
        assert_eq!(
            SlotId::parse("streamcam_camera_crop_settings"),
            SlotId::Setting {
                prefix: "streamcam".into(),
                setting: "camera_crop_settings".into()
            }
        );
        assert_eq!(
            SlotId::parse("CAMERA.streamcam.1.ABCD0001:CROP_SETTINGS"),
            SlotId::instance("CAMERA.streamcam.1.ABCD0001", "CROP_SETTINGS")
        );
        assert_eq!(SlotId::parse("weird"), SlotId::Other("weird".into()));
    }

    #[test]
    fn display_round_trips_everything() {
        for s in [
            "g502hero_g1_m1",
            "g502hero_g11_m3_shifted",
            "g502hero_mouse_settings",
            "CAMERA.streamcam.1.ABCD0001:VIDEO_SETTINGS",
            "g502hero_g01_m1",
            "x_g_m1",
            "_g1_m1",
            ":X",
            "plain",
            "a_",
        ] {
            assert_eq!(SlotId::parse(s).to_string(), s, "{s}");
        }
    }

    #[test]
    fn shift_helpers() {
        let s = SlotId::button("g502hero", 3, 1, false);
        assert!(!s.is_shifted());
        let sh = s.with_shift(true).unwrap();
        assert!(sh.is_shifted());
        assert_eq!(sh.to_string(), "g502hero_g3_m1_shifted");
        assert_eq!(sh.prefix(), Some("g502hero"));
        assert!(SlotId::mouse_settings("x").with_shift(true).is_none());
        assert_eq!(SlotId::instance("a", "B").prefix(), None);
        let parsed: SlotId = "g502hero_g2_m1".parse().unwrap();
        assert_eq!(parsed, SlotId::button("g502hero", 2, 1, false));
    }
}
