//! Protobuf type URLs and the small payload messages not covered by
//! `ogh-model`.
//!
//! Type URLs marked "observed" come from live `GET` captures of G HUB
//! 2025.3; the others are HYPOTHESIS (named after the renderer's action or
//! the observed message family).

use ogh_protocol::TypeUrl;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Type URLs of the payloads produced by the agent.
pub mod urls {
    use super::TypeUrl;

    fn t(package: &str, message: &str) -> TypeUrl {
        TypeUrl::logi(package, message)
    }

    /// `devices.Device.Info.List` (observed).
    pub fn device_info_list() -> TypeUrl {
        t("devices", "Device.Info.List")
    }
    /// `devices.Device.Info` (HYPOTHESIS: payload of `/devices/state/changed`).
    pub fn device_info() -> TypeUrl {
        t("devices", "Device.Info")
    }
    /// `devices.Device.Known.List` (observed).
    pub fn known_list() -> TypeUrl {
        t("devices", "Device.Known.List")
    }
    /// `profiles.Profiles` (observed).
    pub fn profiles() -> TypeUrl {
        t("profiles", "Profiles")
    }
    /// `profiles.Profile` (HYPOTHESIS).
    pub fn profile() -> TypeUrl {
        t("profiles", "Profile")
    }
    /// `profiles.ProfileId` (observed).
    pub fn profile_id() -> TypeUrl {
        t("profiles", "ProfileId")
    }
    /// `profiles.PersistentFeatures` (observed).
    pub fn persistent_features() -> TypeUrl {
        t("profiles", "PersistentFeatures")
    }
    /// `applications.Applications` (observed).
    pub fn applications() -> TypeUrl {
        t("applications", "Applications")
    }
    /// `applications.Application` (HYPOTHESIS).
    pub fn application() -> TypeUrl {
        t("applications", "Application")
    }
    /// `cards.Card.FilteredCollection` (observed).
    pub fn card_collection() -> TypeUrl {
        t("cards", "Card.FilteredCollection")
    }
    /// `cards.Card` (HYPOTHESIS).
    pub fn card() -> TypeUrl {
        t("cards", "Card")
    }
    /// `application.Configuration` (observed).
    pub fn configuration() -> TypeUrl {
        t("application", "Configuration")
    }
    /// `application.FeatureFlags` (observed).
    pub fn feature_flags() -> TypeUrl {
        t("application", "FeatureFlags")
    }
    /// `mouse.Info` (observed).
    pub fn mouse_info() -> TypeUrl {
        t("mouse", "Info")
    }
    /// `agent.Status` (Open G HUB extension).
    pub fn agent_status() -> TypeUrl {
        t("agent", "Status")
    }
    /// `config.GhubImportStatus` (Open G HUB extension).
    pub fn ghub_import_status() -> TypeUrl {
        t("config", "GhubImportStatus")
    }
    /// `config.ImportResult` (Open G HUB extension).
    pub fn import_result() -> TypeUrl {
        t("config", "ImportResult")
    }
    /// `config.File` (Open G HUB extension).
    pub fn config_file() -> TypeUrl {
        t("config", "File")
    }
    /// `devices.Device.GivenName` (HYPOTHESIS: G HUB sends `{value}`).
    pub fn given_name() -> TypeUrl {
        t("devices", "Device.GivenName")
    }
    /// `webcam.Controls` (Open G HUB extension).
    pub fn webcam_controls() -> TypeUrl {
        t("webcam", "Controls")
    }
    /// `mouse.Dpi` (Open G HUB extension).
    pub fn mouse_dpi() -> TypeUrl {
        t("mouse", "Dpi")
    }
    /// `onboard_profiles.ProfileDirectory` (observed).
    pub fn onboard_directory() -> TypeUrl {
        t("onboard_profiles", "ProfileDirectory")
    }
    /// `onboard_profiles.ProfileSlot` (observed).
    pub fn onboard_slot() -> TypeUrl {
        t("onboard_profiles", "ProfileSlot")
    }
    /// Result of the agent's own `/macros/validate` (not a G HUB message).
    pub fn macro_validation() -> TypeUrl {
        t("ogh", "MacroValidation")
    }
    /// Slot overview of the agent's own `/onboard_profiles/<id>/slots` path
    /// (not a G HUB message).
    pub fn onboard_slots() -> TypeUrl {
        t("ogh", "OnboardSlots")
    }
    /// `devices.OnboardMode` (observed).
    pub fn onboard_mode() -> TypeUrl {
        t("devices", "OnboardMode")
    }
    /// `lighting_support.Slots` (observed).
    pub fn lighting_state() -> TypeUrl {
        t("lighting_support", "Slots")
    }
    /// `lighting_support.Color.Palette` (observed).
    pub fn palette() -> TypeUrl {
        t("lighting_support", "Color.Palette")
    }
    /// `util.Enable` (observed).
    pub fn enable() -> TypeUrl {
        t("util", "Enable")
    }
    /// `updates.Status` (observed).
    pub fn updates_status() -> TypeUrl {
        t("updates", "Status")
    }
}

