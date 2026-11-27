//! G HUB's webcam routes besides the UVC image controls (paths and
//! payloads from its renderer and the conformance corpus):
//!
//! * `/uvc/<id>/global/settings` (F-CAM-12): `Webcam.BroadcastMode
//!   {value}`. On, Open G HUB leaves the camera to other software: its
//!   settings cards are no longer applied (G HUB's text: "disable this
//!   device to let other software have full control").
//! * `/uvc/<id>/showmode/settings` and `/uvc/showmode/notification`
//!   (F-CAM-12): `Webcam.ShowModeSettings {deviceId, pan, tilt, zoom, fov,
//!   orientation}`, the zoom and position used while the camera looks down
//!   at the desk. Kept per camera; no supported camera reports show mode
//!   yet, so the notification is never sent.
//! * `/uvc/<id>/microphone/enable` (F-CAM-09): `{value}`, the built-in
//!   microphone (the camera restarts to apply it).
//! * `/uvc/<id>/microphone/settings` (F-CAM-09): a card whose
//!   `webcamMicrophoneSettings.audioMode` is `MONO` / `STEREO`.
//! * `/webcam/<id>/orientation` (F-CAM-11): `Webcam.Orientation
//!   {orientation}`.
//! * `/dfu/start` (F-CAM-16, F-PAI-09): G HUB's firmware update
//!   (`{entityIds}`). Webcam and receiver firmware updates are out of
//!   scope (Open G HUB never writes firmware): refused with NOT_SUPPORTED;
//!   other devices have no firmware update here either (NO_SUCH_PATH, as
//!   before the route).
//!
//! Every route answers NO_SUCH_PATH for a device that is not a webcam, as
//! G HUB does for `/uvc/<mouse>/global/settings` (corpus).

use ogh_protocol::{AnyPayload, Broadcast, PathParams, Request, TypeUrl, Verb};
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::agent::{Camera, Inner};
use crate::api::{device_id, payload};
use crate::error::{ApiError, ApiResult};
use crate::webcam::{Feature, SetControl};

/// `(template, verbs)` of these routes (letters of the main route table).
pub(crate) const ROUTES: &[(&str, &str)] = &[
    ("/uvc/%(id)s/global/settings", "GSU"),
    ("/uvc/%(id)s/showmode/settings", "GSU"),
    ("/uvc/showmode/notification", "U"),
    ("/uvc/%(id)s/microphone/enable", "GS"),
    ("/uvc/%(id)s/microphone/settings", "GS"),
    ("/webcam/%(id)s/orientation", "GU"),
    ("/dfu/start", "S"),
];

fn webcam(message: &str) -> TypeUrl {
    TypeUrl::logi("webcam", message)
}

fn object(v: Value) -> Map<String, Value> {
    match v {
        Value::Object(m) => m,
        _ => Map::new(),
    }
}

/// Settings key of a webcam's broadcast mode.
pub(crate) fn broadcast_mode_key(signature: &str) -> String {
    format!("ogh/webcam/{signature}/broadcastMode")
}

/// Settings key of a webcam's show mode settings.
fn show_mode_key(signature: &str) -> String {
    format!("ogh/webcam/{signature}/showMode")
}

/// `{value}` payloads (protobuf JSON leaves `false` out).
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct BoolValue {
    value: bool,
}

/// `{value}` with protobuf's JSON form: `false` is left out (G HUB's
/// answer for the StreamCam's broadcast mode is an empty message).
fn bool_message(on: bool) -> Map<String, Value> {
    if on { object(json!({ "value": true })) } else { Map::new() }
}

/// Runs a blocking webcam call off the async runtime.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> ApiResult<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| ApiError::runtime(e.to_string()))?
        .map_err(ApiError::runtime)
}

impl Inner {
    /// The connected webcam named by the path.
    fn uvc_camera(&self, p: &PathParams) -> ApiResult<Camera> {
        self.camera(device_id(p)?).ok_or_else(ApiError::no_such_path)
    }

    fn camera_signature(&self, cam: &Camera) -> String {
        cam.device_info(&self.known_list()).device_signature
    }

    /// F-CAM-12: whether the webcam `signature` is left to other software.
    pub(crate) fn broadcast_mode(&self, signature: &str) -> bool {
        self.db
            .read(|c| c.setting::<bool>(&broadcast_mode_key(signature)))
            .unwrap_or(false)
    }

    /// Answers one of [`ROUTES`].
    pub(crate) async fn webcam_route(&self, tpl: &str, req: &Request, p: &PathParams) -> ApiResult<Option<AnyPayload>> {
        match tpl {
            "/uvc/%(id)s/global/settings" => self.webcam_broadcast_mode(req, p),
            "/uvc/%(id)s/showmode/settings" => self.webcam_show_mode(req, p),
            // Broadcast only (see the module notes).
            "/uvc/showmode/notification" => Ok(None),
            "/uvc/%(id)s/microphone/enable" => self.webcam_microphone_enable(req, p).await,
            "/uvc/%(id)s/microphone/settings" => self.webcam_microphone_settings(req, p).await,
            "/webcam/%(id)s/orientation" => self.webcam_orientation(p).await,
            "/dfu/start" => self.webcam_firmware_update(req),
            _ => Err(ApiError::no_such_path()),
        }
    }

