//! Cards: reusable configuration units assigned to slots.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::lighting::{FirmwareLightingSettings, SyncLightingSettings};
use crate::macros::Macro;
use crate::string_enum::string_enum;
use crate::wheel::WheelSettings;

string_enum! {
    /// `card.attribute`: what kind of configuration the card holds.
    pub enum CardAttribute {
        /// Sentinel (card `ffffffff-…`, "no action").
        Invalid = "INVALID",
        /// Macro / key assignment.
        MacroPlayback = "MACRO_PLAYBACK",
        /// DPI table and report rate.
        MouseSettings = "MOUSE_SETTINGS",
        /// DPI preset of the advanced DPI canvas (same `mouseSettings` body
        /// with an `advancedDpiTable`).
        MouseSettingsAdvanced = "MOUSE_SETTINGS_ADVANCED",
        /// On-device lighting.
        FirmwareLightingSettings = "FIRMWARE_LIGHTING_SETTINGS",
        /// LIGHTSYNC (software) lighting.
        SyncLightingSettings = "SYNC_LIGHTING_SETTINGS",
        /// Headset/speaker equaliser.
        Equalizer = "EQUALIZER",
        /// 5-band "pro" equaliser.
        ProEqualizer = "PRO_EQUALIZER",
        /// Centurion (recent headsets) equaliser.
        CenturionEqualizer = "CENTURION_EQUALIZER",
        /// Webcam crop (pan/tilt/zoom).
        CropSettings = "CROP_SETTINGS",
        /// Webcam exposure.
        ExposureSettings = "EXPOSURE_SETTINGS",
        /// Webcam focus.
        FocusSettings = "FOCUS_SETTINGS",
        /// Webcam image.
        ImageSettings = "IMAGE_SETTINGS",
        /// Webcam video.
        VideoSettings = "VIDEO_SETTINGS",
        /// Webcam camera.
        CameraSettings = "CAMERA_SETTINGS",
        /// Webcam microphone.
        WebcamMicrophoneSettings = "WEBCAM_MICROPHONE_SETTINGS",
        /// Racing wheel (operating range, centering spring…).
        WheelSettings = "WHEEL_SETTINGS",
        /// TRUEFORCE of a racing wheel.
        TrueforceSettings = "TRUEFORCE_SETTINGS",
        /// Pedal sensitivities and brake force.
        PedalSettings = "PEDAL_SETTINGS",
        /// Paddles and dual clutch of a racing wheel.
        PaddlesSettings = "PADDLES_SETTINGS",
        /// RS shifter / handbrake.
        RsShifterHandbrakeSettings = "RS_SHIFTER_HANDBRAKE_SETTINGS",
    }
}

/// `reportRate` of [`MouseSettings`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReportRate {
    /// Polling rate in Hz.
    pub value: u32,
    /// Wireless polling rate. Has explicit presence (proto3 `optional`):
    /// absent on some API cards, stored as `0` on others.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wireless_rate: Option<u32>,
}

/// `dpiTable` of [`MouseSettings`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DpiTable {
    /// DPI levels (onboard profiles pad with zeros to 5 entries).
    pub levels: Vec<u32>,
    /// Default level.
    pub default_dpi: u32,
    /// DPI-shift (sniper) value.
    pub shift_dpi: u32,
    /// Currently active value.
    pub active_dpi: u32,
}

/// One level of an [`AdvancedDpiTable`] (G HUB renderer, `DPI_ADVANCED`
/// canvas: `entries[n].dpi / dpiX / dpiY / asymmetric / lod / disabled`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AdvancedDpiEntry {
    /// Single DPI (used when the advanced mode is off).
    pub dpi: u32,
    /// X DPI (advanced mode).
    #[serde(rename = "dpiX")]
    pub dpi_x: u32,
    /// Y DPI (advanced mode; equal to X unless `asymmetric`).
    #[serde(rename = "dpiY")]
    pub dpi_y: u32,
    /// X and Y differ.
    pub asymmetric: bool,
    /// Lift-off distance, `1..=3` (`ADVANCED_DPI_CANVAS_ADVANCED_LOD_VALUE_<lod-1>`);
    /// `0` when not set.
    pub lod: u32,
    /// Level switched off (beyond the "slots" count).
    pub disabled: bool,
}

impl AdvancedDpiEntry {
    /// `(x, y)` actually meant by the entry: X/Y in advanced mode (Y falls
    /// back to X when absent or not asymmetric), `dpi` otherwise.
    ///
    /// HYPOTHESIS: a zero `dpiX` (entry written by the simple editor) falls
    /// back to `dpi`.
    pub fn xy(&self, advanced: bool) -> (u32, u32) {
        if !advanced {
            return (self.dpi, self.dpi);
        }
        let x = if self.dpi_x == 0 { self.dpi } else { self.dpi_x };
        let y = if self.asymmetric && self.dpi_y != 0 { self.dpi_y } else { x };
        (x, y)
    }
}

