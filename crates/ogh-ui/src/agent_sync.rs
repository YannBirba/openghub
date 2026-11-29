//! Agent ⇄ view-model synchronisation.
//!
//! * **Read**: a [`Snapshot`] of the agent's collections (devices, mouse
//!   capabilities, applications, profiles, active / persistent profile and
//!   the settings cards they use) is fetched in the background, then mapped
//!   onto the view-model types the screens already render ([`apply`]).
//!   Broadcasts (`/devices/state/changed`, `/profiles/update`,
//!   `/applications`, `/profile/active`) trigger a coalesced refresh.
//! * **Write**: user actions are applied optimistically to the view-model
//!   and sent to the agent (`SET /profile/active`, `/profile`,
//!   `/application`, `/assignment`, `/profile/persistent`, settings cards);
//!   a failure shows a notification and reloads the agent's truth.
//!
//! Features the agent does not implement yet stay local: macros, camera,
//! lighting palettes / sync, the demo devices it does not simulate.

use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use gpui_kit::*;
use ogh_model::lighting::custom_effect;
use ogh_model::{Application as AgentApp, Card as AgentCard, DeviceInfo, DeviceInfoList, MouseInfo, Profile as AgentProfile};
use ogh_protocol::{Response, Verb};
use serde_json::{Value, json};

use crate::agent_link::{AgentClient, LinkKind};
use crate::app::{NoticeKind, OpenGHubApp};
use crate::i18n::t_args;
use crate::lighting::Hsl;
use crate::mock::{
    OnboardSlot,
    Application, Assignment, Capabilities, ConnectionType, Device, DeviceConfig, DeviceType, DpiCaps, Effect, Profile,
    WirelessRate, ZoneLighting, ZoneSpot, ZoneType,
};

/// Interns strings the view-model keeps as `&'static str` (model ids, slot
/// prefixes): a handful per device model, never released.
fn intern(s: &str) -> &'static str {
    static POOL: LazyLock<Mutex<HashSet<&'static str>>> = LazyLock::new(Default::default);
    let Ok(mut pool) = POOL.lock() else {
        return "";
    };
    if let Some(found) = pool.get(s) {
        return found;
    }
    let leaked: &'static str = Box::leak(s.to_owned().into_boxed_str());
    pool.insert(leaked);
    leaked
}

/// Everything the UI reads from the agent in one refresh.
#[derive(Default, Debug)]
pub struct Snapshot {
    /// Language saved by the agent (`GET /configuration`), empty if unset.
    pub language: String,
    /// F-LGT-05: the user's palette (`GET /lighting/palette/custom`).
    pub custom_palette: Vec<Hsl>,
    /// F-LGT-22: the user's saved lighting effects.
    pub saved_effects: Vec<crate::mock::SavedEffect>,
    /// The agent finished its first device scan (the device list is final).
    pub scan_done: bool,
    /// F-CRA-01: reference of the crash the agent restarted after, not yet
    /// acknowledged (`GET /agent/crash`).
    pub agent_crash: Option<String>,
    /// A device's onboard slot list was still being read: refresh again.
    pub onboard_pending: bool,
    /// Persistent features: slots configured once for every profile.
    pub persistent_features: ogh_model::PersistentFeatures,
    /// The agent's configuration (start with the session, notifications).
    pub configuration: Option<ogh_model::Configuration>,
    /// UVC controls of each webcam (`GET /webcam/<id>/controls`).
    pub camera_controls: HashMap<String, Vec<WebcamControl>>,
    /// F-CAM-09: microphone gain (0 – 1) of each webcam that has one.
    pub camera_mic: HashMap<String, f32>,
    /// F-AUD-04: sidetone gain (0 – 1) of each headset announcing it.
    pub sidetone: HashMap<String, f32>,
    /// F-CAM-12: webcams left to other software (broadcast mode).
    pub camera_broadcast: HashMap<String, bool>,
    pub devices: Vec<DeviceInfo>,
    pub mouse: HashMap<String, MouseInfo>,
    pub applications: Vec<AgentApp>,
    pub profiles: Vec<AgentProfile>,
    pub active: String,
    pub persistent: String,
    pub cards: Vec<AgentCard>,
    /// Active onboard slot per device id, zero-based.
    pub onboard_active: HashMap<String, usize>,
    /// "DPI always on" per device id (devices with DPI LEDs).
    pub dpi_always_on: HashMap<String, bool>,
    /// F-LGT-17: lights-off delay set per device id, minutes (`0`: never).
    pub lights_off: HashMap<String, u32>,
    /// F-LGT-17: power-saving effect per device id, `(minutes, brightness %)`.
    pub dim_after: HashMap<String, (u32, u8)>,
    /// F-BAT-02: sleep timer per device id (devices that announce one).
    pub sleep_timers: HashMap<String, crate::sleep_timer::SleepTimer>,
    /// F-DPI-13: angle snapping per device id (devices that announce it).
    pub angle_snapping: HashMap<String, bool>,
    /// F-DPI-11: wireless report rate per device id.
    pub wireless_rate: HashMap<String, WirelessRate>,
    /// F-ASG-19 / F-ASG-20: keyboard switches per device id (keyboards
    /// that announce them).
    pub keyboard: HashMap<String, crate::keyboard::KeyboardState>,
    /// F-PAI-05: hosts per device id (multi-host devices).
    pub hosts: HashMap<String, crate::hosts::Hosts>,
    /// F-WHL-01: racing wheel settings per device id (wheels announcing
    /// an operating range).
    pub wheel: HashMap<String, crate::wheel::WheelState>,
    /// Overall lighting brightness by device id, percent (F-LGT-15).
    pub overall_brightness: HashMap<String, u8>,
    /// Startup / shutdown effects by device id (F-LGT-16).
    pub power_effects: HashMap<String, crate::power_effects::PowerEffects>,
    /// F-BAT-01: `(percent, charging)` per wireless device id.
    pub battery: HashMap<String, (Option<u8>, bool)>,
    /// Onboard memory overview per device id: (memory used %, slots).
    pub onboard_slots: HashMap<String, (u8, Vec<OnboardSlot>)>,
    /// Devices ever seen (`GET /devices/list/known`, F-HOM-10).
    pub known: Vec<KnownEntry>,
    /// Blocker type of each blocked device (F-HOM-14).
    pub blockers: HashMap<String, String>,
    /// Wireless receivers (F-PAI-01/02).
    pub receivers: Vec<ReceiverEntry>,
    /// Detailed logging on in the agent (F-SET-07).
    pub verbose_logging: bool,
    /// F-LGT-14: lighting off after inactivity.
    pub lighting_sleep: bool,
    /// F-LGT-20: games may drive the lighting (`allowLedSdk`).
    pub led_sdk: bool,
    /// F-LGT-21: devices whose lighting Windows Dynamic Lighting drives
    /// (`/lighting/lamparray/state` `ACTIVE`).
    pub windows_lighting: HashSet<String>,
    /// F-LGT-21: devices whose Windows Dynamic Lighting dialog is not shown
    /// again.
    pub wdl_dialog_hidden: HashSet<String>,
    /// F-NOT-08: device models whose desktop notifications are off
    /// (`deviceNotificationSettings` of `GET /notifications/config`).
    pub muted_models: HashSet<String>,
    /// F-HOM-12: preferred image per device id
    /// (`persistentData.preferredImage` of `/devices/<id>/persistent_data`).
    pub preferred_images: HashMap<String, PreferredImage>,
    /// F-UPD-04: notes of the running version (`GET /resources/release_notes`).
    pub release_notes: Option<crate::views::release_notes::ReleaseNotes>,
    /// F-ONG-04: devices whose presentation is marked seen in their
    /// `persistent_data`.
    pub splash_seen: HashSet<String>,
}

/// F-HOM-12: G HUB's `preferredImage` (the chosen `colorSelection` entry):
/// manifest resource keys of the device image and of its picker thumbnail.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PreferredImage {
    pub image_key: String,
    pub thumb_key: String,
}

/// F-HOM-12: the preferred image of a `/devices/<id>/persistent_data`
/// answer, if one with an image key is stored.
pub fn preferred_image_of(persistent: &Value) -> Option<PreferredImage> {
    let p = &persistent["preferredImage"];
    let image_key = p["imageKey"].as_str().filter(|k| !k.is_empty())?.to_owned();
    let thumb_key = p["thumbKey"].as_str().unwrap_or_default().to_owned();
    Some(PreferredImage { image_key, thumb_key })
}

/// F-HOM-12: `SET /devices/<id>/persistent_data` body of G HUB's
/// `SET_PREFERRED_DEVICE_IMAGE` (the choice also marks the colour splash
/// as seen).
pub fn preferred_image_payload(p: &PreferredImage) -> Value {
    json!({
        "preferredImage": {"imageKey": p.image_key, "thumbKey": p.thumb_key},
        "deviceSplashShown": {"value": true},
    })
}

/// F-LGT-21: whether a `/devices/<id>/persistent_data` answer hides the
/// Windows Dynamic Lighting dialog. HYPOTHESIS: G HUB keeps its "don't
/// show it again" (`showWdlDialog`) in its renderer's own store; Open G
/// HUB keeps it with the device, `showWdlDialog: {value: false}`.
pub fn wdl_dialog_hidden_in(persistent: &Value) -> bool {
    persistent["showWdlDialog"]["value"] == false
}

/// `SET /devices/<id>/persistent_data` body of the dialog's "don't show it
/// again".
pub fn wdl_dialog_payload(show: bool) -> Value {
    json!({ "showWdlDialog": { "value": show } })
}

/// F-LGT-17: the lights-off delay of a `firmware_lighting.Power.Saving`
/// answer, in minutes (`0`: never); `None` when no `sleep` member is set.
pub fn lights_off_minutes(power_saving: &Value) -> Option<u32> {
    let sleep = power_saving.get("sleep")?;
    let seconds = sleep.get("seconds").and_then(Value::as_u64).unwrap_or(0);
    Some(u32::try_from(seconds / 60).unwrap_or(u32::MAX))
}

/// F-ONB-11: the effect a failed save refused for lack of room, from G
/// HUB's `software_lighting.DeviceSave.Event` (`state: FAILED`, `error:
/// NOT_ENOUGH_MEMORY`), shown as `PROGRESS_EFFECT_ERROR`.
pub fn effect_too_large(event: &Value) -> Option<&str> {
    (event["state"] == "FAILED" && event["error"] == "NOT_ENOUGH_MEMORY")
        .then(|| event["effectUid"].as_str())
        .flatten()
}

/// F-LGT-17: the power-saving effect of a `Power.Saving` answer: `(minutes
/// idle before it, 0 = never; brightness percent)` (proto3: absent is 0).
pub fn dim_after(power_saving: &Value) -> (u32, u8) {
    let seconds = power_saving.pointer("/inactivity/seconds").and_then(Value::as_u64).unwrap_or(0);
    let brightness = power_saving.get("brightness").and_then(Value::as_f64).unwrap_or(0.0);
    (u32::try_from(seconds / 60).unwrap_or(u32::MAX), (brightness.clamp(0.0, 1.0) * 100.0).round() as u8)
}

/// F-NOT-08: models whose desktop notifications are off, from a
/// `/notifications/config` answer (`deviceNotificationSettings`, a map of
/// G HUB's per-device settings).
pub fn muted_models(config: &Value) -> HashSet<String> {
    config["deviceNotificationSettings"]
        .as_object()
        .into_iter()
        .flat_map(|m| m.values())
        .filter(|s| s["desktopNotifications"]["disabled"] == true)
        .filter_map(|s| s["deviceModel"].as_str().map(str::to_owned))
        .collect()
}

/// One receiver of `GET /receivers/list`.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ReceiverEntry {
    pub id: String,
    pub display_name: String,
    /// G HUB `pairingState` of the current or last pairing, empty if none.
    pub pairing_state: String,
    /// Device id by slot (`"1"`…`"6"`).
    pub paired_devices: std::collections::BTreeMap<String, String>,
    /// `MOUSE` or `KEYBOARD` receiver.
    pub device_type: String,
    /// F-PAI-03: `(display name, pairing action)` of the models it takes.
    #[serde(skip)]
    pub compatible: Vec<(String, String)>,
}

/// One entry of the known-devices list.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct KnownEntry {
    pub model_id: String,
    #[serde(rename = "type")]
    pub device_type: String,
    pub serial_number: String,
    /// First seen, milliseconds since the epoch (a string, like G HUB).
    pub timestamp: String,
}

impl KnownEntry {
    /// Model id without its colour extension (`streamcam_ext1` → `streamcam`).
    pub fn base_model(&self) -> &str {
        self.model_id.split("_ext").next().unwrap_or(&self.model_id)
    }

    /// Readable model name when no connected device names it:
    /// `g502_hero` → `G502 HERO`.
    pub fn fallback_name(&self) -> String {
        self.base_model().split('_').filter(|w| !w.is_empty()).map(str::to_uppercase).collect::<Vec<_>>().join(" ")
    }

    /// First-seen day, `YYYY-MM-DD` (UTC).
    pub fn first_seen(&self) -> Option<String> {
        let ms: i64 = self.timestamp.parse().ok()?;
        let (y, m, d) = civil_from_days(ms.div_euclid(86_400_000));
        Some(format!("{y:04}-{m:02}-{d:02}"))
    }
}

/// Days since 1970-01-01 → (year, month, day) (H. Hinnant's algorithm).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// F-PRO-12: G HUB's "{APPLICATION_NAME} {PROFILE_NAME} is now active"
/// when the agent's active profile is another one than the UI shows (a
/// switch the UI asked for is already shown, so it is not announced).
pub fn activation_notice(
    store: &crate::mock::MockStore,
    active: &str,
    profiles: &[AgentProfile],
    applications: &[AgentApp],
) -> Option<SharedString> {
    if active.is_empty() || active == store.active_profile {
        return None;
    }
    let profile = profiles.iter().find(|p| p.id == active)?;
    let app = applications.iter().find(|a| a.application_id == profile.application_id)?;
    Some(crate::i18n::t_args(
        "PROFILE_ACTIVATED_NOTIFICATION_TEXT",
        &[("APPLICATION_NAME", &crate::i18n::t(&app.name)), ("PROFILE_NAME", &crate::i18n::t(&profile.name))],
    ))
}

/// F-PRO-12: G HUB asks "{NEW} is now active. Keep configuring {OLD}?"
/// (YES / NO) when the agent switches profiles while a device page is open
/// (`appState.deviceId`). Open G HUB always edits the active profile (the
/// configs, assignments and writes all follow it), so it cannot keep the
/// old one in the editor: it tells instead, in a dialog, when that page is
/// open, nothing covers the window (F-NOT-06) and no other dialog waits.
pub fn switch_dialog_wanted(
    device_page_open: bool,
    notifications_enabled: bool,
    cover: crate::app::BannerCover,
    dialog_open: bool,
) -> bool {
    device_page_open && notifications_enabled && !cover.splash && !cover.onboarding && !dialog_open
}

/// One UVC control of a webcam, as served by the agent.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WebcamControl {
    pub name: String,
    pub min: i32,
    pub max: i32,
    pub value: i32,
    pub auto_supported: bool,
    pub auto: bool,
}

/// G HUB's shutter steps: `(UVC 100 µs units, 1/s denominator)` (same
/// table as the agent's `webcam::EXPOSURE_TABLE`).
const EXPOSURE_STEPS: [(i32, u32); 10] =
    [(5, 2000), (10, 800), (20, 400), (39, 200), (78, 120), (156, 60), (312, 30), (625, 24), (1250, 20), (2047, 17)];

impl WebcamControl {
    /// Exposure moves through G HUB's shutter steps the camera allows.
    fn exposure_steps(&self) -> Option<Vec<(i32, u32)>> {
        if self.name != "exposure" {
            return None;
        }
        let steps: Vec<_> = EXPOSURE_STEPS.iter().copied().filter(|(u, _)| (self.min..=self.max).contains(u)).collect();
        (steps.len() > 1).then_some(steps)
    }

    /// Index of the step nearest to the value.
    fn nearest(steps: &[(i32, u32)], value: i32) -> usize {
        (0..steps.len()).min_by_key(|&i| (steps[i].0 - value).abs()).unwrap_or(0)
    }

    /// Position of the value on a `0..=1` slider.
    pub fn frac(&self) -> f32 {
        if let Some(steps) = self.exposure_steps() {
            return Self::nearest(&steps, self.value) as f32 / (steps.len() - 1) as f32;
        }
        let span = (self.max - self.min).max(1) as f32;
        ((self.value - self.min) as f32 / span).clamp(0.0, 1.0)
    }

    /// Raw value of a slider position.
    pub fn value_at(&self, frac: f32) -> i32 {
        let f = frac.clamp(0.0, 1.0);
        if let Some(steps) = self.exposure_steps() {
            return steps[(f * (steps.len() - 1) as f32).round() as usize].0;
        }
        self.min + ((self.max - self.min) as f32 * f).round() as i32
    }

    /// Value shown next to the slider: shutter time for exposure, ISO for
    /// gain (G HUB's units), else %.
    pub fn display(&self) -> String {
        // F-CAM-18: G HUB shows these around their centre (tint −50…50,
        // exposure compensation −128…127, temperature ±2000 K).
        let signed = |v: i32| if v > 0 { format!("+{v}") } else { v.to_string() };
        match self.name.as_str() {
            "tint" => return signed(self.value - 50),
            "exposureCompensation" => return signed(self.value - 128),
            "temperatureCompensation" => return format!("{}K", signed(self.value * 40 - 2000)),
            _ => {}
        }
        if let Some(steps) = self.exposure_steps() {
            return format!("1/{} s", steps[Self::nearest(&steps, self.value)].1);
        }
        if self.name == "gain" && self.max >= 240 {
            return format!("ISO {}", ((self.value.max(0) + 8) / 16 * 100 + 100).min(1600));
        }
        format!("{}%", (self.frac() * 100.0).round() as u32)
    }

    /// A two-state control without automatic mode: shown as a switch.
    pub fn is_switch(&self) -> bool {
        self.max - self.min == 1 && !self.auto_supported
    }

