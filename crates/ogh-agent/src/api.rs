//! Request dispatch: the route table and every handler.
//!
//! Payload shapes follow the live G HUB captures for `GET` answers. `SET` /
//! `REMOVE` payloads were never captured (the investigation was read-only):
//! each one is documented with a `HYPOTHESIS:` note.

use std::sync::OnceLock;

use ogh_hid::features::ids;
use ogh_hid::features::onboard::OnboardMode;
use ogh_model::card_id::{self, BuiltinCardId};
use ogh_model::dpi::DpiConstraints;
use ogh_model::lighting::FirmwareLightingSettings;
use ogh_model::profile::{ProfileId, DEFAULT_PROFILE_NAME, MAX_PROFILE_NAME_LEN};
use ogh_model::{
    Application, CardAttribute, CardCollection, CardFilter, Color, Configuration, LightingEffect,
    LightingState, Palette, PersistentFeature, PersistentFeatures, Profile, Profiles,
};
use ogh_protocol::{AnyPayload, Broadcast, PathParams, Request, Response, Router, TypeUrl, Verb};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::agent::Inner;
use crate::devices::convert::{lighting_state, onboard_directory, parse_slot_name, zone_type};
use crate::devices::{catalog, Connected};
use crate::engine::persistent_features;
use crate::error::{ApiError, ApiResult};
use crate::keys;
use crate::types::{
    urls, AssignmentRequest, DpiPayload, Enable, KnownList, OnboardModePayload, ProfileSlotPayload,
};

/// `GET /macros/validate` payload: the macro to check. HYPOTHESIS: G HUB
/// answers a GET without this payload with "Wrong payload format!" (observed);
/// the field name is ours.
#[derive(Debug, serde::Deserialize)]
struct MacroValidatePayload {
    #[serde(rename = "macro")]
    macro_: ogh_model::Macro,
}

/// Answer of `GET /macros/validate`.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct MacroValidation {
    valid: bool,
    issues: Vec<crate::macro_validate::MacroIssue>,
}

/// One slot of the overview (`/onboard_profiles/<id>/slots`).
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OnboardSlotView {
    onboard_slot_id: String,
    enabled: bool,
    /// Empty string for a slot without data.
    name: String,
    empty: bool,
    /// Share of the slot's sector that holds data, in percent.
    used_percent: u8,
}

/// Overview of the onboard memory (`/onboard_profiles/<id>/slots`).
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OnboardSlotsView {
    active_profile: String,
    storage_used_percent: u8,
    slots: Vec<OnboardSlotView>,
}

/// One-slot operation of the onboard memory (F-ONB-05/06/08).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SlotOp {
    Enable,
    Disable,
    Rename,
    Restore,
}

/// Payload of the one-slot routes.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct SlotOpPayload {
    onboard_slot_id: String,
    name: String,
}

/// `SET /onboard_profiles/<id>/profile` payload: which onboard slot to write
/// and which software profile to copy into it.
#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct OnboardSavePayload {
    onboard_slot_id: String,
    profile_id: String,
}

/// Every implemented path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Route {
    DevicesList,
    DevicesKnown,
    DevicesStateChanged,
    AgentQuit,
    AgentStatus,
    AgentCrash,
    Profiles,
    ProfilesUpdate,
    ProfileActive,
    Profile,
    ProfilePersistent,
    PersistentFeatures,
    Applications,
    Application,
    ApplicationDisable,
    ApplicationCategoryColor,
    Cards,
    CardsUpdated,
    Card,
    Assignment,
    Configuration,
    MouseInfo,
    MouseDpi,
    WebcamControls,
    MState,
    MStateChanged,
    Scripts,
    ScriptNew,
    ScriptDelete,
    ScriptName,
    ScriptDescription,
    ScriptDuplicate,
    ScriptContent,
    ScriptOutput,
    /// F-DPI-10 announcements (subscribe only).
    OsdDpi,
    ProfileScript,
    ApplicationsScan,
    OnboardRestoreDefaults,
    /// F-ONB-07: defragmentation of the onboard memory.
    OnboardDefragment,
    /// F-ONB-05/06/08: one slot of the onboard memory.
    OnboardSlotOp(SlotOp),
    GivenName,
    GhubImport,
    ConfigExport,
    ConfigImport,
    OnboardProfiles,
    OnboardActive,
    OnboardMode,
    OnboardSave,
    OnboardSlots,
    OnboardSlotsCached,
    MacrosValidate,
    LightingState,
    Palette(&'static str),
    /// Compatibility routes (see [`crate::compat`]), keyed by template.
    Compat(&'static str),
    LightingSleep,
    /// F-UPD-01/02/09.
    Updates,
    /// F-UPD-07.
    UpdatesRepair,
    UpdatesReset,
    /// F-UPD-08 (Open G HUB extension).
    AgentDiagnostics,
    FeatureFlags,
    InputEvents,
}

/// Verbs accepted by a route.
#[derive(Debug, Clone, Copy)]
struct Spec {
    route: Route,
    get: bool,
    set: bool,
    remove: bool,
    subscribe: bool,
    /// Every verb needs a payload (checked before the verb, like G HUB:
    /// `GET /card` answers "Wrong payload format!").
    payload: bool,
}

const fn spec(route: Route, verbs: &str) -> Spec {
    let b = verbs.as_bytes();
    let mut s = Spec {
        route,
        get: false,
        set: false,
        remove: false,
        subscribe: false,
        payload: false,
    };
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'G' => s.get = true,
            b'S' => s.set = true,
            b'R' => s.remove = true,
            b'U' => s.subscribe = true,
            b'P' => s.payload = true,
            _ => {}
        }
        i += 1;
    }
    s
}

/// F-PRO-18: unified profiles / activities. Paths of G HUB's renderer
/// (`app.asar`): `GET /unified_profiles/{activities, activities/active,
/// activity/persistent, statuses}` (also subscribed), `SET|REMOVE
/// /unified_profiles/activity`, `SET /unified_profiles/activity/{manual,
/// deactivate}`, `SET /unified_profiles/assignment`. The G HUB 2025.3 agent
/// answers `NO_SUCH_PATH` (corpus `get__unified_profiles__*`): they are
/// deliberately absent from this table, so every verb answers the same.
pub const UNIFIED_PROFILES_PATHS: &[&str] = &[
    "/unified_profiles/activities",
    "/unified_profiles/activities/active",
    "/unified_profiles/activity",
    "/unified_profiles/activity/persistent",
    "/unified_profiles/activity/manual",
    "/unified_profiles/activity/deactivate",
    "/unified_profiles/statuses",
    "/unified_profiles/assignment",
];

/// `(template, spec)`; verbs: G = GET, S = SET, R = REMOVE, U = SUBSCRIBE;
/// P = payload required whatever the verb.
const ROUTES: &[(&str, Spec)] = &[
    ("/devices/list", spec(Route::DevicesList, "G")),
    ("/devices/list/known", spec(Route::DevicesKnown, "G")),
    (
        "/devices/state/changed",
        spec(Route::DevicesStateChanged, "U"),
    ),
    // Open G HUB extension: broadcast when the agent quits (tray "Quit"),
    // so the UI closes with it.
    ("/agent/quit", spec(Route::AgentQuit, "U")),
    // Open G HUB extension: `{scanDone}` once the first device scan ended.
    ("/agent/status", spec(Route::AgentStatus, "G")),
    // Open G HUB extension (F-CRA-01): the crash this agent restarted
    // after, `{}` if none; SET acknowledges it (the UI has shown it).
    ("/agent/crash", spec(Route::AgentCrash, "GS")),
    // Open G HUB extension: version and paths (About tab's debug block).
    ("/agent/diagnostics", spec(Route::AgentDiagnostics, "G")),
    ("/profiles", spec(Route::Profiles, "G")),
    ("/profiles/update", spec(Route::ProfilesUpdate, "U")),
    ("/profile/active", spec(Route::ProfileActive, "GSU")),
    ("/profile", spec(Route::Profile, "SRP")),
    (
        "/profile/persistent",
        spec(Route::ProfilePersistent, "GSRU"),
    ),
    (
        "/profiles/persistent_features",
        spec(Route::PersistentFeatures, "GSRU"),
    ),
    ("/applications", spec(Route::Applications, "GU")),
    // Memory banks M1…Mn (F-ASG-13): `{mState, count}`; one-bank devices
    // answer NO_SUCH_PATH, like G HUB for the G502.
    ("/input/%(id)s/mstate", spec(Route::MState, "GS")),
    ("/input/mstate/changed", spec(Route::MStateChanged, "U")),
    // Lua scripts (F-PRO-16), shapes of the G HUB renderer.
    ("/scripts", spec(Route::Scripts, "GU")),
    ("/script/new", spec(Route::ScriptNew, "GS")),
    ("/script/delete", spec(Route::ScriptDelete, "SP")),
    ("/script/name", spec(Route::ScriptName, "SP")),
    ("/script/description", spec(Route::ScriptDescription, "SP")),
    ("/script/duplicate", spec(Route::ScriptDuplicate, "SP")),
    ("/script/editor/content", spec(Route::ScriptContent, "GSP")),
    ("/script/editor/output", spec(Route::ScriptOutput, "U")),
    ("/osd/dpi", spec(Route::OsdDpi, "U")),
    ("/profile/script_id", spec(Route::ProfileScript, "SP")),
    // "SCAN NOW" (G HUB renderer: RESCAN_FOR_APPLICATIONS).
    ("/applications/scan", spec(Route::ApplicationsScan, "S")),
    ("/application", spec(Route::Application, "SRP")),
    // `{applicationId, isDisabled}` (G HUB renderer, EDIT_APPLICATION flow).
    ("/application/disable", spec(Route::ApplicationDisable, "S")),
    ("/application/category_color", spec(Route::ApplicationCategoryColor, "S")),
    ("/cards", spec(Route::Cards, "G")),
    ("/cards/updated", spec(Route::CardsUpdated, "U")),
    ("/card", spec(Route::Card, "SRP")),
    ("/assignment", spec(Route::Assignment, "SP")),
    ("/configuration", spec(Route::Configuration, "GSU")),
    ("/mouse/%(id)s/info", spec(Route::MouseInfo, "G")),
    ("/mouse/%(id)s/dpi", spec(Route::MouseDpi, "GSU")),
    ("/webcam/%(id)s/controls", spec(Route::WebcamControls, "GS")),
    // `{value}` (G HUB renderer, SET_DEVICE_GIVEN_NAME); GET adds `maxLength`.
    ("/devices/%(id)s/given_name", spec(Route::GivenName, "GS")),
    ("/ghub/import", spec(Route::GhubImport, "GS")),
    ("/config/export", spec(Route::ConfigExport, "SP")),
    ("/config/import", spec(Route::ConfigImport, "SP")),
    (
        "/onboard_profiles/%(id)s/profiles",
        spec(Route::OnboardProfiles, "GU"),
    ),
    (
        "/onboard_profiles/%(id)s/active_profile",
        spec(Route::OnboardActive, "GSU"),
    ),
    (
        "/onboard_profiles/%(id)s/onboard_mode",
        spec(Route::OnboardMode, "GSU"),
    ),
    (
        "/onboard_profiles/%(id)s/profile",
        spec(Route::OnboardSave, "S"),
    ),
    // Factory reset of the onboard memory (G HUB renderer:
    // SET_ONBOARD_RESTORE_DEFAULTS; payload not used).
    (
        "/onboard_profiles/%(id)s/restore_defaults",
        spec(Route::OnboardRestoreDefaults, "S"),
    ),
    // F-ONB-07 (G HUB renderer: SET_DEFRAGMENT_ONBOARD_MEMORY, payload not
    // used). SUBSCRIBE: progress broadcasts (Open G HUB extension).
    (
        "/onboard_profiles/%(id)s/defragment",
        spec(Route::OnboardDefragment, "SU"),
    ),
    ("/onboard_profiles/%(id)s/enable_profile", spec(Route::OnboardSlotOp(SlotOp::Enable), "S")),
    ("/onboard_profiles/%(id)s/disable_profile", spec(Route::OnboardSlotOp(SlotOp::Disable), "S")),
    ("/onboard_profiles/%(id)s/edit_profile", spec(Route::OnboardSlotOp(SlotOp::Rename), "S")),
    ("/onboard_profiles/%(id)s/restore_default_profile", spec(Route::OnboardSlotOp(SlotOp::Restore), "S")),
    (
        "/onboard_profiles/%(id)s/slots",
        spec(Route::OnboardSlots, "G"),
    ),
    // Open G HUB extension: the cached slot list, or `{pending: true}` while
    // it is read in the background (never waits for the ~1.7 s HID read).
    (
        "/onboard_profiles/%(id)s/slots_cached",
        spec(Route::OnboardSlotsCached, "G"),
    ),
    ("/macros/validate", spec(Route::MacrosValidate, "G")),
    ("/lighting/%(id)s/state", spec(Route::LightingState, "GS")),
    (
        "/lighting/palette/gsignature",
        spec(Route::Palette("gsignature"), "GU"),
    ),
    (
        "/lighting/palette/vibrant",
        spec(Route::Palette("vibrant"), "GU"),
    ),
    (
        "/lighting/palette/pastel",
        spec(Route::Palette("pastel"), "GU"),
    ),
    ("/lighting/palette/mono", spec(Route::Palette("mono"), "GU")),
    (
        "/lighting/palette/custom",
        spec(Route::Palette("custom"), "GSU"),
    ),
    (
        "/lighting/turn_off_for_inactivity",
        spec(Route::LightingSleep, "GSU"),
    ),
    // F-UPD-01/02 (Open G HUB: the project's GitHub releases).
    ("/updates/status", spec(Route::Updates, "GU")),
    ("/updates/check_now", spec(Route::Updates, "S")),
    ("/updates/download", spec(Route::Updates, "S")),
    ("/updates/install", spec(Route::Updates, "S")),
    ("/updates/restart_now", spec(Route::Updates, "S")),
    // F-UPD-09: broadcast only.
    ("/updates/frontend_restart_incoming", spec(Route::Updates, "U")),
    // F-UPD-07: G HUB's renderer sends GET repair, SET reset (no payload).
    (
        "/updates/repair_configuration",
        spec(Route::UpdatesRepair, "G"),
    ),
    ("/updates/reset", spec(Route::UpdatesReset, "S")),
    ("/feature_flags", spec(Route::FeatureFlags, "G")),
    // Open G HUB extension: host-mode button events (UI feedback).
    (
        crate::buttons::PATH_INPUT_EVENTS,
        spec(Route::InputEvents, "GU"),
    ),
];

