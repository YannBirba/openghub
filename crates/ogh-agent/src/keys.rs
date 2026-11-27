//! Settings keys and well-known paths.
//!
//! Setting keys reuse the names of G HUB's `settings.db` document so an
//! imported document keeps working and an export stays readable by G HUB.

/// Persistent features (`profiles.PersistentFeatures`).
pub const PERSISTENT_FEATURES: &str = ogh_store::SETTING_PERSISTENT_FEATURES;
/// Persistent ("locked") profile, `{}` or `{"id": …}`.
pub const PERSISTENT_PROFILE: &str = "persistent";
/// Devices ever seen (`Device.Known.List`).
pub const KNOWN_DEVICES: &str = "devices/known";
/// Custom colour palette.
pub const CUSTOM_PALETTE: &str = "lighting_custom_palette";
/// Turn lighting off after inactivity (HYPOTHESIS: G HUB's `lighting_sleep`).
pub const LIGHTING_SLEEP: &str = "lighting_sleep";
/// Configuration members without a G HUB settings key (Open G HUB own).
pub const CONFIGURATION_EXTRA: &str = "ogh/configuration";
/// Names the user gave to devices (F-HOM-07), by device signature.
pub const GIVEN_NAMES: &str = "ogh/given_names";
/// Version that created the settings.
pub const FIRST_RUN_VERSION: &str = "first_run_version";
/// Creation time of the settings.
pub const CREATED: &str = "created";

/// Per-device onboard-mode preference.
pub fn onboard_mode(signature: &str) -> String {
    format!("devices/{signature}/onboard_mode")
}

/// Last onboard profile slot selected on a device (the device reports 0
/// while in host mode).
pub fn onboard_active(signature: &str) -> String {
    format!("devices/{signature}/onboard_active")
}

/// F-DPI-13: angle snapping choice of a device (`true` / `false`). G HUB's
/// renderer keeps it in the device's `globalSettings`, not per profile.
pub fn angle_snapping(signature: &str) -> String {
    format!("devices/{signature}/angle_snapping")
}

/// Wireless report rate chosen with `/wireless/<id>/report_rate`
/// (F-DPI-11), Hz.
pub fn wireless_report_rate(signature: &str) -> String {
    format!("devices/{signature}/wireless_report_rate")
}

/// F-DPI-16: named DPI corrections of a device (`mouse.Dpi.Corrections`).
pub fn dpi_corrections(signature: &str) -> String {
    format!("devices/{signature}/dpi_corrections")
}

/// `/profile/active`.
pub const PATH_PROFILE_ACTIVE: &str = "/profile/active";
/// Agent-internal broadcast: a DPI button changed the DPI (`mouse.Dpi`),
/// shown as G HUB's `OSD_DPI_CHANGED` notification (F-DPI-10).
pub const PATH_OSD_DPI: &str = "/osd/dpi";
/// `/profile/persistent`.
pub const PATH_PROFILE_PERSISTENT: &str = "/profile/persistent";
/// `/profiles/update`.
pub const PATH_PROFILES_UPDATE: &str = "/profiles/update";
/// `/profiles/persistent_features`.
pub const PATH_PERSISTENT_FEATURES: &str = "/profiles/persistent_features";
/// `/agent/quit` (Open G HUB extension): the agent is quitting.
pub const PATH_AGENT_QUIT: &str = "/agent/quit";
/// `/devices/state/changed`.
pub const PATH_DEVICE_STATE: &str = "/devices/state/changed";
/// `/applications`.
pub const PATH_APPLICATIONS: &str = "/applications";
/// `/cards/updated`.
pub const PATH_CARDS_UPDATED: &str = "/cards/updated";
/// `/configuration`.
pub const PATH_CONFIGURATION: &str = "/configuration";
/// `/lighting/palette/custom`.
pub const PATH_CUSTOM_PALETTE: &str = "/lighting/palette/custom";
/// `/lighting/turn_off_for_inactivity`.
pub const PATH_LIGHTING_SLEEP: &str = "/lighting/turn_off_for_inactivity";