    /// Answers `fields` as `url`; a `SET` also broadcasts it on its path.
    fn answer(&self, req: &Request, url: &TypeUrl, fields: Map<String, Value>) -> ApiResult<Option<AnyPayload>> {
        let out = AnyPayload::new(url.to_string(), fields);
        if req.verb == Verb::Set {
            self.bus.publish(Broadcast::new(req.path.clone(), Some(out.clone())));
        }
        Ok(Some(out))
    }

    fn webcam_broadcast_mode(&self, req: &Request, p: &PathParams) -> ApiResult<Option<AnyPayload>> {
        let cam = self.uvc_camera(p)?;
        let signature = self.camera_signature(&cam);
        if req.verb == Verb::Set {
            let on = payload::<BoolValue>(req)?.value;
            self.db.write(|c| c.set_setting_value(&broadcast_mode_key(&signature), json!(on)));
            tracing::info!(id = %cam.id, on, "webcam broadcast mode");
            // Back from broadcast mode: the camera gets its settings again.
            if !on {
                self.apply_camera_cards(cam.id.clone(), signature.clone(), false);
            }
        }
        let on = self.broadcast_mode(&signature);
        self.answer(req, &webcam("Webcam.BroadcastMode"), bool_message(on))
    }

    /// `SET` merges the members it receives; `deviceId` is always the
    /// camera's.
    fn webcam_show_mode(&self, req: &Request, p: &PathParams) -> ApiResult<Option<AnyPayload>> {
        const MEMBERS: [&str; 5] = ["pan", "tilt", "zoom", "fov", "orientation"];
        let cam = self.uvc_camera(p)?;
        let key = show_mode_key(&self.camera_signature(&cam));
        let mut doc = match self.db.read(|c| c.settings.get(&key).cloned()) {
            Some(Value::Object(m)) => m,
            _ => Map::new(),
        };
        if req.verb == Verb::Set {
            let incoming = req.payload.as_ref().ok_or_else(ApiError::wrong_payload)?;
            for (k, v) in &incoming.fields {
                if MEMBERS.contains(&k.as_str()) {
                    doc.insert(k.clone(), v.clone());
                }
            }
            let stored = Value::Object(doc.clone());
            self.db.write(|c| c.set_setting_value(&key, stored));
        }
        doc.insert("deviceId".into(), Value::String(cam.id));
        self.answer(req, &webcam("Webcam.ShowModeSettings"), doc)
    }

    /// HYPOTHESIS: the payload type (`{value}` was observed in the
    /// renderer, not the message name).
    async fn webcam_microphone_enable(&self, req: &Request, p: &PathParams) -> ApiResult<Option<AnyPayload>> {
        let cam = self.uvc_camera(p)?;
        if Feature::Microphone.xu(cam.info.pid).is_none() {
            return Err(ApiError::not_supported("this webcam cannot switch its microphone off"));
        }
        let path = cam.info.path.clone();
        if req.verb == Verb::Set {
            let on = payload::<BoolValue>(req)?.value;
            let set = SetControl { name: Feature::Microphone.name().into(), value: i32::from(on), auto: None };
            let write = path.clone();
            blocking(move || crate::webcam::set_control(&write, &set)).await?;
            // F-CAM-16: the camera restarts; it cannot be read back now.
            if Feature::Microphone.restarts_camera() {
                tracing::info!(id = %cam.id, on, "webcam microphone switched (the camera restarts)");
                self.forget_camera_controls(&cam.id);
                return self.answer(req, &TypeUrl::logi("util", "BoolValue"), bool_message(on));
            }
        }
        let c = blocking(move || crate::webcam::read_extension(&path, Feature::Microphone))
            .await?
            .ok_or_else(ApiError::no_such_path)?;
        self.answer(req, &TypeUrl::logi("util", "BoolValue"), bool_message(c.value != 0))
    }