fn router() -> &'static Router<Spec> {
    static R: OnceLock<Router<Spec>> = OnceLock::new();
    R.get_or_init(|| {
        let mut r = Router::new();
        for (tpl, s) in ROUTES {
            if let Err(e) = r.insert(tpl, *s) {
                tracing::error!("bad route {tpl}: {e}");
            }
        }
        for (tpl, verbs) in crate::compat::ROUTES
            .iter()
            .chain(crate::webcam_routes::ROUTES)
            .chain(crate::keyboard_routes::ROUTES)
            .chain(crate::hosts_routes::ROUTES)
            .chain(crate::battery_routes::ROUTES)
            .chain(crate::audio_routes::ROUTES)
            .chain(crate::light_routes::ROUTES)
            .chain(crate::wheel_routes::ROUTES)
            .chain(crate::integrations::ROUTES)
        {
            if let Err(e) = r.insert(tpl, spec(Route::Compat(tpl), verbs)) {
                tracing::error!("bad route {tpl}: {e}");
            }
        }
        r
    })
}

/// Every route template with its verbs (documentation, conformance).
pub fn routes() -> Vec<(&'static str, Vec<Verb>)> {
    ROUTES
        .iter()
        .copied()
        .chain(
            crate::compat::ROUTES
                .iter()
                .chain(crate::webcam_routes::ROUTES)
                .chain(crate::keyboard_routes::ROUTES)
                .chain(crate::hosts_routes::ROUTES)
                .chain(crate::battery_routes::ROUTES)
                .chain(crate::audio_routes::ROUTES)
                .chain(crate::light_routes::ROUTES)
                .chain(crate::wheel_routes::ROUTES)
                .chain(crate::integrations::ROUTES)
                .map(|(t, v)| (*t, spec(Route::Compat(t), v))),
        )
        .map(|(t, s)| {
            let mut v = Vec::new();
            if s.get {
                v.push(Verb::Get);
            }
            if s.set {
                v.push(Verb::Set);
            }
            if s.remove {
                v.push(Verb::Remove);
            }
            if s.subscribe {
                v.push(Verb::Subscribe);
            }
            (t, v)
        })
        .collect()
}

/// `true` when `path` (concrete or template) accepts `SUBSCRIBE`.
pub fn is_subscribable(path: &str) -> bool {
    if let Some(m) = router().route(path) {
        return m.value.subscribe;
    }
    // Template subscriptions (`/mouse/%(id)s/dpi`).
    routes()
        .iter()
        .any(|(t, v)| *t == path && v.contains(&Verb::Subscribe))
}

// ------------------------------------------------------------------ helpers

pub(crate) fn pack<T: Serialize>(url: TypeUrl, v: &T) -> ApiResult<Option<AnyPayload>> {
    Ok(Some(AnyPayload::pack(&url, v)?))
}

/// Parse error of a payload: a JSON type mismatch on a known field makes
/// the message unreadable (observed: `INVALID_MESSAGE_RECEIVED`); unknown
/// fields are ignored by serde, like G HUB's protobuf parser.
fn parse_error(e: ogh_protocol::ProtocolError) -> ApiError {
    match e {
        ogh_protocol::ProtocolError::Json(j)
            if j.classify() == serde_json::error::Category::Data =>
        {
            ApiError::invalid_message()
        }
        _ => ApiError::wrong_payload(),
    }
}

pub(crate) fn payload<T: DeserializeOwned>(req: &Request) -> ApiResult<T> {
    req.payload
        .as_ref()
        .ok_or_else(ApiError::wrong_payload)?
        .unpack()
        .map_err(parse_error)
}

pub(crate) fn payload_or_default<T: DeserializeOwned + Default>(req: &Request) -> ApiResult<T> {
    match &req.payload {
        None => Ok(T::default()),
        Some(p) => p.unpack().map_err(parse_error),
    }
}

impl Route {
    /// Script operation of a script route.
    fn script_op(self) -> crate::scripts::Op {
        use crate::scripts::Op;
        match self {
            Route::ScriptNew => Op::New,
            Route::ScriptDelete => Op::Delete,
            Route::ScriptName => Op::Name,
            Route::ScriptDescription => Op::Description,
            Route::ScriptDuplicate => Op::Duplicate,
            Route::ScriptContent => Op::Content,
            Route::ProfileScript => Op::ProfileScript,
            _ => Op::List,
        }
    }
}

/// Marker: the request must be answered with `INVALID_MESSAGE_RECEIVED`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct InvalidPayload;

/// F-PRO-14: slots a persistent feature locks when the request names none:
/// the master profile's assignments matching the feature, by G HUB's
/// renderer rules (`configuringSlots` computed from the active profile).
///
/// * `ASSIGNMENTS`: the model's button and wheel slots (`_g`, `_scroll`) and
///   its FKC `input_configuration` slot (G HUB uses the latter alone for
///   FKC keyboards; HYPOTHESIS: taking both is equivalent, a model has one
///   or the other).
/// * `WEBCAM`: the per-instance camera slots (`<signature>:CROP_SETTINGS`…)
///   or the per-model ones (`camera_crop_settings`…).
/// * `MICROPHONE`: `microphone_settings` / `blue_voice_settings` (stored
///   only: no headset is handled yet).
///
/// Other types return no slot (the caller must send them).
pub(crate) fn feature_slots(master: &Profile, f: &ogh_model::PersistentFeature) -> Vec<String> {
    let prefix = f.device_prefix.as_str();
    let signature = f.device_signature.as_str();
    let of_model = |s: &str| !prefix.is_empty() && s.contains(prefix);
    let keep = |s: &str| match f.feature_type.as_str() {
        "ASSIGNMENTS" => {
            of_model(s)
                && (s.contains("_g") || s.contains("_scroll") || s == format!("{prefix}_input_configuration"))
        }
        "WEBCAM" if !signature.is_empty() => s
            .strip_prefix(signature)
            .and_then(|r| r.strip_prefix(':'))
            .is_some_and(|a| ["CROP_SETTINGS", "EXPOSURE_SETTINGS", "IMAGE_SETTINGS", "FOCUS_SETTINGS"].contains(&a)),
        "WEBCAM" => {
            of_model(s)
                && [
                    "camera_crop_settings",
                    "camera_exposure_settings",
                    "camera_image_settings",
                    "camera_focus_settings",
                ]
                .iter()
                .any(|a| s.contains(a))
        }
        "MICROPHONE" => of_model(s) && (s.contains("microphone_settings") || s.contains("blue_voice_settings")),
        _ => false,
    };
    master
        .assignments
        .iter()
        .filter(|a| keep(&a.slot_id))
        .map(|a| a.slot_id.clone())
        .collect()
}

pub(crate) fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Longest device name (characters). G HUB asks the device
/// (`GET_DEVICE_GIVEN_NAME_MAX_LENGTH`); names are kept by Open G HUB here,
/// so one bound serves every device.
pub(crate) const GIVEN_NAME_MAX_LENGTH: u32 = 32;

pub(crate) fn device_id(params: &PathParams) -> ApiResult<&str> {
    params.id().ok_or_else(ApiError::no_such_path)
}

pub(crate) fn require_feature(dev: &Connected, feature: u16) -> ApiResult<()> {
    if dev.probe.identity.features.iter().any(|f| f.id == feature) {
        Ok(())
    } else {
        Err(ApiError::no_such_path())
    }
}

/// Writes one effect per zone of `dev` (software lighting, not saved to
/// the device). Every zone must exist and every effect be playable.
pub(crate) async fn write_zone_effects<'a>(
    dev: &Connected,
    effects: impl Iterator<Item = &'a LightingEffect>,
) -> ApiResult<()> {
    let mut writes = Vec::new();
    for e in effects {
        let zone = dev
            .probe
            .zones
            .iter()
            .find(|z| zone_type(z.location) == e.zone_type)
            .ok_or_else(|| ApiError::invalid_arg(format!("no zone {}", e.zone_type)))?;
        let fx = crate::devices::convert::led_effect(e)
            .ok_or_else(|| ApiError::not_supported(format!("effect {}", e.id)))?;
        writes.push((zone.index, fx));
    }
    dev.worker
        .call(move |d| -> ogh_hid::Result<()> {
            for (z, fx) in &writes {
                d.set_zone_effect(*z, fx, false)?;
            }
            Ok(())
        })
        .await??;
    Ok(())
}

/// Original palettes (Open G HUB colours, not G HUB's).
fn static_palette(name: &str) -> Vec<&'static str> {
    match name {
        "gsignature" => vec!["#00A3FF", "#FF2E63", "#7DFF3A", "#FFB000"],
        "vibrant" => vec![
            "#FF2D2D", "#FF8A00", "#FFE600", "#3DFF5A", "#00FFA3", "#00E5FF", "#2D6BFF", "#8B2DFF",
            "#FF2DD4", "#FFFFFF",
        ],
        "pastel" => vec![
            "#FFB3BA", "#FFDFBA", "#FFFFBA", "#BAFFC9", "#BAE1FF", "#D7BAFF", "#FFBAF0", "#C9F2EE",
        ],
        "mono" => vec![
            "#FFFFFF", "#D9D9D9", "#B3B3B3", "#8C8C8C", "#666666", "#404040",
        ],
        _ => Vec::new(),
    }
}

