//! Routes read by the G HUB renderer that Open G HUB answers for
//! compatibility (conformance corpus `tests/corpus/ghub-2025.3`).
//!
//! Most of them describe features Open G HUB does not have (accounts,
//! cloud updates, receivers, Lua scripts, LampArray…) and answer the neutral
//! value G HUB itself answers on a machine without them: an empty message
//! of the observed type. Simple settings are stored as JSON documents and
//! echoed back (`SET` merges the members it receives). Shapes and error
//! wordings come from the corpus; where only the `GET` side was observed,
//! the `SET` behaviour is a HYPOTHESIS.

use ogh_hid::features::ids;
use ogh_protocol::{AnyPayload, Broadcast, PathParams, Request, TypeUrl, Verb};
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::agent::Inner;
use crate::api::{device_id, pack, payload, require_feature};
use crate::devices::catalog;
use crate::error::{ApiError, ApiResult};

/// `(template, verbs)`, same letters as the main route table.
pub(crate) const ROUTES: &[(&str, &str)] = &[
    ("/devices/%(id)s/persistent_data", "GSU"),
    ("/devices/%(id)s/blockers", "G"),
    ("/devices/%(id)s/driver_info", "G"),
    ("/devices/driver_info", "U"),
    ("/devices/resources", "G"),
    ("/devices/model/info", "G"),
    ("/devices/pairable", "G"),
    ("/devices/subdevices/list", "GP"),
    ("/lighting/%(id)s/mode", "GU"),
    // F-LGT-25 / F-LGT-09, see `crate::lighting_live`.
    ("/lighting/%(id)s/mode/wake", "S"),
    ("/lighting/%(id)s/master_switch_on", "U"),
    ("/lighting/%(id)s/keep_alive", "S"),
    ("/lighting/screen_sampler/refresh_preview", "S"),
    ("/lighting/%(id)s/brightness", "GSU"),
    ("/lighting/%(id)s/power_saving", "GS"),
    ("/lighting/%(id)s/firmware/startup", "GS"),
    ("/lighting/%(id)s/firmware/shutdown", "GS"),
    ("/lighting/%(id)s/firmware/pc_shutdown", "GS"),
    // F-LGT-18, see `crate::low_battery`.
    ("/lighting/%(id)s/low_battery", "GS"),
    ("/lighting/%(id)s/low_battery/dismiss", "S"),
    ("/lighting/%(id)s/firmware/battery/warning", "GS"),
    // F-BAT-08: a state of headsets / earbuds (mobile alerts).
    ("/devices/%(id)s/donotdisturb_state", "GS"),
    // F-LUA-05: `{language}` → `{localPath}` (renderer).
    ("/script/documentation", "G"),
    // F-UPD-04, see `crate::release_notes`.
    ("/resources/release_notes", "GS"),
    ("/lighting/effect/prefabs", "G"),
    ("/lighting/effect/info", "GP"),
    ("/lighting/effect/presets", "GP"),
    ("/lighting/effect/save", "SUP"),
    ("/lighting/effect/delete", "RUP"),
    ("/lighting/lamparray/state", "GUP"),
    ("/lighting/viewer/state", "GP"),
    // F-LGT-22: effects saved to the device's slots (device_effects.rs).
    // F-LGT-22 / F-ONB-11: `DeviceSave.Event`s are published on it (an
    // effect that does not fit the onboard memory, a refused save).
    ("/lighting/%(id)s/custom/effect/save", "SUP"),
    ("/lighting/%(id)s/custom/effects", "G"),
    ("/mouse/%(id)s/dpi_shift", "GU"),
    ("/mouse/%(id)s/dpi_always_on", "GS"),
    ("/mouse/%(id)s/angle_snapping", "GS"),
    ("/wireless/%(id)s/report_rate", "GS"),
    ("/mouse/%(id)s/dpi_corrections", "GU"),
    ("/mouse/%(id)s/dpi_correction", "SR"),
    // F-DPI-17: hybrid engine (0x2400) and mode status (0x8090).
    ("/mouse/%(id)s/hybrid_engine", "GS"),
    ("/mouse/%(id)s/mode_status", "GSU"),
    // F-DPI-15: sensor calibration (0x2202). Verbs of the renderer:
    // `SET start {…Dpi.Tuning.Parameters}`, `SET stop`, `SUBSCRIBE
    // progress|finished`; `factory` / `restore` only appear in G HUB's agent
    // (HYPOTHESIS: GET and SET).
    ("/mouse/%(id)s/dpi_tune/start", "S"),
    ("/mouse/%(id)s/dpi_tune/stop", "S"),
    ("/mouse/%(id)s/dpi_tune/progress", "U"),
    ("/mouse/%(id)s/dpi_tune/finished", "U"),
    ("/mouse/%(id)s/dpi_tune/factory", "GS"),
    ("/mouse/%(id)s/dpi_tune/restore", "GS"),
    // F-DPI-14: surface tuning (0x2240). Renderer: `GET surfaces`, `SET
    // start {name}`, `SET save|active {uid}`, `REMOVE surface {uid}`,
    // `SUBSCRIBE event`; `abort` only in G HUB's agent (HYPOTHESIS: SET).
    ("/surface_tuning/%(id)s/surfaces", "G"),
    ("/surface_tuning/%(id)s/surface", "GR"),
    ("/surface_tuning/%(id)s/start", "S"),
    ("/surface_tuning/%(id)s/abort", "S"),
    ("/surface_tuning/%(id)s/save", "S"),
    ("/surface_tuning/%(id)s/active", "S"),
    ("/surface_tuning/%(id)s/event", "U"),
    ("/battery/%(id)s/state", "G"),
    // F-BAT-02, see `crate::battery::SleepTimer`.
    ("/battery/%(id)s/sleep_timer", "GS"),
    ("/battery/state/changed", "U"),
    ("/gshift", "GSU"),
    ("/notifications/config", "GSU"),
    ("/notifications/devices/config", "GS"),
    ("/notifications/audio_prompt/languages", "GU"),
    ("/receivers/list", "G"),
    ("/receivers/state/changed", "U"),
    // Payload required: the handler answers G HUB's own message.
    ("/receivers/compatible_devices", "G"),
    ("/receivers/pair", "SRUP"),
    ("/logging/ghub_backend/status", "G"),
    ("/settings/error", "GSU"),
    ("/notifications", "U"),
    // Payload required, checked after the device (see the handlers).
    ("/uvc/%(id)s/deep/settings", "GSU"),
    ("/audio/%(id)s/volume", "GSU"),
    // F-PAI-07: LIGHTSPEED / aux connection of audio devices.
    ("/audio/%(id)s/lightspeed_connection", "GU"),
    ("/logging/ghub_backend/trigger", "SP"),
    ("/resources/localized_packages", "GP"),
    ("/applications/all", "GP"),
    ("/integration_manager/settings/led_sdk_enabled", "GSU"),
    // F-INT-07: running integrations (none in Open G HUB).
    ("/api/v1/integrations/active/instances", "GU"),
    ("/api/v1/integrations/states", "G"),
    ("/accounts/get_account", "G"),
    ("/updates/channel", "GSU"),
    ("/updates/periodic_check", "GSU"),
    ("/updates/pipeline/info", "G"),
    ("/crash_reporting/status", "GS"),
    ("/recommendation_timestamp", "G"),
    ("/community/query/defaults", "G"),
    // F-PRO-19, see `crate::config_profiles`.
    ("/configuration_profile/%(id)s/info", "G"),
    ("/configuration_profile/%(id)s/active_profile", "SP"),
    ("/configuration_profile/%(id)s/active_profile/changed", "U"),
    ("/configuration_profile/%(id)s/profile_names", "SP"),
    // F-PRO-20, see [`IPROFILE`].
    (IPROFILE, "U"),
];

