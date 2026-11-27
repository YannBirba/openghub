//! Lighting effects (firmware and LIGHTSYNC), device lighting state, palettes and prefabs.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::string_enum::string_enum;
use crate::Color;

string_enum! {
    /// Lighting effect identifier.
    pub enum EffectId {
        /// Lights off.
        Off = "OFF",
        /// Fixed colour.
        Fixed = "FIXED",
        /// Colour cycle.
        Cycle = "CYCLE",
        /// Breathing.
        Breathing = "BREATHING",
    }
}

string_enum! {
    /// Lighting zone of a device.
    pub enum ZoneType {
        /// Proto3 default value.
        Invalid = "INVALID",
        /// Main zone.
        Primary = "ZONE_PRIMARY",
        /// Logo zone.
        Branding = "ZONE_BRANDING",
    }
}

/// Parameters of a `FIXED` effect.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FixedParams {
    /// Colour.
    pub color: Color,
}

/// Writes `v` as an integer when it is one (G HUB's `1` stays `1`, not
/// `1.0`), else as a float.
fn number<S: serde::Serializer>(v: &f64, s: S) -> Result<S::Ok, S::Error> {
    if v.fract() == 0.0 && v.abs() < 9.0e15 {
        s.serialize_i64(*v as i64)
    } else {
        s.serialize_f64(*v)
    }
}

/// Percent (1–100) of an effect `intensity`: up to 1 G HUB's ratio (the
/// renderer shows `floor(100 × intensity)`), above 1 a percent; 0 (or
/// less) is 0, the device default.
pub fn intensity_percent(intensity: f64) -> u8 {
    if intensity <= 0.0 || intensity.is_nan() {
        return 0;
    }
    let pct = if intensity <= 1.0 { intensity * 100.0 } else { intensity };
    pct.round().clamp(1.0, 100.0) as u8
}

/// Parameters of a `CYCLE` effect.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CycleParams {
    /// Period in milliseconds (UI range 1000–20000).
    pub period_in_ms: u32,
    /// Brightness: G HUB's ratio 0–1 (its default `1`); above 1, a
    /// percent (older Open G HUB cards). See [`intensity_percent`].
    #[serde(serialize_with = "number")]
    pub intensity: f64,
    /// Saturation (UI range 0–255).
    pub saturation: u32,
}

/// Parameters of a `BREATHING` effect.
///
/// HYPOTHESIS: not observed in captures; shape inferred from `CYCLE` plus a
/// colour. Unknown members are preserved in `extra`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BreathingParams {
    /// Colour.
    pub color: Color,
    /// Period in milliseconds.
    pub period_in_ms: u32,
    /// Brightness, as [`CycleParams::intensity`].
    #[serde(serialize_with = "number")]
    pub intensity: f64,
    /// Unknown members.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One effect applied to one zone.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LightingEffect {
    /// Effect id.
    pub id: EffectId,
    /// Target zone.
    pub zone_type: ZoneType,
    /// Persistent (survives profile changes).
    pub persistent: bool,
    /// `FIXED` parameters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fixed_params: Option<FixedParams>,
    /// `CYCLE` parameters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cycle_params: Option<CycleParams>,
    /// `BREATHING` parameters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub breathing_params: Option<BreathingParams>,
    /// Other parameter objects (`…Params`) not modelled yet.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl LightingEffect {
    /// A `FIXED` effect.
    pub fn fixed(zone: ZoneType, color: Color) -> Self {
        Self {
            id: EffectId::Fixed,
            zone_type: zone,
            fixed_params: Some(FixedParams { color }),
            ..Default::default()
        }
    }
}

/// Body of a `FIRMWARE_LIGHTING_SETTINGS` card (also onboard `lighting`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FirmwareLightingSettings {
    /// Effects, one per zone.
    pub effects: Vec<LightingEffect>,
    /// Effects used in power-saving mode.
    pub power_saving_effects: Vec<LightingEffect>,
}

/// Body of a `SYNC_LIGHTING_SETTINGS` card (LIGHTSYNC).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SyncLightingSettings {
    /// Synced devices: device signature → lighting category (G HUB
    /// renderer `syncLightingSettings.devices[deviceSignature]`); a device
    /// not listed keeps its own lighting. Absent (the cards stored by G HUB
    /// itself carry only `effects`): every device is synced.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub devices: Option<Map<String, Value>>,
    /// Effects.
    pub effects: Vec<LightingEffect>,
}

/// Current colour of one zone (`/lighting/<id>/state`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ZoneState {
    /// Colour shown.
    pub zone_color: Color,
}

/// `lighting_support.Slots` payload of `GET /lighting/<id>/state`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LightingState {
    /// Zone name → state.
    pub info_map: BTreeMap<String, ZoneState>,
    /// Whether the state is persistent.
    pub persistent: bool,
}

/// `lighting_support.Color.Palette` (`/lighting/palette/<name>`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Palette {
    /// Colours.
    pub colors: Vec<Color>,
}