/// `(Configuration member, G HUB settings key)`.
///
/// HYPOTHESIS: inferred from matching names between `GET /configuration`
/// and the keys of `settings.db`.
const CONFIG_KEYS: &[(&str, &str)] = &[
    ("autolaunch", "autostart"),
    ("language", "language"),
    ("onboardingShown", "onboarding_shown"),
    ("migrationShown", "migration_shown"),
    ("seenCoachMarks", "seen_coach_marks"),
    ("brand", "brand"),
    ("notificationsEnabled", "notifications_enabled"),
    (
        "lowBatteryNotificationsEnabled",
        "low_battery_notifications_enabled",
    ),
    ("lockNotificationsEnabled", "lock_notifications_enabled"),
    ("mouseButtonsSwapped", "mouse_buttons_swapped"),
    ("homeLayout", "home_layout"),
    ("deviceRecommendation", "device_recommendation_enabled"),
    (
        "blueVoiceAdvancedControlsEnabled",
        "blue_voice_advanced_controls_enabled",
    ),
    ("marketingEmailsOptinShown", "marketing_emails_optin_shown"),
    ("profileSetupPopupShown", "profile_setup_popup_shown"),
    ("webcamInUse", "webcam_in_use"),
    ("nonInteractivePrompted", "non_interactive_prompted"),
];

/// Loose structural limits used to validate `MOUSE_SETTINGS` cards that
/// are not tied to a device (values are snapped to the sensor grid when
/// applied).
/// LIGHTSYNC slot of the G HUB renderer (`lighting_setting_sync`, no
/// device prefix): the profile's `syncLightingCard` (F-LGT-12).
pub(crate) const SYNC_LIGHTING_SLOT: &str = "lighting_setting_sync";

const LOOSE_DPI: DpiConstraints = DpiConstraints {
    min: 1,
    max: 65_535,
    step: 1,
    max_levels: ogh_model::MAX_DPI_LEVELS,
};

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct IdPayload {
    id: String,
    application_id: String,
}

// ------------------------------------------------------------------ dispatch

impl Inner {
    /// Answers one request (in-process clients: an unreadable payload is
    /// reported as `INVALID_ARG "Wrong payload format!"`).
    pub(crate) async fn dispatch(&self, req: &Request) -> Response {
        match self.dispatch_checked(req).await {
            Ok(r) => r,
            Err(InvalidPayload) => ApiError::wrong_payload().into_response(req),
        }
    }

    /// Answers one request, or reports that the payload made the whole
    /// message unreadable.
    pub(crate) async fn dispatch_checked(&self, req: &Request) -> Result<Response, InvalidPayload> {
        match self.dispatch_inner(req).await {
            Ok(payload) => Ok(Response::success(req, payload)),
            Err(e) if e.invalid_message => Err(InvalidPayload),
            Err(e) => {
                tracing::debug!(path = %req.path, verb = %req.verb, "request failed: {e}");
                Ok(e.into_response(req))
            }
        }
    }

    async fn dispatch_inner(&self, req: &Request) -> ApiResult<Option<AnyPayload>> {
        let m = router()
            .route(&req.path)
            .ok_or_else(ApiError::no_such_path)?;
        let s = *m.value;
        let allowed = match req.verb {
            Verb::Get => s.get,
            Verb::Set => s.set,
            Verb::Remove => s.remove,
            Verb::Subscribe | Verb::Unsubscribe => s.subscribe,
            _ => false,
        };
        // In-process (un)subscriptions only validate the path (the
        // WebSocket layer never answers them, like G HUB).
        if matches!(req.verb, Verb::Subscribe | Verb::Unsubscribe) {
            if !s.subscribe {
                return Err(ApiError::no_such_path());
            }
            if let Some(id) = m.params.id() {
                // F-BAT-05: a POWERPLAY pad is addressed by its receiver id.
                if matches!(s.route, Route::Compat(t) if crate::battery_routes::is_charge_pad_route(t))
                    && self.charge_pad(id).is_some()
                {
                    return Ok(None);
                }
                let dev = self.devices.get(id)?;
                if s.route == Route::Compat(crate::compat::IPROFILE) && !crate::compat::has_data_sync(&dev.info) {
                    return Err(ApiError::no_such_path());
                }
                // F-AUD-* / F-MIC-*: only on a device with the function.
                if let Route::Compat(t) = s.route {
                    if crate::audio_routes::is_audio_route(t) {
                        crate::audio_routes::check_subscription(t, &dev.info)?;
                    }
                }
            }
            return Ok(None);
        }
        if s.payload && req.payload.is_none() {
            return Err(ApiError::wrong_payload());
        }
        if !allowed {
            // Observed: an existing route called with a verb it does not
            // handle answers INVALID_ARG (not NO_SUCH_PATH).
            return Err(ApiError::invalid_arg(format!(
                "no handler for '{} {}'.",
                req.verb, req.path
            )));
        }
        let p = &m.params;
        let v = &req.verb;
        match s.route {
            Route::DevicesList => pack(
                urls::device_info_list(),
                &ogh_model::DeviceInfoList { device_infos: self.device_infos() },
            ),
            Route::DevicesKnown => pack(
                urls::known_list(),
                &self
                    .db
                    .read(|c| c.setting::<KnownList>(keys::KNOWN_DEVICES))
                    .unwrap_or_default(),
            ),
            Route::Profiles => pack(urls::profiles(), &self.profiles()),
            Route::ProfileActive if *v == Verb::Get => pack(
                urls::profile_id(),
                &ProfileId {
                    id: self.active_profile(),
                },
            ),
            Route::ProfileActive => self.set_profile_active(req).await,
            Route::Profile if *v == Verb::Set => self.set_profile(req).await,
            Route::Profile => self.remove_profile(req).await,
            Route::ProfilePersistent => self.profile_persistent(req).await,
            Route::PersistentFeatures => self.persistent_features(req).await,
            Route::Applications => pack(urls::applications(), &self.db.read(|c| c.applications())),
            Route::Application if *v == Verb::Set => self.set_application(req).await,
            Route::Application => self.remove_application(req).await,
            Route::ApplicationDisable => self.disable_application(req).await,
            Route::ApplicationCategoryColor => self.set_category_color(req).await,
            Route::Cards => self.get_cards(req),
            Route::Card if *v == Verb::Set => self.set_card(req).await,
            Route::Card => self.remove_card(req).await,
            Route::Assignment => self.set_assignment(req).await,
            Route::Configuration if *v == Verb::Get => {
                pack(urls::configuration(), &self.configuration())
            }
            Route::Configuration => self.set_configuration(req),
            Route::MouseInfo => {
                let dev = self.devices.get(device_id(p)?)?;
                let info = dev.mouse_info().ok_or_else(ApiError::no_such_path)?;
                pack(urls::mouse_info(), &info)
            }
            Route::MouseDpi => self.mouse_dpi(req, p).await,
            Route::WebcamControls => self.webcam_controls(req, p).await,
            Route::GivenName => self.given_name(req, p),
            Route::AgentStatus => Ok(Some(AnyPayload::new(
                urls::agent_status().to_string(),
                serde_json::json!({ "scanDone": self.scan_done.load(std::sync::atomic::Ordering::Acquire) })
                    .as_object()
                    .cloned()
                    .unwrap_or_default(),
            ))),
            Route::AgentCrash => {
                let mut last = crate::db::lock(&self.last_crash);
                if req.verb == Verb::Set {
                    if let Some(c) = last.take() {
                        tracing::info!(reference = %c.reference_id, "crash report acknowledged");
                    }
                }
                let body = last.as_ref().map_or_else(|| serde_json::json!({}), |c| serde_json::json!(c));
                Ok(Some(AnyPayload::new(
                    urls::agent_crash().to_string(),
                    body.as_object().cloned().unwrap_or_default(),
                )))
            }
            Route::GhubImport => {
                if req.verb == Verb::Set {
                    let r: crate::config_io::GhubImportRequest = payload(req)?;
                    let out = self.ghub_import(r).await?;
                    pack(urls::import_result(), &out)
                } else {
                    pack(urls::ghub_import_status(), &self.ghub_import_status())
                }
            }
            Route::ConfigExport => {
                let r: crate::config_io::ConfigFileRequest = payload(req)?;
                let path = self.export_config(&r.path).await?;
                pack(
                    urls::config_file(),
                    &crate::config_io::ConfigFileRequest {
                        path: path.display().to_string(),
                    },
                )
            }
            Route::ConfigImport => {
                let r: crate::config_io::ConfigFileRequest = payload(req)?;
                let out = self.import_from(std::path::Path::new(&r.path)).await?;
                pack(urls::import_result(), &out)
            }
            Route::OnboardProfiles => {
                let dev = self.devices.get(device_id(p)?)?;
                require_feature(&dev, ids::ONBOARD_PROFILES)?;
                let profiles = dev.worker.call(|d| d.read_onboard_profiles()).await??;
                let mut dir = onboard_directory(&profiles);
                dir.active_profile =
                    format!("PROFILE_{}", self.onboard_slot(&dev, profiles.active));
                pack(urls::onboard_directory(), &dir)
            }
            Route::OnboardActive
            | Route::OnboardMode
            | Route::OnboardSave
            | Route::OnboardRestoreDefaults
            | Route::OnboardDefragment
            | Route::OnboardSlotOp(_)
                if req.verb != Verb::Get =>
            {
                // The slot list is cached (a full read takes ~1.5 s): any
                // write to the onboard memory invalidates it.
                if let Ok(id) = device_id(p) {
                    crate::db::lock(&self.onboard_cache).remove(id);
                }
                match s.route {
                    Route::OnboardActive => self.onboard_active(req, p).await,
                    Route::OnboardMode => self.onboard_mode(req, p).await,
                    Route::OnboardRestoreDefaults => self.onboard_restore_defaults(req, p).await,
                    Route::OnboardDefragment => self.onboard_defragment(req, p).await,
                    Route::OnboardSlotOp(op) => self.onboard_slot_op(op, req, p).await,
                    _ => self.onboard_save(req, p).await,
                }
            }
            Route::OnboardActive => self.onboard_active(req, p).await,
            Route::OnboardMode => self.onboard_mode(req, p).await,
            Route::OnboardSave => self.onboard_save(req, p).await,
            Route::OnboardSlots => self.onboard_slots(p).await,
            Route::OnboardSlotsCached => self.onboard_slots_cached(p),
            Route::ApplicationsScan => self.scan_applications().await,
            Route::MState => self.m_state_route(req, p).await,
            Route::MStateChanged => Ok(None),
            Route::Scripts
            | Route::ScriptNew
            | Route::ScriptDelete
            | Route::ScriptName
            | Route::ScriptDescription
            | Route::ScriptDuplicate
            | Route::ScriptContent
            | Route::ProfileScript => self.script_route(s.route.script_op(), req),
            Route::ScriptOutput | Route::OsdDpi => Ok(None),
            Route::OnboardRestoreDefaults => self.onboard_restore_defaults(req, p).await,
            Route::OnboardDefragment => self.onboard_defragment(req, p).await,
            Route::OnboardSlotOp(op) => self.onboard_slot_op(op, req, p).await,
            Route::MacrosValidate => self.macros_validate(req),
            Route::LightingState => self.lighting_state(req, p).await,
            Route::Palette(name) => self.palette(req, name),
            Route::LightingSleep => self.lighting_sleep(req),
            Route::Updates => self.updates_route(&req.path).await,
            Route::UpdatesRepair => pack(
                TypeUrl::logi("updates", "RepairReport"),
                &self.repair_configuration().await?,
            ),
            Route::UpdatesReset => {
                let backup = self.reset_configuration().await?;
                pack(TypeUrl::logi("updates", "ResetReport"), &serde_json::json!({ "backupPath": backup }))
            }
            Route::AgentDiagnostics => pack(TypeUrl::logi("agent", "Diagnostics"), &self.diagnostics()),
            Route::InputEvents => pack(crate::buttons::event_list_url(), &self.buttons.recent()),
            // Observed: no flag set (empty message); the Electron-only
            // `backend_restart_disabled` flag is irrelevant to Open G HUB.
            Route::FeatureFlags => Ok(Some(AnyPayload::new(
                urls::feature_flags().to_string(),
                Map::new(),
            ))),
            Route::Compat(tpl) => self.compat(tpl, req, p).await,
            Route::DevicesStateChanged | Route::ProfilesUpdate | Route::CardsUpdated | Route::AgentQuit => {
                Err(ApiError::no_such_path())
            }
        }
    }

