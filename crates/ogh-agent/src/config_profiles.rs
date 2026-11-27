//! Per-device configuration profiles (F-PRO-19), G HUB's
//! `/configuration_profile/<id>/{info,active_profile,profile_names}`.
//!
//! Shapes come from the G HUB renderer (`app.asar`):
//! - `GET info` → `{activeProfile, hasSwControl, maxNameLength, profiles,
//!   profilesCount}` (the renderer's empty default for
//!   `active_profile/changed`);
//! - `SET active_profile {value: <index>}`, index 0 being the software
//!   (G HUB) mode, `> 0` an onboard profile of the device;
//! - `SET profile_names {profiles: [{index, name}]}` (wheel onboard profile
//!   rename dialog, `index` comes from `Object.keys`, hence a string);
//! - `SUBSCRIBE active_profile/changed` carries the same message as `info`.
//!
//! G HUB 2025.3 answers `NO_SUCH_PATH` for a mouse and a keyboard
//! (conformance corpus). HYPOTHESIS: only racing wheels and bases expose
//! these profiles; no bundled model has them, so every device answers
//! `NO_SUCH_PATH` and the state model below only runs for such a device.

use ogh_model::DeviceInfo;
use serde::{Deserialize, Deserializer, Serialize};

/// Settings key of a device's configuration profiles.
pub(crate) fn key(signature: &str) -> String {
    format!("devices/{signature}/configuration_profile")
}

/// Whether a device exposes configuration profiles.
///
/// HYPOTHESIS: none of the supported devices does (the HID feature behind
/// them was never observed), like G HUB's answers for the G502 and the
/// G213 in the corpus.
pub(crate) fn supported(_info: &DeviceInfo) -> bool {
    false
}

/// One named profile of the device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct NamedProfile {
    #[serde(deserialize_with = "index_any")]
    pub index: u32,
    pub name: String,
}

/// The `info` message (also broadcast on `active_profile/changed`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct Info {
    pub active_profile: u32,
    pub has_sw_control: bool,
    pub max_name_length: u32,
    pub profiles: Vec<NamedProfile>,
    pub profiles_count: u32,
}

/// `SET active_profile` payload.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct ActiveRequest {
    pub value: u32,
}

/// `SET profile_names` payload.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct NamesRequest {
    pub profiles: Vec<NamedProfile>,
}

/// Accepts `1` as well as `"1"` (the renderer sends object keys).
fn index_any<'de, D: Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Any {
        N(u32),
        S(String),
    }
    match Any::deserialize(d)? {
        Any::N(n) => Ok(n),
        Any::S(s) => s.trim().parse().map_err(serde::de::Error::custom),
    }
}

impl Info {
    /// Selects profile `value` (0 = software mode).
    pub fn set_active(&mut self, value: u32) -> Result<(), String> {
        if value > self.profiles_count {
            return Err(format!("profile {value} out of 0..={}", self.profiles_count));
        }
        if value == 0 && !self.has_sw_control {
            return Err("software control is not available".into());
        }
        self.active_profile = value;
        Ok(())
    }

    /// Renames profiles; every entry is checked before any is applied.
    pub fn rename(&mut self, names: &[NamedProfile]) -> Result<(), String> {
        for n in names {
            let name = n.name.trim();
            if name.is_empty() {
                return Err(format!("empty name for profile {}", n.index));
            }
            if self.max_name_length > 0 && name.chars().count() > self.max_name_length as usize {
                return Err(format!("name of profile {} longer than {}", n.index, self.max_name_length));
            }
            if !self.profiles.iter().any(|p| p.index == n.index) {
                return Err(format!("no profile {}", n.index));
            }
        }
        for n in names {
            if let Some(p) = self.profiles.iter_mut().find(|p| p.index == n.index) {
                p.name = n.name.trim().to_owned();
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{Info, NamedProfile, NamesRequest};

    fn wheel() -> Info {
        Info {
            active_profile: 1,
            has_sw_control: true,
            max_name_length: 8,
            profiles: (1..=3).map(|i| NamedProfile { index: i, name: format!("P{i}") }).collect(),
            profiles_count: 3,
        }
    }

    #[test]
    fn active_profile_is_bounded_and_zero_needs_software_control() {
        let mut i = wheel();
        assert!(i.set_active(3).is_ok());
        assert!(i.set_active(4).is_err());
        assert_eq!(i.active_profile, 3);
        assert!(i.set_active(0).is_ok());
        i.has_sw_control = false;
        assert!(i.set_active(0).is_err());
    }

    #[test]
    fn rename_accepts_string_indexes_and_is_all_or_nothing() {
        let req: NamesRequest =
            serde_json::from_value(serde_json::json!({"profiles": [{"index": "2", "name": " Drift "}]})).unwrap();
        let mut i = wheel();
        i.rename(&req.profiles).unwrap();
        assert_eq!(i.profiles[1].name, "Drift");
        let bad = [
            NamedProfile { index: 1, name: "ok".into() },
            NamedProfile { index: 9, name: "x".into() },
        ];
        assert!(i.rename(&bad).is_err());
        assert_eq!(i.profiles[0].name, "P1");
        let long = [NamedProfile { index: 1, name: "123456789".into() }];
        assert!(i.rename(&long).is_err());
    }

    #[test]
    fn info_serializes_with_renderer_field_names() {
        let v = serde_json::to_value(wheel()).unwrap();
        for k in ["activeProfile", "hasSwControl", "maxNameLength", "profiles", "profilesCount"] {
            assert!(v.get(k).is_some(), "{k}");
        }
    }
}