    /// F-CAM-18: whether the panel shows this control, as G HUB does: each
    /// compensation only while the automatic mode it corrects is on, the
    /// tint only with a manual white balance.
    pub fn shown(&self, controls: &[WebcamControl]) -> bool {
        let auto = |n: &str| controls.iter().find(|c| c.name == n).map(|c| c.auto_supported && c.auto);
        match self.name.as_str() {
            "exposureCompensation" => auto("exposure") != Some(false),
            "temperatureCompensation" => auto("whiteBalance") != Some(false),
            "tint" => auto("whiteBalance") != Some(true),
            _ => true,
        }
    }
}

/// Webcam card attributes offered as presets (F-CAM-02), with their title.
pub const CAM_PRESET_ATTRS: [(&str, &str); 4] = [
    ("IMAGE_SETTINGS", "WEBCAM_IMAGE"),
    ("EXPOSURE_SETTINGS", "WEBCAM_EXPOSURE"),
    ("CROP_SETTINGS", "WEBCAM_CROP"),
    ("FOCUS_SETTINGS", "WEBCAM_FOCUS"),
];

/// The presets of one webcam setting group (F-CAM-02): the cards made for
/// this camera model, and the one in the camera instance's slot.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CamPresetGroup {
    /// Title key (`WEBCAM_IMAGE`…).
    pub title: &'static str,
    /// Per-instance slot (`<signature>:<ATTRIBUTE>`, F-DEV-10).
    pub slot: String,
    /// Card in the slot.
    pub current: Option<String>,
    /// `(card id, label)`, built-in presets first; several manual cards
    /// are numbered ("Manual", "Manual 2").
    pub options: Vec<(String, SharedString)>,
    /// Ids of the user's own presets (not built-in, not manual): the ones
    /// that can be deleted.
    pub custom: Vec<String>,
    /// First built-in preset (the slot falls back to it on deletion).
    pub fallback: Option<String>,
}

/// Preset groups of the camera with `signature` (`CAMERA.streamcam.1.<serial>`).
pub fn camera_presets(signature: &str, cards: &[AgentCard], pf: &ogh_model::PersistentFeatures) -> Vec<CamPresetGroup> {
    let model: String = signature.split('.').take(2).collect::<Vec<_>>().join(".");
    CAM_PRESET_ATTRS
        .iter()
        .filter_map(|(attr, title)| {
            let mut options: Vec<(bool, String, String)> = cards
                .iter()
                .filter(|c| c.attribute.as_str() == *attr && c.device_signature == model)
                .map(|c| (!c.read_only, c.name.clone(), c.id.clone()))
                .collect();
            if options.is_empty() {
                return None;
            }
            options.sort();
            let slot = format!("{signature}:{attr}");
            let current = pf.assignments.iter().find(|a| a.slot_id == slot).map(|a| a.card_id.clone());
            let custom = options
                .iter()
                .filter(|(editable, name, _)| *editable && !name.ends_with("_MANUAL_ADJUSTMENT"))
                .map(|(_, _, id)| id.clone())
                .collect();
            let fallback = options.iter().find(|(editable, _, _)| !editable).map(|(_, _, id)| id.clone());
            Some(CamPresetGroup {
                title,
                slot,
                current,
                custom,
                fallback,
                options: {
                    let mut manual = 0;
                    options
                        .into_iter()
                        .map(|(_, name, id)| {
                            let label = camera_preset_label(&name);
                            if name.ends_with("_MANUAL_ADJUSTMENT") {
                                manual += 1;
                                if manual > 1 {
                                    return (id, format!("{label} {manual}").into());
                                }
                            }
                            (id, label)
                        })
                        .collect()
                },
            })
        })
        .collect()
}

/// F-CAM-13: the filter choice of the camera with `signature`: G HUB's
/// filters (`VIDEO_SETTINGS` cards for any model or made for this one,
/// built-in first), after "none" (empty id). `current` is `Some("")`
/// without a filter (no card, or G HUB's `FILTER_NONE_<model>`).
pub fn camera_filters(signature: &str, cards: &[AgentCard], pf: &ogh_model::PersistentFeatures) -> CamPresetGroup {
    let model: String = signature.split('.').take(2).collect::<Vec<_>>().join(".");
    let slot = format!("{signature}:VIDEO_SETTINGS");
    let mut filters: Vec<(bool, &str, &str)> = cards
        .iter()
        .filter(|c| {
            c.attribute.as_str() == "VIDEO_SETTINGS"
                && (c.device_signature.is_empty() || c.device_signature == model)
                && !c.name.starts_with("FILTER_NONE")
        })
        .map(|c| (!c.read_only, c.name.as_str(), c.id.as_str()))
        .collect();
    filters.sort_unstable();
    let current = pf
        .assignments
        .iter()
        .find(|a| a.slot_id == slot)
        .map(|a| a.card_id.as_str())
        .filter(|id| filters.iter().any(|f| f.2 == *id))
        .unwrap_or_default()
        .to_owned();
    let mut options = Vec::with_capacity(filters.len() + 1);
    options.push((String::new(), crate::i18n::t("FILTER_NONE")));
    options.extend(filters.iter().map(|(_, name, id)| ((*id).to_owned(), filter_label(name))));
    CamPresetGroup { title: "WEBCAM_FILTER_TITLE", slot, current: Some(current), options, ..Default::default() }
}

/// Display name of a filter card (G HUB's `FILTER_*` keys).
pub fn filter_label(name: &str) -> SharedString {
    crate::i18n::t(match name {
        "BLACK_AND_WHITE" => "FILTER_BLACK_WHITE",
        "CARTOON" => "FILTER_CARTOON",
        "SICKNESS" => "FILTER_SICKNESS",
        "ZOMBIE" => "FILTER_ZOMBIE",
        "CUSTOM" => "FILTER_CUSTOM",
        other => other,
    })
}

/// F-CAM-16: webcams restarting to apply a setting, by device id: when the
/// restart was asked and whether the camera has gone since. Like G HUB's
/// `rebootingDeviceList`, a camera leaves the list when it is back (seen
/// gone, then active), or after `CAMERA_REBOOT_TIMEOUT` if it never left.
pub fn camera_reboots_update(
    rebooting: &mut HashMap<String, (std::time::Instant, bool)>,
    devices: &[DeviceInfo],
    now: std::time::Instant,
) {
    rebooting.retain(|id, (since, gone)| {
        let active = devices.iter().any(|d| d.id == *id && d.state == "ACTIVE");
        if !active {
            *gone = true;
        }
        !(active && *gone) && now.duration_since(*since) < CAMERA_REBOOT_TIMEOUT
    });
}

/// Longest wait for a restarting webcam (F-CAM-16).
pub const CAMERA_REBOOT_TIMEOUT: Duration = Duration::from_secs(30);

/// Display name of a webcam preset card: G HUB keys, "Manual" for the
/// cards made from manual adjustments, user names as they are.
pub fn camera_preset_label(name: &str) -> SharedString {
    if name.ends_with("_MANUAL_ADJUSTMENT") {
        crate::i18n::t("WEBCAM_PRESET_MANUAL")
    } else if name.starts_with("DEFAULT_CARD_NAME_") {
        crate::i18n::t("DEFAULT")
    } else {
        crate::i18n::t(name)
    }
}

fn payload<T: serde::de::DeserializeOwned>(r: &Response) -> Option<T> {
    if !r.code().is_success() {
        return None;
    }
    r.payload.as_ref()?.unpack().ok()
}

/// Fetches a snapshot (blocking, background executor).
pub fn fetch(client: &AgentClient) -> Result<Snapshot, String> {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Status {
        scan_done: bool,
    }
    // Older agents have no status route: their list is always final.
    let scan_done = payload::<Status>(&client.get("/agent/status")).is_none_or(|s| s.scan_done);
    #[derive(serde::Deserialize, Default)]
    #[serde(rename_all = "camelCase", default)]
    struct Crash {
        reference_id: String,
    }
    let agent_crash = payload::<Crash>(&client.get("/agent/crash")).map(|c| c.reference_id).filter(|r| !r.is_empty());
    let devices: DeviceInfoList = payload(&client.get("/devices/list")).ok_or("GET /devices/list failed")?;
    // F-HOM-14: why a blocked device cannot be used.
    #[derive(serde::Deserialize, Default)]
    #[serde(default)]
    struct Blocker {
        #[serde(rename = "type")]
        kind: String,
    }
    #[derive(serde::Deserialize, Default)]
    #[serde(default)]
    struct Blockers {
        blockers: Vec<Blocker>,
    }
    let blockers: HashMap<String, String> = devices
        .device_infos
        .iter()
        .filter(|d| d.state == "BLOCKED")
        .filter_map(|d| {
            let b = payload::<Blockers>(&client.get(&format!("/devices/{}/blockers", d.id)))?;
            Some((d.id.clone(), b.blockers.into_iter().next()?.kind))
        })
        .collect();
    let mut mouse = HashMap::new();
    for d in &devices.device_infos {
        if d.device_type == "MOUSE" {
            if let Some(info) = payload::<MouseInfo>(&client.get(&format!("/mouse/{}/info", d.id))) {
                mouse.insert(d.id.clone(), info);
            }
        }
    }
    #[derive(serde::Deserialize, Default)]
    #[serde(default)]
    struct Apps {
        applications: Vec<AgentApp>,
    }
    #[derive(serde::Deserialize, Default)]
    #[serde(default)]
    struct Profiles {
        profiles: Vec<AgentProfile>,
    }
    #[derive(serde::Deserialize, Default)]
    #[serde(default)]
    struct Id {
        id: String,
    }
    #[derive(serde::Deserialize, Default)]
    #[serde(default)]
    struct Cards {
        cards: Vec<AgentCard>,
    }
    let applications = payload::<Apps>(&client.get("/applications")).unwrap_or_default().applications;
    let profiles = payload::<Profiles>(&client.get("/profiles")).unwrap_or_default().profiles;
    let active = payload::<Id>(&client.get("/profile/active")).unwrap_or_default().id;
    let persistent = payload::<Id>(&client.get("/profile/persistent")).unwrap_or_default().id;
    #[derive(serde::Deserialize, Default)]
    #[serde(default, rename_all = "camelCase")]
    struct Known {
        known_list: Vec<KnownEntry>,
    }
    let known = payload::<Known>(&client.get("/devices/list/known")).unwrap_or_default().known_list;
    // Only settings cards matter here; built-in command cards are local.
    let cards = payload::<Cards>(&client.request(Verb::Get, "/cards", Some(json!({}))))
        .unwrap_or_default()
        .cards
        .into_iter()
        .filter(|c| {
            c.mouse_settings.is_some()
                || c.firmware_lighting_settings.is_some()
                || c.sync_lighting_settings.is_some()
                || c.macro_.is_some()
                || CAM_PRESET_ATTRS.iter().any(|(a, _)| c.attribute.as_str() == *a)
        })
        .collect();
    #[derive(serde::Deserialize, Default)]
    #[serde(default, rename_all = "camelCase")]
    struct ActiveSlot {
        onboard_slot_id: String,
    }
    let mut battery = HashMap::new();
    for d in devices.device_infos.iter().filter(|d| d.capabilities.has_battery_status) {
        if let Some(v) = payload::<Value>(&client.get(&format!("/battery/{}/state", d.id))) {
            battery.insert(d.id.clone(), battery_of(&v));
        }
    }
    let mut dpi_always_on = HashMap::new();
    for d in devices.device_infos.iter().filter(|d| d.capabilities.dpi_lighting) {
        if let Some(v) = payload::<Value>(&client.get(&format!("/mouse/{}/dpi_always_on", d.id))) {
            dpi_always_on.insert(d.id.clone(), v["enabled"].as_bool().unwrap_or(false));
        }
    }
    let mut lights_off = HashMap::new();
    let mut dim_after_of = HashMap::new();
    for d in devices.device_infos.iter().filter(|d| d.capabilities.lighting_support.is_some()) {
        if let Some(v) = payload::<Value>(&client.get(&format!("/lighting/{}/power_saving", d.id))) {
            if let Some(m) = lights_off_minutes(&v) {
                lights_off.insert(d.id.clone(), m);
            }
            dim_after_of.insert(d.id.clone(), dim_after(&v));
        }
    }
    let mut sleep_timers = HashMap::new();
    for d in devices.device_infos.iter() {
        if crate::sleep_timer::Kind::of(&d.capabilities.extra) == crate::sleep_timer::Kind::None {
            continue;
        }
        if let Some(v) = payload::<Value>(&client.get(&format!("/battery/{}/sleep_timer", d.id))) {
            sleep_timers.insert(d.id.clone(), crate::sleep_timer::SleepTimer::of(&v));
        }
    }
    let mut angle_snapping = HashMap::new();
    for d in devices.device_infos.iter().filter(|d| d.capabilities.angle_snapping) {
        if let Some(v) = payload::<Value>(&client.get(&format!("/mouse/{}/angle_snapping", d.id))) {
            angle_snapping.insert(d.id.clone(), angle_snapping_of(&v));
        }
    }
    let mut wireless_rate = HashMap::new();
    for d in devices.device_infos.iter().filter(|d| d.capabilities.wireless_report_rate) {
        if let Some(w) = payload::<Value>(&client.get(&format!("/wireless/{}/report_rate", d.id))).and_then(|v| wireless_rate_of(&v)) {
            wireless_rate.insert(d.id.clone(), w);
        }
    }
    let mut keyboard = HashMap::new();
    for d in devices.device_infos.iter() {
        let has = |cap: &str| d.capabilities.extra.get(cap).and_then(Value::as_bool) == Some(true);
        let fn_inverted = if has("fnInversion") {
            payload::<Value>(&client.get(&format!("/input/{}/fn_inversion", d.id))).map(|v| crate::keyboard::fn_inverted_of(&v))
        } else {
            None
        };
        let game_mode = if has("disableKeys") {
            let mode = payload::<Value>(&client.get(&format!("/keyboard/{}/game_mode", d.id)));
            let keys = payload::<Value>(&client.get(&format!("/disable_key/{}/disabled", d.id)));
            mode.zip(keys).map(|(m, k)| crate::keyboard::game_mode_from(&m, &k))
        } else {
            None
        };
        if fn_inverted.is_some() || game_mode.is_some() {
            keyboard.insert(d.id.clone(), crate::keyboard::KeyboardState { fn_inverted, game_mode });
        }
    }
    let mut hosts = HashMap::new();
    for d in devices.device_infos.iter() {
        if d.capabilities.extra.get("hostInfos").and_then(Value::as_bool) != Some(true) {
            continue;
        }
        let read = |route: &str| payload::<Value>(&client.get(&format!("/hosts_info/{}/{route}", d.id)));
        let (current, ble, bluetooth) = (read("current"), read("ble"), read("bluetooth"));
        hosts.insert(d.id.clone(), crate::hosts::Hosts::of(current.as_ref(), ble.as_ref(), bluetooth.as_ref()));
    }
    let mut wheel = HashMap::new();
    for d in devices.device_infos.iter().filter(|d| d.capabilities.extra.contains_key("operatingRange")) {
        let settings = payload::<Value>(&client.get(&format!("/wheel/{}/wheel_settings", d.id))).unwrap_or(Value::Null);
        if let Some(w) = crate::wheel::WheelState::of(&d.capabilities.extra, &settings) {
            wheel.insert(d.id.clone(), w);
        }
    }
    let mut overall_brightness = HashMap::new();
    for d in devices.device_infos.iter().filter(|d| d.capabilities.lighting_support.is_some()) {
        let v = payload::<Value>(&client.get(&format!("/lighting/{}/brightness", d.id)));
        if let Some(pct) = v.as_ref().and_then(crate::lightsync::overall_brightness_of) {
            overall_brightness.insert(d.id.clone(), pct);
        }
    }
    let mut preferred_images = HashMap::new();
    let mut splash_seen = HashSet::new();
    let mut wdl_dialog_hidden = HashSet::new();
    for d in &devices.device_infos {
        let v = payload::<Value>(&client.get(&format!("/devices/{}/persistent_data", d.id)));
        if let Some(p) = v.as_ref().and_then(preferred_image_of) {
            preferred_images.insert(d.id.clone(), p);
        }
        if v.as_ref().is_some_and(crate::device_splash::seen_in) {
            splash_seen.insert(d.id.clone());
        }
        if v.as_ref().is_some_and(wdl_dialog_hidden_in) {
            wdl_dialog_hidden.insert(d.id.clone());
        }
    }
    // F-LGT-21: G HUB's renderer asks it for every device with lighting.
    let mut windows_lighting = HashSet::new();
    for d in devices.device_infos.iter().filter(|d| d.capabilities.lighting_support.is_some()) {
        let v = payload::<Value>(&client.request(Verb::Get, "/lighting/lamparray/state", Some(json!({ "deviceId": d.id }))));
        if v.is_some_and(|v| v["status"] == "ACTIVE") {
            windows_lighting.insert(d.id.clone());
        }
    }
    let mut power_effects = HashMap::new();
    for d in devices.device_infos.iter().filter(|d| d.capabilities.lighting_support.is_some()) {
        let read = |what: &str| payload::<Value>(&client.get(&format!("/lighting/{}/firmware/{what}", d.id)));
        let (startup, shutdown, pc) = (read("startup"), read("shutdown"), read("pc_shutdown"));
        power_effects.insert(
            d.id.clone(),
            crate::power_effects::power_effects_of(startup.as_ref(), shutdown.as_ref(), pc.as_ref()),
        );
    }
    let mut onboard_active = HashMap::new();
    for d in &devices.device_infos {
        let path = format!("/onboard_profiles/{}/active_profile", d.id);
        let slot = payload::<ActiveSlot>(&client.get(&path)).unwrap_or_default().onboard_slot_id;
        if let Some(n) = slot.strip_prefix("PROFILE_").and_then(|n| n.parse::<usize>().ok()) {
            onboard_active.insert(d.id.clone(), n.saturating_sub(1));
        }
    }
    #[derive(serde::Deserialize, Default)]
    #[serde(default, rename_all = "camelCase")]
    struct SlotItem {
        name: String,
        empty: bool,
        enabled: bool,
        used_percent: u8,
    }
    #[derive(serde::Deserialize, Default)]
    #[serde(default, rename_all = "camelCase")]
    struct SlotsView {
        storage_used_percent: u8,
        slots: Vec<SlotItem>,
        /// The agent is still reading them (no wait here: ~1.7 s of HID).
        pending: bool,
    }
    let mut onboard_slots = HashMap::new();
    let mut onboard_pending = false;
    for d in &devices.device_infos {
        let view = payload::<SlotsView>(&client.get(&format!("/onboard_profiles/{}/slots_cached", d.id)));
        if view.as_ref().is_some_and(|v| v.pending) {
            onboard_pending = true;
            continue;
        }
        if let Some(view) = view {
            let slots = view
                .slots
                .into_iter()
                .map(|s| OnboardSlot { name: s.name, empty: s.empty, enabled: s.enabled, used_percent: s.used_percent })
                .collect();
            onboard_slots.insert(d.id.clone(), (view.storage_used_percent, slots));
        }
    }
    #[derive(serde::Deserialize, Default)]
    #[serde(default)]
    struct Controls {
        controls: Vec<WebcamControl>,
    }
    let mut camera_controls = HashMap::new();
    let mut camera_mic = HashMap::new();
    let mut camera_broadcast = HashMap::new();
    for d in devices.device_infos.iter().filter(|d| d.device_type == "CAMERA") {
        if let Some(v) = payload::<Value>(&client.get(&format!("/uvc/{}/global/settings", d.id))) {
            camera_broadcast.insert(d.id.clone(), v["value"].as_bool().unwrap_or(false));
        }
        if let Some(c) = payload::<Controls>(&client.get(&format!("/webcam/{}/controls", d.id))) {
            camera_controls.insert(d.id.clone(), c.controls);
        }
        let body = json!({ "channel": "INPUT" });
        let v = payload::<Value>(&client.request(Verb::Get, &format!("/audio/{}/volume", d.id), Some(body)));
        if let Some(g) = v.and_then(|v| v["gain"].as_f64()) {
            camera_mic.insert(d.id.clone(), g as f32);
        }
    }
    let mut sidetone = HashMap::new();
    for d in devices.device_infos.iter().filter(|d| crate::audio::has_sidetone(&d.capabilities.extra)) {
        let path = format!("/audio/{}/sidetone", d.id);
        if let Some(v) = payload::<Value>(&client.request(Verb::Get, &path, Some(crate::audio::sidetone_request()))) {
            sidetone.insert(d.id.clone(), crate::audio::sidetone_of(&v));
        }
    }
    let configuration = payload::<ogh_model::Configuration>(&client.get("/configuration"));
    let persistent_features =
        payload::<ogh_model::PersistentFeatures>(&client.get("/profiles/persistent_features")).unwrap_or_default();
    let language = configuration.as_ref().map(|c| c.language.clone()).unwrap_or_default();
    let custom_palette = payload::<Value>(&client.get("/lighting/palette/custom"))
        .map(|v| palette_of(&v))
        .unwrap_or_default();
    let saved_effects = payload::<Value>(&client.get("/lighting/effect/prefabs"))
        .map(|v| {
            saved_effects_of(&v, |id| {
                payload::<Value>(&client.request(Verb::Get, "/lighting/effect/info", Some(json!({ "id": id }))))
            })
        })
        .unwrap_or_default();
    #[derive(serde::Deserialize, Default)]
    #[serde(default, rename_all = "camelCase")]
    struct Receivers {
        receiver_infos: Vec<ReceiverEntry>,
    }
    let mut receivers = payload::<Receivers>(&client.get("/receivers/list")).unwrap_or_default().receiver_infos;
    for r in &mut receivers {
        let body = json!({ "receiverId": r.id, "method": 1 });
        if let Some(v) = payload::<Value>(&client.request(Verb::Get, "/receivers/compatible_devices", Some(body))) {
            r.compatible = v["resultDevices"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|d| {
                    Some((
                        d["modelInfo"]["displayName"].as_str()?.to_owned(),
                        d["pairingInfo"]["pairingAction"].as_str().unwrap_or_default().to_owned(),
                    ))
                })
                .collect();
        }
    }
    let verbose_logging = payload::<Value>(&client.get("/logging/ghub_backend/status"))
        .is_some_and(|v| v["enabledByUser"] == true);
    let lighting_sleep = payload::<Value>(&client.get("/lighting/turn_off_for_inactivity"))
        .is_some_and(|v| v["enabled"] == true);
    // G HUB's default is on.
    let led_sdk = payload::<Value>(&client.get("/integration_manager/settings/led_sdk_enabled"))
        .is_none_or(|v| v["allowLedSdk"] != false);
    let muted_models = payload::<Value>(&client.get("/notifications/config")).map(|v| muted_models(&v)).unwrap_or_default();
    let release_notes = payload::<crate::views::release_notes::ReleaseNotes>(&client.get("/resources/release_notes"));
    Ok(Snapshot {
        preferred_images,
        release_notes,
        splash_seen,
        muted_models,
        lighting_sleep,
        led_sdk,
        windows_lighting,
        wdl_dialog_hidden,
        verbose_logging,
        receivers,
        blockers,
        known,
        scan_done,
        agent_crash,
        onboard_pending,
        custom_palette,
        saved_effects,
        language,
        configuration,
        persistent_features,
        camera_controls,
        camera_mic,
        sidetone,
        camera_broadcast,
        devices: devices.device_infos,
        mouse,
        applications,
        profiles,
        active,
        persistent,
        cards,
        onboard_active,
        dpi_always_on,
        lights_off,
        dim_after: dim_after_of,
        sleep_timers,
        angle_snapping,
        wireless_rate,
        keyboard,
        hosts,
        wheel,
        overall_brightness,
        power_effects,
        battery,
        onboard_slots,
    })
}