    pub(crate) fn publish<T: Serialize>(&self, path: &str, url: TypeUrl, v: &T) {
        match AnyPayload::pack(&url, v) {
            Ok(p) => self.bus.publish(Broadcast::new(path, Some(p))),
            Err(e) => tracing::error!("cannot pack broadcast for {path}: {e}"),
        }
    }

    fn profiles(&self) -> Profiles {
        self.db.read(|c| Profiles {
            profiles: c.profiles.clone(),
        })
    }

    pub(crate) fn publish_profiles(&self) {
        self.publish(
            keys::PATH_PROFILES_UPDATE,
            urls::profiles(),
            &self.profiles(),
        );
    }

    // ----------------------------------------------------------- profiles

    /// HYPOTHESIS: `SET /profile/active {id}` makes the profile active for
    /// its application and active now, until the foreground application
    /// changes.
    async fn set_profile_active(&self, req: &Request) -> ApiResult<Option<AnyPayload>> {
        let ProfileId { id } = payload(req)?;
        self.db.write(|c| c.set_active_for_application(&id))?;
        crate::db::lock(&self.engine).manual = Some(id.clone());
        self.publish_profiles();
        self.refresh_active().await;
        pack(
            urls::profile_id(),
            &ProfileId {
                id: self.active_profile(),
            },
        )
    }

    /// HYPOTHESIS: `SET /profile` carries a whole `Profile` (creation when
    /// `id` is empty or unknown, replacement otherwise, assignments
    /// included) and answers the stored profile.
    async fn set_profile(&self, req: &Request) -> ApiResult<Option<AnyPayload>> {
        let mut profile: Profile = payload(req)?;
        if profile.name.trim().is_empty() {
            profile.name = DEFAULT_PROFILE_NAME.into();
        }
        if profile.name.chars().count() > MAX_PROFILE_NAME_LEN {
            return Err(ApiError::invalid_arg(format!(
                "profile name longer than {MAX_PROFILE_NAME_LEN} characters"
            )));
        }
        if profile.id.is_empty() {
            profile.id = new_id();
        }
        let saved = self.db.write(|c| -> ApiResult<Profile> {
            if c.app(&profile.application_id).is_none() {
                return Err(ApiError::not_found(format!(
                    "application '{}' not found",
                    profile.application_id
                )));
            }
            let first_of_app = !c
                .profiles
                .iter()
                .any(|p| p.application_id == profile.application_id && p.id != profile.id);
            let make_active = profile.active_for_application || first_of_app;
            profile.active_for_application = false;
            c.upsert_profile(profile.clone());
            if make_active {
                c.set_active_for_application(&profile.id)?;
            }
            c.profile(&profile.id)
                .cloned()
                .ok_or_else(|| ApiError::runtime("profile vanished"))
        })?;
        self.publish_profiles();
        if !self.refresh_active().await && saved.id == self.active_profile() {
            self.apply_all().await;
        }
        pack(urls::profile(), &saved)
    }

    /// HYPOTHESIS: `REMOVE /profile {id}`; the last profile of an
    /// application cannot be removed; when the removed profile was the
    /// application's active one, its first remaining profile takes over.
    async fn remove_profile(&self, req: &Request) -> ApiResult<Option<AnyPayload>> {
        let IdPayload { id, .. } = payload(req)?;
        self.db.write(|c| -> ApiResult<()> {
            let p = c
                .profile(&id)
                .cloned()
                .ok_or_else(|| ApiError::not_found(format!("profile '{id}' not found")))?;
            let siblings: Vec<String> = c
                .profiles
                .iter()
                .filter(|x| x.application_id == p.application_id && x.id != id)
                .map(|x| x.id.clone())
                .collect();
            let Some(first) = siblings.first() else {
                return Err(ApiError::invalid_arg(
                    "the last profile of an application cannot be removed",
                ));
            };
            c.remove_profile(&id);
            if p.active_for_application {
                c.set_active_for_application(first)?;
            }
            if c.setting::<ProfileId>(keys::PERSISTENT_PROFILE)
                .is_some_and(|x| x.id == id)
            {
                c.set_setting_value(keys::PERSISTENT_PROFILE, Value::Object(Map::new()));
            }
            Ok(())
        })?;
        self.publish_profiles();
        self.refresh_active().await;
        pack(urls::profile_id(), &ProfileId { id })
    }

    /// `/profile/persistent`: the locked profile, stored like G HUB
    /// (`persistent` = `{}` or `{"id": …}`).
    async fn profile_persistent(&self, req: &Request) -> ApiResult<Option<AnyPayload>> {
        match req.verb {
            Verb::Set => {
                let ProfileId { id } = payload(req)?;
                self.db.write(|c| -> ApiResult<()> {
                    if c.profile(&id).is_none() {
                        return Err(ApiError::not_found(format!("profile '{id}' not found")));
                    }
                    c.set_setting(keys::PERSISTENT_PROFILE, &ProfileId { id: id.clone() })
                })?;
            }
            Verb::Remove => self.db.write(|c| {
                c.set_setting_value(keys::PERSISTENT_PROFILE, Value::Object(Map::new()))
            }),
            _ => {}
        }
        let current = self
            .db
            .read(|c| c.setting::<ProfileId>(keys::PERSISTENT_PROFILE))
            .unwrap_or_default();
        if req.verb != Verb::Get {
            self.publish(keys::PATH_PROFILE_PERSISTENT, urls::profile_id(), &current);
            self.refresh_active().await;
        }
        pack(urls::profile_id(), &current)
    }

    /// `/profiles/persistent_features`.
    ///
    /// HYPOTHESIS: `SET` merges — each feature of the payload replaces the
    /// feature with the same (type, devicePrefix, deviceSignature) and the
    /// payload assignments are upserted; `REMOVE` with features removes
    /// them (and the assignments of their slots), without payload clears
    /// everything.
    async fn persistent_features(&self, req: &Request) -> ApiResult<Option<AnyPayload>> {
        let same = |a: &PersistentFeature, b: &PersistentFeature| {
            a.feature_type == b.feature_type
                && a.device_prefix == b.device_prefix
                && a.device_signature == b.device_signature
        };
        // Per-instance (webcam) slots touched: re-apply those cameras;
        // a filter slot emptied takes the filter off (F-CAM-13).
        let mut camera_slots = false;
        let mut filters_off = Vec::new();
        if req.verb != Verb::Get {
            let incoming: PersistentFeatures = payload_or_default(req)?;
            camera_slots = incoming.assignments.iter().any(|a| a.slot_id.contains(':'));
            if req.verb == Verb::Remove {
                filters_off.extend(incoming.assignments.iter().filter_map(|a| {
                    let suffix = crate::camera_settings::VIDEO_SETTINGS;
                    a.slot_id.strip_suffix(suffix)?.strip_suffix(':').map(str::to_owned)
                }));
            }
            self.db.write(|c| -> ApiResult<()> {
                let mut pf = persistent_features(c);
                if req.verb == Verb::Set {
                    for mut f in incoming.features {
                        // F-PRO-14: locking keeps the master profile's
                        // settings: its cards become the persistent ones
                        // (a slot already persistent keeps its card).
                        let master = if f.master_profile.is_empty() {
                            None
                        } else {
                            c.profile(&f.master_profile).cloned()
                        };
                        if let Some(master) = master {
                            if f.configuring_slots.is_empty() {
                                f.configuring_slots = feature_slots(&master, &f);
                            }
                            for slot in &f.configuring_slots {
                                if pf.assignments.iter().any(|a| &a.slot_id == slot) {
                                    continue;
                                }
                                if let Some(card) = master.card_for_slot(slot) {
                                    pf.assignments.push(ogh_model::Assignment {
                                        slot_id: slot.clone(),
                                        card_id: card.to_owned(),
                                    });
                                }
                            }
                        }
                        pf.features.retain(|x| !same(x, &f));
                        pf.features.push(f);
                    }
                    for a in incoming.assignments {
                        pf.assignments.retain(|x| x.slot_id != a.slot_id);
                        pf.assignments.push(a);
                    }
                    if !incoming.sync_lighting_card.is_empty() {
                        pf.sync_lighting_card = incoming.sync_lighting_card;
                    }
                    if !incoming.lighting_card.is_empty() {
                        pf.lighting_card = incoming.lighting_card;
                    }
                } else if incoming.features.is_empty() && incoming.assignments.is_empty() {
                    pf = PersistentFeatures::default();
                } else {
                    for f in &incoming.features {
                        let slots: Vec<String> = pf
                            .features
                            .iter()
                            .filter(|x| same(x, f))
                            .flat_map(|x| x.configuring_slots.clone())
                            .collect();
                        pf.features.retain(|x| !same(x, f));
                        pf.assignments.retain(|a| !slots.contains(&a.slot_id));
                    }
                    for a in &incoming.assignments {
                        pf.assignments.retain(|x| x.slot_id != a.slot_id);
                    }
                }
                c.set_setting(keys::PERSISTENT_FEATURES, &pf)
            })?;
        }
        let pf = self.db.read(persistent_features);
        if req.verb != Verb::Get {
            self.publish(
                keys::PATH_PERSISTENT_FEATURES,
                urls::persistent_features(),
                &pf,
            );
            self.apply_all().await;
            if camera_slots {
                let off: Vec<&str> = filters_off.iter().map(String::as_str).collect();
                self.reapply_cameras(&off);
            }
        }
        pack(urls::persistent_features(), &pf)
    }

    // ------------------------------------------------------- applications

    /// HYPOTHESIS: `SET /application` carries a whole `Application`;
    /// a new application (empty or unknown id) gets a default profile
    /// sharing its UUID, as observed for G HUB's applications.
    async fn set_application(&self, req: &Request) -> ApiResult<Option<AnyPayload>> {
        let mut app: Application = payload(req)?;
        if app.name.trim().is_empty() {
            return Err(ApiError::invalid_arg("application name is empty"));
        }
        if app.id().is_empty() {
            app.application_id = new_id();
        }
        if app.application_id.is_empty() {
            app.application_id = app.database_id.clone();
        }
        if app.database_id.is_empty() {
            app.database_id = app.application_id.clone();
        }
        let saved = self.db.write(|c| -> ApiResult<Application> {
            if app.is_desktop() && c.apps.iter().any(|a| a.is_desktop() && a.id() != app.id()) {
                return Err(ApiError::invalid_arg(
                    "there is already a desktop application",
                ));
            }
            let is_new = c.app(app.id()).is_none();
            c.upsert_app(app.clone());
            if is_new && !c.profiles.iter().any(|p| p.application_id == app.id()) {
                c.upsert_profile(default_profile(app.id()));
            }
            Ok(app.clone())
        })?;
        self.publish(
            keys::PATH_APPLICATIONS,
            urls::applications(),
            &self.db.read(|c| c.applications()),
        );
        self.publish_profiles();
        self.refresh_active().await;
        pack(urls::application(), &saved)
    }