/// F-PRO-20: profiles imported on a multi-host device (iProfile data
/// sync). G HUB's renderer only subscribes (`UNSUBSCRIBE` then `SUBSCRIBE`,
/// never `GET`), and only for a device with the `iprofileDatasyncSupport`
/// capability; a broadcast carries `{profileId, profileName}` and opens
/// its "move profile to an application" dialog (`IPROFILE_DATA_CHANGED`,
/// `MULTI_HOST_MOVE_PROFILE_*`). The subscription is accepted for such a
/// device and answered `NO_SUCH_PATH` otherwise (like the per-device
/// routes G HUB lacks for the G502).
///
/// HYPOTHESIS: the corpus has no answer (the route is not probed); the
/// HID++ data-sync feature behind it is not public, so nothing is ever
/// published: none of the supported devices has the capability.
pub(crate) const IPROFILE: &str = "/iprofile/%(id)s/imported_profile";

/// The device's `iprofileDatasyncSupport` capability (F-PRO-20).
pub(crate) fn has_data_sync(info: &ogh_model::DeviceInfo) -> bool {
    info.capabilities.extra.get("iprofileDatasyncSupport").and_then(Value::as_bool).unwrap_or(false)
}

fn t(package: &str, message: &str) -> TypeUrl {
    TypeUrl::logi(package, message)
}

fn object(v: Value) -> Map<String, Value> {
    match v {
        Value::Object(m) => m,
        _ => Map::new(),
    }
}

fn message(url: TypeUrl, fields: Value) -> ApiResult<Option<AnyPayload>> {
    Ok(Some(AnyPayload::new(url.to_string(), object(fields))))
}

fn empty(url: TypeUrl) -> ApiResult<Option<AnyPayload>> {
    message(url, json!({}))
}