fn device_type(s: &str) -> DeviceType {
    match s {
        "KEYBOARD" => DeviceType::Keyboard,
        "HEADSET" | "SPEAKER" | "MICROPHONE" => DeviceType::Headset,
        "CAMERA" => DeviceType::Camera,
        _ => DeviceType::Mouse,
    }
}

fn connection(s: &str) -> ConnectionType {
    match s {
        "LIGHTSPEED" | "WIRELESS" | "RECEIVER" => ConnectionType::Lightspeed,
        "BLUETOOTH" => ConnectionType::Bluetooth,
        _ => ConnectionType::Usb,
    }
}

fn zone_type(s: &str) -> Option<ZoneType> {
    match s {
        "ZONE_PRIMARY" => Some(ZoneType::Primary),
        "ZONE_BRANDING" | "ZONE_LOGO" => Some(ZoneType::Branding),
        _ => None,
    }
}

/// Maps one agent device onto the view-model. Illustration geometry
/// (hotspots, LED areas) comes from the matching template by model, else by
/// device family; only buttons the agent exposes as slots are kept.
pub fn map_device(info: &DeviceInfo, mouse: Option<&MouseInfo>, templates: &[Device]) -> Device {
    let kind = device_type(&info.device_type);
    let model = if info.device_model.is_empty() { &info.device_base_model } else { &info.device_model };
    let template = templates
        .iter()
        .find(|t| t.model_id == model.as_str())
        .or_else(|| templates.iter().find(|t| t.device_type == kind));
    let prefix = intern(&info.slot_prefix);
    let has_slot = |slot: &str| info.slots.contains_key(&format!("{prefix}_{slot}_m1"));
    let hotspots = template
        .map(|t| t.hotspots.iter().filter(|h| has_slot(h.slot)).cloned().collect())
        .unwrap_or_default();
    let caps = &info.capabilities;
    let lighting_zones = caps
        .lighting_support
        .as_ref()
        .map(|ls| {
            ls.zones
                .iter()
                .filter_map(|z| zone_type(&z.zone_type))
                .enumerate()
                .map(|(i, zone)| {
                    template
                        .and_then(|t| t.capabilities.lighting_zones.iter().find(|s| s.zone == zone).cloned())
                        .unwrap_or(ZoneSpot { zone, center: (0.5, 0.3 + 0.3 * i as f32), size: (0.2, 0.08) })
                })
                .collect()
        })
        .unwrap_or_default();
    let dpi = mouse.map(|m| DpiCaps {
        min: m.dpi_info.range.min,
        max: m.dpi_info.range.max,
        step: m.dpi_info.range.steps.max(1),
        default_dpi: m.dpi_info.default_dpi,
        report_rates: {
            let mut r = m.report_rates.rates.clone();
            r.sort_unstable();
            r
        },
        max_levels: if m.dpi_info.range.max_levels == 0 { 5 } else { m.dpi_info.range.max_levels as usize },
        // F-DPI-12: offered only when the agent announces X/Y or LOD (0x2202).
        advanced: (m.dpi_info.asymmetric() || m.dpi_info.lod()).then_some(crate::dpi_advanced::AdvancedDpiCaps {
            asymmetric: m.dpi_info.asymmetric(),
            lod: m.dpi_info.lod(),
        }),
    });
    let onboard = caps
        .onboard_profiles
        .as_ref()
        .filter(|o| o.supports_onboard_mode)
        .map(|_| template.and_then(|t| t.capabilities.onboard_profiles).unwrap_or(1));
    let firmware = info
        .active_interfaces
        .first()
        .map(|i| i.firmware_version.as_str())
        .filter(|v| !v.is_empty())
        .unwrap_or(&info.firmware_name);
    Device {
        id: info.id.clone(),
        pid: info.pid as u16,
        // Colour variants have their own art (`streamcam_ext1`: graphite).
        model_id: if info.device_ext > 0 { intern(&format!("{model}_ext{}", info.device_ext)) } else { intern(model) },
        display_name: if info.given_name.is_empty() { info.display_name.clone() } else { info.given_name.clone() },
        device_type: kind,
        connection: connection(&info.display_connection_type),
        slot_prefix: prefix,
        signature: info.device_signature.clone(),
        firmware: intern(firmware),
        battery: None,
        charging: false,
        capabilities: Capabilities {
            dpi,
            lighting_zones,
            onboard_profiles: onboard,
            assignments: !info.slots.is_empty() && kind != DeviceType::Camera,
            mstates: info.mstate_count().min(u8::MAX as u32) as u8,
            webcam: caps.webcam_support.is_some() || kind == DeviceType::Camera,
            angle_snapping: caps.angle_snapping,
            sleep_timer: crate::sleep_timer::Kind::of(&caps.extra),
            dpi_lighting: caps.dpi_lighting,
            battery_status: caps.has_battery_status,
            exclude_g_shift: caps.extra.get("excludeGShift").and_then(serde_json::Value::as_bool) == Some(true),
        },
        hotspots,
        onboard_mode: info.onboard_mode,
        onboard_active: 0,
        onboard_slots: vec![],
        onboard_storage: 0,
        angle_snapping: false,
        wireless_rate: None,
        dpi_always_on: false,
        device_model: model.clone(),
        notifications: true,
        sleep_timer: crate::sleep_timer::SleepTimer::default(),
        dim_after_minutes: 0,
        dim_brightness: 50,
        lights_off_minutes: None,
        thumbnail: (!info.thumbnail.is_empty()).then(|| info.thumbnail.clone()),
        state: info.state.clone(),
        blocker: None,
        subdevice: info.is_subdevice,
        non_interactive: caps.extra.get("nonInteractive").and_then(Value::as_bool) == Some(true),
        keyboard: Default::default(),
        wheel: None,
        hosts: None,
        simulated: info.active_interfaces.iter().any(|i| i.extra.get("path").and_then(Value::as_str).is_some_and(|p| p.starts_with("sim:"))),
    }
}

pub fn map_application(a: &AgentApp) -> Application {
    let path = a
        .user_paths
        .first()
        .cloned()
        .or_else(|| (!a.application_path.is_empty()).then(|| a.application_path.clone()));
    let poster = [&a.poster_url, &a.poster_path, &a.poster]
        .into_iter()
        .find(|s| !s.is_empty())
        .cloned();
    Application { id: a.id().to_string(), name: a.name.clone(), is_custom: a.is_custom, exe_path: path, poster_url: poster, disabled: a.is_disabled, category_colors: a.category_colors.clone() }
}

pub fn map_profile(p: &AgentProfile) -> Profile {
    Profile {
        id: p.id.clone(),
        name: p.name.clone(),
        application_id: p.application_id.clone(),
        active_for_application: p.active_for_application,
        assignments: p
            .assignments
            .iter()
            .map(|a| Assignment { slot_id: a.slot_id.clone(), card_id: a.card_id.clone() })
            .collect(),
    }
}

// ── lighting / mouse settings cards ─────────────────────────────────────

fn hex_of(c: Hsl) -> String {
    let rgb = hsla(c.h / 360.0, c.s, c.l, 1.0).to_rgb();
    let to = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", to(rgb.r), to(rgb.g), to(rgb.b))
}

/// `(percent, charging)` of a `wireless.Battery` (G HUB form).
pub fn battery_of(v: &Value) -> (Option<u8>, bool) {
    let percent = v["percentage"].as_u64().and_then(|p| u8::try_from(p.min(100)).ok());
    (percent, v["charging"].as_bool().unwrap_or(false))
}

/// F-DPI-13: `SET /mouse/<id>/angle_snapping` body (G HUB: `{value}`).
pub fn angle_snapping_payload(on: bool) -> Value {
    json!({ "value": on })
}

/// F-DPI-13: state in a `mouse.AngleSnapping` answer (`value` is omitted
/// when `false`).
pub fn angle_snapping_of(v: &Value) -> bool {
    v["value"].as_bool().unwrap_or(false)
}

/// F-DPI-11: `SET /wireless/<id>/report_rate` body (G HUB: `{reportRate}`).
pub fn wireless_rate_payload(hz: u32) -> Value {
    json!({ "reportRate": hz })
}

/// F-DPI-11: a `wireless.Wireless.ReportRate` answer (`reportRate`,
/// `rateList`; `receiverLimited` from Open G HUB's agent). `None` without
/// a rate list.
pub fn wireless_rate_of(v: &Value) -> Option<WirelessRate> {
    let mut rates: Vec<u32> = v["rateList"]
        .as_array()?
        .iter()
        .filter_map(|r| u32::try_from(r.as_u64()?).ok())
        .collect();
    if rates.is_empty() {
        return None;
    }
    rates.sort_unstable();
    let rate = v["reportRate"].as_u64().and_then(|r| u32::try_from(r).ok()).unwrap_or(1000);
    Some(WirelessRate { rate, rates, receiver_limited: v["receiverLimited"].as_bool().unwrap_or(false) })
}

/// `lighting.Palette` body of the user's palette (G HUB: `{colors: [{hex}]}`).
pub fn palette_payload(colors: &[Hsl]) -> Value {
    json!({ "colors": colors.iter().map(|c| json!({ "hex": hex_of(*c) })).collect::<Vec<_>>() })
}

/// The colours of a `lighting.Palette` (`hex` entries; others skipped),
/// at most [`crate::lighting::CUSTOM_MAX`].
pub fn palette_of(v: &Value) -> Vec<Hsl> {
    v["colors"]
        .as_array()
        .map(|a| a.iter().filter_map(|c| hsl_of_hex(c["hex"].as_str()?)).take(crate::lighting::CUSTOM_MAX).collect())
        .unwrap_or_default()
}

fn hsl_of_hex(hex: &str) -> Option<Hsl> {
    let [r, g, b] = ogh_model::color::parse_hex(hex)?;
    let c: Hsla = Rgba { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: 1.0 }.into();
    Some(Hsl { h: c.h * 360.0, s: c.s, l: c.l })
}

fn zone_name(z: ZoneType) -> &'static str {
    match z {
        ZoneType::Primary => "ZONE_PRIMARY",
        ZoneType::Branding => "ZONE_BRANDING",
    }
}

/// G HUB's 0–1 `intensity` of a brightness percent.
fn ratio(brightness: u8) -> f64 {
    f64::from(brightness) / 100.0
}

/// Brightness percent of an `intensity`: up to 1 a ratio (G HUB), above a
/// percent (older cards).
fn brightness_of(v: &Value) -> Option<u8> {
    let x = v.as_f64()?;
    let pct = if x <= 1.0 { x * 100.0 } else { x };
    Some(pct.round().clamp(1.0, 100.0) as u8)
}

fn rgb_of(c: Hsl) -> [u8; 3] {
    ogh_model::color::parse_hex(&hex_of(c)).unwrap_or_default()
}

fn hsl_of_rgb([r, g, b]: [u8; 3]) -> Hsl {
    hsl_of_hex(&format!("#{r:02X}{g:02X}{b:02X}")).unwrap_or(crate::lighting::BLACK)
}

/// F-LGT-09/10/11: G HUB's metadata block of an advanced effect (`None`
/// for the other effects). The zone colour is the stars / echo / audio
/// colour, `bg` the sky / rest / background colour (the quiet colour of a
/// reactive audio visualizer).
fn advanced_effect(z: &ZoneLighting, zone: &str) -> Option<Value> {
    use ogh_model::lighting_adv::{
        AudioColor, AudioVisualizer, EchoPress, ScreenSampler, Starlight, AUDIO_VISUALIZER, AUDIO_VISUALIZER_METADATA,
        BASS_RANGE_HZ, ECHO_PRESS, ECHO_PRESS_METADATA, FULL_RANGE_HZ, SCREEN_SAMPLER, SCREEN_SAMPLER_METADATA,
        SCREEN_SAMPLER_REGION, STARLIGHT, STARLIGHT_METADATA,
    };
    let color = rgb_of(Hsl { h: z.hue, s: z.sat, l: z.lum });
    let bg = rgb_of(z.bg);
    let a = &z.advanced;
    Some(match z.effect {
        Effect::Starlight => json!({
            "id": STARLIGHT, "zoneType": zone,
            (STARLIGHT_METADATA): Starlight { sky: bg, star: color, count: a.star_count, speed_ms: z.period_ms }.to_value(),
        }),
        Effect::EchoPress => json!({
            "id": ECHO_PRESS, "zoneType": zone,
            (ECHO_PRESS_METADATA): EchoPress { rest: bg, echo: color, speed_ms: z.period_ms }.to_value(),
        }),
        Effect::ScreenSampler => {
            let s = ScreenSampler {
                region: a.region,
                color_boost: a.color_boost,
                smoothing: a.smoothing,
                background: bg,
                rate_hz: a.sample_rate_hz,
            };
            json!({
                "id": SCREEN_SAMPLER, "zoneType": zone,
                (SCREEN_SAMPLER_METADATA): s.metadata(),
                (SCREEN_SAMPLER_REGION): a.region.to_value(zone, zone),
            })
        }
        Effect::AudioVisualizer => {
            let (low_hz, high_hz) = if a.bass_only { BASS_RANGE_HZ } else { FULL_RANGE_HZ };
            let (palette, background) = match a.audio_mode {
                crate::mock::AudioMode::Fixed => (AudioColor::Fixed(color), bg),
                crate::mock::AudioMode::Reactive => (AudioColor::Reactive { low: bg, high: color }, [0; 3]),
            };
            let v = AudioVisualizer { color: palette, background, low_hz, high_hz, boost: a.audio_boost, max_amplitude: None };
            json!({"id": AUDIO_VISUALIZER, "zoneType": zone, (AUDIO_VISUALIZER_METADATA): v.to_value()})
        }
        _ => return None,
    })
}