/// `advancedDpiTable` of [`MouseSettings`] (G HUB's `MOUSE_SETTINGS_ADVANCED`
/// presets). `entries` is keyed by the 1-based level index (`{"1": …}`),
/// as the renderer builds it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AdvancedDpiTable {
    /// X/Y and LOD columns in use.
    pub advanced_enabled: bool,
    /// 1-based default level.
    pub default_index: u32,
    /// 1-based DPI-shift level.
    pub shift_index: u32,
    /// Levels by 1-based index.
    pub entries: std::collections::BTreeMap<u32, AdvancedDpiEntry>,
}

impl AdvancedDpiTable {
    /// Enabled levels, in index order, with their index.
    pub fn levels(&self) -> impl Iterator<Item = (u32, &AdvancedDpiEntry)> {
        self.entries.iter().filter(|(_, e)| !e.disabled).map(|(i, e)| (*i, e))
    }

    /// The level at 1-based `index` if enabled, else the default level,
    /// else the first enabled one.
    pub fn level(&self, index: u32) -> Option<&AdvancedDpiEntry> {
        let enabled = |i: u32| self.entries.get(&i).filter(|e| !e.disabled);
        enabled(index)
            .or_else(|| enabled(self.default_index))
            .or_else(|| self.levels().next().map(|(_, e)| e))
    }

    /// Plain [`DpiTable`] equivalent (X values), for code that only knows
    /// single-axis tables.
    pub fn to_dpi_table(&self) -> DpiTable {
        let x = |e: &AdvancedDpiEntry| e.xy(self.advanced_enabled).0;
        let levels: Vec<u32> = self.levels().map(|(_, e)| x(e)).collect();
        let default_dpi = self.level(self.default_index).map_or(0, x);
        DpiTable {
            levels,
            default_dpi,
            shift_dpi: self.level(self.shift_index).map_or(default_dpi, x),
            active_dpi: default_dpi,
        }
    }
}

/// Body of a `MOUSE_SETTINGS` card (and of G HUB's
/// `MOUSE_SETTINGS_ADVANCED` presets).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MouseSettings {
    /// Polling rate.
    pub report_rate: ReportRate,
    /// DPI levels.
    pub dpi_table: DpiTable,
    /// Per-level X/Y DPI and LOD (F-DPI-12); absent from plain cards.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub advanced_dpi_table: Option<AdvancedDpiTable>,
    /// DPI correction applied (F-DPI-16, id of `/mouse/<id>/dpi_corrections`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub correction_id: Option<String>,
}

/// Fields shared by the three equaliser bodies.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EqualizerMeta {
    /// `HEADSET`, `SPEAKER`…
    pub device_type: String,
    /// `SIMPLE`, `ADVANCED`, `PRO`, `CENTURION`.
    #[serde(rename = "type")]
    pub eq_type: String,
    /// Name or localisation key.
    pub name: String,
    /// Tag.
    pub tag: String,
    /// Id.
    pub id: String,
    /// Source preset.
    pub source_id: String,
}

/// Body of an `EQUALIZER` card.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Equalizer {
    /// Bass/treble gains.
    #[serde(serialize_with = "crate::num::f64_vec_whole")]
    pub simple: Vec<f64>,
    /// 10-band gains (dB, ±6 in the UI).
    #[serde(serialize_with = "crate::num::f64_vec_whole")]
    pub advanced: Vec<f64>,
    /// Common metadata.
    #[serde(flatten)]
    pub meta: EqualizerMeta,
}

/// Body of a `PRO_EQUALIZER` card.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProEqualizer {
    /// Band values.
    #[serde(serialize_with = "crate::num::f64_vec_whole")]
    pub bands: Vec<f64>,
    /// Common metadata.
    #[serde(flatten)]
    pub meta: EqualizerMeta,
}

/// Body of a `CENTURION_EQUALIZER` card.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CenturionEqualizer {
    /// Band gains.
    #[serde(serialize_with = "crate::num::f64_vec_whole")]
    pub gains: Vec<f64>,
    /// Common metadata.
    #[serde(flatten)]
    pub meta: EqualizerMeta,
}

/// A webcam control value `{value, mode: AUTO|MANUAL}`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WebcamControl {
    /// Value in device units.
    pub value: i64,
    /// `AUTO` or `MANUAL`.
    pub mode: String,
}

/// Body of a `CROP_SETTINGS` card.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CropSettings {
    /// Pan.
    pub pan: WebcamControl,
    /// Tilt.
    pub tilt: WebcamControl,
    /// Zoom (100 = 1x).
    pub zoom: WebcamControl,
    /// Field of view.
    pub fov: i64,
    /// Show mode.
    pub show_mode: bool,
    /// Created by manual adjustment.
    pub manual_card: bool,
    /// Unknown members.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Loosely typed body of the other webcam cards (exposure, focus, image,