/// Request of `/devices/resources` (`Device.Info.Basic`, observed).
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct DeviceBasic {
    id: String,
    device_type: String,
    device_model: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Packages {
    packages: Vec<String>,
}

/// `{id}` payload (`/devices/subdevices/list`).
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct IdPayload {
    id: String,
}

/// `integrations.IntegrationIDs` (`{guids}`), the request of
/// `/api/v1/integrations/states`. HYPOTHESIS: only the error of a GET
/// without payload was observed; the request type comes from G HUB's
/// protocol descriptors.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct IntegrationIds {
    #[allow(dead_code)]
    guids: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct DevicesPayload {
    devices: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct ModelPayload {
    device_model: String,
}

/// `SET /logging/ghub_backend/trigger` payload.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct LoggingTrigger {
    action: String,
}

/// `SET /uvc/<id>/deep/settings` payload (G HUB's renderer).
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct DeepSettings {
    anti_flicker: Option<u32>,
    video_stabilization: Option<bool>,
}

/// `/audio/<id>/volume` payload (G HUB: `{channel, gain, muted}`).
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct VolumeRequest {
    gain: Option<f32>,
}

/// Settings key of a webcam's anti-flicker choice (Hz).
pub(crate) fn anti_flicker_key(signature: &str) -> String {
    format!("ogh/webcam/{signature}/antiFlicker")
}

impl Inner {
    /// F-CAM-07, G HUB's `Webcam.DeepSettings`: `antiFlicker` (50 / 60 Hz,
    /// UVC power line frequency), kept per camera and applied again when
    /// it is plugged in. `videoStabilization` goes through a Logitech
    /// extension unit that is not known: refused.
    async fn webcam_deep_settings(&self, req: &Request, p: &PathParams) -> ApiResult<Option<AnyPayload>> {
        let id = device_id(p)?;
        // Not a webcam (or unknown): NO_SUCH_PATH, as G HUB (corpus).
        let cam = self.camera(id).ok_or_else(ApiError::no_such_path)?;
        // Then the payload G HUB requires whatever the verb.
        if req.payload.is_none() {
            return Err(ApiError::wrong_payload());
        }
        let path = cam.info.path.clone();
        if req.verb == Verb::Set {
            let s: DeepSettings = payload(req)?;
            if s.video_stabilization.is_some() && s.anti_flicker.is_none() {
                return Err(ApiError::not_supported("video stabilization is not supported"));
            }
            if let Some(hz) = s.anti_flicker {
                let value = crate::webcam::power_line_value(hz)
                    .ok_or_else(|| ApiError::invalid_arg(format!("anti-flicker {hz} Hz")))?;
                let set = crate::webcam::SetControl { name: "powerLineFrequency".into(), value, auto: None };
                let write = path.clone();
                tokio::task::spawn_blocking(move || crate::webcam::set_control(&write, &set))
                    .await
                    .map_err(|e| ApiError::runtime(e.to_string()))?
                    .map_err(ApiError::runtime)?;
                let signature = cam.device_info(&self.known_list()).device_signature;
                self.db.write(|c| c.set_setting_value(&anti_flicker_key(&signature), json!(hz)));
            }
        }
        let read = path.clone();
        let controls = tokio::task::spawn_blocking(move || crate::webcam::read_controls(&read))
            .await
            .map_err(|e| ApiError::runtime(e.to_string()))?
            .map_err(ApiError::runtime)?;
        let hz = controls
            .iter()
            .find(|c| c.name == "powerLineFrequency")
            .and_then(|c| crate::webcam::anti_flicker_hz(c.value))
            .ok_or_else(ApiError::no_such_path)?;
        let out = json!({ "antiFlicker": hz });
        if req.verb == Verb::Set {
            if let Ok(p) = AnyPayload::pack(&t("webcam", "Webcam.DeepSettings"), &out) {
                self.bus.publish(Broadcast::new(format!("/uvc/{id}/deep/settings"), Some(p)));
            }
        }
        message(t("webcam", "Webcam.DeepSettings"), out)
    }

    /// F-CAM-09: volume of a webcam's microphone (G HUB's
    /// `/audio/<id>/volume`, channel `INPUT`, gain 0 – 1): the system's
    /// capture device of that camera.
    async fn webcam_mic_volume(&self, req: &Request, p: &PathParams) -> ApiResult<Option<AnyPayload>> {
        let id = device_id(p)?;
        // Not a webcam: NO_SUCH_PATH, as G HUB for the G502 (corpus).
        let cam = self.camera(id).ok_or_else(ApiError::no_such_path)?;
        // Then the payload G HUB requires whatever the verb.
        if req.payload.is_none() {
            return Err(ApiError::wrong_payload());
        }
        let name = cam.device_info(&self.known_list()).display_name;
        let set = if req.verb == Verb::Set { payload::<VolumeRequest>(req)?.gain } else { None };
        let v = tokio::task::spawn_blocking(move || crate::audio::input_volume(&name, set))
            .await
            .map_err(|e| ApiError::runtime(e.to_string()))?
            .map_err(|e| {
                // NO_SUCH_PATH keeps G HUB's wording: the reason goes to the log.
                tracing::info!(id, "webcam microphone unavailable: {e}");
                ApiError::new(ogh_protocol::ResultCode::NoSuchPath, e)
            })?;
        let out = json!({ "channel": "INPUT", "gain": v.gain, "muted": v.muted });
        if req.verb == Verb::Set {
            if let Ok(p) = AnyPayload::pack(&t("audio", "Volume"), &out) {
                self.bus.publish(Broadcast::new(format!("/audio/{id}/volume"), Some(p)));
            }
        }
        message(t("audio", "Volume"), out)
    }

    /// F-SET-07: `ENABLE` / `DISABLE` detailed logging, `SAVE` the logs in
    /// a zip on the desktop (answered with its path).
    async fn logging_trigger(&self, req: &Request) -> ApiResult<Option<AnyPayload>> {
        let LoggingTrigger { action } = payload(req)?;
        let mut archive = String::new();
        match action.as_str() {
            "ENABLE" => {
                crate::logs::set_verbose(true);
                tracing::info!("detailed logging on ({})", env!("CARGO_PKG_VERSION"));
            }
            "DISABLE" => {
                tracing::info!("detailed logging off");
                crate::logs::set_verbose(false);
            }
            "SAVE" => {
                use crate::logs::Entry;
                let mut summary = format!(
                    "Open G HUB {}\nOS: {} {}\n\nDevices:\n",
                    env!("CARGO_PKG_VERSION"),
                    std::env::consts::OS,
                    std::env::consts::ARCH
                );
                for d in self.device_infos() {
                    summary.push_str(&format!(
                        "- {} {} pid {:04X} {:?} {:?}\n",
                        d.device_model, d.display_name, d.pid, d.state, d.connection_type
                    ));
                }
                for r in crate::db::lock(&self.receivers).iter() {
                    summary.push_str(&format!("- receiver {:04X} {}\n", r.hid.pid, r.hid.path));
                }
                let errors = crate::error::recent_errors();
                summary.push_str(&format!("\nRefused requests ({}):\n", errors.len()));
                for e in &errors {
                    summary.push_str(e);
                    summary.push('\n');
                }
                let devices = serde_json::to_vec_pretty(&self.device_infos()).unwrap_or_default();
                let mut entries = vec![
                    ("system.txt".to_owned(), Entry::Bytes(summary.into_bytes())),
                    ("devices.json".to_owned(), Entry::Bytes(devices)),
                ];
                if let Some(p) = crate::logs::agent_log_path() {
                    entries.push(("ogh-agent.log".into(), Entry::File(p)));
                }
                entries.push(("ogh-ui.log".into(), Entry::File(crate::logs::ui_log_path())));
                let dir = self.logs_dir.clone().unwrap_or_else(crate::logs::default_archive_dir);
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs());
                let path = tokio::task::spawn_blocking(move || crate::logs::archive(&dir, entries, now))
                    .await
                    .map_err(|e| ApiError::runtime(e.to_string()))?
                    .map_err(|e| ApiError::runtime(format!("log archive: {e}")))?;
                tracing::info!(path = %path.display(), "logs archived");
                archive = path.to_string_lossy().into_owned();
            }
            other => return Err(ApiError::invalid_arg(format!("unknown logging action '{other}'"))),
        }
        message(
            t("logging", "Trigger"),
            json!({ "action": action, "agentLogsArchivePath": archive, "agentLogsPaths": [] }),
        )
    }

    /// Answers a compatibility route.
    pub(crate) async fn compat(
        &self,
        tpl: &str,
        req: &Request,
        p: &PathParams,
    ) -> ApiResult<Option<AnyPayload>> {
        match tpl {
            // ---------------------------------------------------- devices
            "/devices/%(id)s/persistent_data" => {
                let key = self.device_key(p, "persistent_data", None)?;
                self.stored(req, &key, t("devices", "PersistentData"), json!({}))
            }
            // F-HOM-14: `{blockers: [{type, recoverable}]}` (G HUB renderer:
            // `blocker.type`, `blocker.recoverable`).
            "/devices/%(id)s/blockers" => {
                let id = device_id(p)?;
                match self.blocker_of(id) {
                    Some(kind) => Ok(Some(AnyPayload::pack(
                        &t("devices", "Blockers"),
                        &json!({"blockers": [{"type": kind, "recoverable": false}]}),
                    )?)),
                    None => {
                        self.devices.get(id)?;
                        empty(t("devices", "Blockers"))
                    }
                }
            }
            "/devices/%(id)s/driver_info" => {
                self.devices.get(device_id(p)?)?;
                empty(t("devices", "Driver.Info"))
            }
            "/devices/resources" => self.device_resources(req),
            // F-BAT-08: G HUB's renderer reads `isDonotdisturbEnabled` from
            // headsets and earbuds (their "mobile alerts", a state the
            // device keeps) and sends it back on SET. Open G HUB drives no
            // such device: `NO_SUCH_PATH` for every device, like the other
            // routes of a capability a device does not have.
            "/devices/%(id)s/donotdisturb_state" => {
                self.devices.get(device_id(p)?)?;
                Err(ApiError::no_such_path())
            }
            "/script/documentation" => self.script_documentation(),
            "/resources/release_notes" => self.release_notes(req),
            "/devices/model/info" => {
                let devices: Vec<Value> = catalog::templates()
                    .iter()
                    .map(|m| {
                        let d = &m.device;
                        json!({"modelId": d.device_model, "slotPrefix": d.slot_prefix,
                               "displayName": d.display_name,
                               "extendedDisplayName": d.extended_display_name,
                               "type": d.device_type, "thumbnail": d.thumbnail,
                               "derivatives": []})
                    })
                    .collect();
                message(
                    t("devices_support", "Device.Model.List"),
                    json!({ "devices": devices }),
                )
            }
            // F-PAI-03: every model that pairs with a receiver.
            "/devices/pairable" => {
                let list: Vec<Value> = crate::pairing::models().iter().map(crate::pairing::device_entry).collect();
                message(t("pairing", "Pairing.Device.List"), json!({ "list": list }))
            }
            "/devices/subdevices/list" => {
                // The renderer sends `{id}` (corpus); no payload is
                // `INVALID_ARG`.
                let IdPayload { id } = payload(req)?;
                message(t("devices", "Subdevice.List"), self.subdevices_of(&id))
            }

            // --------------------------------------------------- lighting
            "/lighting/%(id)s/mode"
            | "/lighting/%(id)s/mode/wake"
            | "/lighting/%(id)s/master_switch_on"
            | "/lighting/%(id)s/keep_alive"
            | "/lighting/screen_sampler/refresh_preview" => self.lighting_live_route(tpl, req, p).await,
            // F-LGT-15: overall brightness, `{value: percent / 100}` (G HUB
            // renderer `SET_DEVICE_BRIGHTNESS`); a change dims the lighting
            // written to the device (see `engine::overall_brightness`).
            "/lighting/%(id)s/brightness" => {
                let dev = self.devices.get(device_id(p)?)?;
                require_feature(&dev, ids::COLOR_LED_EFFECTS)?;
                let key = crate::engine::overall_brightness_key(&dev.info.device_signature);
                let out = self.stored(req, &key, t("util", "Number"), json!({"value": 1}))?;
                if req.verb == Verb::Set {
                    self.apply_to(&dev).await?;
                }
                Ok(out)
            }
            // F-LGT-17: G HUB's renderer sends the whole document back
            // (`SET_POWER_SAVING_SETTINGS`): `sleep.seconds` (lights off
            // after, read by `lighting_sleep`), `inactivity.seconds`,
            // `brightness`, `firmwareEffects` (only stored).
            "/lighting/%(id)s/power_saving" => {
                let dev = self.devices.get(device_id(p)?)?;
                require_feature(&dev, ids::COLOR_LED_EFFECTS)?;
                let key = crate::lighting_sleep::settings_key(&dev.info.device_signature);
                self.stored(req, &key, t("firmware_lighting", "Power.Saving"), json!({}))
            }
            // F-LGT-16 (see `power_effects`): stored documents; the
            // shutdown ones are shown in software when the session ends.
            // HYPOTHESIS: G HUB answered NO_SUCH_PATH for `shutdown` and
            // `pc_shutdown` on a G502 HERO (no firmware support); Open G
            // HUB plays them for any device with LED zones.
            "/lighting/%(id)s/firmware/startup" => {
                let dev = self.devices.get(device_id(p)?)?;
                require_feature(&dev, ids::COLOR_LED_EFFECTS)?;
                let key = crate::power_effects::startup_key(&dev.info.device_signature);
                self.stored(
                    req,
                    &key,
                    t("firmware_lighting", "Boot.Effect"),
                    json!({"enabled": true, "intensity": 0}),
                )
            }
            "/lighting/%(id)s/firmware/shutdown" => {
                let dev = self.devices.get(device_id(p)?)?;
                require_feature(&dev, ids::COLOR_LED_EFFECTS)?;
                let key = crate::power_effects::shutdown_key(&dev.info.device_signature);
                self.stored(
                    req,
                    &key,
                    t("firmware_lighting", "Boot.Effect"),
                    json!({"enabled": false, "intensity": 0}),
                )
            }
            "/lighting/%(id)s/firmware/pc_shutdown" => {
                let dev = self.devices.get(device_id(p)?)?;
                require_feature(&dev, ids::COLOR_LED_EFFECTS)?;
                let key = crate::power_effects::pc_shutdown_key(&dev.info.device_signature);
                self.stored(req, &key, t("util", "BoolValue"), json!({"value": false}))
            }
            "/lighting/%(id)s/low_battery"
            | "/lighting/%(id)s/low_battery/dismiss"
            | "/lighting/%(id)s/firmware/battery/warning" => self.low_battery_route(tpl, req, p).await,
            // F-LGT-22: saved effects (lighting_effects.rs).
            "/lighting/effect/prefabs"
            | "/lighting/effect/info"
            | "/lighting/effect/presets"
            | "/lighting/effect/save"
            | "/lighting/effect/delete" => self.lighting_effect_route(tpl, req),
            // F-LGT-21, see `crate::light_routes`.
            "/lighting/lamparray/state" => self.lamparray_state(req).await,
            "/lighting/%(id)s/custom/effect/save" | "/lighting/%(id)s/custom/effects" => {
                self.device_effect_route(tpl, req, p)
            }
            "/lighting/viewer/state" => {
                let DevicesPayload { devices } = payload(req)?;
                match devices.iter().find_map(|d| self.viewer_state(d)) {
                    Some(state) => message(t("software_lighting", "Effect.Viewer"), state),
                    None => Err(ApiError::invalid_arg(
                        "Effect Viewer does not exist containing the requested device(s).",
                    )
                    .with_payload(AnyPayload::new(
                        t("software_lighting", "Effect.Viewer").to_string(),
                        object(json!({"devices": devices, "actionType": "INVALID_ACTION"})),
                    ))),
                }
            }

            // ------------------------------------------------------ mouse
            "/mouse/%(id)s/dpi_shift" => {
                let dev = self.devices.get(device_id(p)?)?;
                require_feature(&dev, ids::ADJUSTABLE_DPI)?;
                empty(t("mouse", "Dpi.Shift.State"))
            }
            "/battery/%(id)s/state" => {
                let dev = self.devices.get(device_id(p)?)?;
                let b = crate::battery::read(&dev).await?.ok_or_else(ApiError::no_such_path)?;
                message(t("wireless", "Battery"), crate::battery::payload(&dev.info.id, &b))
            }
            "/battery/state/changed" => Ok(None),
            // F-BAT-02: without the capability, G HUB's answer for the
            // G502 (conformance corpus). HYPOTHESIS: a device announcing it
            // (Open G HUB announces none) is refused, the Centurion 0x0108
            // feature behind it not being implemented.
            "/battery/%(id)s/sleep_timer" => {
                let dev = self.devices.get(device_id(p)?)?;
                if !crate::battery::has_sleep_timer(&dev.info.capabilities) {
                    return Err(ApiError::no_such_path());
                }
                if req.verb == Verb::Set {
                    let _: crate::battery::SleepTimer = payload(req)?;
                }
                Err(ApiError::not_supported("sleep timer: Centurion feature 0x0108 is not implemented"))
            }
            "/mouse/%(id)s/dpi_always_on" => {
                let dev = self.devices.get(device_id(p)?)?;
                // F-DPI-08/09: the DPI LEDs' NV config (0x1300) when the
                // device has them; otherwise the value is only kept.
                if crate::api::require_feature(&dev, ids::LED_SW_CONTROL).is_ok() {
                    return self.dpi_always_on(req, &dev).await;
                }
                let key = self.device_key(p, "dpi_always_on", Some(ids::ADJUSTABLE_DPI))?;
                self.stored(req, &key, t("util", "Enable"), json!({}))
            }
            "/mouse/%(id)s/angle_snapping" => self.angle_snapping(req, p).await,
            "/wireless/%(id)s/report_rate" => self.wireless_report_rate(req, p).await,
            "/mouse/%(id)s/dpi_corrections" | "/mouse/%(id)s/dpi_correction" => self.dpi_corrections(req, p),
            "/mouse/%(id)s/hybrid_engine" => self.hybrid_engine(req, p),
            "/mouse/%(id)s/mode_status" => self.mode_status(req, p),
            // F-DPI-15 / F-DPI-14: the calibration functions of 0x2202 and
            // the functions of 0x2240 are not public; no protocol is guessed.
            // A device without the feature answers NO_SUCH_PATH, like G HUB
            // for the G502 (corpus `get__surface_tuning__*`).
            t if t.starts_with("/mouse/%(id)s/dpi_tune/") => {
                let dev = self.devices.get(device_id(p)?)?;
                require_feature(&dev, ids::EXTENDED_ADJUSTABLE_DPI)?;
                Err(ApiError::not_supported(
                    "sensor calibration is not supported: the calibration functions of HID++ 0x2202 are not known",
                ))
            }
            t if t.starts_with("/surface_tuning/") => {
                let dev = self.devices.get(device_id(p)?)?;
                require_feature(&dev, ids::SURFACE_TUNING)?;
                Err(ApiError::not_supported(
                    "surface tuning is not supported: the functions of HID++ 0x2240 are not known",
                ))
            }

            // ------------------------------------------- global settings
            "/gshift" => self.stored(req, "gshift", t("devices", "GShift"), json!({})),
            "/notifications/config" => {
                let mut out = self.stored(
                    req,
                    "notifications/config",
                    t("notifications", "Settings"),
                    json!({}),
                )?;
                // G HUB's renderer reads the per-device settings from
                // `deviceNotificationSettings` (a map; only its values are
                // used). HYPOTHESIS: keyed by device model.
                if let Some(p) = out.as_mut() {
                    p.fields.insert(
                        "deviceNotificationSettings".into(),
                        Value::Object(self.all_device_notification_settings()),
                    );
                }
                Ok(out)
            }
            "/notifications/devices/config" => self.device_notifications_config(req),
            // No headset audio prompts.
            "/notifications/audio_prompt/languages" => message(
                t("notifications", "Audio.Languages"),
                json!({"languageList": []}),
            ),
            "/receivers/list" => message(t("devices", "Receiver.Info.List"), self.receivers_list()),
            "/receivers/state/changed" => Ok(None),
            "/uvc/%(id)s/deep/settings" => self.webcam_deep_settings(req, p).await,
            "/audio/%(id)s/volume" => self.webcam_mic_volume(req, p).await,
            // F-PAI-07: G HUB reads it from audio devices with an aux mode
            // (renderer `hasAuxMode()`, payload `{value}`, `false` = aux),
            // and answers NO_SUCH_PATH for the others (corpus: G502, G213).
            // No such headset is supported here: every device is refused.
            "/audio/%(id)s/lightspeed_connection" => {
                self.devices.get(device_id(p)?)?;
                Err(ApiError::no_such_path())
            }
            // F-NOT-07: broadcast only.
            "/notifications" => Ok(None),
            // F-SET-10: GET the current write error (`code` empty if none);
            // SET retries the write now ("try to fix").
            "/settings/error" => {
                if req.verb == Verb::Set {
                    let db = self.db.clone();
                    let r = tokio::task::spawn_blocking(move || db.flush_now()).await;
                    if let Ok(Err(e)) = r {
                        tracing::warn!("settings still not written: {e}");
                    }
                }
                let code = self.db.write_error().unwrap_or_default();
                Ok(crate::agent::settings_error_payload(code))
            }
            // F-SET-07: detailed logging and log archive.
            "/logging/ghub_backend/status" => message(
                t("logging", "Status"),
                json!({ "enabledByUser": crate::logs::verbose(), "enabledByCfg": false }),
            ),
            "/logging/ghub_backend/trigger" => self.logging_trigger(req).await,
            "/receivers/pair" => match (&req.verb, self.self_arc()) {
                (Verb::Set | Verb::Remove, Some(me)) => me.receiver_pair(req).await,
                _ => Ok(None),
            },
            "/receivers/compatible_devices" => {
                message(t("pairing", "Pairing.Compatibility"), self.compatible_devices(req)?)
            }
            // Lua scripting is not available yet.
            // Open G HUB ships its own UI strings: no package is served.
            "/resources/localized_packages" => {
                let Packages { packages } = payload(req)?;
                let packages: Vec<Value> = packages
                    .into_iter()
                    .map(|name| json!({"name": name, "available": false, "strings": {}}))
                    .collect();
                message(
                    t("resources", "LocalizedPackages"),
                    json!({ "packages": packages }),
                )
            }
            // No bundled game catalogue: the known applications are listed.
            "/applications/all" => {
                let _: Map<String, Value> = payload(req)?;
                let infos: Vec<Value> = self.db.read(|c| {
                    c.apps
                        .iter()
                        .filter(|a| !a.is_desktop())
                        .map(|a| {
                            json!({"applicationId": a.id(), "name": a.name,
                                   "posterUrl": a.poster_url,
                                   "posterTitlePosition": a.poster_title_position})
                        })
                        .collect()
                });
                message(
                    t("applications", "ApplicationInfos"),
                    json!({ "applicationInfos": infos }),
                )
            }
            // F-LGT-20, see `crate::light_routes`.
            "/integration_manager/settings/led_sdk_enabled" => self.led_sdk_setting(req),
            // F-INT-07: Open G HUB runs no integration. G HUB answers an
            // empty `ActiveIntegrations` (map `integrations`: guid →
            // `IntegrationInstances`) when none runs (corpus).
            "/api/v1/integrations/active/instances" => empty(t("integrations", "ActiveIntegrations")),
            // `IntegrationStates` (map `integrations`: guid →
            // `{installed}`): none is installed, so the map stays empty
            // whatever is asked. A GET without payload is `INVALID_ARG
            // "Wrong payload format!"` (corpus).
            "/api/v1/integrations/states" => {
                let IntegrationIds { .. } = payload(req)?;
                empty(t("integrations", "IntegrationStates"))
            }

            // -------------------------------------- cloud-less defaults
            // No Logitech account: an empty account (signed out).
            "/accounts/get_account" => empty(t("accounts", "LogiAccount")),
            "/updates/channel" => self.stored(
                req,
                "updates/channel",
                t("updates", "Channel"),
                json!({"pipelineHost": "", "name": "stable", "accessGroups": []}),
            ),
            // F-UPD-02: read by crate::updates (check every 86 400 s, as
            // G HUB; a found update is downloaded, not installed).
            "/updates/periodic_check" => self.stored(
                req,
                "updates/periodic_check",
                t("updates", "PeriodicCheck"),
                crate::updates::periodic_default(),
            ),
            "/updates/pipeline/info" => message(
                t("updates", "Depository"),
                json!({"version": env!("CARGO_PKG_VERSION"), "buildId": "",
                       "branch": "open-g-hub", "accessGroup": "", "region": "",
                       "depots": [], "lockdownName": ""}),
            ),
            // No crash reporting: always disabled, whatever is set.
            "/crash_reporting/status" => {
                let mut doc = self.stored(
                    req,
                    "crash_reporting",
                    t("crash_reporting", "Status"),
                    json!({"enabled": false, "userPrompted": true, "versionNumber": ""}),
                )?;
                if let Some(d) = doc.as_mut() {
                    d.fields.insert("enabled".into(), Value::Bool(false));
                }
                Ok(doc)
            }
            "/recommendation_timestamp" => message(
                t("util", "Time"),
                json!({"milliseconds": 0, "seconds": 0, "minutes": 0, "hours": 0,
                       "days": 0, "dateTime": "0"}),
            ),
            "/community/query/defaults" => {
                message(t("community", "QueryDefaults"), json!({"queries": []}))
            }
            "/configuration_profile/%(id)s/info"
            | "/configuration_profile/%(id)s/active_profile"
            | "/configuration_profile/%(id)s/profile_names" => self.configuration_profile(tpl, req, p),
            // F-CAM-09, F-CAM-11, F-CAM-12.
            _ if crate::webcam_routes::ROUTES.iter().any(|(t, _)| *t == tpl) => self.webcam_route(tpl, req, p).await,
            // F-ASG-18 – F-ASG-23.
            _ if crate::keyboard_routes::ROUTES.iter().any(|(t, _)| *t == tpl) => self.keyboard_route(tpl, req, p).await,
            // F-PAI-05.
            _ if crate::hosts_routes::ROUTES.iter().any(|(t, _)| *t == tpl) => self.hosts_route(tpl, req, p).await,
            // F-BAT-04 – F-BAT-06, F-PAI-06.
            _ if crate::battery_routes::ROUTES.iter().any(|(t, _)| *t == tpl) => self.battery_route(tpl, req, p).await,
            // F-AUD-01 – F-AUD-13, F-MIC-01 – F-MIC-07.
            _ if crate::audio_routes::is_audio_route(tpl) => self.audio_route(tpl, req, p).await,
            // F-LGT-23, F-LGT-24.
            _ if crate::light_routes::ROUTES.iter().any(|(t, _)| *t == tpl) => self.light_route(tpl, p),
            // F-WHL-01 – F-WHL-07.
            _ if crate::wheel_routes::ROUTES.iter().any(|(t, _)| *t == tpl) => self.wheel_route(tpl, req, p).await,
            // F-INT-01, F-INT-02, F-INT-05.
            _ if crate::integrations::ROUTES.iter().any(|(t, _)| *t == tpl) => self.integration_route(tpl, req).await,
            _ => Err(ApiError::no_such_path()),
        }
    }

    /// F-PRO-19: per-device configuration profiles. A device without them
    /// answers `NO_SUCH_PATH`, like G HUB (corpus: G502, G213). The state of
    /// a device that has them is kept in the settings (HYPOTHESIS: G HUB
    /// reads it from the device; no such device was observed).
    fn configuration_profile(&self, tpl: &str, req: &Request, p: &PathParams) -> ApiResult<Option<AnyPayload>> {
        use crate::config_profiles::{self as cp, ActiveRequest, Info, NamesRequest};
        let dev = self.devices.get(device_id(p)?)?;
        if !cp::supported(&dev.info) {
            return Err(ApiError::no_such_path());
        }
        // HYPOTHESIS: the message type name.
        let url = t("configuration_profile", "ConfigurationProfile.Info");
        let key = cp::key(&dev.info.device_signature);
        let mut info: Info = self
            .db
            .read(|c| c.settings.get(&key).cloned())
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default();
        if tpl.ends_with("/info") {
            return pack(url, &info);
        }
        if tpl.ends_with("/active_profile") {
            let ActiveRequest { value } = payload(req)?;
            info.set_active(value).map_err(ApiError::invalid_arg)?;
        } else {
            let NamesRequest { profiles } = payload(req)?;
            info.rename(&profiles).map_err(ApiError::invalid_arg)?;
        }
        let v = serde_json::to_value(&info).map_err(|e| ApiError::runtime(e.to_string()))?;
        self.db.write(|c| c.set_setting_value(&key, v));
        self.publish(&format!("/configuration_profile/{}/active_profile/changed", dev.info.id), url, &info);
        Ok(None)
    }

    /// Settings key of a per-device document, after checking the device
    /// (and an optional HID++ feature) exists.
    /// `GET|SET /mouse/<id>/dpi_always_on` on a device with DPI LEDs:
    /// `util.Enable {enabled}` (proto3: `false` is omitted, as G HUB
    /// answers). A `SET` writes the device and broadcasts the new state.
    async fn dpi_always_on(&self, req: &Request, dev: &crate::devices::Connected) -> ApiResult<Option<AnyPayload>> {
        let url = t("util", "Enable");
        let want = match req.verb {
            Verb::Set => Some(
                req.payload
                    .as_ref()
                    .ok_or_else(ApiError::wrong_payload)?
                    .to_value()
                    .get("enabled")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            ),
            _ => None,
        };
        let on = dev
            .worker
            .call(move |h| -> ogh_hid::Result<Option<bool>> {
                if let Some(on) = want {
                    h.set_dpi_leds_always_on(on)?;
                }
                h.dpi_leds_always_on()
            })
            .await??
            .ok_or_else(ApiError::no_such_path)?;
        let body = if on { json!({"enabled": true}) } else { json!({}) };
        if want.is_some() {
            self.publish(&req.path, url.clone(), &body);
        }
        message(url, body)
    }

    /// F-DPI-16: named DPI corrections. `GET /mouse/<id>/dpi_corrections`
    /// answers `mouse.Dpi.Corrections {corrections: {id: correction}}`;
    /// `SET /mouse/<id>/dpi_correction` adds or replaces one
    /// (`{id, name, sourceMouseName, sourceDpi, tuning: {dpiCorrection}}`,
    /// names unique), `REMOVE` (or `SET` with `delete: true`, as the
    /// renderer sends it) drops it by `id`. Both answer the new list and a
    /// change is broadcast on `/mouse/<id>/dpi_corrections`.
    ///
    /// Kept per device signature. G HUB answers `NO_SUCH_PATH` on the G502
    /// HERO (corpus); HYPOTHESIS: corrections exist on sensors with 0x2202
    /// (G HUB's `Feature2202ExtendedAdjustableDPI` carries the calibration
    /// results), so other devices get `NO_SUCH_PATH` too. The correction
    /// is only stored: the sensor tuning that measures it (F-DPI-15) and
    /// its use by the device are not implemented.
    fn dpi_corrections(&self, req: &Request, p: &PathParams) -> ApiResult<Option<AnyPayload>> {
        use ogh_model::{DpiCorrection, DpiCorrections};
        let url = t("mouse", "Dpi.Corrections");
        let dev = self.devices.get(device_id(p)?)?;
        if require_feature(&dev, ids::EXTENDED_ADJUSTABLE_DPI).is_err() {
            return Err(ApiError::no_such_path());
        }
        let key = crate::keys::dpi_corrections(&dev.info.device_signature);
        let mut all: DpiCorrections = self.db.read(|c| c.setting(&key)).unwrap_or_default();
        let single = req.path.ends_with("/dpi_correction");
        let changed = match (single, &req.verb) {
            (false, Verb::Get | Verb::Subscribe) => false,
            (true, Verb::Set | Verb::Remove) => {
                let c: DpiCorrection = payload(req)?;
                if req.verb == Verb::Remove || c.delete {
                    if !all.remove(&c.id) {
                        return Err(ApiError::invalid_arg(format!("no DPI correction '{}'", c.id)));
                    }
                } else {
                    all.upsert(c).map_err(|e| ApiError::invalid_arg(e.to_string()))?;
                }
                true
            }
            _ => return Err(ApiError::no_such_path()),
        };
        let body = serde_json::to_value(&all).map_err(|e| ApiError::runtime(e.to_string()))?;
        if changed {
            self.db.write(|c| c.set_setting_value(&key, body.clone()));
            let path = format!("/mouse/{}/dpi_corrections", dev.info.id);
            self.publish(&path, url.clone(), &body);
        }
        message(url, body)
    }

    /// F-DPI-13: `GET|SET /mouse/<id>/angle_snapping`, G HUB's
    /// `mouse.AngleSnapping {value}` (renderer: `SET {value: bool}`, then
    /// `GET`, `payload.value` kept in the device's `globalSettings`; asked
    /// only when the device has the `angleSnapping` capability). `false` is
    /// omitted (proto3), as for `util.Enable`.
    ///
    /// The choice is kept per device. In onboard mode it is byte 17 of the
    /// active onboard profile (read from it, written to it). In host mode
    /// the value is only kept: the functions of 0x2230 AngleSnapping are not
    /// known, so nothing is sent to the device (known gap). A device
    /// without the capability is refused.
    async fn angle_snapping(&self, req: &Request, p: &PathParams) -> ApiResult<Option<AnyPayload>> {
        use crate::devices::convert::{angle_snapping_byte, angle_snapping_on};
        let url = t("mouse", "AngleSnapping");
        let dev = self.devices.get(device_id(p)?)?;
        if !dev.info.capabilities.angle_snapping {
            // As G HUB for the G502 (corpus `get__mouse__*__angle_snapping`).
            return Err(ApiError::no_such_path());
        }
        let key = crate::keys::angle_snapping(&dev.info.device_signature);
        // HYPOTHESIS: a payload without `value` means `false` (proto3).
        let want = match req.verb {
            Verb::Set => Some(
                req.payload
                    .as_ref()
                    .ok_or_else(|| ApiError::invalid_arg("Angle Snapping Set failed : invalid payload"))?
                    .to_value()
                    .get("value")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            ),
            _ => None,
        };
        let onboard = dev.info.onboard_mode && require_feature(&dev, ids::ONBOARD_PROFILES).is_ok();
        let on = if onboard {
            let profiles = dev.worker.call(|d| d.read_onboard_profiles()).await??;
            let slot = self.onboard_slot(&dev, profiles.active);
            let target = profiles
                .slots
                .iter()
                .find(|s| u16::from(s.slot) == slot)
                .ok_or_else(|| ApiError::invalid_arg(format!("no onboard slot {slot}")))?;
            let current = angle_snapping_on(target.profile.angle_snapping);
            match want {
                Some(on) if on != current => {
                    if !profiles.description.is_user_profile_sector(target.sector) {
                        return Err(ApiError::invalid_arg(format!(
                            "onboard slot {slot} holds a factory profile that cannot be changed"
                        )));
                    }
                    let sector = target.sector;
                    let mut written = target.profile.clone();
                    written.angle_snapping = angle_snapping_byte(on);
                    let expected = written.clone();
                    dev.worker
                        .call(move |d| d.write_onboard_profile(sector, &written))
                        .await??;
                    let after = dev.worker.call(|d| d.read_onboard_profiles()).await??;
                    if after.slots.iter().find(|s| u16::from(s.slot) == slot).map(|s| &s.profile) != Some(&expected) {
                        return Err(ApiError::runtime(format!(
                            "onboard slot {slot} does not hold the angle snapping that was written"
                        )));
                    }
                    on
                }
                Some(on) => on,
                None => current,
            }
        } else {
            want.unwrap_or_else(|| self.db.read(|c| c.setting::<bool>(&key)).unwrap_or(false))
        };
        if want.is_some() {
            self.db.write(|c| c.set_setting_value(&key, Value::Bool(on)));
        }
        let body = if on { json!({"value": true}) } else { json!({}) };
        if want.is_some() {
            self.publish(&req.path, url.clone(), &body);
        }
        message(url, body)
    }

    /// F-DPI-11: `GET|SET /wireless/<id>/report_rate`, G HUB's
    /// `wireless.Wireless.ReportRate {reportRate, rateList}` (agent
    /// strings `report_rate`, `rate_list`; renderer: asked only with the
    /// `wirelessReportRate` capability, `SET {reportRate}` from the device
    /// settings page, the answer kept in `globalSettings.wirelessReportRate`).
    ///
    /// The rate is 0x8061's gaming wireless rate. `rateList` lists the
    /// device's wireless rates. `receiverLimited` (Open G HUB member) is
    /// set when the device is reached through a receiver that carries fewer
    /// rates than the device has (the renderer's 2 kHz warning, which G HUB
    /// derives from the receiver's `supports2khz`). HYPOTHESIS: such a
    /// receiver shows as rates missing from 0x8061 fn 1.
    ///
    /// The choice is kept per device and applied at once when the device is
    /// reached through a receiver (0x8061 sets the rate of the connection
    /// in use); a corded device keeps it for its next wireless connection.
    /// A device without 0x8061 wireless rates is refused.
    async fn wireless_report_rate(&self, req: &Request, p: &PathParams) -> ApiResult<Option<AnyPayload>> {
        let url = t("wireless", "Wireless.ReportRate");
        let dev = self.devices.get(device_id(p)?)?;
        let Some(rates) = dev.probe.wireless_report_rate.clone() else {
            // As G HUB for the G502 (corpus `get__wireless__*__report_rate`).
            return Err(ApiError::no_such_path());
        };
        let key = crate::keys::wireless_report_rate(&dev.info.device_signature);
        let wireless = dev.probe.identity.wireless_link();
        let want = match req.verb {
            Verb::Set => Some(
                req.payload
                    .as_ref()
                    .and_then(|v| v.to_value().get("reportRate").and_then(Value::as_u64))
                    .and_then(|v| u32::try_from(v).ok())
                    .ok_or_else(|| ApiError::invalid_arg("Wireless report rate Set failed : invalid payload"))?,
            ),
            _ => None,
        };
        if let Some(hz) = want.filter(|hz| !rates.supported_hz.contains(hz)) {
            return Err(ApiError::invalid_arg(format!("{hz} Hz is not a wireless report rate of this device")));
        }
        let (current, usable) = dev
            .worker
            .call(move |h| -> ogh_hid::Result<(Option<u32>, Vec<u32>)> {
                let usable = if wireless { h.actual_report_rates()? } else { Vec::new() };
                if let Some(hz) = want.filter(|_| wireless) {
                    if usable.contains(&hz) {
                        h.set_wireless_report_rate(hz)?;
                    }
                }
                Ok((h.wireless_report_rate()?.map(|r| r.current_hz), usable))
            })
            .await??;
        let limited = wireless && rates.supported_hz.iter().any(|hz| !usable.contains(hz));
        if let Some(hz) = want {
            if wireless && !usable.contains(&hz) {
                return Err(ApiError::invalid_arg(format!("{hz} Hz is not carried by the receiver")));
            }
            self.db.write(|c| c.set_setting_value(&key, json!(hz)));
        }
        // Corded: the device's wireless rate is not changed, the choice is.
        let rate = match want {
            Some(hz) => hz,
            None if wireless => current.unwrap_or(rates.current_hz),
            None => self
                .db
                .read(|c| c.setting::<u32>(&key))
                .or(current)
                .unwrap_or(rates.current_hz),
        };
        let mut body = json!({"reportRate": rate, "rateList": rates.supported_hz});
        if limited {
            body["receiverLimited"] = json!(true);
        }
        if want.is_some() {
            self.publish(&req.path, url.clone(), &body);
        }
        message(url, body)
    }

    /// F-DPI-17: `GET|SET /mouse/<id>/hybrid_engine`, G HUB's `{enabled}`
    /// (renderer: `SET {enabled: bool}`, then `GET`, the payload kept as
    /// `hybridEngineEnabled`; asked only when the device has a hybrid
    /// engine). A device without 0x2400 HybridTracking answers
    /// NO_SUCH_PATH, like G HUB for the G502 (corpus). `false` is omitted
    /// (proto3). HYPOTHESIS: message type `util.Enable`.
    ///
    /// The functions of 0x2400 (`EnableHybridEngine`,
    /// `IsHybridEngineEnabled` in G HUB's agent) are not known: the choice
    /// is only kept per device, nothing is sent to it (known gap).
    fn hybrid_engine(&self, req: &Request, p: &PathParams) -> ApiResult<Option<AnyPayload>> {
        let dev = self.devices.get(device_id(p)?)?;
        require_feature(&dev, ids::HYBRID_TRACKING)?;
        let url = t("util", "Enable");
        let key = format!("devices/{}/hybrid_engine", dev.info.device_signature);
        let body = |on: bool| if on { json!({"enabled": true}) } else { json!({}) };
        if req.verb == Verb::Set {
            let v = req.payload.as_ref().ok_or_else(ApiError::wrong_payload)?.to_value();
            let on = match v.get("enabled") {
                None | Some(Value::Null) => false,
                Some(Value::Bool(b)) => *b,
                Some(_) => return Err(ApiError::invalid_arg("'enabled' is a boolean")),
            };
            self.db.write(|c| c.set_setting_value(&key, Value::Bool(on)));
            self.publish(&req.path, url.clone(), &body(on));
            return message(url, body(on));
        }
        let on = self.db.read(|c| c.settings.get(&key).and_then(Value::as_bool)).unwrap_or(false);
        message(url, body(on))
    }

    /// F-DPI-17: `GET|SET|SUBSCRIBE /mouse/<id>/mode_status`, G HUB's
    /// `mouse.ModeStatus {value, hybridMode, surfaceMode}` (enums as names:
    /// `LOW_LATENCY` / `POWER_SAVE`, `AUTOMATIC_DETECTION_MODE` /
    /// `LOD_MODE` / `COMPATIBILITY_MODE`; the renderer sends all three).
    /// A device without 0x8090 ModeStatus answers NO_SUCH_PATH, like G HUB
    /// for the G502 (corpus). Default values are omitted (proto3).
    ///
    /// The functions of 0x8090 are not known: the state is only kept per
    /// device and broadcast on a `SET`, nothing is read from or sent to
    /// the device (known gap). HYPOTHESIS: a `SET` member left out keeps
    /// its stored value.
    fn mode_status(&self, req: &Request, p: &PathParams) -> ApiResult<Option<AnyPayload>> {
        const HYBRID: [&str; 2] = ["LOW_LATENCY", "POWER_SAVE"];
        const SURFACE: [&str; 3] = ["AUTOMATIC_DETECTION_MODE", "LOD_MODE", "COMPATIBILITY_MODE"];
        fn name(v: &Value, names: &[&'static str], what: &str) -> ApiResult<&'static str> {
            let found = match v {
                Value::String(s) => names.iter().find(|n| **n == s.as_str()).copied(),
                Value::Number(n) => n.as_u64().and_then(|i| usize::try_from(i).ok()).and_then(|i| names.get(i).copied()),
                _ => None,
            };
            found.ok_or_else(|| ApiError::invalid_arg(format!("bad {what}: {v}")))
        }
        let dev = self.devices.get(device_id(p)?)?;
        require_feature(&dev, ids::MODE_STATUS)?;
        let url = t("mouse", "ModeStatus");
        let key = format!("devices/{}/mode_status", dev.info.device_signature);
        let stored = self.db.read(|c| c.settings.get(&key).cloned()).unwrap_or_else(|| json!({}));
        let mut value = stored.get("value").and_then(Value::as_i64).unwrap_or(0);
        let mut hybrid = name(stored.get("hybridMode").unwrap_or(&json!(0)), &HYBRID, "hybridMode")?;
        let mut surface = name(stored.get("surfaceMode").unwrap_or(&json!(0)), &SURFACE, "surfaceMode")?;
        if req.verb == Verb::Set {
            let v = req.payload.as_ref().ok_or_else(ApiError::wrong_payload)?.to_value();
            if let Some(x) = v.get("value") {
                value = x
                    .as_i64()
                    .filter(|n| i32::try_from(*n).is_ok())
                    .ok_or_else(|| ApiError::invalid_arg(format!("bad value: {x}")))?;
            }
            if let Some(x) = v.get("hybridMode") {
                hybrid = name(x, &HYBRID, "hybridMode")?;
            }
            if let Some(x) = v.get("surfaceMode") {
                surface = name(x, &SURFACE, "surfaceMode")?;
            }
        }
        let mut body = Map::new();
        if value != 0 {
            body.insert("value".into(), json!(value));
        }
        if hybrid != HYBRID[0] {
            body.insert("hybridMode".into(), json!(hybrid));
        }
        if surface != SURFACE[0] {
            body.insert("surfaceMode".into(), json!(surface));
        }
        let body = Value::Object(body);
        if req.verb == Verb::Set {
            self.db.write(|c| c.set_setting_value(&key, body.clone()));
            self.publish(&req.path, url.clone(), &body);
        }
        message(url, body)
    }

    /// F-NOT-08: `/notifications/devices/config`, as G HUB's renderer
    /// uses it: `GET {deviceModel}` answers `{deviceNotificationSettings:
    /// {deviceModel, desktopNotifications: {disabled, equalizerDisabled,
    /// surroundSoundDisabled, firmwareUpdateDisabled, quarantineDisabled},
    /// audioPromptNotifications: {disabled, batteryDisabled}}}`; `SET`
    /// sends that settings object itself. Stored per device model.
    /// HYPOTHESIS: the `SET` answer repeats the `GET` one; G HUB answers
    /// INVALID_ARG for models without notification support, here every
    /// model has settings.
    fn device_notifications_config(&self, req: &Request) -> ApiResult<Option<AnyPayload>> {
        let model = match &req.payload {
            Some(_) => payload::<ModelPayload>(req)?.device_model,
            None => String::new(),
        };
        if model.is_empty() {
            return Err(ApiError::invalid_arg("Could not parse new device notification settings"));
        }
        if req.verb == Verb::Set {
            let mut doc = self.device_notification_settings(&model);
            let incoming = req.payload.as_ref().map(|p| Value::Object(p.fields.clone())).unwrap_or_default();
            crate::notify::merge(&mut doc, &incoming);
            doc["deviceModel"] = json!(model);
            let key = crate::notify::device_settings_key(&model);
            self.db.write(|c| c.set_setting_value(&key, doc));
        }
        message(
            t("notifications", "Settings.Device"),
            json!({ "deviceNotificationSettings": self.device_notification_settings(&model) }),
        )
    }

    /// Every stored per-device notification setting, keyed by model.
    fn all_device_notification_settings(&self) -> Map<String, Value> {
        let prefix = crate::notify::device_settings_key("");
        let models: Vec<String> = self.db.read(|c| {
            c.settings.keys().filter_map(|k| k.strip_prefix(&prefix)).map(str::to_owned).collect()
        });
        models.into_iter().map(|m| (m.clone(), self.device_notification_settings(&m))).collect()
    }

    /// F-LGT-13: G HUB's `Effect.Viewer` of a device whose lighting the
    /// agent animates (software effect, F-LGT-06): the colours shown now,
    /// `state.deviceStates[<lighting category>].infoMap[<zone>].zoneColor`,
    /// and the effect's clock in `state.time.milliseconds` (what the
    /// renderer reads while it polls the viewer). `None`: no viewer.
    ///
    /// HYPOTHESIS: G HUB's viewer plays the effect being edited (`SET
    /// /lighting/viewer`); Open G HUB has no such player, the device's own
    /// software effect is shown, and only its animated zones are listed.
    fn viewer_state(&self, id: &str) -> Option<Value> {
        let (t_ms, len, frame) = self.soft_fx.frame_now(id)?;
        let dev = self.devices.get(id).ok()?;
        let mut info_map = Map::new();
        for (zone, rgb) in &frame[..len] {
            let Some(z) = dev.probe.zones.iter().find(|z| z.index == *zone) else { continue };
            let name = crate::devices::convert::zone_type(z.location);
            let color = crate::devices::convert::rgba_color(rgb.r, rgb.g, rgb.b);
            info_map.insert(name.as_str().to_owned(), json!({ "zoneColor": color }));
        }
        let category = dev
            .info
            .capabilities
            .lighting_support
            .as_ref()
            .map_or_else(String::new, |l| l.device_category.clone());
        Some(json!({
            "devices": [id],
            "actionType": "START",
            "state": {
                "deviceStates": { category: { "infoMap": info_map } },
                "time": { "milliseconds": t_ms },
            },
        }))
    }

    fn device_key(&self, p: &PathParams, name: &str, feature: Option<u16>) -> ApiResult<String> {
        let dev = self.devices.get(device_id(p)?)?;
        if let Some(f) = feature {
            require_feature(&dev, f)?;
        }
        Ok(format!("devices/{}/{name}", dev.info.device_signature))
    }

    /// A stored JSON document: `GET` answers `default` overlaid with the
    /// stored members; `SET` merges the payload members, stores and
    /// broadcasts on the request path (HYPOTHESIS for every `SET`).
    fn stored(
        &self,
        req: &Request,
        key: &str,
        url: TypeUrl,
        default: Value,
    ) -> ApiResult<Option<AnyPayload>> {
        let mut doc = object(default);
        if let Some(Value::Object(saved)) = self.db.read(|c| c.settings.get(key).cloned()) {
            doc.extend(saved);
        }
        if req.verb == Verb::Set {
            let incoming = req
                .payload
                .as_ref()
                .ok_or_else(ApiError::wrong_payload)?
                .fields
                .clone();
            doc.extend(incoming);
            let v = Value::Object(doc.clone());
            self.db.write(|c| c.set_setting_value(key, v));
            let out = AnyPayload::new(url.to_string(), doc.clone());
            self.bus
                .publish(Broadcast::new(req.path.clone(), Some(out)));
        }
        pack(url, &Value::Object(doc))
    }

    /// `GET /devices/resources {deviceModel, id, deviceType}`.
    ///
    /// Observed: no payload → `Invalid payload`; an `id` that is not a
    /// connected device → `Failed to get depot` with the request echoed as
    /// `Device.Info.Basic`; otherwise the resources of the connected device
    /// (its model wins over `deviceModel`). Open G HUB serves no Logitech
    /// image: the list is empty and the UI draws its own vector art (a
    /// known difference with G HUB).
    fn device_resources(&self, req: &Request) -> ApiResult<Option<AnyPayload>> {
        if req.payload.is_none() {
            return Err(ApiError::invalid_arg("Invalid payload"));
        }
        let b: DeviceBasic = payload(req)?;
        if self.devices.get(&b.id).is_err() {
            return Err(ApiError::invalid_arg("Failed to get depot").with_payload(
                AnyPayload::new(
                    t("devices", "Device.Info.Basic").to_string(),
                    object(json!({"id": b.id, "deviceType": b.device_type,
                                  "deviceModel": b.device_model, "slotPrefix": "", "pid": 0,
                                  "deviceSignature": "", "supportsIndividuality": false,
                                  "individualMode": false, "onboardMode": false,
                                  "parentId": "", "defaultSlotFormat": "INVALID_FORMAT"})),
                ),
            ));
        }
        message(t("devices", "Resource.List"), json!({"resources": []}))
    }
}

#[cfg(test)]
mod iprofile_tests {
    use super::has_data_sync;

    /// F-PRO-20: the capability as `devices.Device.Info` carries it.
    #[test]
    fn data_sync_capability() {
        let info = |v: serde_json::Value| -> ogh_model::DeviceInfo {
            serde_json::from_value(serde_json::json!({"capabilities": v})).unwrap()
        };
        assert!(has_data_sync(&info(serde_json::json!({"iprofileDatasyncSupport": true}))));
        assert!(!has_data_sync(&info(serde_json::json!({"iprofileDatasyncSupport": false}))));
        assert!(!has_data_sync(&info(serde_json::json!({}))));
    }
}
