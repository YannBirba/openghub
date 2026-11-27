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
    /// `agent.Crash` (Open G HUB extension, F-CRA-01).
    pub fn agent_crash() -> TypeUrl {
        t("agent", "Crash")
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

impl KnownList {
    /// Records a device seen now, in G HUB's form: the model id carries
    /// the extension (`streamcam_ext1`), and an HID++ unit id is written as
    /// G HUB does, the decimal value of its hex digits (`10000001` →
    /// `268435457`). Entries older versions wrote for the same device
    /// (`streamcam`, hex serial) are merged into it. Returns whether the
    /// list changed.
    pub fn record(&mut self, model: &str, device_type: &str, ext: u32, unit_id: &str, now_ms: u128) -> bool {
        let model_id = if ext > 0 && !model.contains("_ext") { format!("{model}_ext{ext}") } else { model.to_owned() };
        let base = |m: &str| m.split("_ext").next().unwrap_or(m).to_owned();
        let serial = if device_type != "CAMERA" && unit_id.len() == 8 {
            u32::from_str_radix(unit_id, 16).map_or_else(|_| unit_id.to_owned(), |v| v.to_string())
        } else {
            unit_id.to_owned()
        };
        let same_device =
            |k: &KnownDevice| base(&k.model_id) == base(&model_id) && (k.serial_number == serial || k.serial_number == unit_id);
        let before = self.known_list.len();
        let keep = self
            .known_list
            .iter()
            .position(|k| k.model_id == model_id && k.serial_number == serial);
        let mut i = 0;
        self.known_list.retain(|k| {
            let drop = same_device(k) && Some(i) != keep;
            i += 1;
            !drop
        });
        if keep.is_some() {
            return self.known_list.len() != before;
        }
        self.known_list.push(KnownDevice {
            model_id,
            device_type: device_type.to_owned(),
            device_ext: ext,
            serial_number: serial,
            timestamp: now_ms.to_string(),
            ..Default::default()
        });
        true
    }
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
///
/// The renderer's own form (LIGHTSYNC, software lighting) is
/// `{profile, slotId, card, updateCard}`: the card travels inline and is
/// stored before being assigned (G HUB renderer `SET_ASSIGNMENT` saga).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AssignmentRequest {
    /// Profile to modify.
    pub profile_id: String,
    /// Profile to modify (renderer form).
    pub profile: String,
    /// Slot.
    pub slot_id: String,
    /// Card (empty = unassign).
    pub card_id: String,
    /// Inline card (renderer form), stored then assigned.
    pub card: Option<ogh_model::Card>,
    /// Renderer flag sent with an inline card (always `true` observed).
    pub update_card: bool,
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

#[cfg(test)]
mod known_tests {
    use super::{KnownDevice, KnownList};

    fn entry(model: &str, serial: &str) -> KnownDevice {
        KnownDevice { model_id: model.into(), serial_number: serial.into(), ..Default::default() }
    }

    /// F-HOM-10: devices are recorded in G HUB's form, once.
    #[test]
    fn known_devices_use_ghub_ids() {
        // What G HUB itself wrote for the user's devices.
        let mut l = KnownList { known_list: vec![entry("streamcam_ext1", "ABCD0001"), entry("g502_hero", "268435457")] };
        assert!(!l.record("streamcam", "CAMERA", 1, "ABCD0001", 5), "white StreamCam already known");
        assert!(!l.record("g502_hero", "MOUSE", 0, "10000001", 5), "hex unit id = G HUB's decimal serial");
        assert_eq!(l.known_list.len(), 2);

        // Duplicates written by older versions are merged away.
        l.known_list.push(entry("streamcam", "ABCD0001"));
        l.known_list.push(entry("g502_hero", "10000001"));
        assert!(l.record("g502_hero", "MOUSE", 0, "10000001", 6));
        assert!(l.record("streamcam", "CAMERA", 1, "ABCD0001", 6));
        let ids: Vec<_> = l.known_list.iter().map(|k| (k.model_id.as_str(), k.serial_number.as_str())).collect();
        assert_eq!(ids, [("streamcam_ext1", "ABCD0001"), ("g502_hero", "268435457")]);
        assert_eq!(l.known_list[1].timestamp, "", "first-seen time kept");

        // A new device is added with its first-seen time.
        assert!(l.record("g_pro_wireless", "MOUSE", 0, "0A0B0C0D", 7));
        let last = l.known_list.last().unwrap();
        assert_eq!((last.serial_number.as_str(), last.timestamp.as_str(), last.device_type.as_str()), ("168496141", "7", "MOUSE"));
    }
}
