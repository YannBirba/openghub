//! Onboard (on-device memory) profiles.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::card::MouseSettings;
use crate::lighting::LightingEffect;
use crate::macros::Macro;

/// Simple `{enabled}` toggle.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Enable {
    /// Enabled.
    pub enabled: bool,
}

/// Lighting of an onboard profile (no power-saving effects, unlike
/// [`crate::lighting::FirmwareLightingSettings`]).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OnboardLighting {
    /// Effects, one per zone.
    pub effects: Vec<LightingEffect>,
}

/// A button mapping stored on the device.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ButtonMapping {
    /// Button index.
    pub button: u32,
    /// Remapped action (absent = default behaviour). Keystroke modifiers are
    /// a bitmask here, not HID usages.
    #[serde(rename = "macro", skip_serializing_if = "Option::is_none")]
    pub macro_: Option<Macro>,
}

/// One onboard profile slot.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OnboardProfile {
    /// `PROFILE_1`…
    pub onboard_slot_id: String,
    /// Enabled.
    pub enabled: bool,
    /// Name.
    pub name: String,
    /// DPI/report rate (levels padded with zeros to the device maximum).
    pub mouse_settings: MouseSettings,
    /// Angle snapping.
    pub angle_snapping: Enable,
    /// Lighting.
    pub lighting: OnboardLighting,
    /// Button mappings.
    pub button_mappings: Vec<ButtonMapping>,
    /// G-Shift mappings.
    pub gshift_mappings: Vec<ButtonMapping>,
    /// Layer remappings.
    pub layer_remappings: Map<String, Value>,
    /// Game mode keys.
    pub game_mode_keys: Vec<Value>,
}

/// `onboard_profiles.ProfileDirectory` payload.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OnboardProfileDirectory {
    /// Active slot (`PROFILE_1`).
    pub active_profile: String,
    /// Entries (5 on the G502 HERO).
    pub directory_entries: Vec<OnboardProfile>,
}

impl OnboardProfileDirectory {
    /// The active entry.
    pub fn active(&self) -> Option<&OnboardProfile> {
        self.directory_entries
            .iter()
            .find(|e| e.onboard_slot_id == self.active_profile)
    }
}
