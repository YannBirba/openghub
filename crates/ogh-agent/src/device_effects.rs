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
//! lists 0x8071 RgbEffects.
//!
//! The transfer of an effect into the device's memory (0x8071) and the
//! reading of its slots are not known: both routes answer NOT_SUPPORTED,
//! and a save also reports G HUB's `FAILED` event so the renderer does not
//! wait. Nothing is claimed to be on the device that is not.

use ogh_hid::features::ids;
use ogh_protocol::{AnyPayload, PathParams, Request, TypeUrl, Verb};
use serde::Deserialize;
use serde_json::json;

use crate::agent::Inner;
use crate::api::{device_id, payload, require_feature};
use crate::error::{ApiError, ApiResult};

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct MetadataInterface {
    id: String,
}

/// `software_lighting.DeviceSave`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct DeviceSave {
    metadata_interface: MetadataInterface,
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
        match (tpl, &req.verb) {
            ("/lighting/%(id)s/custom/effects", &Verb::Get) => Err(ApiError::not_supported(
                "reading the effect slots of the device is not supported (HID++ 0x8071 slots not known)",
            )),
            ("/lighting/%(id)s/custom/effect/save", &Verb::Set) => {
                let save: DeviceSave = payload(req)?;
                self.publish(
                    &req.path,
                    TypeUrl::logi("software_lighting", "DeviceSave.Event"),
                    &json!({
                        "deviceId": dev.info.id,
                        "effectUid": save.metadata_interface.id,
                        "state": "FAILED",
                        "error": "UNKNOWN",
                        "progress": 0,
                    }),
                );
                Err(ApiError::not_supported(
                    "saving an effect to the device is not supported (HID++ 0x8071 transfer not known)",
                ))
            }
            // SUBSCRIBE / UNSUBSCRIBE of the save path.
            _ => Ok(None),
        }
    }
}