/// Reads an advanced effect back into `z` (`false`: not one).
fn read_advanced(z: &mut ZoneLighting, id: &str, e: &Value) -> bool {
    use ogh_model::lighting_adv::{
        AudioColor, AudioVisualizer, EchoPress, ScreenSampler, Starlight, AUDIO_VISUALIZER, AUDIO_VISUALIZER_METADATA,
        BASS_RANGE_HZ, ECHO_PRESS, ECHO_PRESS_METADATA, SCREEN_SAMPLER, SCREEN_SAMPLER_METADATA, SCREEN_SAMPLER_REGION,
        STARLIGHT, STARLIGHT_METADATA,
    };
    fn main_color(z: &mut ZoneLighting, c: [u8; 3]) {
        let c = hsl_of_rgb(c);
        (z.hue, z.sat, z.lum) = (c.h.round(), c.s, c.l);
    }
    fn second_color(z: &mut ZoneLighting, c: [u8; 3]) {
        let c = hsl_of_rgb(c);
        z.bg = Hsl { h: c.h.round(), s: c.s, l: c.l };
    }
    let colors = |z: &mut ZoneLighting, main: [u8; 3], second: [u8; 3]| {
        main_color(z, main);
        second_color(z, second);
    };
    match id {
        STARLIGHT => {
            let s = Starlight::of(e.get(STARLIGHT_METADATA));
            colors(z, s.star, s.sky);
            z.advanced.star_count = s.count;
            z.period_ms = s.speed_ms;
            z.effect = Effect::Starlight;
        }
        ECHO_PRESS => {
            let p = EchoPress::of(e.get(ECHO_PRESS_METADATA));
            colors(z, p.echo, p.rest);
            z.period_ms = p.speed_ms;
            z.effect = Effect::EchoPress;
        }
        SCREEN_SAMPLER => {
            let s = ScreenSampler::of(e.get(SCREEN_SAMPLER_METADATA), e.get(SCREEN_SAMPLER_REGION));
            second_color(z, s.background);
            z.advanced.region = s.region;
            z.advanced.color_boost = s.color_boost;
            z.advanced.smoothing = s.smoothing;
            z.advanced.sample_rate_hz = s.rate_hz;
            z.effect = Effect::ScreenSampler;
        }
        AUDIO_VISUALIZER => {
            let a = AudioVisualizer::of(e.get(AUDIO_VISUALIZER_METADATA));
            let (mode, main, second) = match a.color {
                AudioColor::Fixed(c) => (crate::mock::AudioMode::Fixed, c, a.background),
                AudioColor::Reactive { low, high } => (crate::mock::AudioMode::Reactive, high, low),
                // Not offered on zonal devices: its first colour, fixed.
                AudioColor::Gradient { stops, .. } => (crate::mock::AudioMode::Fixed, stops[0], a.background),
            };
            colors(z, main, second);
            z.advanced.audio_mode = mode;
            z.advanced.bass_only = (a.low_hz, a.high_hz) == BASS_RANGE_HZ;
            z.advanced.audio_boost = a.boost;
            z.effect = Effect::AudioVisualizer;
        }
        _ => return false,
    }
    true
}

/// The effect of one view-model zone, in G HUB's shape (`…Params`).
pub fn zone_effect(z: &ZoneLighting) -> Value {
    let color = json!({ "hex": hex_of(Hsl { h: z.hue, s: z.sat, l: z.lum }) });
    let zone = zone_name(z.zone);
    match z.effect {
        Effect::Off => json!({ "id": "OFF", "zoneType": zone }),
        Effect::Fixed => json!({ "id": "FIXED", "zoneType": zone, "fixedParams": { "color": color } }),
        Effect::Cycle => json!({
            "id": "CYCLE", "zoneType": zone,
            "cycleParams": { "periodInMs": z.period_ms, "intensity": ratio(z.brightness), "saturation": 100 }
        }),
        Effect::Breathing => json!({
            "id": "BREATHING", "zoneType": zone,
            "breathingParams": { "color": color, "periodInMs": z.period_ms, "intensity": ratio(z.brightness) }
        }),
        // F-LGT-06: G HUB's software effects (intensity 0–1, saturation
        // 0–255).
        Effect::Colorwave => json!({
            "id": "COLORWAVE", "zoneType": zone,
            "colorwaveParams": { "periodInMs": z.period_ms, "intensity": ratio(z.brightness), "saturation": 255 }
        }),
        Effect::Ripple => json!({
            "id": "RIPPLE", "zoneType": zone,
            "rippleParams": { "color": color, "periodInMs": z.period_ms, "saturation": 255 }
        }),
        Effect::Kitt => json!({
            "id": "KITT", "zoneType": zone,
            "kittParams": {
                "color": color, "bgColor": { "hex": hex_of(z.bg) }, "periodInMs": z.period_ms,
                "overlap": z.overlap, "intensity": ratio(z.brightness)
            }
        }),
        Effect::Decomposition => json!({
            "id": "DECOMPOSITION", "zoneType": zone,
            "decompositionParams": { "periodInMs": z.period_ms, "intensity": ratio(z.brightness) }
        }),
        // F-LGT-09/10/11: G HUB's metadata blocks.
        Effect::Starlight | Effect::EchoPress | Effect::ScreenSampler | Effect::AudioVisualizer => {
            advanced_effect(z, zone).unwrap_or_else(|| json!({ "id": "OFF", "zoneType": zone }))
        }
        // F-LGT-08: G HUB's `keyframeInfo`, the zone's own slot.
        Effect::Keyframe => json!({
            "id": ogh_model::lighting_keyframe::KEYFRAME, "zoneType": zone,
            (ogh_model::lighting_keyframe::KEYFRAME_INFO): z.keyframes.to_info(zone),
        }),
        // F-LGT-19: an onboard animation (`customParams`, intensity 0–1).
        Effect::Custom => json!({
            "id": custom_effect::ID, "zoneType": zone,
            (custom_effect::PARAMS): {
                "slot": z.custom.slot,
                "frameRate": z.custom.frame_rate,
                "intensity": ratio(z.brightness),
            }
        }),
    }
}

/// `FIRMWARE_LIGHTING_SETTINGS` effects for the view-model zones.
pub fn lighting_effects(zones: &[ZoneLighting]) -> Value {
    json!({ "effects": zones.iter().map(zone_effect).collect::<Vec<_>>() })
}

/// Reads zones back from a lighting card (unknown effects are skipped).
pub fn zones_from_card(card: &AgentCard, base: &[ZoneLighting]) -> Vec<ZoneLighting> {
    let Some(fls) = &card.firmware_lighting_settings else {
        return base.to_vec();
    };
    let v = serde_json::to_value(fls).unwrap_or_default();
    let effects = v.get("effects").and_then(Value::as_array).cloned().unwrap_or_default();
    zones_from_effects(&effects, base)
}

/// `SET /lighting/effect/save` body (F-LGT-22): G HUB's `{prefab, info}`;
/// `info` holds the zones' effects (Open G HUB's own shape). `id`: the
/// effect to replace, `None` for a new one.
pub fn saved_effect_payload(id: Option<&str>, name: &str, zones: &[ZoneLighting]) -> Value {
    let mut prefab = json!({ "name": name, "type": "CUSTOM", "deviceSupport": ["MOUSE_RGB_ZONAL"] });
    if let Some(id) = id {
        prefab["id"] = json!(id);
    }
    json!({ "prefab": prefab, "info": lighting_effects(zones) })
}

/// Assignment-panel tab of a card the agent holds (not built-in): a game
/// command (`card.category` set, as G HUB's COMMANDS tab lists them,
/// F-PRO-21), a launch card (F-ASG-11) or an integration action (F-ASG-17,
/// G HUB's ACTIONS tab), else a macro.
pub fn user_card_tab(c: &ogh_model::Card) -> crate::mock::CardCategory {
    use crate::mock::CardCategory;
    use ogh_model::macros::MacroKind;
    if !c.category.is_empty() {
        CardCategory::Commands
    } else if matches!(c.macro_.as_ref().map(|m| m.kind()), Some(MacroKind::Launch(_) | MacroKind::Action(_))) {
        CardCategory::Actions
    } else {
        CardCategory::Macros
    }
}

/// The user's effects among `GET /lighting/effect/prefabs` (`readOnly`
/// false), with their `info` from `info_of(id)`.
pub fn saved_effects_of(prefabs: &Value, info_of: impl Fn(&str) -> Option<Value>) -> Vec<crate::mock::SavedEffect> {
    prefabs["list"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| p["readOnly"] != true)
        .filter_map(|p| {
            let id = p["id"].as_str()?.to_owned();
            let effects = info_of(&id)
                .and_then(|v| v.pointer("/info/effects").and_then(Value::as_array).cloned())
                .unwrap_or_default();
            Some(crate::mock::SavedEffect { name: p["name"].as_str().unwrap_or_default().to_owned(), id, effects })
        })
        .collect()
}

/// A name for a new saved effect: `base`, then `base 2`, `base 3`… not
/// already taken.
pub fn new_effect_name(base: &str, saved: &[crate::mock::SavedEffect]) -> String {
    let taken = |n: &str| saved.iter().any(|s| s.name == n);
    if !taken(base) {
        return base.to_owned();
    }
    (2..).map(|i| format!("{base} {i}")).find(|n| !taken(n)).unwrap_or_default()
}

/// Zones with the effects of `effects` (by `zoneType`; others unchanged).
pub fn zones_from_effects(effects: &[Value], base: &[ZoneLighting]) -> Vec<ZoneLighting> {
    base.iter()
        .map(|z| {
            let mut z = z.clone();
            let Some(e) = effects.iter().find(|e| e.get("zoneType").and_then(Value::as_str) == Some(zone_name(z.zone))) else {
                return z;
            };
            let id = e.get("id").and_then(Value::as_str).unwrap_or("");
            let params = [
                "fixedParams",
                "cycleParams",
                "breathingParams",
                "colorwaveParams",
                "rippleParams",
                "kittParams",
                "decompositionParams",
            ]
            .iter()
            .find_map(|k| e.get(*k));
            z.effect = match id {
                "OFF" => Effect::Off,
                "FIXED" => Effect::Fixed,
                "CYCLE" => Effect::Cycle,
                "BREATHING" => Effect::Breathing,
                "COLORWAVE" | "COLORWAVE_S" => Effect::Colorwave,
                "RIPPLE" | "RIPPLE_S" => Effect::Ripple,
                "KITT" => Effect::Kitt,
                "DECOMPOSITION" => Effect::Decomposition,
                ogh_model::lighting_keyframe::KEYFRAME => {
                    use ogh_model::lighting_keyframe::{Keyframes, KEYFRAME_INFO, KEYFRAME_METADATA};
                    z.keyframes = Keyframes::of(e.get(KEYFRAME_INFO), e.get(KEYFRAME_METADATA), zone_name(z.zone));
                    Effect::Keyframe
                }
                custom_effect::ID => {
                    // F-LGT-19: `customParams {slot, frameRate, intensity 0–1}`.
                    let p = e.get(custom_effect::PARAMS);
                    let num = |k: &str| p.and_then(|p| p.get(k)).and_then(Value::as_u64).and_then(|v| u32::try_from(v).ok());
                    z.custom = crate::mock::CustomEffect {
                        slot: num("slot").unwrap_or(0),
                        frame_rate: num("frameRate").unwrap_or(custom_effect::BASE_FRAME_RATE),
                    };
                    let intensity = p.and_then(|p| p.get("intensity")).and_then(Value::as_f64).unwrap_or(1.0);
                    z.brightness = (intensity.clamp(0.01, 1.0) * 100.0).round() as u8;
                    Effect::Custom
                }
                _ => {
                    read_advanced(&mut z, id, e);
                    return z;
                }
            };
            if let Some(p) = params {
                if let Some(c) = p.pointer("/color/hex").and_then(Value::as_str).and_then(hsl_of_hex) {
                    z.hue = c.h.round();
                    z.sat = c.s;
                    z.lum = c.l;
                }
                if let Some(c) = p.pointer("/bgColor/hex").and_then(Value::as_str).and_then(hsl_of_hex) {
                    z.bg = Hsl { h: c.h.round(), s: c.s, l: c.l };
                }
                if let Some(ms) = p.get("periodInMs").and_then(Value::as_u64) {
                    z.period_ms = ms as u32;
                }
                if let Some(b) = p.get("intensity").and_then(brightness_of) {
                    z.brightness = b;
                }
                if let Some(o) = p.get("overlap").and_then(Value::as_u64) {
                    z.overlap = o.clamp(1, 100) as u8;
                }
            }
            z
        })
        .collect()
}

/// Applies a snapshot to the store. `templates` are the bundled device
/// illustrations; `extras` (demo mode) are simulated devices the agent does
/// not provide. Returns the device configs read from the agent's cards.
/// `SET /profile` payload for a profile: its identity and its slot
/// assignments (the cards carry the device settings).
pub fn profile_body(p: &crate::mock::Profile) -> Value {
    json!({
        "id": p.id,
        "name": p.name,
        "applicationId": p.application_id,
        "activeForApplication": p.active_for_application,
        "assignments": p.assignments.iter().map(|a| json!({"slotId": a.slot_id, "cardId": a.card_id})).collect::<Vec<_>>(),
    })
}

/// The accent colour from a device's lighting: its primary zone (else the
/// first lit zone). An animated effect gives its base colour, so the
/// interface never blinks with it; a zone that is off gives none.
pub fn device_light(config: &crate::mock::DeviceConfig) -> Option<u32> {
    use crate::mock::{Effect, ZoneType};
    let lit = |z: &&crate::mock::ZoneLighting| z.effect != Effect::Off && z.lum > 0.02;
    let zone = config
        .lighting
        .iter()
        .find(|z| z.zone == ZoneType::Primary && lit(z))
        .or_else(|| config.lighting.iter().find(lit))?;
    let [r, g, b] = crate::keyframes::rgb_of_hsl(crate::lighting::Hsl { h: zone.hue, s: zone.sat, l: zone.lum });
    Some(u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b))
}

impl OpenGHubApp {
    /// "Desk light": the accent is the light of the device on screen (else
    /// of the first lit device), the brand teal without one. The component
    /// theme is mapped again only when the colour changes.
    pub fn sync_accent(&mut self, cx: &mut Context<Self>) {
        let shown = match &self.route {
            crate::app::Route::Device(id) => Some(id.clone()),
            _ => None,
        };
        let ids: Vec<String> = shown.into_iter().chain(self.store.devices.iter().map(|d| d.id.clone())).collect();
        let light = ids.iter().find_map(|id| self.store.config(id).as_ref().and_then(device_light));
        if crate::theme::set_accent(light) {
            crate::theme::apply(cx);
            cx.notify();
        }
    }
}