    /// `SET /applications/scan` (F-PRO-04): looks for installed games and
    /// adds them (each new one with a default profile); games already known
    /// are marked installed. Answers with the applications (HYPOTHESIS: the
    /// G HUB answer is not observed) and broadcasts `/applications`.
    pub(crate) async fn scan_applications(&self) -> ApiResult<Option<AnyPayload>> {
        let roots = self.scan_roots.clone();
        let started = std::time::Instant::now();
        let (found, catalog) = tokio::task::spawn_blocking(move || {
            let roots = roots.unwrap_or_else(crate::app_scan::ScanRoots::platform);
            let found = crate::app_scan::scan(&roots);
            let catalog = roots
                .catalog
                .as_ref()
                .and_then(|p| std::fs::read_to_string(p).ok())
                .map(|j| crate::app_scan::catalog_index(&j))
                .unwrap_or_default();
            (found, catalog)
        })
        .await
        .map_err(|e| ApiError::runtime(e.to_string()))?;
        let merged = self.db.write(|c| {
            let merged = crate::app_scan::merge(&c.apps, &found, &catalog, new_id);
            for app in merged.updated.iter().chain(&merged.added) {
                c.upsert_app(app.clone());
            }
            for app in &merged.added {
                if !c.profiles.iter().any(|p| p.application_id == app.application_id) {
                    c.upsert_profile(default_profile(&app.application_id));
                }
            }
            merged
        });
        tracing::info!(
            found = found.len(),
            added = merged.added.len(),
            updated = merged.updated.len(),
            ms = started.elapsed().as_millis() as u64,
            "applications scanned"
        );
        // F-PRO-21: commands of the games (their saved keys, else the
        // catalogue's).
        let installed = self.db.read(|c| c.apps.clone());
        let steam_roots = self
            .scan_roots
            .as_ref()
            .map(|r| r.steam.clone())
            .unwrap_or_else(|| crate::app_scan::ScanRoots::platform().steam);
        let binds = tokio::task::spawn_blocking(move || crate::game_commands::read_binds(&installed, &steam_roots))
            .await
            .map_err(|e| ApiError::runtime(e.to_string()))?;
        let lang = self
            .db
            .read(|c| c.setting::<String>("language"))
            .filter(|l| !l.is_empty())
            .unwrap_or_else(crate::locale::system_language);
        let cards = self.db.write(|c| crate::game_commands::seed(c, &lang, &binds));
        tracing::info!(games_with_saved_keys = binds.len(), cards = cards.len(), "game commands");
        let commands_changed = !cards.is_empty();
        if commands_changed {
            self.publish(
                keys::PATH_CARDS_UPDATED,
                urls::card_collection(),
                &CardCollection { cards, filter: None },
            );
        }
        let apps = self.db.read(|c| c.applications());
        if !merged.added.is_empty() || !merged.updated.is_empty() || commands_changed {
            self.publish(keys::PATH_APPLICATIONS, urls::applications(), &apps);
            self.publish_profiles();
            self.refresh_active().await;
        }
        pack(urls::applications(), &apps)
    }

    /// `/input/<id>/mstate` (F-ASG-13). HYPOTHESIS: the payload shape.
    async fn m_state_route(&self, req: &Request, p: &PathParams) -> ApiResult<Option<AnyPayload>> {
        #[derive(Serialize, Deserialize, Default)]
        #[serde(rename_all = "camelCase", default)]
        struct MState {
            device_id: String,
            m_state: u32,
            count: u32,
        }
        let dev = self.devices.get(device_id(p)?)?;
        let count = dev.info.mstate_count();
        if count <= 1 {
            return Err(ApiError::no_such_path());
        }
        if req.verb == Verb::Set {
            let MState { m_state, .. } = payload(req)?;
            self.set_m_state(&dev, m_state).await.map_err(ApiError::invalid_arg)?;
        }
        let out = MState { device_id: dev.info.id.clone(), m_state: self.m_state(&dev.info.id), count };
        let url = TypeUrl::logi("input", "MState");
        if req.verb == Verb::Set {
            self.publish("/input/mstate/changed", url.clone(), &out);
        }
        pack(url, &out)
    }

    /// Connected devices and webcams, with the names the user gave them.
    pub(crate) fn device_infos(&self) -> Vec<ogh_model::DeviceInfo> {
        let names: std::collections::HashMap<String, String> =
            self.db.read(|c| c.setting(keys::GIVEN_NAMES)).unwrap_or_default();
        let mut infos: Vec<_> =
            self.devices.connected().into_iter().chain(self.camera_infos()).chain(self.blocked_infos()).collect();
        for info in &mut infos {
            if let Some(n) = names.get(&info.device_signature) {
                info.given_name.clone_from(n);
            }
        }
        infos
    }

    /// `/devices/<id>/given_name` (F-HOM-07). `GET` → `{value, maxLength}`;
    /// `SET {value}` stores the name by device signature (an empty name
    /// goes back to the model name). The name stays in Open G HUB's
    /// settings: nothing is written to the device.
    fn given_name(&self, req: &Request, p: &PathParams) -> ApiResult<Option<AnyPayload>> {
        #[derive(Serialize, Deserialize, Default)]
        #[serde(rename_all = "camelCase", default)]
        struct GivenName {
            value: String,
            max_length: u32,
        }
        let id = device_id(p)?;
        let signature = self
            .device_infos()
            .into_iter()
            .find(|d| d.id == id)
            .map(|d| d.device_signature)
            .ok_or_else(|| ApiError::not_found(format!("device '{id}' not found")))?;
        let value = if req.verb == Verb::Set {
            let GivenName { value, .. } = payload(req)?;
            let value = value.trim().to_owned();
            if value.chars().count() > GIVEN_NAME_MAX_LENGTH as usize {
                return Err(ApiError::invalid_arg(format!("name longer than {GIVEN_NAME_MAX_LENGTH} characters")));
            }
            self.db.write(|c| -> ApiResult<()> {
                let mut names: std::collections::HashMap<String, String> =
                    c.setting(keys::GIVEN_NAMES).unwrap_or_default();
                if value.is_empty() {
                    names.remove(&signature);
                } else {
                    names.insert(signature.clone(), value.clone());
                }
                c.set_setting(keys::GIVEN_NAMES, &names)?;
                Ok(())
            })?;
            if let Some(info) = self.device_infos().into_iter().find(|d| d.id == id) {
                self.publish(keys::PATH_DEVICE_STATE, urls::device_info(), &info);
            }
            value
        } else {
            self.db
                .read(|c| c.setting::<std::collections::HashMap<String, String>>(keys::GIVEN_NAMES))
                .unwrap_or_default()
                .remove(&signature)
                .unwrap_or_default()
        };
        pack(urls::given_name(), &GivenName { value, max_length: GIVEN_NAME_MAX_LENGTH })
    }