/// One software effect prefab (`/lighting/effect/prefabs`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EffectPrefab {
    /// UUID.
    pub id: String,
    /// Kind: `SOLID`, `COLOR_CYCLE`, `KEYFRAME`, `SCREEN_SAMPLER`…
    #[serde(rename = "type")]
    pub prefab_type: String,
    /// Lighting categories supported (`MOUSE_RGB_ZONAL`…).
    pub device_support: Vec<String>,
    /// Keyframe file for `KEYFRAME` prefabs.
    pub info_path: String,
    /// Name or localisation key.
    pub name: String,
    /// Built-in.
    pub read_only: bool,
    /// Default prefab.
    pub default: bool,
    /// Owning application, if any.
    pub application_id: String,
}

/// `software_lighting.Effect.Prefabs` payload.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EffectPrefabs {
    /// Prefabs.
    pub list: Vec<EffectPrefab>,
}

#[cfg(test)]
mod intensity_tests {
    use super::{intensity_percent, FirmwareLightingSettings};

    /// G HUB writes `intensity` as a 0–1 ratio: a card with 0.6 is read
    /// (it used to drop the whole lighting card), and an integral value
    /// is written back as an integer.
    #[test]
    fn ratio_intensity_is_read_and_written_back() {
        let json = serde_json::json!({"effects": [
            {"id": "BREATHING", "zoneType": "ZONE_PRIMARY", "breathingParams": {"periodInMs": 4000, "intensity": 0.6}},
            {"id": "CYCLE", "zoneType": "ZONE_BRANDING", "cycleParams": {"periodInMs": 5000, "intensity": 1}},
        ]});
        let s: FirmwareLightingSettings = serde_json::from_value(json.clone()).expect("G HUB card");
        assert_eq!(intensity_percent(s.effects[0].breathing_params.as_ref().unwrap().intensity), 60);
        assert_eq!(intensity_percent(s.effects[1].cycle_params.as_ref().unwrap().intensity), 100);
        let back = serde_json::to_value(&s).unwrap();
        assert_eq!(back["effects"][1]["cycleParams"]["intensity"], serde_json::json!(1));
        assert_eq!(back["effects"][0]["breathingParams"]["intensity"], serde_json::json!(0.6));
        // Older cards: a percent; 0 is the device default.
        assert_eq!((intensity_percent(80.0), intensity_percent(0.0)), (80, 0));
    }
}

/// F-LGT-19: G HUB's `CUSTOM` firmware effect, an animation stored in an
/// onboard effect slot (`customParams {slot, frameRate, intensity}`,
/// renderer default `frameRate: 32`, `intensity: 1`). The renderer edits the
/// rate as a percentage, 50–100 % in steps of 2
/// (`light-sync-frame-rate-slider`): `frameRate = floor(32 / (pct / 100))`,
/// shown as `floor(32 / frameRate * 100)`.
pub mod custom_effect {
    /// Effect id.
    pub const ID: &str = "CUSTOM";
    /// Member holding the parameters.
    pub const PARAMS: &str = "customParams";
    /// `frameRate` at 100 %.
    pub const BASE_FRAME_RATE: u32 = 32;
    /// Slider minimum, percent.
    pub const MIN_PERCENT: u32 = 50;
    /// Slider maximum, percent.
    pub const MAX_PERCENT: u32 = 100;
    /// Slider step, percent.
    pub const STEP_PERCENT: u32 = 2;

    /// `pct` on the slider: within bounds, on a step.
    pub fn snap_percent(pct: u32) -> u32 {
        let p = pct.clamp(MIN_PERCENT, MAX_PERCENT);
        MIN_PERCENT + (p - MIN_PERCENT + STEP_PERCENT / 2) / STEP_PERCENT * STEP_PERCENT
    }

    /// `frameRate` written for a slider percentage.
    pub fn frame_rate_of_percent(pct: u32) -> u32 {
        BASE_FRAME_RATE * 100 / snap_percent(pct)
    }

    /// Slider percentage shown for a `frameRate` (`0`, proto3's omitted
    /// value, shows the default 100 %).
    pub fn percent_of_frame_rate(frame_rate: u32) -> u32 {
        if frame_rate == 0 {
            return MAX_PERCENT;
        }
        (BASE_FRAME_RATE * 100 / frame_rate).clamp(MIN_PERCENT, MAX_PERCENT)
    }
}

#[cfg(test)]
mod custom_effect_tests {
    use super::custom_effect::{frame_rate_of_percent, percent_of_frame_rate, snap_percent};

    /// Same integers as G HUB's renderer (`Math.floor`).
    #[test]
    fn frame_rate_like_g_hub() {
        assert_eq!(frame_rate_of_percent(100), 32);
        assert_eq!(frame_rate_of_percent(50), 64);
        assert_eq!(frame_rate_of_percent(52), 61);
        assert_eq!(percent_of_frame_rate(61), 52);
        assert_eq!(percent_of_frame_rate(64), 50);
        assert_eq!(percent_of_frame_rate(32), 100);
        assert_eq!(percent_of_frame_rate(0), 100);
        assert_eq!(percent_of_frame_rate(500), 50, "out of range");
        assert_eq!((snap_percent(10), snap_percent(73), snap_percent(255)), (50, 74, 100));
        for pct in (50..=100).step_by(2) {
            let back = percent_of_frame_rate(frame_rate_of_percent(pct));
            assert!(back.abs_diff(pct) <= 2, "{pct} -> {back}");
        }
    }
}
