//! Profiles, assignments and persistent features.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Localisation key of a default profile name.
pub const DEFAULT_PROFILE_NAME: &str = "PROFILE_NAME_DEFAULT";

/// Maximum profile name length enforced by the UI.
pub const MAX_PROFILE_NAME_LEN: usize = 64;

/// `slotId → cardId`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Assignment {
    /// Slot (see [`crate::SlotId`]).
    pub slot_id: String,
    /// Card.
    pub card_id: String,
}

impl Assignment {
    /// Creates an assignment.
    pub fn new(slot_id: impl Into<String>, card_id: impl Into<String>) -> Self {
        Self {
            slot_id: slot_id.into(),
            card_id: card_id.into(),
        }
    }
}

/// A profile of an application.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Profile {
    /// UUID (the default profile of an application shares its UUID).
    pub id: String,
    /// Name or localisation key.
    pub name: String,
    /// Owning application.
    pub application_id: String,
    /// Active profile of its application.
    pub active_for_application: bool,
    /// Slot assignments.
    pub assignments: Vec<Assignment>,
    /// Legacy lighting card.
    pub lighting_card: String,
    /// LIGHTSYNC card.
    pub sync_lighting_card: String,
    /// Lua script.
    pub script_id: String,
    /// Has persistent assignments.
    pub has_persistent_assignments: bool,
    /// Disabled.
    pub disabled: bool,
    /// Unknown members.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Profile {
    /// Card assigned to `slot_id` in this profile.
    pub fn card_for_slot(&self, slot_id: &str) -> Option<&str> {
        self.assignments
            .iter()
            .find(|a| a.slot_id == slot_id)
            .map(|a| a.card_id.as_str())
    }

    /// Assigns `card_id` to `slot_id`, replacing an existing assignment;
    /// returns the previous card.
    pub fn assign(&mut self, slot_id: &str, card_id: &str) -> Option<String> {
        if let Some(a) = self.assignments.iter_mut().find(|a| a.slot_id == slot_id) {
            return Some(std::mem::replace(&mut a.card_id, card_id.to_owned()));
        }
        self.assignments.push(Assignment::new(slot_id, card_id));
        None
    }

    /// Removes the assignment of `slot_id`; returns the removed card.
    pub fn unassign(&mut self, slot_id: &str) -> Option<String> {
        let pos = self.assignments.iter().position(|a| a.slot_id == slot_id)?;
        Some(self.assignments.remove(pos).card_id)
    }
}

/// `profiles.Profiles` payload (and stored `profiles` document).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Profiles {
    /// Profiles.
    pub profiles: Vec<Profile>,
}

/// `profiles.ProfileId` payload (`/profile/active`, `/profile/persistent`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProfileId {
    /// Profile UUID (empty = none).
    pub id: String,
}

/// One locked feature: a set of slots whose persistent assignment wins over
/// the active profile.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PersistentFeature {
    /// `MOUSE_SETTINGS`, `LIGHTING`, `WEBCAM`…
    #[serde(rename = "type")]
    pub feature_type: String,
    /// Device model.
    pub device_model: String,
    /// Master profile.
    pub master_profile: String,
    /// Slots locked by this feature.
    pub configuring_slots: Vec<String>,
    /// Device slot prefix (model-wide lock).
    pub device_prefix: String,
    /// Device signature (instance lock).
    pub device_signature: String,
}

/// `profiles.PersistentFeatures` payload (and stored `persistent_features`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PersistentFeatures {
    /// Locked features.
    pub features: Vec<PersistentFeature>,
    /// Persistent assignments.
    pub assignments: Vec<Assignment>,
    /// Legacy lighting card.
    pub lighting_card: String,
    /// LIGHTSYNC card.
    pub sync_lighting_card: String,
}