/// One entry of `devices.Device.Known.List` (observed shape).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct KnownDevice {
    /// Model id (`g502_hero`).
    pub model_id: String,
    /// `MOUSE`, `CAMERA`…
    #[serde(rename = "type")]
    pub device_type: String,
    /// Model extension.
    pub device_ext: u32,
    /// Serial number.
    pub serial_number: String,
    /// First-seen time, milliseconds since the epoch (int64 → string).
    pub timestamp: String,
    /// Signature (empty in captures).
    pub signature: String,
    /// Reported to analytics (always `false` here: no telemetry).
    pub reported_to_analytics: bool,
}

/// `devices.Device.Known.List` (also the stored `devices/known` document).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct KnownList {
    /// Devices ever seen.
    pub known_list: Vec<KnownDevice>,
}

/// `util.Enable`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Enable {
    /// Enabled.
    pub enabled: bool,
}

/// `devices.OnboardMode`.
///
/// HYPOTHESIS: a single boolean, named like `Device.Info.onboardMode`;
/// `enabled` is accepted as an alias on input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OnboardModePayload {
    /// Device runs from its onboard memory.
    #[serde(alias = "enabled")]
    pub onboard_mode: bool,
}

/// `onboard_profiles.ProfileSlot`.
///
/// HYPOTHESIS: carries the slot name used by the directory
/// (`PROFILE_1`…); `slot`, `slotId` and `activeProfile` are accepted as
/// aliases on input.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProfileSlotPayload {
    /// `PROFILE_<n>`.
    #[serde(alias = "slot", alias = "slotId", alias = "activeProfile")]
    pub onboard_slot_id: String,
}

/// `mouse.Dpi` — Open G HUB extension of `/mouse/<id>/dpi`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DpiPayload {
    /// Current sensor DPI (`SET`: value to apply, snapped to the sensor grid).
    pub value: u32,
    /// Factory default DPI (read only).
    pub default_dpi: u32,
}

/// Payload of `SET /assignment`.
///
/// HYPOTHESIS: the renderer's `SET_ASSIGNMENT` saga sends the profile, the
/// slot and the card; an empty `cardId` removes the assignment and an empty
/// `profileId` targets the active profile.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AssignmentRequest {
    /// Profile to modify.
    pub profile_id: String,
    /// Slot.
    pub slot_id: String,
    /// Card (empty = unassign).
    pub card_id: String,
}

/// `updates.Status` (observed shape): Open G HUB never updates itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdatesStatus {
    /// Always `NO_UPDATES`.
    pub state: String,
    /// Last error code (0).
    pub error_code: i64,
    /// Last error message (empty).
    pub error_message: String,
    /// Seconds before the next retry (0).
    pub retry_countdown: i64,
}

impl Default for UpdatesStatus {
    fn default() -> Self {
        Self {
            state: "NO_UPDATES".into(),
            error_code: 0,
            error_message: String::new(),
            retry_countdown: 0,
        }
    }
}

/// `application.FeatureFlags` (observed: `payload.features.<flag>`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FeatureFlags {
    /// Flag name → value.
    pub features: Map<String, Value>,
}