    /// `SET /application/disable {applicationId, isDisabled}` (F-PRO-07): a
    /// disabled application no longer switches profiles automatically.
    /// The answer is the updated application (HYPOTHESIS: not observed).
    async fn disable_application(&self, req: &Request) -> ApiResult<Option<AnyPayload>> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Disable {
            application_id: String,
            is_disabled: bool,
        }
        let Disable { application_id, is_disabled } = payload(req)?;
        let saved = self.db.write(|c| -> ApiResult<Application> {
            let mut app = c
                .app(&application_id)
                .cloned()
                .ok_or_else(|| ApiError::not_found(format!("application '{application_id}' not found")))?;
            if app.is_desktop() && is_disabled {
                return Err(ApiError::invalid_arg("the desktop application cannot be disabled"));
            }
            app.is_disabled = is_disabled;
            c.upsert_app(app.clone());
            Ok(app)
        })?;
        self.publish(
            keys::PATH_APPLICATIONS,
            urls::applications(),
            &self.db.read(|c| c.applications()),
        );
        self.refresh_active().await;
        pack(urls::application(), &saved)
    }

    /// `SET /application/category_color {applicationId, categoryName,
    /// color: {hex} | null}` (F-ASG-24): colour of a command category,
    /// kept in the application's `categoryColors` (`[{tag, hex}]`, the form
    /// G HUB reads). `color: null` removes it. Answers the application.
    ///
    /// HYPOTHESIS: Open G HUB route. G HUB keeps the colours in the
    /// metadata of its COMMAND lighting effect
    /// (`metadata.commandMetadata.categoryColors`) and falls back to the
    /// application's `categoryColors`, which is where they are stored here
    /// (no COMMAND lighting effect is run).
    async fn set_category_color(&self, req: &Request) -> ApiResult<Option<AnyPayload>> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Hex {
            hex: String,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct CategoryColor {
            application_id: String,
            category_name: String,
            #[serde(default)]
            color: Option<Hex>,
        }
        let CategoryColor { application_id, category_name, color } = payload(req)?;
        if category_name.trim().is_empty() {
            return Err(ApiError::invalid_arg("category name is empty"));
        }
        let hex = color.map(|c| c.hex);
        if let Some(h) = &hex {
            if !h.starts_with('#') || ogh_model::color::parse_hex(h).is_none() {
                return Err(ApiError::invalid_arg(format!("'{h}' is not a #rrggbb colour")));
            }
        }
        let saved = self.db.write(|c| -> ApiResult<Application> {
            let mut app = c
                .app(&application_id)
                .cloned()
                .ok_or_else(|| ApiError::not_found(format!("application '{application_id}' not found")))?;
            app.set_category_color(&category_name, hex.as_deref());
            c.upsert_app(app.clone());
            Ok(app)
        })?;
        self.publish(
            keys::PATH_APPLICATIONS,
            urls::applications(),
            &self.db.read(|c| c.applications()),
        );
        pack(urls::application(), &saved)
    }

    /// HYPOTHESIS: `REMOVE /application {applicationId}` (`id` accepted);
    /// removes its profiles; the desktop application cannot be removed.
    async fn remove_application(&self, req: &Request) -> ApiResult<Option<AnyPayload>> {
        let p: IdPayload = payload(req)?;
        let id = if p.application_id.is_empty() {
            p.id
        } else {
            p.application_id
        };
        self.db.write(|c| -> ApiResult<()> {
            let app = c
                .app(&id)
                .ok_or_else(|| ApiError::not_found(format!("application '{id}' not found")))?;
            if app.is_desktop() {
                return Err(ApiError::invalid_arg(
                    "the desktop application cannot be removed",
                ));
            }
            c.remove_app(&id);
            Ok(())
        })?;
        self.publish(
            keys::PATH_APPLICATIONS,
            urls::applications(),
            &self.db.read(|c| c.applications()),
        );
        self.publish_profiles();
        self.refresh_active().await;
        pack(urls::applications(), &self.db.read(|c| c.applications()))
    }

    // -------------------------------------------------------------- cards

    /// `GET /cards` with a filter payload (the live agent answers
    /// `INVALID_ARG` without one).
    ///
    /// The payload is the filter itself (`{}` = everything); confirmed by
    /// the corpus, where `{"filter": 12}` is ignored as an unknown field.
    /// HYPOTHESIS: built-in cards are synthesized: all known non-keystroke
    /// ones when no ids are given, any decodable id otherwise.
    fn get_cards(&self, req: &Request) -> ApiResult<Option<AnyPayload>> {
        let filter: CardFilter = payload(req)?;
        let mut cards: Vec<_> = self.db.read(|c| {
            c.cards
                .iter()
                .filter(|x| filter.matches(x))
                .cloned()
                .collect()
        });
        let mut extra = Vec::new();
        if filter.ids.is_empty() {
            extra.extend(card_id::known_builtin_ids().filter_map(|i| card_id::builtin_card(&i)));
            extra.push(card_id::invalid_card());
            extra.extend(
                catalog::templates()
                    .iter()
                    .flat_map(|t| t.default_cards.clone()),
            );
            // F-CAM-13: G HUB's filters, unless its settings brought them.
            extra.extend(
                crate::camera_settings::builtin_filters()
                    .filter(|f| filter.matches(f) && !cards.iter().any(|c| c.id == f.id)),
            );
        } else {
            for id in &filter.ids {
                if cards.iter().any(|c| &c.id == id) {
                    continue;
                }
                if let Some(c) = builtin_or_default(id) {
                    extra.push(c);
                }
            }
        }
        cards.extend(extra.into_iter().filter(|c| filter.matches(c)));
        pack(
            urls::card_collection(),
            &CardCollection {
                cards,
                filter: Some(filter),
            },
        )
    }

    /// HYPOTHESIS: `SET /card` carries a whole `Card` (new id generated when
    /// empty) and answers the stored card; built-in and read-only cards
    /// cannot be modified.
    async fn set_card(&self, req: &Request) -> ApiResult<Option<AnyPayload>> {
        let card: ogh_model::Card = payload(req)?;
        let card = self.store_card(card).await?;
        pack(urls::card(), &card)
    }

    /// Validates, stores and broadcasts a card (`SET /card`, or an inline
    /// card of `SET /assignment`); the active profile is applied again
    /// when it uses the card.
    pub(crate) async fn store_card(&self, mut card: ogh_model::Card) -> ApiResult<ogh_model::Card> {
        if card.id.is_empty() {
            card.id = new_id();
        }
        if card_id::is_builtin(&card.id)
            || card.id == card_id::INVALID_CARD_ID
            || catalog::default_card(&card.id).is_some()
            || card.read_only
        {
            return Err(ApiError::invalid_arg("built-in cards are read-only"));
        }
        if !card.is_consistent() || card.attribute == CardAttribute::Invalid {
            return Err(ApiError::invalid_arg(format!(
                "card body missing for attribute {}",
                card.attribute
            )));
        }
        // F-MAC-17: the agent decides what the onboard memory can hold.
        if let Some(m) = card.macro_.as_mut() {
            if let Some(seq) = &m.sequence {
                m.onboardable = seq.onboardable();
            }
        }
        if let Some(ms) = card.mouse_settings.as_mut() {
            LOOSE_DPI.validate_table(&ms.dpi_table)?;
            // F-DPI-01: levels are stored in ascending order, without repeats.
            ms.dpi_table.levels.sort_unstable();
            ms.dpi_table.levels.dedup();
        }
        self.db.write(|c| c.upsert_card(card.clone()));
        self.publish(
            keys::PATH_CARDS_UPDATED,
            urls::card_collection(),
            &CardCollection {
                cards: vec![card.clone()],
                filter: None,
            },
        );
        if self.card_in_use(&card.id) {
            self.apply_all().await;
        }
        Ok(card)
    }

    /// Open G HUB extension: `REMOVE /card {id}`; assignments using the
    /// card are removed from every profile.
    async fn remove_card(&self, req: &Request) -> ApiResult<Option<AnyPayload>> {
        let IdPayload { id, .. } = payload(req)?;
        let in_use = self.card_in_use(&id);
        self.db.write(|c| -> ApiResult<()> {
            if !c.remove_card(&id) {
                return Err(ApiError::not_found(format!("card '{id}' not found")));
            }
            let users: Vec<String> = c
                .profiles
                .iter()
                .filter(|p| p.assignments.iter().any(|a| a.card_id == id))
                .map(|p| p.id.clone())
                .collect();
            for pid in users {
                if let Some(p) = c.profile_mut(&pid) {
                    p.assignments.retain(|a| a.card_id != id);
                }
            }
            // Persistent slots (webcam settings, locked features) too: a slot
            // never points to a card that is gone.
            let mut pf = persistent_features(c);
            let before = pf.assignments.len();
            pf.assignments.retain(|a| a.card_id != id);
            if pf.assignments.len() != before {
                c.set_setting(keys::PERSISTENT_FEATURES, &pf)?;
            }
            Ok(())
        })?;
        self.publish_profiles();
        if in_use {
            self.apply_all().await;
        }
        pack(urls::profile_id(), &ProfileId { id })
    }

    fn card_in_use(&self, card: &str) -> bool {
        let active = self.active_profile();
        self.db.read(|c| {
            c.profile(&active)
                .is_some_and(|p| p.assignments.iter().any(|a| a.card_id == card))
                || persistent_features(c)
                    .assignments
                    .iter()
                    .any(|a| a.card_id == card)
        })
    }

    async fn set_assignment(&self, req: &Request) -> ApiResult<Option<AnyPayload>> {
        let AssignmentRequest {
            profile_id,
            profile,
            slot_id,
            mut card_id,
            card,
            update_card: _,
        } = payload(req)?;
        if slot_id.is_empty() {
            return Err(ApiError::invalid_arg("slotId is empty"));
        }
        let profile_id = if profile_id.is_empty() { profile } else { profile_id };
        // Renderer form: the inline card is stored first.
        if let Some(inline) = card.filter(|c| card_id.is_empty() && c.attribute != CardAttribute::Invalid) {
            card_id = self.store_card(inline).await?.id;
        }
        // F-LGT-12: the LIGHTSYNC slot is the profile's `syncLightingCard`
        // (G HUB renderer: `SET_ASSIGNMENT` on `lighting_setting_sync`,
        // read back as `profile.syncLightingCard`).
        // HYPOTHESIS: G HUB's agent keeps it out of `assignments`.
        if slot_id == SYNC_LIGHTING_SLOT {
            return self.set_sync_lighting_card(profile_id, card_id).await;
        }
        // F-ASG-15: wheel up / down slots take keys, media keys and non-DPI
        // mouse actions only (G HUB's rule).
        if !card_id.is_empty() {
            let card = self.db.read(|c| c.card(&card_id).cloned()).or_else(|| builtin_or_default(&card_id));
            if !ogh_model::macros::allowed_on_slot(&slot_id, card.as_ref().and_then(|c| c.macro_.as_ref())) {
                return Err(ApiError::invalid_arg(format!("card '{card_id}' cannot be assigned to '{slot_id}'")));
            }
        }
        let profile_id = if profile_id.is_empty() {
            self.active_profile()
        } else {
            profile_id
        };
        // A slot locked by a persistent feature (G HUB "use the same
        // settings in every profile", e.g. the G502's DPI and lighting) is
        // configured by its persistent assignment: writing the profile
        // instead was silently ignored (the device kept the persistent card).
        let locked = self.db.read(|c| {
            ogh_model::resolution::is_locked_slot(&crate::engine::persistent_features(c), &slot_id)
        });
        if locked && !card_id.is_empty() {
            let known = self.db.read(|c| c.card(&card_id).is_some()) || builtin_or_default(&card_id).is_some();
            if !known {
                return Err(ApiError::not_found(format!("card '{card_id}' not found")));
            }
            let pf = self.db.write(|c| -> ApiResult<PersistentFeatures> {
                let mut pf = crate::engine::persistent_features(c);
                match pf.assignments.iter_mut().find(|a| a.slot_id == slot_id) {
                    Some(a) => a.card_id = card_id.clone(),
                    None => pf.assignments.push(ogh_model::Assignment {
                        slot_id: slot_id.clone(),
                        card_id: card_id.clone(),
                    }),
                }
                c.set_setting(keys::PERSISTENT_FEATURES, &pf)?;
                Ok(pf)
            })?;
            tracing::info!(%slot_id, %card_id, "persistent assignment updated");
            self.publish(keys::PATH_PERSISTENT_FEATURES, urls::persistent_features(), &pf);
            self.apply_all().await;
            let profile = self
                .db
                .read(|c| c.profile(&profile_id).cloned())
                .ok_or_else(|| ApiError::not_found(format!("profile '{profile_id}' not found")))?;
            return pack(urls::profile(), &profile);
        }
        let profile = self.db.write(|c| -> ApiResult<Profile> {
            if !card_id.is_empty()
                && c.card(&card_id).is_none()
                && builtin_or_default(&card_id).is_none()
            {
                return Err(ApiError::not_found(format!("card '{card_id}' not found")));
            }
            let p = c
                .profile_mut(&profile_id)
                .ok_or_else(|| ApiError::not_found(format!("profile '{profile_id}' not found")))?;
            if card_id.is_empty() {
                p.unassign(&slot_id);
            } else {
                p.assign(&slot_id, &card_id);
            }
            Ok(p.clone())
        })?;
        self.publish_profiles();
        if profile.id == self.active_profile() {
            self.apply_all().await;
        }
        pack(urls::profile(), &profile)
    }

    /// `SET /assignment` on the LIGHTSYNC slot: sets (or clears, empty
    /// card) the profile's sync card.
    async fn set_sync_lighting_card(&self, profile_id: String, card_id: String) -> ApiResult<Option<AnyPayload>> {
        let profile_id = if profile_id.is_empty() { self.active_profile() } else { profile_id };
        let profile = self.db.write(|c| -> ApiResult<Profile> {
            if !card_id.is_empty() && c.card(&card_id).is_none() {
                return Err(ApiError::not_found(format!("card '{card_id}' not found")));
            }
            let p = c
                .profile_mut(&profile_id)
                .ok_or_else(|| ApiError::not_found(format!("profile '{profile_id}' not found")))?;
            p.sync_lighting_card = card_id;
            Ok(p.clone())
        })?;
        self.publish_profiles();
        if profile.id == self.active_profile() {
            self.apply_all().await;
        }
        pack(urls::profile(), &profile)
    }

    // ------------------------------------------------------ configuration

    fn configuration(&self) -> Configuration {
        let mut obj = match serde_json::to_value(Configuration::default()) {
            Ok(Value::Object(m)) => m,
            _ => Map::new(),
        };
        // Members of the observed message not modelled by `Configuration`.
        for (k, v) in [
            ("blueVoiceAdvancedControlsEnabled", Value::Bool(false)),
            ("settingsLoadedFromBackup", Value::Bool(false)),
            ("nonInteractivePrompted", Value::Array(Vec::new())),
            ("webcamInUse", Value::Bool(false)),
            ("marketingEmailsOptinShown", Value::Bool(false)),
            ("profileSetupPopupShown", Value::Bool(false)),
            ("showCloseRecommendationPopup", Value::Bool(false)),
        ] {
            obj.entry(k).or_insert(v);
        }
        self.db.read(|c| {
            if let Some(Value::Object(extra)) = c.settings.get(keys::CONFIGURATION_EXTRA) {
                obj.extend(extra.clone());
            }
            for (field, key) in CONFIG_KEYS {
                if let Some(v) = c.settings.get(*key) {
                    obj.insert((*field).into(), v.clone());
                }
            }
        });
        serde_json::from_value(Value::Object(obj)).unwrap_or_default()
    }

    /// HYPOTHESIS: `SET /configuration` sends (part of) the configuration;
    /// members present overwrite the stored ones.
    fn set_configuration(&self, req: &Request) -> ApiResult<Option<AnyPayload>> {
        let fields = req
            .payload
            .as_ref()
            .ok_or_else(ApiError::wrong_payload)?
            .fields
            .clone();
        // Type check against the model.
        let mut merged = match serde_json::to_value(self.configuration()) {
            Ok(Value::Object(m)) => m,
            _ => Map::new(),
        };
        merged.extend(fields.clone());
        let autolaunch = fields.get("autolaunch").and_then(Value::as_bool);
        serde_json::from_value::<Configuration>(Value::Object(merged))
            .map_err(|_| ApiError::wrong_payload())?;
        self.db.write(|c| {
            let mut extra = match c.settings.get(keys::CONFIGURATION_EXTRA) {
                Some(Value::Object(m)) => m.clone(),
                _ => Map::new(),
            };
            for (k, v) in fields {
                match CONFIG_KEYS.iter().find(|(f, _)| *f == k) {
                    Some((_, key)) => c.set_setting_value(key, v),
                    None => {
                        extra.insert(k, v);
                    }
                }
            }
            c.set_setting_value(keys::CONFIGURATION_EXTRA, Value::Object(extra));
        });
        if let Some(on) = autolaunch {
            match crate::autostart::set(on) {
                Ok(()) => tracing::info!(on, "start with the session"),
                Err(e) => tracing::warn!("start with the session not changed: {e}"),
            }
        }
        let cfg = self.configuration();
        self.publish(keys::PATH_CONFIGURATION, urls::configuration(), &cfg);
        pack(urls::configuration(), &cfg)
    }

    // ------------------------------------------------------------ devices

    /// Open G HUB extension `/mouse/<id>/dpi`: the live sensor DPI.
    /// `SET {value}` applies immediately (snapped to the sensor grid)
    /// without touching the profile.
    /// Open G HUB extension `/webcam/<id>/controls`: the UVC image controls
    /// (`GET`), or one changed (`SET`, answers with all of them).
    async fn webcam_controls(&self, req: &Request, p: &PathParams) -> ApiResult<Option<AnyPayload>> {
        let id = device_id(p)?;
        let cam = self
            .camera(id)
            .ok_or_else(|| ApiError::not_found(format!("webcam '{id}' not found")))?;
        let path = cam.info.path.clone();
        if req.verb == Verb::Set {
            let set: crate::webcam::SetControl = payload(req)?;
            let path = path.clone();
            let applied = set.clone();
            tokio::task::spawn_blocking(move || crate::webcam::set_control(&path, &applied))
                .await
                .map_err(|e| ApiError::runtime(e.to_string()))?
                .map_err(ApiError::runtime)?;
            // F-CAM-14: kept in the camera's settings card, re-applied when
            // it is plugged in again.
            let signature = cam.device_info(&self.known_list()).device_signature;
            self.record_camera_setting(&signature, &set);
            // F-CAM-16: the camera restarts and cannot be read for a while:
            // the answer is what it was told; it is read again once back.
            if crate::webcam::restarts_camera(&set.name) {
                tracing::info!(%id, control = %set.name, "webcam restarting to apply a setting");
                let mut controls = cam.controls.clone().unwrap_or_default();
                if let Some(c) = controls.iter_mut().find(|c| c.name == set.name) {
                    c.value = set.value;
                }
                self.forget_camera_controls(id);
                let out = crate::webcam::Controls { controls };
                self.publish(&req.path, urls::webcam_controls(), &out);
                return pack(urls::webcam_controls(), &out);
            }
        }
        let controls = match (&cam.controls, req.verb == Verb::Set) {
            (Some(c), false) => c.clone(),
            _ => {
                let c = tokio::task::spawn_blocking(move || crate::webcam::read_controls(&path))
                    .await
                    .map_err(|e| ApiError::runtime(e.to_string()))?
                    .map_err(ApiError::runtime)?;
                self.cache_camera_controls(id, c.clone());
                c
            }
        };
        let out = crate::webcam::Controls { controls };
        if req.verb == Verb::Set {
            self.publish(&req.path, urls::webcam_controls(), &out);
        }
        pack(urls::webcam_controls(), &out)
    }

    async fn mouse_dpi(&self, req: &Request, p: &PathParams) -> ApiResult<Option<AnyPayload>> {
        let dev = self.devices.get(device_id(p)?)?;
        require_feature(&dev, ids::ADJUSTABLE_DPI)?;
        if req.verb == Verb::Set {
            let DpiPayload { value, .. } = payload(req)?;
            let v = u16::try_from(value).map_err(|_| ApiError::invalid_arg("DPI out of range"))?;
            dev.worker
                .call(move |d| -> ogh_hid::Result<u16> {
                    let snapped = d.dpi()?.supported.snap(v).ok_or_else(|| {
                        ogh_hid::Error::InvalidArgument(format!("{v} DPI not supported"))
                    })?;
                    d.set_dpi(snapped)
                })
                .await??;
        }
        let st = dev.worker.call(|d| d.dpi()).await??;
        let out = DpiPayload {
            value: u32::from(st.current),
            default_dpi: u32::from(st.default),
        };
        if req.verb == Verb::Set {
            self.publish(&req.path, urls::mouse_dpi(), &out);
        }
        pack(urls::mouse_dpi(), &out)
    }

    async fn onboard_active(&self, req: &Request, p: &PathParams) -> ApiResult<Option<AnyPayload>> {
        let dev = self.devices.get(device_id(p)?)?;
        require_feature(&dev, ids::ONBOARD_PROFILES)?;
        if req.verb == Verb::Set {
            let ProfileSlotPayload { onboard_slot_id } = payload(req)?;
            let slot = parse_slot_name(&onboard_slot_id)
                .ok_or_else(|| ApiError::invalid_arg(format!("bad slot '{onboard_slot_id}'")))?;
            dev.worker
                .call(move |d| d.set_current_profile(slot))
                .await??;
            let sig = dev.info.device_signature.clone();
            self.db
                .write(|c| c.set_setting_value(&keys::onboard_active(&sig), Value::from(slot)));
        }
        // In host mode the device reports profile 0, so the answer is the
        // stored slot anyway: while the background slot read holds the
        // device (~1.7 s after attach), give it without queuing behind it.
        let busy = req.verb == Verb::Get
            && !dev.probe.onboard_mode
            && crate::db::lock(&self.onboard_reading).contains(&dev.info.id);
        let cur = if busy {
            0
        } else {
            dev.worker.call(|d| d.current_profile()).await??
        };
        let out = ProfileSlotPayload {
            onboard_slot_id: format!("PROFILE_{}", self.onboard_slot(&dev, cur)),
        };
        if req.verb == Verb::Set {
            self.publish(&req.path, urls::onboard_slot(), &out);
        }
        pack(urls::onboard_slot(), &out)
    }

    /// Slot of the active onboard profile. HYPOTHESIS: in host mode the
    /// device reports profile 0; like G HUB (which shows `PROFILE_1` then),
    /// the last selected slot is reported, slot 1 by default.
    pub(crate) fn onboard_slot(&self, dev: &Connected, reported: u16) -> u16 {
        let slot = crate::devices::convert::slot_of_profile_id(reported);
        if slot != 0 {
            return slot;
        }
        let sig = &dev.info.device_signature;
        self.db
            .read(|c| c.setting::<u16>(&keys::onboard_active(sig)))
            .unwrap_or(1)
    }

    /// `GET /macros/validate`: lists the keystroke problems of a sequence
    /// macro (F-MAC-13). A macro without a sequence has none to check.
    fn macros_validate(&self, req: &Request) -> ApiResult<Option<AnyPayload>> {
        let MacroValidatePayload { macro_ } = payload(req)?;
        let issues = macro_
            .sequence
            .as_ref()
            .map(crate::macro_validate::validate)
            .unwrap_or_default();
        pack(
            urls::macro_validation(),
            &MacroValidation {
                valid: issues.is_empty(),
                issues,
            },
        )
    }

    /// `GET /onboard_profiles/<id>/slots` (agent extension): name, state and
    /// occupancy of every slot, for the on-board slots overlay.
    async fn onboard_slots(&self, p: &PathParams) -> ApiResult<Option<AnyPayload>> {
        let dev = self.devices.get(device_id(p)?)?;
        require_feature(&dev, ids::ONBOARD_PROFILES)?;
        let view = self.onboard_view(&dev).await?;
        pack(urls::onboard_slots(), &view)
    }

    fn onboard_slots_cached(&self, p: &PathParams) -> ApiResult<Option<AnyPayload>> {
        let dev = self.devices.get(device_id(p)?)?;
        require_feature(&dev, ids::ONBOARD_PROFILES)?;
        let cached = crate::db::lock(&self.onboard_cache).get(&dev.info.id).cloned();
        match cached {
            Some(view) => pack(urls::onboard_slots(), &view),
            None => {
                self.read_onboard_in_background(dev);
                pack(urls::onboard_slots(), &serde_json::json!({ "pending": true }))
            }
        }
    }

    /// The onboard slot list of `dev`, from the cache or read from the
    /// device (then cached).
    pub(crate) async fn onboard_view(&self, dev: &crate::devices::Connected) -> ApiResult<OnboardSlotsView> {
        if let Some(view) = crate::db::lock(&self.onboard_cache).get(&dev.info.id).cloned() {
            return Ok(view);
        }
        let profiles = dev.worker.call(|d| d.read_onboard_profiles()).await??;
        let size = u32::from(profiles.description.sector_size).max(1);
        let slots = profiles
            .slots
            .iter()
            .map(|s| {
                let empty = s.from_rom || s.used_bytes == 0;
                OnboardSlotView {
                    onboard_slot_id: format!("PROFILE_{}", s.slot),
                    enabled: s.enabled,
                    name: if empty {
                        String::new()
                    } else {
                        s.profile.name.clone().unwrap_or_default()
                    },
                    empty,
                    used_percent: u8::try_from(u32::from(s.used_bytes) * 100 / size).unwrap_or(100),
                }
            })
            .collect();
        let view = OnboardSlotsView {
            active_profile: format!("PROFILE_{}", self.onboard_slot(dev, profiles.active)),
            storage_used_percent: profiles.storage_used_percent,
            slots,
        };
        crate::db::lock(&self.onboard_cache).insert(dev.info.id.clone(), view.clone());
        Ok(view)
    }

    /// `SET /onboard_profiles/<id>/profile`: copies a software profile into an
    /// onboard slot (see [`crate::onboard_save`]). The slot is read back and
    /// must match what was written, or the request fails.
    async fn onboard_save(&self, req: &Request, p: &PathParams) -> ApiResult<Option<AnyPayload>> {
        let dev = self.devices.get(device_id(p)?)?;
        require_feature(&dev, ids::ONBOARD_PROFILES)?;
        let OnboardSavePayload {
            onboard_slot_id,
            profile_id,
        } = payload(req)?;
        let slot = parse_slot_name(&onboard_slot_id)
            .ok_or_else(|| ApiError::invalid_arg(format!("bad slot '{onboard_slot_id}'")))?;
        let before = dev.worker.call(|d| d.read_onboard_profiles()).await??;
        let target = before
            .slots
            .iter()
            .find(|s| u16::from(s.slot) == slot)
            .ok_or_else(|| ApiError::invalid_arg(format!("no onboard slot {slot}")))?;
        let sector = target.sector;
        let buttons = dev.worker.call(|d| d.spy_button_count()).await?? as usize;
        let profile = self
            .db
            .read(|c| crate::onboard_save::onboard_profile_for(c, &profile_id, &dev, &target.profile, buttons))
            .inspect_err(|e| {
                // F-ONB-11: G HUB's renderer follows the effect download.
                let url = crate::onboard_save::save_event_url().to_string();
                if let Some(event) = e.payload.as_deref().filter(|p| p.type_url == url) {
                    let path = crate::onboard_save::save_event_path(&dev.info.id);
                    self.bus.publish(Broadcast::new(&path, Some(event.clone())));
                }
            })?;
        let written = profile.clone();
        dev.worker
            .call(move |d| d.write_onboard_profile(sector, &written))
            .await??;
        let after = dev.worker.call(|d| d.read_onboard_profiles()).await??;
        let stored = after.slots.iter().find(|s| u16::from(s.slot) == slot);
        if stored.map(|s| &s.profile) != Some(&profile) {
            return Err(ApiError::invalid_arg(format!(
                "onboard slot {slot} does not hold the profile that was written"
            )));
        }
        let out = ProfileSlotPayload {
            onboard_slot_id: format!("PROFILE_{slot}"),
        };
        self.publish(&req.path, urls::onboard_slot(), &out);
        pack(urls::onboard_slot(), &out)
    }

    /// F-DEV-06: factory reset of the onboard memory (ROM profiles copied
    /// back, every slot enabled, slot 1 current). Answers with the new slot
    /// directory, broadcast to `/onboard_profiles/<id>/profiles`.
    async fn onboard_restore_defaults(&self, req: &Request, p: &PathParams) -> ApiResult<Option<AnyPayload>> {
        let _ = req;
        let id = device_id(p)?;
        let dev = self.devices.get(id)?;
        require_feature(&dev, ids::ONBOARD_PROFILES)?;
        tracing::info!(id, "onboard memory: factory reset");
        dev.worker.call(|d| d.restore_onboard_defaults()).await??;
        let after = dev.worker.call(|d| d.read_onboard_profiles()).await??;
        let dir = crate::devices::convert::onboard_directory(&after);
        self.publish(&format!("/onboard_profiles/{id}/profiles"), urls::onboard_directory(), &dir);
        pack(urls::onboard_directory(), &dir)
    }

    /// F-ONB-07: `SET /onboard_profiles/<id>/defragment` (G HUB renderer:
    /// SET_DEFRAGMENT_ONBOARD_MEMORY, payload not used; its
    /// `defragmentingStatus` is `{active: true}` until the answer, then
    /// `{}`). The profiles in use move to contiguous sectors, see
    /// `Device::defragment_onboard_memory`. Progress is broadcast on the
    /// request path as `{active: true, progress}` (0 – 100), then `{}`
    /// (Open G HUB extension mirroring the renderer's slice; HYPOTHESIS:
    /// message type, G HUB publishes nothing). Answers with the new slot
    /// directory, broadcast to `/onboard_profiles/<id>/profiles`.
    ///
    /// Safety: rewriting the memory of a real device is not validated, so
    /// only a simulated device is defragmented; any other answers
    /// NOT_SUPPORTED without a single HID++ call.
    async fn onboard_defragment(&self, req: &Request, p: &PathParams) -> ApiResult<Option<AnyPayload>> {
        let id = device_id(p)?;
        let dev = self.devices.get(id)?;
        require_feature(&dev, ids::ONBOARD_PROFILES)?;
        if self.devices.sim_handle(id).is_none() {
            return Err(ApiError::not_supported(
                "defragmenting the onboard memory is only enabled on the simulator",
            ));
        }
        tracing::info!(id, "onboard memory: defragmentation");
        let url = TypeUrl::logi("onboard_profiles", "DefragmentStatus");
        let (bus, path, status) = (self.bus.clone(), req.path.clone(), url.clone());
        let done = dev
            .worker
            .call(move |d| {
                d.defragment_onboard_memory(&mut |progress| {
                    let body = serde_json::json!({"active": true, "progress": progress});
                    if let Ok(p) = AnyPayload::pack(&status, &body) {
                        bus.publish(Broadcast::new(&path, Some(p)));
                    }
                })
            })
            .await;
        self.publish(&req.path, url, &serde_json::json!({}));
        let report = done??;
        tracing::info!(id, moves = report.moves.len(), "onboard memory defragmented");
        let after = dev.worker.call(|d| d.read_onboard_profiles()).await??;
        let mut dir = onboard_directory(&after);
        dir.active_profile = format!("PROFILE_{}", self.onboard_slot(&dev, after.active));
        self.publish(&format!("/onboard_profiles/{id}/profiles"), urls::onboard_directory(), &dir);
        pack(urls::onboard_directory(), &dir)
    }

    /// F-ONB-05/06/08 (`enable_profile`, `disable_profile`,
    /// `restore_default_profile`: `{onboardSlotId}`, observed in G HUB's
    /// renderer; `edit_profile`: `{onboardSlotId, name}`, HYPOTHESIS: the
    /// renderer no longer sends it for mice). Answers with the new slot
    /// directory, broadcast to `/onboard_profiles/<id>/profiles`.
    async fn onboard_slot_op(&self, op: SlotOp, req: &Request, p: &PathParams) -> ApiResult<Option<AnyPayload>> {
        let id = device_id(p)?;
        let dev = self.devices.get(id)?;
        require_feature(&dev, ids::ONBOARD_PROFILES)?;
        let SlotOpPayload { onboard_slot_id, name } = payload(req)?;
        let slot = parse_slot_name(&onboard_slot_id)
            .and_then(|s| u8::try_from(s).ok())
            .ok_or_else(|| ApiError::invalid_arg(format!("bad slot '{onboard_slot_id}'")))?;
        tracing::info!(id, slot, ?op, "onboard memory");
        dev.worker
            .call(move |d| match op {
                SlotOp::Enable => d.set_onboard_slot_enabled(slot, true),
                SlotOp::Disable => d.set_onboard_slot_enabled(slot, false),
                SlotOp::Rename => d.rename_onboard_profile(slot, &name),
                SlotOp::Restore => d.restore_onboard_default_profile(slot),
            })
            .await??;
        let after = dev.worker.call(|d| d.read_onboard_profiles()).await??;
        let mut dir = crate::devices::convert::onboard_directory(&after);
        dir.active_profile = format!("PROFILE_{}", self.onboard_slot(&dev, after.active));
        self.publish(&format!("/onboard_profiles/{id}/profiles"), urls::onboard_directory(), &dir);
        pack(urls::onboard_directory(), &dir)
    }

    async fn onboard_mode(&self, req: &Request, p: &PathParams) -> ApiResult<Option<AnyPayload>> {
        let id = device_id(p)?;
        let dev = self.devices.get(id)?;
        require_feature(&dev, ids::ONBOARD_PROFILES)?;
        if req.verb == Verb::Set {
            let OnboardModePayload { onboard_mode } = payload(req)?;
            let mode = if onboard_mode {
                OnboardMode::Onboard
            } else {
                OnboardMode::Host
            };
            dev.worker.call(move |d| d.set_onboard_mode(mode)).await??;
            let sig = dev.info.device_signature.clone();
            self.db.write(|c| {
                c.set_setting_value(&keys::onboard_mode(&sig), Value::Bool(onboard_mode))
            });
            if let Some(info) = self.devices.set_onboard_flag(id, onboard_mode) {
                self.publish(keys::PATH_DEVICE_STATE, urls::device_info(), &info);
            }
            let out = OnboardModePayload { onboard_mode };
            self.publish(&req.path, urls::onboard_mode(), &out);
            if !onboard_mode {
                let dev = self.devices.get(id)?;
                self.apply_to(&dev).await?;
            }
            return pack(urls::onboard_mode(), &out);
        }
        let mode = dev.worker.call(|d| d.onboard_mode()).await??;
        pack(
            urls::onboard_mode(),
            &OnboardModePayload {
                onboard_mode: mode == OnboardMode::Onboard,
            },
        )
    }

    /// `/lighting/<id>/state`.
    ///
    /// HYPOTHESIS: `SET` previews lighting without saving it: the payload
    /// is either a list of effects (`{"effects": [...]}`, as in firmware
    /// lighting cards) or the state shape (`infoMap` of zone colours, applied
    /// as fixed colours).
    async fn lighting_state(&self, req: &Request, p: &PathParams) -> ApiResult<Option<AnyPayload>> {
        let dev = self.devices.get(device_id(p)?)?;
        require_feature(&dev, ids::COLOR_LED_EFFECTS)?;
        if req.verb == Verb::Set {
            let raw = req.payload.as_ref().ok_or_else(ApiError::wrong_payload)?;
            let effects: Vec<LightingEffect> = if raw.fields.contains_key("effects") {
                raw.unpack::<FirmwareLightingSettings>()
                    .map_err(|_| ApiError::wrong_payload())?
                    .effects
            } else {
                let st: LightingState = raw.unpack().map_err(|_| ApiError::wrong_payload())?;
                st.info_map
                    .into_iter()
                    .map(|(zone, s)| {
                        LightingEffect::fixed(ogh_model::ZoneType::parse(&zone), s.zone_color)
                    })
                    .collect()
            };
            write_zone_effects(&dev, effects.iter()).await?;
        }
        let zones = dev.worker.call(|d| d.lighting_zones()).await??;
        let st = lighting_state(
            zones
                .iter()
                .map(|z| (zone_type(z.location), z.current.as_ref())),
        );
        pack(urls::lighting_state(), &st)
    }

    // ----------------------------------------------------------- lighting

    fn palette(&self, req: &Request, name: &str) -> ApiResult<Option<AnyPayload>> {
        if name == "custom" {
            if req.verb == Verb::Set {
                let pal: Palette = payload(req)?;
                self.db
                    .write(|c| c.set_setting(keys::CUSTOM_PALETTE, &pal))?;
                self.publish(keys::PATH_CUSTOM_PALETTE, urls::palette(), &pal);
            }
            let pal: Palette = self
                .db
                .read(|c| c.setting(keys::CUSTOM_PALETTE))
                .unwrap_or_default();
            return pack(urls::palette(), &pal);
        }
        // G HUB sends the mono palette in `rgba` form and the others in
        // `hex` form (observed).
        let colors = static_palette(name)
            .into_iter()
            .map(|h| {
                if name == "mono" {
                    let [r, g, b] = ogh_model::color::parse_hex(h).unwrap_or([255, 255, 255]);
                    crate::devices::convert::rgba_color(r, g, b)
                } else {
                    Color {
                        hex: Some(h.into()),
                        ..Default::default()
                    }
                }
            })
            .collect();
        pack(urls::palette(), &Palette { colors })
    }

    fn lighting_sleep(&self, req: &Request) -> ApiResult<Option<AnyPayload>> {
        if req.verb == Verb::Set {
            let Enable { enabled } = payload(req)?;
            self.db
                .write(|c| c.set_setting_value(keys::LIGHTING_SLEEP, Value::Bool(enabled)));
            self.publish(
                keys::PATH_LIGHTING_SLEEP,
                urls::enable(),
                &Enable { enabled },
            );
        }
        let enabled = self
            .db
            .read(|c| c.setting::<bool>(keys::LIGHTING_SLEEP))
            .unwrap_or(false);
        pack(urls::enable(), &Enable { enabled })
    }
}

