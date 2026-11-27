//! Connected devices (`/devices/list`) and mouse limits (`/mouse/<id>/info`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::card::CardAttribute;

/// One assignable slot of a device, with its factory default card.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DeviceSlot {
    /// Slot id.
    pub id: String,
    /// Kind of card accepted.
    pub attribute: CardAttribute,
    /// Slot disabled.
    pub disabled: bool,
    /// Card used when the profile assigns nothing.
    pub default_card: String,
}

/// One HID interface of a device.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DeviceInterface {
    /// `DEVIO`…
    #[serde(rename = "type")]
    pub interface_type: String,
    /// `vvvv_pppp`.
    pub id: String,
    /// USB product id.
    pub pid: u32,
    /// Firmware version string.
    pub firmware_version: String,
    /// Serial number.
    pub serial_number: String,
    /// Unit id.
    pub unit_id: String,
    /// `USB`, `LIGHTSPEED`, `BLUETOOTH`.
    pub connection_type: String,
    /// Onboard memory available.
    pub has_onboard_mode: bool,
    /// Other members.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `mstateSupport` capability.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MStateSupport {
    /// Number of M-states (key banks); 1 = no M key.
    pub count: u32,
    /// Timeout.
    pub time_out: u32,
}

/// `onboardProfiles` capability.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OnboardProfilesSupport {
    /// Profile naming disabled.
    pub disable_profile_naming: bool,
    /// Onboard profiles always active.
    pub profiles_always_active: bool,
    /// Supports onboard mode.
    pub supports_onboard_mode: bool,
    /// Uses a file system.
    pub use_file_system: bool,
    /// Prefer software defaults.
    pub prioritize_software_defaults: bool,
}

/// One effect supported by a lighting zone.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SupportedEffect {
    /// Effect id (`OFF`, `FIXED`, `CYCLE`, `BREATHING`…).
    pub id: String,
    /// Usable by LIGHTSYNC.
    pub syncable: bool,
    /// Other members.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A lighting zone of a device.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LightingZone {
    /// Zone type.
    pub zone_type: String,
    /// Supported effects.
    pub supported_effects: Vec<SupportedEffect>,
    /// Other members.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `lightingSupport` capability.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LightingSupport {
    /// `MOUSE_RGB_ZONAL`…
    pub device_category: String,
    /// Zones.
    pub zones: Vec<LightingZone>,
    /// Other members.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Device capabilities: the commonly used ones are typed, all others are
/// kept in `extra` (the list has ~50 members, most rarely used).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Capabilities {
    /// M-state support.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mstate_support: Option<MStateSupport>,
    /// Onboard profiles support.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub onboard_profiles: Option<OnboardProfilesSupport>,
    /// Lighting support.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lighting_support: Option<LightingSupport>,
    /// Webcam support (loosely typed).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub webcam_support: Option<Value>,
    /// DPI indicator lighting.
    pub dpi_lighting: bool,
    /// Battery status available.
    pub has_battery_status: bool,
    /// Angle snapping available.
    pub angle_snapping: bool,
    /// Separate wireless report rate (`/wireless/<id>/report_rate`;
    /// always sent, `false` on the live G502 HERO).
    pub wireless_report_rate: bool,
    /// Other capabilities.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A connected device (`devices.Device.Info`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DeviceInfo {
    /// Session id (`dev00000000`, sequential per session).
    pub id: String,
    /// USB product id.
    pub pid: u32,
    /// Firmware name.
    pub firmware_name: String,
    /// Sub-device of a receiver.
    pub is_subdevice: bool,
    /// Parent device id.
    pub parent_id: String,
    /// `ACTIVE`…
    pub state: String,
    /// Running from onboard memory.
    pub onboard_mode: bool,
    /// Per-instance settings ("individuality").
    pub individual_mode: bool,
    /// Connection type.
    pub connection_type: String,
    /// Displayed connection type.
    pub display_connection_type: String,
    /// `MOUSE`, `KEYBOARD`, `HEADSET`, `CAMERA`…
    pub device_type: String,
    /// Model id (`g502_hero`).
    pub device_model: String,
    /// Base model.
    pub device_base_model: String,
    /// Display name.
    pub display_name: String,
    /// Extended display name.
    pub extended_display_name: String,
    /// Prefix of the device slots (`g502hero`).
    pub slot_prefix: String,
    /// Thumbnail URL (`pipeline://…`).
    pub thumbnail: String,
    /// Model extension.
    pub device_ext: u32,
    /// Serial number.
    pub device_unit_id: String,
    /// `<TYPE>.<model>.<ext>.<unitId>`.
    pub device_signature: String,
    /// User-given name.
    pub given_name: String,
    /// HID interfaces.
    pub active_interfaces: Vec<DeviceInterface>,
    /// Slots by id.
    pub slots: BTreeMap<String, DeviceSlot>,
    /// Capabilities.
    pub capabilities: Capabilities,
    /// Other members.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl DeviceInfo {
    /// Builds the device signature `<TYPE>.<model>.<ext>.<unitId>`.
    pub fn make_signature(device_type: &str, model: &str, ext: u32, unit_id: &str) -> String {
        format!("{device_type}.{model}.{ext}.{unit_id}")
    }

    /// Factory default card of a slot.
    pub fn default_card(&self, slot_id: &str) -> Option<&str> {
        self.slots.get(slot_id).map(|s| s.default_card.as_str())
    }

    /// Number of M-states (at least 1).
    pub fn mstate_count(&self) -> u32 {
        self.capabilities
            .mstate_support
            .as_ref()
            .map_or(1, |m| m.count.max(1))
    }
}

