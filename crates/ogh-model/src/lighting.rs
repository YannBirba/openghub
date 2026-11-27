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

/// Parameters of a `CYCLE` effect.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CycleParams {
    /// Period in milliseconds (UI range 1000–20000).
    pub period_in_ms: u32,
    /// Brightness (UI range 1–100).
    pub intensity: u32,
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
    /// Brightness.
    pub intensity: u32,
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