pub fn apply(app: &mut OpenGHubApp, snap: Snapshot) {
    // The saved language wins over the OS one, once: later snapshots must
    // not undo a choice still on its way to the agent.
    let mut from_backup = false;
    // F-LGT-22: the agent keeps the saved effects.
    app.store.saved_effects.clone_from(&snap.saved_effects);
    if !app.language_synced {
        app.language_synced = true;
        // Saved preferences (the toggles used to be lost at restart).
        if let Some(c) = &snap.configuration {
            let cfg = &mut app.store.configuration;
            cfg.autolaunch = c.autolaunch;
            cfg.notifications_enabled = c.notifications_enabled;
            cfg.low_battery_notifications_enabled = c.low_battery_notifications_enabled;
            cfg.lock_notifications_enabled = c.lock_notifications_enabled;
            app.seen_coach_marks.clone_from(&c.seen_coach_marks);
            app.non_interactive.prompted = crate::views::non_interactive::prompted_of(&c.extra);
            app.saved_menus = crate::app::saved_menus_of(&c.extra);
            from_backup = c.extra.get("settingsLoadedFromBackup").and_then(Value::as_bool) == Some(true);
            app.onboard_dialog_hidden = c.extra.get("showOnBoardMemoryDialog").and_then(Value::as_bool) == Some(false);
            app.legends = crate::app::model_flags_of(&c.extra, crate::app::SHOW_LEGENDS);
            // F-HOM-05: the carousel's selected device.
            app.carousel_selected = crate::views::home::carousel_saved(&c.extra);
            // F-HOM-04, unless a test start route chose the layout.
            if !std::env::var("OGH_START").is_ok_and(|r| r == "grid" || r == "list") {
                cfg.home_layout = crate::mock::HomeLayout::parse(&c.home_layout);
            }
            // F-ONG-02, once: the first configuration says if it was seen.
            app.onboarding_from_configuration(c.onboarding_shown);
        }
        // F-UPD-04, once, after the onboarding's choice (first start).
        if let Some(notes) = snap.release_notes.clone() {
            let first_start = app.onboarding.open;
            app.release_notes.received(notes, first_start, crate::agent_link::demo_requested());
        }
        // Like the preferences: read once, then the UI writes it.
        app.store.custom_palette = snap.custom_palette.clone();
        if !snap.language.is_empty() {
            let code = crate::i18n::match_language(&snap.language);
            if code != app.store.configuration.language {
                crate::i18n::set_language(&code);
                app.store.configuration.language = code;
            }
        }
    }
    // F-HOM-12: the art cache is keyed by the preferred image, so a change
    // (here or from G HUB) loads the matching art.
    app.preferred_images.clone_from(&snap.preferred_images);
    let templates = app.templates.clone();
    let mut devices: Vec<Device> = snap
        .devices
        .iter()
        .map(|d| map_device(d, snap.mouse.get(&d.id), &templates))
        .collect();
    for d in &mut devices {
        d.blocker = snap.blockers.get(&d.id).cloned();
        if let Some(slot) = snap.onboard_active.get(&d.id) {
            d.onboard_active = *slot;
        }
        d.dpi_always_on = snap.dpi_always_on.get(&d.id).copied().unwrap_or(false);
        d.lights_off_minutes = snap.lights_off.get(&d.id).copied();
        if let Some(&(minutes, brightness)) = snap.dim_after.get(&d.id) {
            d.dim_after_minutes = minutes;
            d.dim_brightness = brightness;
        }
        if let Some(t) = snap.sleep_timers.get(&d.id) {
            d.sleep_timer = *t;
        }
        d.angle_snapping = snap.angle_snapping.get(&d.id).copied().unwrap_or(false);
        d.wireless_rate = snap.wireless_rate.get(&d.id).cloned();
        d.keyboard = snap.keyboard.get(&d.id).cloned().unwrap_or_default();
        d.hosts = snap.hosts.get(&d.id).cloned();
        // The axis readings outlive a refresh (they come from events).
        let axes = d.wheel.take().map(|w| w.axes);
        d.wheel = snap.wheel.get(&d.id).cloned().map(|mut w| {
            if let Some(a) = axes {
                w.axes = a;
            }
            w
        });
        d.notifications = !snap.muted_models.contains(&d.device_model);
        if let Some(&(percent, charging)) = snap.battery.get(&d.id) {
            d.battery = percent;
            d.charging = charging;
        }
        if let Some((storage, slots)) = snap.onboard_slots.get(&d.id) {
            d.onboard_storage = *storage;
            d.onboard_slots = slots.clone();
        } else if let Some(known) = app.store.device(&d.id) {
            // Being re-read by the agent (after a write): the last known
            // list stays on screen until the new one arrives.
            d.onboard_storage = known.onboard_storage;
            d.onboard_slots = known.onboard_slots.clone();
        }
    }
    if from_backup && app.confirm.is_none() {
        app.confirm = Some(OpenGHubApp::settings_from_backup_notice());
    }
    if app.agent.as_ref().is_some_and(|a| a.kind == LinkKind::Demo) {
        for t in &templates {
            if !devices.iter().any(|d| d.id == t.id || d.model_id == t.model_id) {
                let mut extra = t.clone();
                extra.simulated = true;
                devices.push(extra);
            }
        }
    }
    let known: HashSet<String> = app.store.devices.iter().map(|d| d.id.clone()).collect();
    let low_battery = app.store.configuration.low_battery_notifications_enabled;
    let greetings = crate::app::device_greetings(devices.iter().filter(|d| !known.contains(&d.id)), low_battery);
    for notice in greetings {
        app.push_notice(notice);
    }
    // F-ONG-04: a new model is presented once (seen marks written by this
    // UI count before the agent's next answer).
    app.device_splash_seen.extend(snap.splash_seen.iter().cloned());
    if app.device_splash.is_none() {
        let candidates = devices.iter().map(|d| crate::device_splash::Candidate {
            id: &d.id,
            model: &d.device_model,
            ready: d.is_ready(),
            simulated: d.simulated,
        });
        let pick = crate::device_splash::to_present(
            candidates,
            &app.device_splash_seen,
            &app.device_splash_done,
            &snap.known,
            app.session_start_ms,
        )
        .map(|c| c.id.to_owned());
        if let Some(d) = pick.and_then(|id| devices.iter().find(|d| d.id == id)) {
            app.device_splash = crate::device_splash::DeviceSplash::new(&d.id, &d.device_model, &d.display_name);
        }
    }
    // Cards the assignments name: user macros (from G HUB or the editor)
    // and built-ins outside the panel's list (key combinations like
    // `Ctrl + F5`). Without them an assigned button showed "empty".
    // G HUB's imported macros are read-only cards: listed too.
    for c in snap.cards.iter().filter(|c| c.macro_.is_some() && !ogh_model::card_id::is_builtin(&c.id)) {
        if !c.application_id.is_empty() {
            app.macro_apps.insert(c.id.clone(), c.application_id.clone());
        }
        let entry = crate::mock::Card {
            id: c.id.clone(),
            name: if c.name.is_empty() { crate::i18n::t("OGH_MACRO_UNNAMED").to_string() } else { c.name.clone() },
            category: user_card_tab(c),
            color: c.macro_.as_ref().and_then(|m| m.color.as_ref()).and_then(ogh_model::MacroColor::rgb8),
            group: c.category.clone(),
            // Signature: the key of a keystroke card, shown as a keycap.
            key: c
                .macro_
                .as_ref()
                .filter(|m| m.keystroke.is_some())
                .map(|m| m.action_name.clone())
                .filter(|k| !k.is_empty())
                .map(SharedString::from),
        };
        match app.store.cards.iter_mut().find(|x| x.id == c.id) {
            Some(x) => *x = entry,
            None => app.store.cards.push(entry),
        }
        // F-MAC-14: sequence macros (imported from G HUB, or saved in an
        // earlier session) open in the editor, so they can be changed and
        // deleted; anything the editor cannot show stays read-only.
        if !app.store.macros.iter().any(|m| m.id == c.id) {
            if let Some(def) = crate::macro_card::def_from_card(c) {
                app.store.macros.push(def);
            }
        }
    }
    let referenced: Vec<String> = snap
        .profiles
        .iter()
        .flat_map(|p| p.assignments.iter().map(|a| a.card_id.clone()))
        .collect();
    for id in referenced {
        if app.store.card(&id).is_none() {
            if let Some(card) = crate::cards::card_for_id(&id) {
                app.store.cards.push(card);
            }
        }
    }
    // Webcam setting cards (duplicated into new presets).
    app.known_devices = snap.known.clone();
    app.receivers = snap.receivers.clone();
    app.lighting_sleep = snap.lighting_sleep;
    app.led_sdk = snap.led_sdk;
    app.windows_lighting.clone_from(&snap.windows_lighting);
    app.wdl_dialog_hidden.extend(snap.wdl_dialog_hidden.iter().cloned());
    use crate::app::LoggingState;
    match (&app.logging, snap.verbose_logging) {
        (LoggingState::Disabled | LoggingState::Finished(_), true) => app.logging = LoggingState::Enabled,
        (LoggingState::Enabled, false) => app.logging = LoggingState::Disabled,
        _ => {}
    }
    app.persistent_features = snap.persistent_features.clone();
    app.cam_cards = snap
        .cards
        .iter()
        .filter(|c| CAM_PRESET_ATTRS.iter().any(|(a, _)| c.attribute.as_str() == *a))
        .cloned()
        .collect();
    // F-CAM-02: preset groups of each webcam.
    app.cam_presets = snap
        .devices
        .iter()
        .filter(|d| d.device_type == "CAMERA")
        .map(|d| (d.id.clone(), camera_presets(&d.device_signature, &snap.cards, &snap.persistent_features)))
        .collect();
    // F-CAM-13: filter choice of each webcam.
    app.cam_filters = snap
        .devices
        .iter()
        .filter(|d| d.device_type == "CAMERA")
        .map(|d| (d.id.clone(), camera_filters(&d.device_signature, &snap.cards, &snap.persistent_features)))
        .collect();
    // F-CAM-16: restarting webcams that are back.
    camera_reboots_update(&mut app.cam_rebooting, &snap.devices, std::time::Instant::now());
    let store = &mut app.store;
    store.devices = devices;
    if app.drag.is_none() {
        app.cam_controls = snap.camera_controls.clone();
        app.cam_mic = snap.camera_mic.clone();
        app.sidetone = snap.sidetone.clone();
        app.cam_broadcast = snap.camera_broadcast.clone();
    }
    for (id, controls) in &snap.camera_controls {
        let Some(cam) = store.config_mut(id).and_then(|c| c.camera.as_mut()) else { continue };
        let get = |n: &str| controls.iter().find(|c| c.name == n);
        if let Some(c) = get("zoom") { cam.zoom = c.frac(); }
        if let Some(c) = get("brightness") { cam.brightness = c.frac(); }
        if let Some(c) = get("contrast") { cam.contrast = c.frac(); }
        if let Some(c) = get("saturation") { cam.saturation = c.frac(); }
        if let Some(c) = get("focus") { cam.auto_focus = c.auto; }
        if let Some(c) = get("exposure") { cam.auto_exposure = c.auto; }
    }
    let store = &mut app.store;
    if !snap.applications.is_empty() {
        // Locally created macros stay attached to applications that survive.
        store.applications = snap.applications.iter().map(map_application).collect();
        store.profiles = snap.profiles.iter().map(map_profile).collect();
        // Macros made before the agent's data arrived (or the demo one) name
        // the placeholder desktop id: they belong to the real desktop.
        if let Some(desktop) = store.applications.iter().find(|a| a.is_desktop()).map(|a| a.id.clone()) {
            for m in store.macros.iter_mut().filter(|m| m.application_id == crate::mock::DESKTOP_APP) {
                m.application_id = desktop.clone();
            }
        }
    }
    if !snap.active.is_empty() {
        store.active_profile = snap.active.clone();
    }
    // F-LGT-12: the switch shows what the agent holds (the active
    // profile's sync card).
    let sync_id = snap
        .profiles
        .iter()
        .find(|p| p.id == store.active_profile)
        .map(|p| p.sync_lighting_card.clone())
        .unwrap_or_default();
    let sync_card = crate::lightsync::active_sync_card(&sync_id, &snap.cards).cloned();
    let lit: Vec<String> = snap
        .devices
        .iter()
        .filter(|d| d.capabilities.lighting_support.is_some())
        .map(|d| d.device_signature.clone())
        .collect();
    store.lighting_synced = crate::lightsync::synced_signatures(sync_card.as_ref(), &lit);
    app.sync_card = sync_card;
    app.lighting_categories = snap
        .devices
        .iter()
        .filter_map(|d| Some((d.device_signature.clone(), d.capabilities.lighting_support.as_ref()?.device_category.clone())))
        .collect();
    // F-LGT-15, unless the slider is held.
    if app.drag.is_none() {
        app.overall_brightness = snap.overall_brightness.clone();
    }
    app.power_effects = snap.power_effects.clone();
    let store = &mut app.store;
    store.persistent_profile = (!snap.persistent.is_empty()).then(|| snap.persistent.clone());

    // Settings cards assigned in the active profile → device configs.
    let active = store.active_profile.clone();
    let assignments: HashMap<String, String> = store
        .profiles
        .iter()
        .find(|p| p.id == active)
        .map(|p| p.assignments.iter().map(|a| (a.slot_id.clone(), a.card_id.clone())).collect())
        .unwrap_or_default();
    let device_ids: Vec<String> = store.devices.iter().map(|d| d.id.clone()).collect();
    // A local edit not pushed yet (debounce, drag in progress) wins over
    // the agent's copy: overwriting it here undid the edit (a deleted DPI
    // level came back).
    let busy = app.drag.is_some() || app.config_push_pending;
    for id in device_ids {
        let key = (active.clone(), id.clone());
        let local = store.config(&id);
        if busy || (app.pushed_configs.contains_key(&key) && local.as_ref() != app.pushed_configs.get(&key)) {
            continue;
        }
        let Some(device) = store.device(&id).cloned() else { continue };
        let ms_slot = ogh_model::SlotId::mouse_settings(device.slot_prefix).to_string();
        let light_slot = ogh_model::SlotId::firmware_lighting(device.slot_prefix).to_string();
        // The card the agent applies: a persistent feature (same settings in
        // every profile) wins over the profile, as in G HUB.
        let effective = |slot: &str| -> Option<String> {
            if ogh_model::resolution::is_locked_slot(&snap.persistent_features, slot) {
                if let Some(a) = snap.persistent_features.assignments.iter().find(|a| a.slot_id == slot) {
                    return Some(a.card_id.clone());
                }
            }
            assignments.get(slot).cloned()
        };
        let ms_card = effective(&ms_slot).and_then(|c| snap.cards.iter().find(|x| x.id == c));
        let light_card = effective(&light_slot).and_then(|c| snap.cards.iter().find(|x| x.id == c));
        let Some(config) = store.config_mut(&id) else { continue };
        if let (Some(ms), Some(mouse)) = (ms_card.and_then(|c| c.mouse_settings.as_ref()), config.mouse.as_mut()) {
            let levels: Vec<u32> = ms.dpi_table.levels.iter().copied().filter(|v| *v > 0).collect();
            let advanced = ms.advanced_dpi_table.as_ref().and_then(crate::dpi_advanced::from_card);
            if let Some((levels, default_index, adv)) = advanced.filter(|_| mouse.advanced.is_some()) {
                // F-DPI-12: the advanced table is authoritative when the
                // sensor offers it.
                mouse.dpi_levels = levels;
                mouse.default_index = default_index;
                mouse.advanced = Some(adv);
            } else if !levels.is_empty() {
                mouse.default_index = levels.iter().position(|v| *v == ms.dpi_table.default_dpi).unwrap_or(0);
                mouse.dpi_levels = levels;
                if let Some(a) = mouse.advanced.as_mut() {
                    a.fit(mouse.dpi_levels.len());
                }
            }
            if ms.dpi_table.shift_dpi > 0 {
                mouse.shift_dpi = ms.dpi_table.shift_dpi;
            }
            if ms.report_rate.value > 0 {
                mouse.report_rate = ms.report_rate.value;
            }
            if let Some(c) = ms_card {
                app.cards_by_slot.insert((active.clone(), ms_slot.clone()), c.id.clone());
            }
        }
        if let Some(card) = light_card {
            config.lighting = zones_from_card(card, &config.lighting);
            app.cards_by_slot.insert((active.clone(), light_slot.clone()), card.id.clone());
        }
        let snapshot = config.clone();
        app.pushed_configs.insert((active.clone(), id.clone()), snapshot);
    }
}

