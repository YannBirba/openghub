//! Domain model of Open G HUB.
//!
//! Types mirror the proto3 JSON exchanged by the G HUB agent (camelCase).
//! Every struct uses `#[serde(default)]` so that both the full API form and
//! the sparse form persisted in `settings.db` parse; unknown members are
//! kept in `extra` maps where losing them would matter.
//!
//! Business rules are pure functions: [`dpi`] (DPI / report rate
//! validation), [`resolution`] (profile resolution, G-Shift / M-state
//! lookup, persistent overrides), [`card_id`] (built-in card ids) and
//! [`SlotId`] (slot id grammar). Behaviour not confirmed by observation is
//! documented with `HYPOTHESIS:`.

#![warn(missing_docs)]

mod num;
mod string_enum;

pub mod application;
pub mod card;
pub mod card_id;
pub mod color;
pub mod configuration;
pub mod device;
pub mod dpi;
mod error;
pub mod l10n;
pub mod lighting;
pub mod lighting_adv;
pub mod lighting_fx;
pub mod lighting_keyframe;
pub mod macros;
pub mod onboard;
pub mod profile;
pub mod resolution;
pub mod settings_doc;
pub mod slot;
pub mod sparse;
pub mod wheel;

pub use application::{
    Application, ApplicationCommand, Applications, CategoryColor, DESKTOP_APPLICATION_NAME,
};
pub use card::{
    AdvancedDpiEntry, AdvancedDpiTable, Card, CardAttribute, CardBody, CardCollection, CardFilter,
    CenturionEqualizer, CropSettings, DpiTable, Equalizer, EqualizerMeta, MouseSettings, ProEqualizer, ReportRate, WebcamControl,
    WebcamSettings,
};
pub use card_id::{BuiltinCardId, BuiltinCategory, G_SHIFT_DEFAULT_CARD_ID, INVALID_CARD_ID};
pub use color::{Color, Rgba};
pub use configuration::Configuration;
pub use device::{BoolValue, Capabilities, DeviceInfo, DeviceInfoList, DeviceSlot, MouseInfo};
pub use dpi::{DpiConstraints, DpiCorrection, DpiCorrections, MAX_DPI_LEVELS};
pub use error::RuleError;
pub use l10n::is_localization_key;
pub use lighting::{
    EffectId, EffectPrefab, EffectPrefabs, LightingEffect, LightingState, Palette, ZoneType,
};
pub use macros::{Macro, MacroColor, MacroKind, MacroType, MouseAction, Sequence, SequenceComponent};
pub use onboard::{OnboardProfile, OnboardProfileDirectory};
pub use profile::{
    Assignment, PersistentFeature, PersistentFeatures, Profile, ProfileId, Profiles,
};
pub use settings_doc::GhubSettingsDocument;
pub use slot::SlotId;
