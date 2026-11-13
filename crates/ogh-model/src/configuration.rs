//! Global application configuration (`/configuration`).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// `application.Configuration` payload.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Configuration {
    /// Start with the session.
    pub autolaunch: bool,
    /// UI language (`fr-FR`).
    pub language: String,
    /// Onboarding shown.
    pub onboarding_shown: bool,
    /// Migration dialog shown.
    pub migration_shown: bool,
    /// Coach marks already seen.
    pub seen_coach_marks: Vec<String>,
    /// Brand.
    pub brand: String,
    /// Notifications enabled.
    pub notifications_enabled: bool,
    /// Low battery notifications.
    pub low_battery_notifications_enabled: bool,
    /// Lock notifications.
    pub lock_notifications_enabled: bool,
    /// Left-handed mode.
    pub mouse_buttons_swapped: bool,
    /// `grid` or carousel.
    pub home_layout: String,
    /// Device recommendations.
    pub device_recommendation: bool,
    /// Country.
    pub country_or_region: String,
    /// Free key/value list.
    pub key_value: Vec<Value>,
    /// Other members.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}