impl OpenGHubApp {
    /// Connects to the agent in the background (never blocks the first frame).
    pub fn start_agent(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let res = cx.background_spawn(async { AgentClient::connect() }).await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(client) => this.on_agent_connected(client, cx),
                Err(e) => {
                    tracing::warn!("agent unavailable: {e}");
                    this.agent_disconnected(cx);
                }
            });
        })
        .detach();
    }

    pub fn on_agent_connected(&mut self, client: AgentClient, cx: &mut Context<Self>) {
        tracing::debug!(kind = ?client.kind, "agent connected");
        let was_down = !self.link.connected;
        self.agent = Some(client.clone());
        self.link.connected = true;
        self.link.reconnecting = false;
        self.link.down_since = None;
        self.link.generation += 1;
        if was_down && self.link.ever_connected {
            self.push_toast(crate::i18n::t("OGH_AGENT_RECONNECTED"), NoticeKind::Success, cx);
        }
        let first = !self.link.ever_connected;
        self.link.ever_connected = true;
        self.refresh_from_agent(cx);
        if first && client.kind != LinkKind::Demo {
            self.offer_ghub_import(cx);
            cx.spawn(async move |this, cx| {
                let running = cx.background_spawn(async { crate::ghub_check::ghub_running() }).await;
                if running {
                    tracing::warn!("Logitech G HUB (lghub_agent.exe) is running");
                    let _ = this.update(cx, |this, cx| {
                        this.push_toast(crate::i18n::t("OGH_GHUB_RUNNING"), NoticeKind::Warning, cx);
                    });
                }
            })
            .detach();
        }
        for path in [
            "/devices/state/changed",
            "/profiles/update",
            "/applications",
            "/profile/active",
            "/battery/state/changed",
            "/receivers/state/changed",
        ] {
            let client = client.clone();
            cx.spawn(async move |this, cx| {
                let rx = cx.background_spawn(async move { client.subscribe(path) }).await;
                let Some(mut rx) = rx else { return };
                while rx.recv().await.is_some() {
                    if this.update(cx, |this, cx| this.refresh_from_agent(cx)).is_err() {
                        break;
                    }
                }
            })
            .detach();
        }
        // F-WHL-04: axis readings of the wheels, redrawn on change only.
        {
            let client = client.clone();
            cx.spawn(async move |this, cx| {
                let rx = cx.background_spawn(async move { client.subscribe("/axis_monitor/event") }).await;
                let Some(mut rx) = rx else { return };
                while let Some(b) = rx.recv().await {
                    let Some(v) = b.payload.map(|p| p.to_value()) else { continue };
                    if this.update(cx, |this, cx| this.axis_event(&v, cx)).is_err() {
                        break;
                    }
                }
            })
            .detach();
        }
        // F-SET-10: the agent cannot write the settings.
        {
            let client = client.clone();
            cx.spawn(async move |this, cx| {
                let rx = cx.background_spawn(async move { client.subscribe("/settings/error") }).await;
                let Some(mut rx) = rx else { return };
                while let Some(b) = rx.recv().await {
                    let code = b.payload.map(|p| p.to_value()).and_then(|v| v["code"].as_str().map(str::to_owned));
                    let Some(code) = code.filter(|c| !c.is_empty()) else { continue };
                    if this.update(cx, |this, cx| this.settings_write_failed(&code, cx)).is_err() {
                        break;
                    }
                }
            })
            .detach();
        }
        // F-UPD-01: the update button follows the agent.
        {
            let client = client.clone();
            cx.spawn(async move |this, cx| {
                let rx = cx.background_spawn(async move { client.subscribe("/updates/status") }).await;
                let Some(mut rx) = rx else { return };
                while let Some(b) = rx.recv().await {
                    let Some(v) = b.payload.map(|p| p.to_value()) else { continue };
                    if this
                        .update(cx, |this, cx| {
                            this.update_status = v;
                            cx.notify();
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .detach();
        }
        // F-UPD-09: the agent installs an update: the window closes (the
        // installer starts the new version).
        {
            let client = client.clone();
            cx.spawn(async move |_, cx| {
                let rx = cx.background_spawn(async move { client.subscribe("/updates/frontend_restart_incoming") }).await;
                let Some(mut rx) = rx else { return };
                if rx.recv().await.is_some() {
                    tracing::info!("update being installed: closing");
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
        }
        // Tray "Quit": the agent stops, the window closes with it.
        {
            let client = client.clone();
            cx.spawn(async move |_, cx| {
                let rx = cx.background_spawn(async move { client.subscribe("/agent/quit") }).await;
                let Some(mut rx) = rx else { return };
                let plan = crate::lifecycle::exit_plan(crate::lifecycle::ExitTrigger::AgentQuit);
                if rx.recv().await.is_some() && plan.quit_ui {
                    tracing::info!(agent_stops = plan.agent_stops, "agent quit from the tray: closing");
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
        }
        if let Some(closed) = client.closed() {
            cx.spawn(async move |this, cx| {
                let _ = closed.await;
                let _ = this.update(cx, |this, cx| {
                    this.agent = None;
                    this.agent_disconnected(cx);
                });
            })
            .detach();
        }
        cx.notify();
    }

    /// Coalesced reload of the agent's collections.
    pub fn refresh_from_agent(&mut self, cx: &mut Context<Self>) {
        if self.refresh_pending {
            return;
        }
        let Some(client) = self.agent.clone() else { return };
        self.refresh_pending = true;
        cx.spawn(async move |this, cx| {
            // Let bursts of broadcasts settle into one reload.
            cx.background_executor().timer(Duration::from_millis(40)).await;
            let started = std::time::Instant::now();
            let snap = cx.background_spawn(async move { fetch(&client) }).await;
            let fetch_ms = started.elapsed().as_millis() as u64;
            if fetch_ms > 150 {
                tracing::warn!(fetch_ms, "slow agent refresh");
            } else {
                tracing::debug!(fetch_ms, "agent refresh");
            }
            let _ = this.update(cx, |this, cx| {
                this.refresh_pending = false;
                // The splash covers the window until the agent's device list
                // is final (it scans in the background right after starting),
                // so no "no device" screen flashes.
                let scanning = matches!(&snap, Ok(s) if !s.scan_done);
                if scanning {
                    this.rescan_soon(cx);
                } else {
                    this.startup.settle();
                    if matches!(&snap, Ok(s) if s.onboard_pending) {
                        this.refresh_later(Duration::from_secs(1), cx);
                    }
                }
                match snap {
                    Ok(snap) => {
                        // F-PRO-12: a profile the agent switched to (game
                        // started or closed) is announced.
                        let notice = (!this.store.active_profile.is_empty() && this.profile_seen)
                            .then(|| activation_notice(&this.store, &snap.active, &snap.profiles, &snap.applications))
                            .flatten();
                        let agent_crash = snap.agent_crash.clone();
                        apply(this, snap);
                        this.sync_accent(cx);
                        this.offer_agent_crash(agent_crash);
                        this.profile_seen = true;
                        if let Some(text) = notice {
                            let device_page = matches!(this.route, crate::app::Route::Device(_));
                            if switch_dialog_wanted(
                                device_page,
                                this.store.configuration.notifications_enabled,
                                this.banner_cover(),
                                this.confirm.is_some(),
                            ) {
                                this.profile_switch_dialog(text, cx);
                            } else {
                                this.push_toast(text, NoticeKind::Info, cx);
                            }
                        }
                        this.sync_device_ui();
                    }
                    Err(e) => tracing::warn!("agent refresh failed: {e}"),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Refreshes again shortly (agent still scanning its devices).
    fn rescan_soon(&mut self, cx: &mut Context<Self>) {
        self.refresh_later(Duration::from_millis(100), cx);
    }

    /// Refreshes from the agent after `delay`.
    pub fn refresh_later(&mut self, delay: Duration, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, |this, cx| this.refresh_from_agent(cx));
        })
        .detach();
    }

    /// Sends a write; on failure notifies and reloads the agent's state.
    pub fn agent_call(&mut self, verb: Verb, path: impl Into<String>, payload: Value, cx: &mut Context<Self>) {
        self.agent_calls(vec![(verb, path.into(), payload)], cx);
    }

    /// Sends several requests in order on one background task; stops at the
    /// first refusal, so a card is stored before the assignment that uses it.
    pub fn agent_calls(&mut self, calls: Vec<(Verb, String, Value)>, cx: &mut Context<Self>) {
        let Some(client) = self.agent.clone() else { return };
        cx.spawn(async move |this, cx| {
            for (verb, path, payload) in calls {
                let c = client.clone();
                let p = path.clone();
                let resp = cx.background_spawn(async move { c.request(verb, &p, Some(payload)) }).await;
                if !resp.code().is_success() {
                    let what = resp.result.as_ref().map(|r| r.what.clone()).unwrap_or_default();
                    tracing::warn!(%path, code = resp.code().as_str(), %what, "agent write refused");
                    let _ = this.update(cx, |this, cx| {
                        this.push_toast(
                            t_args("OGH_AGENT_WRITE_FAILED", &[("CODE", resp.code().as_str())]),
                            NoticeKind::Warning,
                            cx,
                        );
                        this.refresh_from_agent(cx);
                    });
                    return;
                }
            }
        })
        .detach();
    }

    /// F-LGT-22: saves (`SET /lighting/effect/save`) or deletes (`REMOVE
    /// /lighting/effect/delete`) a lighting effect, then reads the list
    /// back from the agent.
    pub fn write_saved_effect(&mut self, verb: Verb, payload: Value, cx: &mut Context<Self>) {
        let Some(client) = self.agent.clone() else { return };
        let path = if verb == Verb::Remove { "/lighting/effect/delete" } else { "/lighting/effect/save" };
        cx.spawn(async move |this, cx| {
            let resp = cx.background_spawn(async move { client.request(verb, path, Some(payload)) }).await;
            let _ = this.update(cx, |this, cx| {
                if !resp.code().is_success() {
                    this.push_toast(t_args("OGH_AGENT_WRITE_FAILED", &[("CODE", resp.code().as_str())]), NoticeKind::Warning, cx);
                }
                this.refresh_from_agent(cx);
            });
        })
        .detach();
    }

    /// Sends one webcam control: a slider position (`frac`, manual mode) or
    /// an automatic mode switch (`auto`).
    /// F-CAM-16: webcam `device_id` restarts to apply a setting: its panel
    /// says so until it is back (G HUB's `SET_UVC_REBOOTING_DEVICE_ID`).
    pub fn begin_camera_reboot(&mut self, device_id: String, cx: &mut Context<Self>) {
        self.cam_rebooting.insert(device_id, (std::time::Instant::now(), false));
        // Its controls are read again once back; the timeout ends the wait.
        self.refresh_later(Duration::from_secs(3), cx);
        self.refresh_later(CAMERA_REBOOT_TIMEOUT + Duration::from_millis(100), cx);
        cx.notify();
    }

    pub fn push_camera(&mut self, device_id: &str, name: &str, frac: Option<f32>, auto: Option<bool>, cx: &mut Context<Self>) {
        let Some(control) = self.cam_controls.get(device_id).and_then(|cs| cs.iter().find(|c| c.name == name)).cloned() else {
            return;
        };
        let value = frac.map_or(control.value, |f| control.value_at(f));
        let mut body = json!({ "name": name, "value": value });
        if let Some(a) = auto {
            body["auto"] = json!(a);
        }
        self.agent_call(Verb::Set, format!("/webcam/{device_id}/controls"), body, cx);
    }

    /// Saves one configuration member (`autolaunch`, `notificationsEnabled`…).
    pub fn push_configuration(&mut self, field: &str, value: Value, cx: &mut Context<Self>) {
        let mut body = serde_json::Map::new();
        body.insert(field.to_owned(), value);
        self.agent_call(Verb::Set, "/configuration", Value::Object(body), cx);
    }

    /// Full profile JSON for `SET /profile`.
    pub fn push_profile(&mut self, profile_id: &str, cx: &mut Context<Self>) {
        let Some(p) = self.store.profiles.iter().find(|p| p.id == profile_id) else { return };
        let body = profile_body(p);
        self.agent_call(Verb::Set, "/profile", body, cx);
    }

    /// Writes changed device configs (DPI table, lighting) as settings cards
    /// assigned in the active profile. Called after each render; debounced
    /// and skipped while a slider is being dragged (commit on release).
    pub fn sync_configs(&mut self, cx: &mut Context<Self>) {
        if self.agent.is_none() || self.drag.is_some() || self.config_push_pending {
            return;
        }
        let changed: Vec<((String, String), DeviceConfig)> = self
            .store
            .configs
            .iter()
            .filter(|(k, v)| k.0 == self.store.active_profile && self.pushed_configs.get(*k) != Some(*v))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        if changed.is_empty() {
            return;
        }
        self.config_push_pending = true;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(250)).await;
            let _ = this.update(cx, |this, cx| {
                this.config_push_pending = false;
                for ((profile, device_id), config) in changed {
                    this.push_config(&profile, &device_id, &config, cx);
                }
            });
        })
        .detach();
    }

    fn push_config(&mut self, profile: &str, device_id: &str, config: &DeviceConfig, cx: &mut Context<Self>) {
        let Some(device) = self.store.device(device_id).cloned() else { return };
        let Some(client) = self.agent.clone() else { return };
        let previous = self.pushed_configs.insert((profile.to_string(), device_id.to_string()), config.clone());
        let mut cards: Vec<(String, Value)> = Vec::new();
        if let Some(mouse) = &config.mouse {
            if previous.as_ref().and_then(|p| p.mouse.as_ref()) != Some(mouse) {
                let default = mouse.dpi_levels.get(mouse.default_index).copied().unwrap_or(0);
                let slot = ogh_model::SlotId::mouse_settings(device.slot_prefix).to_string();
                let mut card = json!({
                    "name": "OGH_MOUSE_SETTINGS",
                    "attribute": "MOUSE_SETTINGS",
                    "profileId": profile,
                    "mouseSettings": {
                        "reportRate": { "value": mouse.report_rate },
                        "dpiTable": { "levels": mouse.dpi_levels, "defaultDpi": default, "shiftDpi": mouse.shift_dpi, "activeDpi": default }
                    }
                });
                // F-DPI-12: the X/Y/LOD table goes with the plain one.
                if let Some(t) = crate::dpi_advanced::advanced_table_json(mouse) {
                    card["mouseSettings"]["advancedDpiTable"] = t;
                }
                cards.push((slot, card));
            }
        }
        if !config.lighting.is_empty() && previous.as_ref().map(|p| &p.lighting) != Some(&config.lighting) {
            let slot = ogh_model::SlotId::firmware_lighting(device.slot_prefix).to_string();
            let mut card = json!({
                "name": "OGH_LIGHTING",
                "attribute": "FIRMWARE_LIGHTING_SETTINGS",
                "profileId": profile,
            });
            card["firmwareLightingSettings"] = lighting_effects(&config.lighting);
            cards.push((slot, card));
        }
        for (slot, mut card) in cards {
            let key = (profile.to_string(), slot.clone());
            if let Some(id) = self.cards_by_slot.get(&key) {
                card["id"] = json!(id);
            }
            let client = client.clone();
            let profile = profile.to_string();
            cx.spawn(async move |this, cx| {
                let res = cx
                    .background_spawn(async move {
                        let r = client.request(Verb::Set, "/card", Some(card));
                        let id = r
                            .payload
                            .as_ref()
                            .and_then(|p| p.fields.get("id"))
                            .and_then(Value::as_str)
                            .map(str::to_owned);
                        let Some(id) = id.filter(|_| r.code().is_success()) else {
                            return Err(r.code().as_str().to_string());
                        };
                        let a = client.request(
                            Verb::Set,
                            "/assignment",
                            Some(json!({"profileId": profile, "slotId": slot, "cardId": id})),
                        );
                        if a.code().is_success() { Ok((slot, id)) } else { Err(a.code().as_str().to_string()) }
                    })
                    .await;
                let _ = this.update(cx, |this, cx| match res {
                    Ok((slot, id)) => {
                        this.cards_by_slot.insert((key.0.clone(), slot), id);
                    }
                    Err(code) => {
                        this.push_toast(t_args("OGH_AGENT_WRITE_FAILED", &[("CODE", &code)]), NoticeKind::Warning, cx)
                    }
                });
            })
            .detach();
        }
    }

    /// Drops per-device UI memory whose device vanished and clears a route
    /// to a device that is gone.
    fn sync_device_ui(&mut self) {
        if let crate::app::Route::Device(id) = &self.route {
            if self.store.device(id).is_none() {
                self.route = crate::app::Route::Home;
            }
        }
    }
}

#[cfg(test)]
mod tests {

    /// F-HOM-12: the choice goes to `persistent_data` as G HUB's
    /// `{preferredImage: {imageKey, thumbKey}, deviceSplashShown}` and is
    /// read back from it.
    #[test]
    fn preferred_image_round_trip() {
        use super::{PreferredImage, preferred_image_of, preferred_image_payload};
        use serde_json::json;
        let p = PreferredImage { image_key: "device_image_white".into(), thumb_key: "thumb_white".into() };
        let body = preferred_image_payload(&p);
        assert_eq!(body["preferredImage"]["imageKey"], "device_image_white");
        assert_eq!(body["deviceSplashShown"]["value"], true);
        assert_eq!(preferred_image_of(&body), Some(p));
        assert_eq!(preferred_image_of(&json!({})), None);
        assert_eq!(preferred_image_of(&json!({"preferredImage": {"value": "white"}})), None);
    }

    /// F-LGT-05: the user's palette goes to the agent as G HUB's
    /// `{colors: [{hex}]}` and comes back as the same colours.
    #[test]
    fn battery_state() {
        use serde_json::json;
        assert_eq!(super::battery_of(&json!({"deviceId": "d", "percentage": 64})), (Some(64), false));
        assert_eq!(super::battery_of(&json!({"percentage": 15, "charging": true})), (Some(15), true));
        assert_eq!(super::battery_of(&json!({"batteryStateOfChargeSupport": "STATE_OF_CHARGE_NOT_SUPPORTED"})), (None, false));
    }

    /// F-DPI-11: `{reportRate}` goes to the agent; the answer's rate list
    /// drops rates above 1 kHz behind a limited receiver (warning shown).
    #[test]
    fn wireless_rate_answer_and_payload() {
        use super::{wireless_rate_of, wireless_rate_payload};
        use crate::mock::WirelessRate;
        use serde_json::json;
        assert_eq!(wireless_rate_payload(2000), json!({"reportRate": 2000}));
        let w = wireless_rate_of(&json!({"reportRate": 500, "rateList": [2000, 1000, 500, 250, 125]})).unwrap();
        assert_eq!(w, WirelessRate { rate: 500, rates: vec![125, 250, 500, 1000, 2000], receiver_limited: false });
        assert_eq!(w.offered(), vec![125, 250, 500, 1000, 2000]);
        assert!(!w.warns());
        let limited = wireless_rate_of(&json!({"reportRate": 1000, "rateList": [2000, 1000, 125], "receiverLimited": true})).unwrap();
        assert_eq!(limited.offered(), vec![125, 1000], "rates above 1 kHz hidden");
        assert!(limited.warns());
        let slow = wireless_rate_of(&json!({"rateList": [1000, 125], "receiverLimited": true})).unwrap();
        assert_eq!(slow.rate, 1000);
        assert!(!slow.warns(), "nothing above 1 kHz to lose");
        assert_eq!(wireless_rate_of(&json!({"reportRate": 1000})), None);
    }

    /// F-DPI-13: the switch goes to the agent as G HUB's `{value}` and is
    /// read back from `mouse.AngleSnapping` (`false` omitted).
    #[test]
    fn angle_snapping_round_trip() {
        use super::{angle_snapping_of, angle_snapping_payload};
        use serde_json::json;
        assert_eq!(angle_snapping_payload(true), json!({"value": true}));
        assert_eq!(angle_snapping_payload(false), json!({"value": false}));
        assert!(angle_snapping_of(&angle_snapping_payload(true)));
        assert!(!angle_snapping_of(&json!({"@type": "type.googleapis.com/logi.protocol.mouse.AngleSnapping"})));
    }

    #[test]
    fn custom_palette_round_trip() {
        use super::{palette_of, palette_payload};
        use crate::lighting::Hsl;
        use serde_json::json;
        let colors = [Hsl { h: 172.0, s: 0.85, l: 0.55 }, Hsl { h: 0.0, s: 1.0, l: 0.5 }];
        let v = palette_payload(&colors);
        assert_eq!(v["colors"][1]["hex"], "#ff0000");
        let back = palette_of(&v);
        assert_eq!(back.len(), 2);
        for (a, b) in colors.iter().zip(&back) {
            assert!((a.h - b.h).abs() < 1.0 && (a.s - b.s).abs() < 0.01 && (a.l - b.l).abs() < 0.01);
        }
        let many = json!({"colors": vec![json!({"hex": "#123456"}); 20]});
        assert_eq!(palette_of(&many).len(), crate::lighting::CUSTOM_MAX);
        assert!(palette_of(&json!({"colors": [{"rgba": {}}]})).is_empty());
    }
    use super::{hex_of, hsl_of_hex, lighting_effects, map_device, zones_from_card};

    /// F-CAM-02: a camera's presets are the cards made for its model, by
    /// group, built-in ones first; the current one is its instance slot's.
    /// F-PRO-12: a switch made by the agent is announced in G HUB's words;
    /// the profile already shown (switch asked by the UI) is not.
    #[test]
    fn profile_switches_are_announced() {
        crate::i18n::set_language("en-US");
        let store = crate::mock::MockStore::new("en-US".into());
        let apps = vec![ogh_model::Application {
            application_id: "cs2".into(),
            name: "Counter-Strike 2".into(),
            ..Default::default()
        }];
        let profiles = vec![ogh_model::Profile {
            id: "p-cs2".into(),
            application_id: "cs2".into(),
            name: "PROFILE_NAME_DEFAULT".into(),
            ..Default::default()
        }];
        assert_eq!(
            super::activation_notice(&store, "p-cs2", &profiles, &apps).as_deref(),
            Some("Counter-Strike 2 Default is now active.")
        );
        assert_eq!(super::activation_notice(&store, &store.active_profile, &profiles, &apps), None);
        assert_eq!(super::activation_notice(&store, "", &profiles, &apps), None);
        assert_eq!(super::activation_notice(&store, "unknown", &profiles, &apps), None);
    }

    /// F-PRO-12: the switch is told in a dialog only on a device page, with
    /// notifications on, nothing covering the window and no other dialog.
    #[test]
    fn profile_switch_dialog_only_on_a_free_device_page() {
        use crate::app::BannerCover;
        let free = BannerCover::default();
        assert!(super::switch_dialog_wanted(true, true, free, false));
        assert!(!super::switch_dialog_wanted(false, true, free, false));
        assert!(!super::switch_dialog_wanted(true, false, free, false));
        assert!(!super::switch_dialog_wanted(true, true, free, true));
        assert!(!super::switch_dialog_wanted(true, true, BannerCover { splash: true, onboarding: false }, false));
        assert!(!super::switch_dialog_wanted(true, true, BannerCover { splash: false, onboarding: true }, false));
        for key in ["APPLICATION_OVERLAY_APPLICATION_PROFILE_SWITCHING_LABEL", "OGH_PROFILE_SWITCH_EDITS_ACTIVE", "BUTTON_OK"] {
            assert!(crate::i18n::has(key), "{key}");
        }
    }

    /// F-HOM-10: known entries read as model names and first-seen days.
    #[test]
    fn known_entries() {
        let k = super::KnownEntry {
            model_id: "streamcam_ext1".into(),
            timestamp: "1795160569809".into(),
            ..Default::default()
        };
        assert_eq!(k.base_model(), "streamcam");
        assert_eq!(k.fallback_name(), "STREAMCAM");
        assert_eq!(k.first_seen().as_deref(), Some("2026-11-20"));
        assert_eq!(super::civil_from_days(0), (1970, 1, 1));
        assert_eq!(super::civil_from_days(11_016), (2000, 2, 29));
        let bad = super::KnownEntry { timestamp: "x".into(), ..Default::default() };
        assert_eq!(bad.first_seen(), None);
    }

    /// Exposure moves through G HUB's shutter steps; gain reads as ISO.
    #[test]
    fn exposure_slider() {
        let c = |value| super::WebcamControl { name: "exposure".into(), min: 5, max: 2047, value, ..Default::default() };
        assert_eq!(c(5).frac(), 0.0);
        assert_eq!(c(2047).frac(), 1.0);
        for (v, _) in super::EXPOSURE_STEPS {
            assert_eq!(c(v).value_at(c(v).frac()), v, "round trip {v}");
        }
        assert_eq!(c(312).display(), "1/30 s");
        assert_eq!(c(300).display(), "1/30 s", "nearest step");
        assert_eq!(c(5).value_at(0.52), 156, "10 steps");
        let g = super::WebcamControl { name: "gain".into(), min: 0, max: 255, value: 48, ..Default::default() };
        assert_eq!(g.display(), "ISO 400");
        let b = super::WebcamControl { name: "brightness".into(), min: 0, max: 200, value: 50, ..Default::default() };
        assert_eq!(b.display(), "25%");
        assert_eq!(b.value_at(0.5), 100);
        assert!(!b.is_switch());
        let p = super::WebcamControl { name: "exposurePriority".into(), min: 0, max: 1, value: 1, ..Default::default() };
        assert!(p.is_switch());
        assert_eq!((p.value_at(0.0), p.value_at(1.0)), (0, 1));
    }

    #[test]
    fn camera_presets_are_grouped_by_setting() {
        let card = |id: &str, attr: &str, name: &str, ro: bool, sig: &str| -> super::AgentCard {
            serde_json::from_value(serde_json::json!({"id": id, "attribute": attr, "name": name,
                "readOnly": ro, "deviceSignature": sig})).unwrap()
        };
        let cards = vec![
            card("m", "IMAGE_SETTINGS", "WEBCAM_IMAGE_MANUAL_ADJUSTMENT", false, "CAMERA.streamcam"),
            card("bw", "IMAGE_SETTINGS", "WEBCAM_PRESET_BLACK_AND_WHITE", true, "CAMERA.streamcam"),
            card("z", "CROP_SETTINGS", "WEBCAM_PRESET_ZOOM_2_X", true, "CAMERA.streamcam"),
            card("other", "IMAGE_SETTINGS", "x", true, "CAMERA.c920"),
        ];
        let sig = "CAMERA.streamcam.1.ABCD0001";
        let pf: ogh_model::PersistentFeatures = serde_json::from_value(serde_json::json!({
            "assignments": [{"slotId": format!("{sig}:IMAGE_SETTINGS"), "cardId": "m"}]})).unwrap();
        let groups = super::camera_presets(sig, &cards, &pf);
        assert_eq!(groups.len(), 2, "image and crop (no exposure/focus cards)");
        assert_eq!(groups[0].title, "WEBCAM_IMAGE");
        assert_eq!(groups[0].current.as_deref(), Some("m"));
        let ids: Vec<&str> = groups[0].options.iter().map(|o| o.0.as_str()).collect();
        assert_eq!(ids, ["bw", "m"], "built-in first, other models excluded");
        assert!(groups[0].custom.is_empty(), "built-in and manual cards cannot be deleted");
        assert_eq!(groups[0].fallback.as_deref(), Some("bw"));
        assert_eq!(groups[1].slot, format!("{sig}:CROP_SETTINGS"));
        assert_eq!(groups[1].current, None);
        assert_eq!(super::camera_preset_label("WEBCAM_IMAGE_MANUAL_ADJUSTMENT").as_ref(), "Manual");
        let two = vec![
            card("a", "FOCUS_SETTINGS", "WEBCAM_FOCUS_MANUAL_ADJUSTMENT", false, "CAMERA.streamcam"),
            card("b", "FOCUS_SETTINGS", "WEBCAM_FOCUS_MANUAL_ADJUSTMENT", false, "CAMERA.streamcam"),
        ];
        let labels: Vec<String> = super::camera_presets(sig, &two, &pf)[0].options.iter().map(|o| o.1.to_string()).collect();
        assert_eq!(labels, ["Manual", "Manual 2"]);
        assert_eq!(super::camera_preset_label("DEFAULT_CARD_NAME_WEBCAM_FOCUS_SETTINGS").as_ref(), "Default");
    }

    /// F-LGT-04: the colour written to the device is the one picked — hex →
    /// hue/saturation/lightness → hex is exact for the user's colour, the
    /// extremes and every palette colour.
    #[test]
    fn picked_colours_round_trip_to_the_device() {
        for hex in ["#00d0ff", "#000000", "#ffffff", "#ff0000", "#00ff00", "#0000ff", "#2d7d99"] {
            let hsl = hsl_of_hex(hex).expect(hex);
            assert_eq!(hex_of(hsl), hex);
        }
        for kind in crate::lighting::PaletteKind::ALL {
            for &c in kind.colors() {
                let hex = hex_of(c);
                let back = hsl_of_hex(&hex).unwrap();
                assert_eq!(hex_of(back), hex, "{kind:?} {c:?}");
            }
        }
        assert!(hsl_of_hex("#00d0f").is_none() && hsl_of_hex("teal").is_none());
    }
    use crate::mock::{Effect, MockStore, ZoneLighting, ZoneType};

    fn g502() -> ogh_model::DeviceInfo {
        serde_json::from_value(serde_json::json!({
            "id": "dev00000007", "pid": 49291, "deviceType": "MOUSE", "deviceModel": "g502_hero",
            "displayName": "G502 HERO", "displayConnectionType": "USB", "slotPrefix": "g502hero",
            "firmwareName": "U127", "onboardMode": false,
            "activeInterfaces": [{"firmwareVersion": "27.3.16", "path": "sim:g502-hero"}],
            "slots": {
                "g502hero_g1_m1": {"id": "g502hero_g1_m1", "attribute": "MACRO_PLAYBACK", "defaultCard": "x"},
                "g502hero_g4_m1": {"id": "g502hero_g4_m1", "attribute": "MACRO_PLAYBACK", "defaultCard": "x"}
            },
            "capabilities": {
                "mstateSupport": {"count": 1},
                "onboardProfiles": {"supportsOnboardMode": true},
                "lightingSupport": {"zones": [{"zoneType": "ZONE_PRIMARY"}, {"zoneType": "ZONE_BRANDING"}]}
            }
        }))
        .expect("device json")
    }

    #[test]
    fn maps_agent_device_with_template_geometry() {
        let templates = MockStore::new("en-US".into()).devices;
        let mouse: ogh_model::MouseInfo = serde_json::from_value(serde_json::json!({
            "dpiInfo": {"defaultDpi": 1000, "range": {"min": 100, "max": 25600, "steps": 50, "maxLevels": 0}},
            "reportRates": {"rates": [1000, 500, 250, 125]}
        }))
        .expect("mouse json");
        let d = map_device(&g502(), Some(&mouse), &templates);
        assert_eq!(d.id, "dev00000007");
        assert_eq!(d.model_id, "g502_hero");
        assert_eq!(d.firmware, "27.3.16");
        assert!(d.simulated);
        let slots: Vec<_> = d.hotspots.iter().map(|h| h.slot).collect();
        assert_eq!(slots, vec!["g1", "g4"], "only buttons the agent exposes");
        let caps = d.capabilities.dpi.expect("dpi");
        assert_eq!((caps.min, caps.max, caps.step, caps.max_levels), (100, 25600, 50, 5));
        assert_eq!(caps.report_rates, vec![125, 250, 500, 1000]);
        assert_eq!(d.capabilities.lighting_zones.len(), 2);
        assert_eq!(d.capabilities.onboard_profiles, Some(5));
    }

    /// The payloads this UI writes are accepted by the real agent.
    #[test]
    fn agent_accepts_ui_writes() {
        use crate::agent_link::AgentClient;
        use ogh_protocol::Verb;
        use serde_json::json;
        let client = AgentClient::demo().expect("agent");
        let snap = super::fetch(&client).expect("snapshot");
        let dev = snap.devices.iter().find(|d| d.device_type == "MOUSE").expect("simulated G502");
        let profile = snap.active.clone();
        let ok = |r: ogh_protocol::Response| {
            assert!(r.code().is_success(), "{:?}", r.result);
            r
        };
        let card = ok(client.request(
            Verb::Set,
            "/card",
            Some(json!({
                "name": "OGH_MOUSE_SETTINGS", "attribute": "MOUSE_SETTINGS", "profileId": profile,
                "mouseSettings": {"reportRate": {"value": 500},
                    "dpiTable": {"levels": [400, 800, 1600], "defaultDpi": 800, "shiftDpi": 400, "activeDpi": 800}}
            })),
        ));
        let card_id = card.payload.as_ref().and_then(|p| p.fields.get("id")).and_then(|v| v.as_str()).expect("id").to_string();
        let slot = ogh_model::SlotId::mouse_settings(&dev.slot_prefix).to_string();
        ok(client.request(Verb::Set, "/assignment", Some(json!({"profileId": profile, "slotId": slot, "cardId": card_id}))));
        let zones = vec![ZoneLighting { zone: ZoneType::Primary, effect: Effect::Cycle, hue: 0.0, sat: 0.8, lum: 0.5, period_ms: 5000, brightness: 80, bg: crate::lighting::BLACK, overlap: 100, custom: crate::mock::CustomEffect::default(), advanced: Default::default(), keyframes: Default::default() }];
        let mut light = json!({"name": "OGH_LIGHTING", "attribute": "FIRMWARE_LIGHTING_SETTINGS", "profileId": profile});
        light["firmwareLightingSettings"] = lighting_effects(&zones);
        ok(client.request(Verb::Set, "/card", Some(light)));
        ok(client.request(Verb::Set, "/assignment", Some(json!({"profileId": profile, "slotId": format!("{}_g4_m1", dev.slot_prefix), "cardId": crate::mock::builtin_card_id(3, 1)}))));
        ok(client.request(Verb::Set, "/application", Some(json!({
            "applicationId": "00000000-0000-4000-8000-0000000000aa", "databaseId": "00000000-0000-4000-8000-0000000000aa",
            "name": "Tool", "isCustom": true, "isInstalled": true, "applicationPath": "C:\\tool.exe", "userPaths": ["C:\\tool.exe"]
        }))));
        ok(client.request(Verb::Set, "/profile", Some(json!({
            "id": "00000000-0000-4000-8000-0000000000ab", "name": "Raid", "applicationId": "00000000-0000-4000-8000-0000000000aa",
            "activeForApplication": false, "assignments": []
        }))));
        ok(client.request(Verb::Set, "/profile/active", Some(json!({"id": "00000000-0000-4000-8000-0000000000ab"}))));
        let snap = super::fetch(&client).expect("snapshot");
        assert_eq!(snap.active, "00000000-0000-4000-8000-0000000000ab");
        assert!(snap.applications.iter().any(|a| a.name == "Tool"));
        assert!(snap.cards.iter().any(|c| c.id == card_id));
    }

    #[test]
    fn lighting_round_trip() {
        let zones = vec![
            ZoneLighting { zone: ZoneType::Primary, effect: Effect::Fixed, hue: 172.0, sat: 0.85, lum: 0.55, period_ms: 6000, brightness: 100, bg: crate::lighting::BLACK, overlap: 100, custom: crate::mock::CustomEffect::default(), advanced: Default::default(), keyframes: Default::default() },
            ZoneLighting { zone: ZoneType::Branding, effect: Effect::Breathing, hue: 20.0, sat: 0.9, lum: 0.5, period_ms: 4000, brightness: 60, bg: crate::lighting::BLACK, overlap: 100, custom: crate::mock::CustomEffect::default(), advanced: Default::default(), keyframes: Default::default() },
        ];
        let card = ogh_model::Card {
            firmware_lighting_settings: serde_json::from_value(lighting_effects(&zones)).ok(),
            ..Default::default()
        };
        let mut base = zones.clone();
        for z in &mut base {
            z.effect = Effect::Off;
        }
        let back = zones_from_card(&card, &base);
        assert_eq!(back[0].effect, Effect::Fixed);
        assert!((back[0].hue - 172.0).abs() <= 1.0);
        assert_eq!(back[1].effect, Effect::Breathing);
        assert_eq!((back[1].period_ms, back[1].brightness), (4000, 60));
        let white = hsl_of_hex("#ffffff").expect("hex");
        assert!(white.l > 0.99);
    }
}

#[cfg(test)]
mod profile_tests {
    use super::profile_body;
    use crate::mock::{Assignment, Profile};
    use serde_json::json;

    /// A duplicate sent to the agent carries the source's assignments, so
    /// the copy plays the same cards (DPI, lighting, buttons).
    #[test]
    fn duplicate_body_carries_the_assignments() {
        let source = Profile {
            id: "src".into(),
            name: "Bureau copy".into(),
            application_id: "app".into(),
            active_for_application: true,
            assignments: vec![Assignment {
                slot_id: "g502hero_mouse_settings".into(),
                card_id: "card-1".into(),
            }],
        };
        let body = profile_body(&source);
        assert_eq!(body["id"], "src");
        assert_eq!(body["applicationId"], "app");
        assert_eq!(
            body["assignments"],
            json!([{"slotId": "g502hero_mouse_settings", "cardId": "card-1"}])
        );
    }
}

#[cfg(test)]
mod saved_effect_tests {
    use super::{lighting_effects, new_effect_name, saved_effect_payload, saved_effects_of, user_card_tab, zones_from_effects};
    use crate::mock::{Effect, SavedEffect, ZoneLighting, ZoneType};
    use serde_json::{json, Value};

    fn zone(zone: ZoneType, effect: Effect) -> ZoneLighting {
        ZoneLighting { zone, effect, hue: 0.0, sat: 0.8, lum: 0.5, period_ms: 5000, brightness: 70, bg: crate::lighting::BLACK, overlap: 100, custom: crate::mock::CustomEffect::default(), advanced: Default::default(), keyframes: Default::default() }
    }

    /// F-LGT-08: a keyframe zone goes out as G HUB's `keyframeInfo` (the
    /// zone's slot), is read by the agent's engine as the same animation
    /// and comes back.
    #[test]
    fn keyframe_round_trip() {
        use ogh_model::lighting_fx::SoftEffect;
        use ogh_model::lighting_keyframe::{Curve, Direction, Frame, Keyframes};
        let mut z = zone(ZoneType::Branding, Effect::Keyframe);
        let mut k = Keyframes::new([255, 0, 0], [0, 0, 255]);
        k.insert(2, Frame { color: [0, 255, 0], length: 9, curve: Curve::OutInBack });
        k.speed_ms = 120;
        k.direction = Direction::Bounce;
        z.keyframes = k;
        let out = lighting_effects(std::slice::from_ref(&z));
        let e = &out["effects"][0];
        assert_eq!((e["id"].as_str(), e["zoneType"].as_str()), (Some("KEYFRAME"), Some("ZONE_BRANDING")));
        assert_eq!(e.pointer("/keyframeInfo/keyframeMap/2/lightingSlots/infoMap/ZONE_BRANDING/zoneColor/hex"), Some(&json!("#00FF00")));
        let parsed: ogh_model::LightingEffect = serde_json::from_value(e.clone()).unwrap();
        assert_eq!(SoftEffect::of(&parsed), Some(SoftEffect::Keyframe(k)), "the agent plays the same frames");
        let effects = out["effects"].as_array().unwrap().clone();
        let back = zones_from_effects(&effects, &[zone(ZoneType::Branding, Effect::Fixed)]);
        assert_eq!((back[0].effect, back[0].keyframes), (Effect::Keyframe, k));
        assert!(!Effect::Keyframe.is_animated() && !Effect::Keyframe.has_color() && Effect::ALL.contains(&Effect::Keyframe));
    }

    /// F-LGT-21: the "don't show it again" of the Windows Dynamic Lighting
    /// dialog, kept in the device's `persistent_data`.
    #[test]
    fn wdl_dialog_choice_round_trip() {
        assert!(super::wdl_dialog_hidden_in(&super::wdl_dialog_payload(false)));
        assert!(!super::wdl_dialog_hidden_in(&super::wdl_dialog_payload(true)));
        assert!(!super::wdl_dialog_hidden_in(&json!({})), "shown by default");
    }

    /// F-LGT-06: COLORWAVE goes out as G HUB's `colorwaveParams` and comes
    /// back.
    #[test]
    fn colorwave_round_trip() {
        let zones = vec![zone(ZoneType::Primary, Effect::Colorwave)];
        let v = lighting_effects(&zones);
        assert_eq!(v["effects"][0]["id"], "COLORWAVE");
        assert_eq!(v["effects"][0]["colorwaveParams"]["periodInMs"], 5000);
        let mut base = zones.clone();
        base[0].effect = Effect::Off;
        base[0].period_ms = 1000;
        let effects = v["effects"].as_array().unwrap().clone();
        let back = zones_from_effects(&effects, &base);
        assert_eq!((back[0].effect, back[0].period_ms, back[0].brightness), (Effect::Colorwave, 5000, 70));
        assert!(Effect::Colorwave.is_animated() && !Effect::Fixed.is_animated());
    }

    /// F-LGT-06: RIPPLE, KITT and DECOMPOSITION go out with G HUB's
    /// `rippleParams`, `kittParams` (`bgColor`, `overlap`) and
    /// `decompositionParams` (intensity 0–1), read the same way by the
    /// agent's engine, and come back.
    #[test]
    fn software_effects_round_trip() {
        use ogh_model::lighting_fx::SoftEffect;
        let mut kitt = zone(ZoneType::Primary, Effect::Kitt);
        kitt.bg = crate::lighting::Hsl { h: 240.0, s: 1.0, l: 0.5 };
        kitt.overlap = 40;
        let mut ripple = zone(ZoneType::Branding, Effect::Ripple);
        ripple.period_ms = 20;
        let zones = vec![kitt.clone(), ripple.clone()];
        let v = lighting_effects(&zones);
        assert_eq!(v["effects"][0]["kittParams"]["bgColor"]["hex"], "#0000ff");
        assert_eq!(v["effects"][0]["kittParams"]["intensity"], 0.7);
        assert_eq!(v["effects"][1]["rippleParams"]["periodInMs"], 20);
        let parsed: ogh_model::LightingEffect = serde_json::from_value(v["effects"][0].clone()).unwrap();
        assert!(matches!(
            SoftEffect::of(&parsed),
            Some(SoftEffect::Kitt { bg_color: [0, 0, 255], overlap: 40, intensity: 70, period_ms: 5000, .. })
        ));
        let mut base = zones.clone();
        for z in &mut base {
            z.effect = Effect::Off;
            z.bg = crate::lighting::BLACK;
            z.overlap = 100;
        }
        let effects = v["effects"].as_array().unwrap().clone();
        let back = zones_from_effects(&effects, &base);
        assert_eq!((back[0].effect, back[0].overlap, back[0].brightness, back[0].bg.h), (Effect::Kitt, 40, 70, 240.0));
        assert_eq!((back[1].effect, back[1].period_ms), (Effect::Ripple, 20));
        let d = lighting_effects(&[zone(ZoneType::Primary, Effect::Decomposition)]);
        assert_eq!(d["effects"][0]["decompositionParams"], json!({"periodInMs": 5000, "intensity": 0.7}));
    }

    /// F-LGT-09/10/11: the advanced effects go out with G HUB's metadata
    /// blocks, read the same way by the agent's engine, and come back.
    #[test]
    fn advanced_effects_round_trip() {
        use crate::mock::AudioMode;
        use ogh_model::lighting_adv::Region;
        use ogh_model::lighting_fx::SoftEffect;
        let blue = crate::lighting::Hsl { h: 240.0, s: 1.0, l: 0.5 };
        let mut stars = zone(ZoneType::Primary, Effect::Starlight);
        stars.bg = blue;
        stars.period_ms = 700;
        stars.advanced.star_count = 30;
        let mut screen = zone(ZoneType::Branding, Effect::ScreenSampler);
        screen.advanced.region = Region::from_rect(0.5, 0.0, 0.5, 0.5);
        screen.advanced.color_boost = 1.5;
        screen.advanced.sample_rate_hz = 12;
        let v = lighting_effects(&[stars.clone(), screen.clone()]);
        assert_eq!(v["effects"][0]["starlightMetadata"]["skyColor"]["hex"], "#0000FF");
        assert_eq!((v["effects"][0]["starlightMetadata"]["starCount"].clone(), v["effects"][0]["starlightMetadata"]["speed"].clone()), (json!(30), json!(700)));
        assert_eq!(v["effects"][1]["screenSamplerRegion"]["left"], 0.5);
        assert_eq!(v["effects"][1]["screenSamplerMetadata"]["frequency"], 12);
        let parsed: ogh_model::LightingEffect = serde_json::from_value(v["effects"][1].clone()).unwrap();
        assert!(matches!(SoftEffect::of(&parsed), Some(SoftEffect::ScreenSampler(s)) if s.rate_hz == 12 && s.color_boost == 1.5));

        let mut audio = zone(ZoneType::Primary, Effect::AudioVisualizer);
        audio.advanced.audio_mode = AudioMode::Reactive;
        audio.advanced.bass_only = true;
        audio.bg = blue;
        let echo = zone(ZoneType::Branding, Effect::EchoPress);
        let v2 = lighting_effects(&[audio.clone(), echo.clone()]);
        let meta = &v2["effects"][0]["audioVisualizerMetadata"];
        assert_eq!(meta["frequencyDefaultRange"], json!({"start": "LOW_16HZ", "end": "LOW_310HZ"}));
        assert_eq!(meta["colorModeReactive"]["colorLow"]["hex"], "#0000FF");
        assert_eq!(v2["effects"][1]["echoPressMetadata"]["speed"], 5000);

        let base = vec![zone(ZoneType::Primary, Effect::Off), zone(ZoneType::Branding, Effect::Off)];
        let back = zones_from_effects(v["effects"].as_array().unwrap(), &base);
        assert_eq!((back[0].effect, back[0].period_ms, back[0].advanced.star_count, back[0].bg.h), (Effect::Starlight, 700, 30, 240.0));
        assert_eq!((back[1].effect, back[1].advanced.sample_rate_hz), (Effect::ScreenSampler, 12));
        assert!((back[1].advanced.region.left - 0.5).abs() < 1e-4 && (back[1].advanced.color_boost - 1.5).abs() < 1e-4);
        let back = zones_from_effects(v2["effects"].as_array().unwrap(), &base);
        assert_eq!((back[0].effect, back[0].advanced.audio_mode, back[0].advanced.bass_only), (Effect::AudioVisualizer, AudioMode::Reactive, true));
        assert_eq!((back[1].effect, back[1].period_ms), (Effect::EchoPress, 5000));
        assert!(!Effect::ScreenSampler.is_animated() && Effect::Starlight.is_animated() && !Effect::EchoPress.has_brightness());
    }

    /// F-LGT-22: G HUB's `{prefab, info}` body; only the user's prefabs are
    /// listed, with their zones; new names do not clash.
    /// F-PRO-21: a game command card (as G HUB stores the catalogue's
    /// commands: read-only, `category` set) goes to the COMMANDS tab;
    /// launch cards to ACTIONS; other user cards to MACROS.
    #[test]
    fn command_cards_go_to_the_commands_tab() {
        use crate::mock::CardCategory;
        let card = |v: Value| -> ogh_model::Card { serde_json::from_value(v).unwrap() };
        let command = card(json!({"id": "197e22d4-097e-4294-a27c-c244218398bf", "name": "Toggle Inventory Display",
            "attribute": "MACRO_PLAYBACK", "category": "Interface", "readOnly": true,
            "applicationId": "ca572e6a-c76d-4e34-bd64-3665c0d0b0c1",
            "macro": {"type": "KEYSTROKE", "actionName": "I", "keystroke": {"code": 12}}}));
        assert_eq!(user_card_tab(&command), CardCategory::Commands);
        let launch = card(json!({"id": "l", "attribute": "MACRO_PLAYBACK",
            "macro": {"type": "LAUNCH_APPLICATION", "app": {"executablePath": "/bin/true"}}}));
        assert_eq!(user_card_tab(&launch), CardCategory::Actions);
        let mac = card(json!({"id": "m", "attribute": "MACRO_PLAYBACK", "macro": {"type": "SEQUENCE", "sequence": {}}}));
        assert_eq!(user_card_tab(&mac), CardCategory::Macros);
        // F-ASG-17: an applet action imported from G HUB (corpus card).
        let action = card(json!({"id": "e99e579a-e4ee-4e31-ba09-2e01b88e1742", "name": "APPLET_SLOBS_TOGGLE_STREAM",
            "attribute": "MACRO_PLAYBACK", "category": "",
            "macro": {"type": "ACTION", "action": {"actionId": "slobs_stream_toggle", "parameters": {},
                "erroneousParameters": {}, "integrationId": "7264dd41c5d6c6f6"}}}));
        assert_eq!(user_card_tab(&action), CardCategory::Actions);
        assert_eq!(crate::i18n::t("APPLET_SLOBS_TOGGLE_STREAM").as_ref(), "Toggle Streaming");
    }

    #[test]
    fn saved_effects() {
        let zones = vec![zone(ZoneType::Primary, Effect::Cycle), zone(ZoneType::Branding, Effect::Off)];
        let body = saved_effect_payload(None, "Mon effet", &zones);
        assert_eq!(body["prefab"]["name"], "Mon effet");
        assert!(body["prefab"].get("id").is_none(), "new effect: the agent picks the id");
        assert_eq!(body["info"]["effects"].as_array().unwrap().len(), 2);
        assert_eq!(saved_effect_payload(Some("x"), "n", &zones)["prefab"]["id"], "x");

        let prefabs = json!({"list": [
            {"id": "b", "name": "SOLID", "readOnly": true},
            {"id": "u", "name": "Mon effet", "readOnly": false}]});
        let info = body["info"].clone();
        let list = saved_effects_of(&prefabs, |id| (id == "u").then(|| json!({ "info": info.clone() })));
        assert_eq!(list.len(), 1);
        assert_eq!((list[0].id.as_str(), list[0].name.as_str(), list[0].effects.len()), ("u", "Mon effet", 2));
        let none: Vec<Value> = Vec::new();
        assert_eq!(zones_from_effects(&none, &zones), zones, "nothing saved: unchanged");

        assert_eq!(new_effect_name("Mon effet", &[]), "Mon effet");
        let taken = |n: &str| SavedEffect { id: n.into(), name: n.into(), effects: Vec::new() };
        assert_eq!(new_effect_name("Mon effet", &[taken("Mon effet"), taken("Mon effet 2")]), "Mon effet 3");
    }

    /// F-CAM-13: "none" first, then G HUB's filters (any model) and the
    /// ones made for this model; `FILTER_NONE_*` counts as none.
    #[test]
    fn camera_filters_offer_none_and_ghub_filters() {
        use super::{AgentCard, camera_filters, filter_label};
        let card = |id: &str, name: &str, ro: bool, sig: &str| -> AgentCard {
            serde_json::from_value(serde_json::json!({"id": id, "attribute": "VIDEO_SETTINGS", "name": name,
                "readOnly": ro, "deviceSignature": sig})).unwrap()
        };
        let cards = vec![
            card("z", "ZOMBIE", true, ""),
            card("c", "CUSTOM", false, "CAMERA.streamcam"),
            card("bw", "BLACK_AND_WHITE", true, ""),
            card("n", "FILTER_NONE_streamcam_ext1", true, ""),
            card("o", "CUSTOM", false, "CAMERA.c920"),
        ];
        let sig = "CAMERA.streamcam.1.ABCD0001";
        let mut pf = ogh_model::PersistentFeatures::default();
        let g = camera_filters(sig, &cards, &pf);
        assert_eq!(g.slot, format!("{sig}:VIDEO_SETTINGS"));
        let ids: Vec<&str> = g.options.iter().map(|o| o.0.as_str()).collect();
        assert_eq!(ids, ["", "bw", "z", "c"]);
        assert_eq!(g.current.as_deref(), Some(""));
        assert_eq!(g.options[1].1, filter_label("BLACK_AND_WHITE"));
        for (slot, card, want) in [("VIDEO_SETTINGS", "z", "z"), ("VIDEO_SETTINGS", "n", "")] {
            pf.assignments = vec![ogh_model::Assignment { slot_id: format!("{sig}:{slot}"), card_id: card.into() }];
            assert_eq!(camera_filters(sig, &cards, &pf).current.as_deref(), Some(want), "{card}");
        }
        for key in ["FILTER_NONE", "FILTER_BLACK_WHITE", "FILTER_CUSTOM", "WEBCAM_FILTER_TITLE"] {
            assert!(crate::i18n::has(key), "{key}");
        }
    }

    /// F-CAM-18: G HUB's centred values, and which controls show with
    /// which automatic modes.
    #[test]
    fn pro_camera_controls() {
        use super::WebcamControl;
        let c = |name: &str, value, auto_supported, auto| WebcamControl {
            name: name.into(),
            min: 0,
            max: 255,
            value,
            auto_supported,
            auto,
        };
        assert_eq!(c("tint", 60, false, false).display(), "+10");
        assert_eq!(c("tint", 50, false, false).display(), "0");
        assert_eq!(c("exposureCompensation", 100, false, false).display(), "-28");
        assert_eq!(c("temperatureCompensation", 75, false, false).display(), "+1000K");
        assert_eq!(c("temperatureCompensation", 0, false, false).display(), "-2000K");
        let auto = [c("exposure", 0, true, true), c("whiteBalance", 0, true, true)];
        let manual = [c("exposure", 0, true, false), c("whiteBalance", 0, true, false)];
        for (name, with_auto) in [("exposureCompensation", true), ("temperatureCompensation", true), ("tint", false)] {
            let x = c(name, 0, false, false);
            assert_eq!((x.shown(&auto), x.shown(&manual)), (with_auto, !with_auto), "{name}");
        }
        assert!(c("vibrance", 0, false, false).shown(&manual));
        for key in ["WEBCAM_TINT", "WEBCAM_VIBRANCE", "WEBCAM_EXPOSURE_COMPENSATION", "WEBCAM_LOW_LIGHT_COMPENSATION"] {
            assert!(crate::i18n::has(key), "{key}");
        }
    }

    /// F-CAM-16: a restarting webcam stays listed until it has gone and
    /// come back, or the wait times out.
    #[test]
    fn camera_reboots_end_when_back() {
        use super::{CAMERA_REBOOT_TIMEOUT, DeviceInfo, camera_reboots_update};
        use std::collections::HashMap;
        let t0 = std::time::Instant::now();
        let cam = |state: &str| DeviceInfo { id: "cam00000000".into(), state: state.into(), ..Default::default() };
        let mut r = HashMap::from([("cam00000000".to_string(), (t0, false))]);
        camera_reboots_update(&mut r, &[cam("ACTIVE")], t0);
        assert!(r.contains_key("cam00000000"), "not gone yet");
        camera_reboots_update(&mut r, &[], t0);
        assert_eq!(r.get("cam00000000").map(|e| e.1), Some(true), "gone");
        camera_reboots_update(&mut r, &[cam("ACTIVE")], t0);
        assert!(r.is_empty(), "back");
        let mut r = HashMap::from([("cam00000000".to_string(), (t0, false))]);
        camera_reboots_update(&mut r, &[cam("ACTIVE")], t0 + CAMERA_REBOOT_TIMEOUT);
        assert!(r.is_empty(), "timed out");
    }
}

#[cfg(test)]
mod onboard_lighting_tests {
    use super::{effect_too_large, lighting_effects, zones_from_effects};
    use crate::mock::{CustomEffect, Effect, ZoneLighting, ZoneType};
    use serde_json::json;

    /// F-LGT-19: a `CUSTOM` effect keeps its slot, frame rate and
    /// intensity (0–1) through the view model.
    #[test]
    fn custom_effect_round_trip() {
        let base = vec![ZoneLighting {
            zone: ZoneType::Primary,
            effect: Effect::Fixed,
            hue: 0.0,
            sat: 0.8,
            lum: 0.5,
            period_ms: 5000,
            brightness: 100,
            bg: crate::lighting::BLACK,
            overlap: 100,
            custom: CustomEffect::default(),
            advanced: Default::default(), keyframes: Default::default(),
        }];
        let read = json!({"id": "CUSTOM", "zoneType": "ZONE_PRIMARY",
            "customParams": {"slot": 2, "frameRate": 40, "intensity": 0.6}});
        let zones = zones_from_effects(std::slice::from_ref(&read), &base);
        assert_eq!(zones[0].effect, Effect::Custom);
        assert_eq!((zones[0].custom, zones[0].brightness), (CustomEffect { slot: 2, frame_rate: 40 }, 60));
        assert_eq!(lighting_effects(&zones)["effects"][0], read);
        assert!(!Effect::ALL.contains(&Effect::Custom), "never offered");
        // proto3: no frame rate is G HUB's default 32.
        let bare = zones_from_effects(&[json!({"id": "CUSTOM", "zoneType": "ZONE_PRIMARY"})], &base);
        assert_eq!((bare[0].custom.frame_rate, bare[0].brightness), (32, 100));
    }

    /// F-ONB-11: G HUB's failed download event names the effect.
    #[test]
    fn effect_too_large_event() {
        let event = json!({"deviceId": "dev00000000", "effectUid": "card-1", "state": "FAILED", "error": "NOT_ENOUGH_MEMORY"});
        assert_eq!(effect_too_large(&event), Some("card-1"));
        assert_eq!(effect_too_large(&json!({"state": "FAILED", "error": "DEVICE_TIMEOUT", "effectUid": "x"})), None);
        assert_eq!(effect_too_large(&json!({})), None);
    }
}