/// `devices.Device.Info.List` payload.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DeviceInfoList {
    /// Devices.
    pub device_infos: Vec<DeviceInfo>,
}

/// `reportRates` of [`MouseInfo`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReportRates {
    /// Wired rates (Hz).
    pub rates: Vec<u32>,
    /// Wireless rates (Hz).
    pub wireless_rates: Vec<u32>,
}

/// DPI range of a sensor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DpiRange {
    /// Minimum DPI.
    pub min: u32,
    /// Maximum DPI.
    pub max: u32,
    /// Step (wire name `steps`).
    pub steps: u32,
    /// Maximum number of levels (0 = not reported).
    pub max_levels: u32,
}

/// `dpiInfo` of [`MouseInfo`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DpiInfo {
    /// Range.
    pub range: DpiRange,
    /// Factory default DPI.
    pub default_dpi: u32,
    /// Per-axis ranges (F-DPI-12): the renderer reads
    /// `dpiInfo.ranges.rangesX / rangesY` as `{"1": {min, max, steps}, …}`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ranges: Option<DpiAxisRanges>,
    /// Separate X/Y DPI (renderer: `dpiInfo.supportsAsymmetric.value`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub supports_asymmetric: Option<BoolValue>,
    /// Lift-off distance (renderer: `dpiInfo.supportsLod.value`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub supports_lod: Option<BoolValue>,
    /// Sensor tuning / DPI corrections (renderer: `dpiInfo.supportsTuning.value`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub supports_tuning: Option<BoolValue>,
}

/// Wrapped boolean (`google.protobuf.BoolValue` → `{value}`; `false` is
/// omitted by proto3 JSON).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BoolValue {
    /// Value.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub value: bool,
}

impl BoolValue {
    /// `Some({value: true})` when `on`, else `None`.
    pub fn some_if(on: bool) -> Option<Self> {
        on.then_some(Self { value: true })
    }
}

/// `dpiInfo.ranges`: ranges per axis, keyed by 1-based index.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DpiAxisRanges {
    /// X ranges.
    pub ranges_x: BTreeMap<u32, DpiRange>,
    /// Y ranges.
    pub ranges_y: BTreeMap<u32, DpiRange>,
}

impl DpiInfo {
    /// Whether X and Y can be set separately.
    pub fn asymmetric(&self) -> bool {
        self.supports_asymmetric.is_some_and(|b| b.value)
    }

    /// Whether the lift-off distance can be set.
    pub fn lod(&self) -> bool {
        self.supports_lod.is_some_and(|b| b.value)
    }
}

/// `mouse.Info` payload of `GET /mouse/<id>/info`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MouseInfo {
    /// Supported report rates.
    pub report_rates: ReportRates,
    /// DPI capabilities.
    pub dpi_info: DpiInfo,
    /// Bunny hopping supported.
    pub is_bunny_hopping_supported: bool,
}
