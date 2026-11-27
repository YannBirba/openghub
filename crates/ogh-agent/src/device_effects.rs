//! Effects saved to a device's memory slots (F-LGT-22): G HUB's
//! `/lighting/<id>/custom/effect/save` and `/lighting/<id>/custom/effects`.
//!
//! Formats from G HUB (renderer `resources/app.asar`, messages of
//! `lghub_agent.exe`):
//! * `SET /lighting/<id>/custom/effect/save software_lighting.DeviceSave
//!   {effectSlot, metadataInterface: {id, metadata}}` (action
//!   `SAVE_EFFECT_TO_DEVICE`: `id` is the saved effect, `metadata` the
//!   `values` of its first preset);
//! * the renderer subscribes to the same path and follows
//!   `software_lighting.DeviceSave.Event {deviceId, effectUid, state
//!   (PREPARING, DOWNLOADING, DOWNLOADED, ABORTED, FAILED), error (NONE,
//!   UNKNOWN, NOT_ENOUGH_MEMORY, INVALID_EFFECT, INVALID_EFFECT_PARAMS,
//!   DEVICE_TIMEOUT), progress}`; on `DOWNLOADED` it reads
//! * `GET /lighting/<id>/custom/effects` → `firmware_lighting.Effects`, one
//!   `CUSTOM` effect per slot with `customParams {slot, name, softwareId…}`
//!   (a slot without `name` is free).
//!
//! Only devices with these slots answer: G HUB gives `NO_SUCH_PATH` for the
//! G502 HERO (conformance corpus). HYPOTHESIS: a device has slots when it
//! lists 0x8071 RgbEffects; their number (G HUB's
//! `lightingSupport…customEffects.slots`) is not known, [`SLOTS`] here.
//!
//! HYPOTHESIS: the transfer of the effect into the device's memory (0x8071)
//! is not known: Open G HUB keeps the slots itself (settings) and writes
//! nothing to the device; the events go PREPARING → DOWNLOADING →
//! DOWNLOADED at once. The answer to the `SET` is empty (not observed).

use ogh_hid::features::ids;
use ogh_protocol::{AnyPayload, PathParams, Request, TypeUrl, Verb};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::agent::Inner;
use crate::api::{device_id, pack, payload, require_feature};
use crate::error::{ApiError, ApiResult};

/// Memory slots of a device (HYPOTHESIS).
pub(crate) const SLOTS: u32 = 4;

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct MetadataInterface {
    id: String,
    metadata: Value,
}

/// `software_lighting.DeviceSave`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct DeviceSave {
    effect_slot: u32,
    metadata_interface: MetadataInterface,
}

fn event_url() -> TypeUrl {
    TypeUrl::logi("software_lighting", "DeviceSave.Event")
}

/// A `DeviceSave.Event`.
fn event(device: &str, uid: &str, state: &str, error: &str, progress: u32) -> Value {
    json!({"deviceId": device, "effectUid": uid, "state": state, "error": error, "progress": progress})
}

/// The `CUSTOM` effect listed for `slot` (`saved`: what it holds).
fn slot_effect(slot: u32, saved: Option<&Value>) -> Value {
    let mut params = json!({"slot": slot});
    if let Some(s) = saved {
        params["name"] = s["name"].clone();
        params["softwareId"] = s["softwareId"].clone();
    }
    json!({"id": "CUSTOM", "zoneType": "ZONE_ALL", "persistent": true, "customParams": params})
}

impl Inner {
    /// `/lighting/<id>/custom/effect/save` and `/lighting/<id>/custom/effects`.
    pub(crate) fn device_effect_route(
        &self,
        tpl: &str,
        req: &Request,
        p: &PathParams,
    ) -> ApiResult<Option<AnyPayload>> {
        let dev = self.devices.get(device_id(p)?)?;
        require_feature(&dev, ids::RGB_EFFECTS)?;
        let id = dev.info.id.clone();
        let key = format!("devices/{}/custom_effects", dev.info.device_signature);
        let stored = || {
            self.db
                .read(|c| c.setting::<Vec<Value>>(&key))
                .unwrap_or_default()
        };
        match (tpl, &req.verb) {
            ("/lighting/%(id)s/custom/effects", &Verb::Get) => {
                let saved = stored();
                let effects: Vec<Value> = (0..SLOTS)
                    .map(|slot| slot_effect(slot, saved.iter().find(|s| s["slot"] == slot)))
                    .collect();
                pack(
                    TypeUrl::logi("firmware_lighting", "Effects"),
                    &json!({ "effects": effects }),
                )
            }
            ("/lighting/%(id)s/custom/effect/save", &Verb::Set) => {
                let DeviceSave {
                    effect_slot,
                    metadata_interface: m,
                } = payload(req)?;
                let uid = m.id;
                let failed = |error: &str, what: String| {
                    self.publish(
                        &req.path,
                        event_url(),
                        &event(&id, &uid, "FAILED", error, 0),
                    );
                    Err(ApiError::invalid_arg(what))
                };
                let Some(name) = self.effect_name(&uid) else {
                    return failed("INVALID_EFFECT", format!("effect '{uid}' not found"));
                };
                if effect_slot >= SLOTS {
                    return failed("NOT_ENOUGH_MEMORY", format!("no slot {effect_slot}"));
                }
                self.publish(
                    &req.path,
                    event_url(),
                    &event(&id, &uid, "PREPARING", "NONE", 0),
                );
                let entry = json!({"slot": effect_slot, "name": name, "softwareId": uid, "metadata": m.metadata});
                self.db.write(|c| {
                    let mut all: Vec<Value> = c.setting(&key).unwrap_or_default();
                    all.retain(|s| s["slot"] != effect_slot);
                    all.push(entry);
                    c.set_setting_value(&key, Value::Array(all));
                });
                self.publish(
                    &req.path,
                    event_url(),
                    &event(&id, &uid, "DOWNLOADING", "NONE", 100),
                );
                self.publish(
                    &req.path,
                    event_url(),
                    &event(&id, &uid, "DOWNLOADED", "NONE", 100),
                );
                tracing::info!(device = %id, slot = effect_slot, effect = %uid, "effect kept in a device slot");
                Ok(None)
            }
            // SUBSCRIBE / UNSUBSCRIBE of the save path.
            _ => Ok(None),
        }
    }
}