/// A built-in card, the `INVALID` sentinel or a bundled default card.
pub(crate) fn builtin_or_default(id: &str) -> Option<ogh_model::Card> {
    if id == card_id::INVALID_CARD_ID {
        return Some(card_id::invalid_card());
    }
    if let Some(c) = BuiltinCardId::decode(id).and_then(|b| card_id::builtin_card(&b)) {
        return Some(c);
    }
    if let Some(c) = crate::camera_settings::builtin_filter(id) {
        return Some(c);
    }
    catalog::default_card(id).or_else(|| {
        // Default cards of generic devices exist implicitly.
        id.starts_with(card_id::DEVICE_DEFAULT_CARD_PREFIX)
            .then(|| ogh_model::Card {
                id: id.to_owned(),
                read_only: true,
                ..Default::default()
            })
    })
}

/// Default profile of a new application (shares the application's UUID).
pub(crate) fn default_profile(app_id: &str) -> Profile {
    Profile {
        id: app_id.to_owned(),
        name: DEFAULT_PROFILE_NAME.into(),
        application_id: app_id.to_owned(),
        active_for_application: true,
        ..Default::default()
    }
}

#[cfg(test)]
mod feature_slot_tests {
    use super::feature_slots;
    use ogh_model::{Assignment, PersistentFeature, Profile};