    /// `GET`: the camera's audio mode as a `WEBCAM_MICROPHONE_SETTINGS`
    /// card (the one of its slot when there is one). `SET` takes such a
    /// card, writes its audio mode and keeps it in the slot's card
    /// (F-CAM-14).
    async fn webcam_microphone_settings(&self, req: &Request, p: &PathParams) -> ApiResult<Option<AnyPayload>> {
        let cam = self.uvc_camera(p)?;
        if Feature::AudioMode.xu(cam.info.pid).is_none() {
            return Err(ApiError::not_supported("this webcam has no audio mode"));
        }
        let signature = self.camera_signature(&cam);
        let path = cam.info.path.clone();
        if req.verb == Verb::Set {
            let card: Value = payload(req)?;
            let mode = crate::webcam::audio_mode_value(&card["webcamMicrophoneSettings"]["audioMode"])
                .ok_or_else(|| ApiError::invalid_arg("audioMode must be MONO or STEREO"))?;
            let set = SetControl {
                name: Feature::AudioMode.name().into(),
                value: i32::try_from(mode).unwrap_or_default(),
                auto: None,
            };
            let (write, applied) = (path.clone(), set.clone());
            blocking(move || crate::webcam::set_control(&write, &applied)).await?;
            self.record_camera_setting(&signature, &set);
        }
        let c = blocking(move || crate::webcam::read_extension(&path, Feature::AudioMode))
            .await?
            .ok_or_else(ApiError::no_such_path)?;
        let mode = u32::try_from(c.value).ok().and_then(crate::webcam::audio_mode_name).unwrap_or("INVALID_MODE");
        let slot = crate::camera_settings::slot(&signature, "WEBCAM_MICROPHONE_SETTINGS");
        let mut card = self
            .db
            .read(|c| {
                let pf = crate::engine::persistent_features(c);
                let id = &pf.assignments.iter().find(|a| a.slot_id == slot)?.card_id;
                serde_json::to_value(c.card(id)?).ok()
            })
            .unwrap_or_else(|| {
                json!({
                    "attribute": "WEBCAM_MICROPHONE_SETTINGS",
                    "deviceSignature": crate::camera_settings::model_signature(&signature),
                })
            });
        card["webcamMicrophoneSettings"]["audioMode"] = json!(mode);
        self.answer(req, &crate::types::urls::card(), object(card))
    }

    /// F-CAM-16: a firmware update of a webcam is refused (no firmware is
    /// ever written); other entities are not handled here.
    fn webcam_firmware_update(&self, req: &Request) -> ApiResult<Option<AnyPayload>> {
        #[derive(Default, Deserialize)]
        #[serde(default, rename_all = "camelCase")]
        struct Start {
            entity_ids: Vec<String>,
        }
        let start: Start = payload(req)?;
        if start.entity_ids.iter().any(|id| self.camera(id).is_some()) {
            return Err(ApiError::not_supported("webcam firmware updates are not supported"));
        }
        // F-PAI-09: G HUB's "Update receiver firmware" (`SET_FIRMWARE_DEVICE
        // {receiverId}`, then the same DFU flow): no firmware is written.
        let receivers = crate::db::lock(&self.receivers);
        if start.entity_ids.iter().any(|id| receivers.iter().any(|r| r.id == *id)) {
            return Err(ApiError::not_supported(
                "receiver firmware updates are not supported: Open G HUB never writes firmware",
            ));
        }
        Err(ApiError::no_such_path())
    }

    /// F-CAM-11: the camera's orientation, NOT_SUPPORTED for models that
    /// do not report it.
    async fn webcam_orientation(&self, p: &PathParams) -> ApiResult<Option<AnyPayload>> {
        let cam = self.uvc_camera(p)?;
        let path = cam.info.path.clone();
        let mode = blocking(move || crate::webcam::read_orientation(&path))
            .await?
            .ok_or_else(|| ApiError::not_supported("this webcam does not report its orientation"))?;
        Ok(Some(AnyPayload::new(webcam("Webcam.Orientation").to_string(), object(json!({ "orientation": mode })))))
    }
}

#[cfg(test)]
mod tests {
    use super::{bool_message, broadcast_mode_key, ROUTES};

    /// Protobuf's JSON form of `{value}`: G HUB's StreamCam answered an
    /// empty `Webcam.BroadcastMode` (broadcast mode off).
    #[test]
    fn broadcast_mode_payloads() {
        assert!(bool_message(false).is_empty());
        assert_eq!(bool_message(true).get("value"), Some(&serde_json::Value::Bool(true)));
        assert_eq!(broadcast_mode_key("CAMERA.streamcam.1.ABCD0001"), "ogh/webcam/CAMERA.streamcam.1.ABCD0001/broadcastMode");
    }

    /// The renderer's paths (`YK`, `XK`, `QK`, `$K` constants and the show
    /// mode notification), once each.
    #[test]
    fn routes_are_ghub_paths() {
        let paths: Vec<_> = ROUTES.iter().map(|(p, _)| *p).collect();
        for p in [
            "/uvc/%(id)s/global/settings",
            "/uvc/%(id)s/showmode/settings",
            "/uvc/showmode/notification",
            "/uvc/%(id)s/microphone/enable",
            "/uvc/%(id)s/microphone/settings",
        ] {
            assert_eq!(paths.iter().filter(|x| **x == p).count(), 1, "{p}");
        }
    }
}