/// video, camera, microphone): members are kept as JSON, with typed accessors.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct WebcamSettings(pub Map<String, Value>);

impl WebcamSettings {
    /// A `{value, mode}` control by name (e.g. `"exposure"`, `"focus"`).
    pub fn control(&self, name: &str) -> Option<WebcamControl> {
        self.0
            .get(name)
            .and_then(|v| serde_json::from_value(v.clone()).ok())
    }

    /// `manualCard` flag.
    pub fn manual_card(&self) -> bool {
        self.0
            .get("manualCard")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }
}

/// A card. Common metadata plus one body, chosen by [`Card::attribute`].
///
/// All bodies are optional members so both the full API form and the
/// sparse stored form parse; [`Card::body`] gives a typed view.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Card {
    /// UUID (built-in cards use [`crate::card_id`] ids).
    pub id: String,
    /// Name or localisation key.
    pub name: String,
    /// Kind of card.
    pub attribute: CardAttribute,
    /// Category (`Editing`, `Mouse`…), used for command colours.
    pub category: String,
    /// Built-in / immutable.
    pub read_only: bool,
    /// Owning application (game command cards).
    pub application_id: String,
    /// Owning profile (profile-specific settings cards).
    pub profile_id: String,
    /// Restricts the card to a device (`CAMERA.streamcam`).
    pub device_signature: String,
    /// `MACRO_PLAYBACK` body.
    #[serde(rename = "macro", skip_serializing_if = "Option::is_none")]
    pub macro_: Option<Macro>,
    /// `MOUSE_SETTINGS` body.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mouse_settings: Option<MouseSettings>,
    /// `FIRMWARE_LIGHTING_SETTINGS` body.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub firmware_lighting_settings: Option<FirmwareLightingSettings>,
    /// `SYNC_LIGHTING_SETTINGS` body.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sync_lighting_settings: Option<SyncLightingSettings>,
    /// `EQUALIZER` body.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub equalizer: Option<Equalizer>,
    /// `PRO_EQUALIZER` body.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pro_equalizer: Option<ProEqualizer>,
    /// `CENTURION_EQUALIZER` body.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub centurion_equalizer: Option<CenturionEqualizer>,
    /// `CROP_SETTINGS` body.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crop_settings: Option<CropSettings>,
    /// `EXPOSURE_SETTINGS` body.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exposure_settings: Option<WebcamSettings>,
    /// `FOCUS_SETTINGS` body.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub focus_settings: Option<WebcamSettings>,
    /// `IMAGE_SETTINGS` body.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_settings: Option<WebcamSettings>,
    /// `VIDEO_SETTINGS` body.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub video_settings: Option<WebcamSettings>,
    /// `CAMERA_SETTINGS` body.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera_settings: Option<WebcamSettings>,
    /// `WEBCAM_MICROPHONE_SETTINGS` body.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub webcam_microphone_settings: Option<WebcamSettings>,
    /// `WHEEL_SETTINGS` body.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wheel_settings: Option<WheelSettings>,
    /// `TRUEFORCE_SETTINGS` body, kept as is ([`crate::wheel`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trueforce_settings: Option<Map<String, Value>>,
    /// `PEDAL_SETTINGS` body, kept as is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pedal_settings: Option<Map<String, Value>>,
    /// `PADDLES_SETTINGS` body, kept as is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paddles_settings: Option<Map<String, Value>>,
    /// `RS_SHIFTER_HANDBRAKE_SETTINGS` body, kept as is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rs_shifter_handbrake_settings: Option<Map<String, Value>>,
    /// Bodies of unknown attributes.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Borrowed, typed view of a card body.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CardBody<'a> {
    /// Macro.
    Macro(&'a Macro),
    /// Mouse settings.
    MouseSettings(&'a MouseSettings),
    /// Firmware lighting.
    FirmwareLighting(&'a FirmwareLightingSettings),
    /// LIGHTSYNC.
    SyncLighting(&'a SyncLightingSettings),
    /// Equaliser.
    Equalizer(&'a Equalizer),
    /// Pro equaliser.
    ProEqualizer(&'a ProEqualizer),
    /// Centurion equaliser.
    CenturionEqualizer(&'a CenturionEqualizer),
    /// Webcam crop.
    Crop(&'a CropSettings),
    /// Other webcam settings (attribute tells which).
    Webcam(&'a WebcamSettings),
    /// Racing wheel settings.
    Wheel(&'a WheelSettings),
    /// A racing body kept as is (attribute tells which).
    Opaque(&'a Map<String, Value>),
    /// No body (`INVALID` sentinel) or unknown attribute.
    None,
}

impl Card {
    /// Typed view of the body matching [`Card::attribute`].
    pub fn body(&self) -> CardBody<'_> {
        use CardAttribute as A;
        match self.attribute {
            A::MacroPlayback => self.macro_.as_ref().map_or(CardBody::None, CardBody::Macro),
            A::MouseSettings | A::MouseSettingsAdvanced => self
                .mouse_settings
                .as_ref()
                .map_or(CardBody::None, CardBody::MouseSettings),
            A::FirmwareLightingSettings => self
                .firmware_lighting_settings
                .as_ref()
                .map_or(CardBody::None, CardBody::FirmwareLighting),
            A::SyncLightingSettings => self
                .sync_lighting_settings
                .as_ref()
                .map_or(CardBody::None, CardBody::SyncLighting),
            A::Equalizer => self
                .equalizer
                .as_ref()
                .map_or(CardBody::None, CardBody::Equalizer),
            A::ProEqualizer => self
                .pro_equalizer
                .as_ref()
                .map_or(CardBody::None, CardBody::ProEqualizer),
            A::CenturionEqualizer => self
                .centurion_equalizer
                .as_ref()
                .map_or(CardBody::None, CardBody::CenturionEqualizer),
            A::CropSettings => self
                .crop_settings
                .as_ref()
                .map_or(CardBody::None, CardBody::Crop),
            A::ExposureSettings => Self::webcam_body(&self.exposure_settings),
            A::FocusSettings => Self::webcam_body(&self.focus_settings),
            A::ImageSettings => Self::webcam_body(&self.image_settings),
            A::VideoSettings => Self::webcam_body(&self.video_settings),
            A::CameraSettings => Self::webcam_body(&self.camera_settings),
            A::WebcamMicrophoneSettings => Self::webcam_body(&self.webcam_microphone_settings),
            A::WheelSettings => self.wheel_settings.as_ref().map_or(CardBody::None, CardBody::Wheel),
            A::TrueforceSettings => Self::opaque(&self.trueforce_settings),
            A::PedalSettings => Self::opaque(&self.pedal_settings),
            A::PaddlesSettings => Self::opaque(&self.paddles_settings),
            A::RsShifterHandbrakeSettings => Self::opaque(&self.rs_shifter_handbrake_settings),
            A::Invalid | A::Unknown(_) => CardBody::None,
        }
    }

    fn webcam_body(w: &Option<WebcamSettings>) -> CardBody<'_> {
        w.as_ref().map_or(CardBody::None, CardBody::Webcam)
    }

    fn opaque(m: &Option<Map<String, Value>>) -> CardBody<'_> {
        m.as_ref().map_or(CardBody::None, CardBody::Opaque)
    }

    /// `true` when the body required by the attribute is present.
    pub fn is_consistent(&self) -> bool {
        matches!(self.attribute, CardAttribute::Invalid) || !matches!(self.body(), CardBody::None)
    }

    /// A `MACRO_PLAYBACK` card.
    pub fn new_macro(id: impl Into<String>, name: impl Into<String>, m: Macro) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            attribute: CardAttribute::MacroPlayback,
            macro_: Some(m),
            ..Default::default()
        }
    }

    /// A `MOUSE_SETTINGS` card.
    pub fn new_mouse_settings(id: impl Into<String>, settings: MouseSettings) -> Self {
        Self {
            id: id.into(),
            name: "DEFAULT_CARD_NAME_MOUSE_SETTINGS".into(),
            attribute: CardAttribute::MouseSettings,
            mouse_settings: Some(settings),
            ..Default::default()
        }
    }
}

/// `filter` of a `Card.FilteredCollection`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CardFilter {
    /// Restrict to ids.
    pub ids: Vec<String>,
    /// Restrict to a profile.
    pub profile_id: String,
    /// Restrict to an application.
    pub application_id: String,
    /// Restrict to a device.
    pub device_signature: String,
    /// Restrict to an attribute (`INVALID` = any).
    pub attribute: CardAttribute,
}

impl CardFilter {
    /// `true` when `card` passes the filter (empty criteria match anything).
    pub fn matches(&self, card: &Card) -> bool {
        (self.ids.is_empty() || self.ids.contains(&card.id))
            && (self.profile_id.is_empty() || self.profile_id == card.profile_id)
            && (self.application_id.is_empty() || self.application_id == card.application_id)
            && (self.device_signature.is_empty() || self.device_signature == card.device_signature)
            && (self.attribute == CardAttribute::Invalid || self.attribute == card.attribute)
    }
}

/// `cards.Card.FilteredCollection` payload of `GET /cards` (also the stored
/// `cards` document, which has no `filter`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CardCollection {
    /// Cards.
    pub cards: Vec<Card>,
    /// Filter that produced the collection.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filter: Option<CardFilter>,
}