    /// F-PRO-14: slots of a lock request naming none, by G HUB's rules.
    #[test]
    fn slots_follow_the_feature_type() {
        let master = Profile {
            assignments: [
                "g502hero_g1_m1",
                "g502hero_g4_m1_shifted",
                "g502hero_mouse_settings",
                "g502hero_lighting_setting_firmware",
                "g903_g1_m1",
                "CAMERA.streamcam.1.ABCD0001:IMAGE_SETTINGS",
                "CAMERA.streamcam.1.ABCD0001:WEBCAM_MICROPHONE_SETTINGS",
                "pro_x_microphone_settings",
            ]
            .iter()
            .map(|s| Assignment { slot_id: (*s).into(), card_id: "c".into() })
            .collect(),
            ..Default::default()
        };
        let slots = |t: &str, prefix: &str, sig: &str| {
            let f = PersistentFeature {
                feature_type: t.into(),
                device_prefix: prefix.into(),
                device_signature: sig.into(),
                ..Default::default()
            };
            feature_slots(&master, &f)
        };
        assert_eq!(slots("ASSIGNMENTS", "g502hero", ""), ["g502hero_g1_m1", "g502hero_g4_m1_shifted"]);
        assert_eq!(slots("WEBCAM", "", "CAMERA.streamcam.1.ABCD0001"), ["CAMERA.streamcam.1.ABCD0001:IMAGE_SETTINGS"]);
        assert_eq!(slots("MICROPHONE", "pro_x", ""), ["pro_x_microphone_settings"]);
        assert!(slots("MOUSE_SETTINGS", "g502hero", "").is_empty(), "named by the caller");
        assert!(slots("ASSIGNMENTS", "", "").is_empty());
    }
}
