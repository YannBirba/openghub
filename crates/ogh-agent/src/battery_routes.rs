//! Battery, charging and audio-pairing routes of G HUB that Open G HUB
//! answers without driving the hardware behind them (paths in G HUB's
//! renderer and agent, messages in its agent's descriptors, conformance
//! corpus: G502 and G213 answer NO_SUCH_PATH for all of them).
//!
//! * F-BAT-04 `/multibattery/<id>/<type>/state` (GET for each
//!   `capabilities.multiBatterySupport.components[].type`, LEFT_EARBUD /
//!   RIGHT_EARBUD): `wireless.Battery` with `componentType`, from G HUB's
//!   `multi_battery_manager` (earbuds, Centurion protocol, not public).
//!   `OSD_MULTI_BATTERY_*` notifications come from it too: nothing to show.
//! * F-BAT-06 low power mode: `SET_LOW_POWER_MODE` →
//!   `/audio/<id>/power_mode_control` `audio.BasePowerMode
//!   {isStandbyModeEnabled}` with `capabilities.hasEuPowerModeControl`
//!   (Centurion 0x0115 EUPowerModeControl, a headset base); charge capping
//!   `SET_CHARGE_CAPPING_STATUS` → `/battery/<id>/eco_mode`
//!   `wireless.BatteryEcoMode {state: INVALID_STATE / DISABLED / ENABLED}`
//!   with `capabilities.hasBatteryEcoMode` (Centurion 0x0618
//!   HeadsetBatterySaver). Neither feature is public: NOT_SUPPORTED for a
//!   device announcing the capability, NO_SUCH_PATH otherwise.
//! * F-BAT-05 POWERPLAY (`isChargePad()` devices in G HUB):
//!   `/charge_pad/<id>/paired_device` (`devices.DevicePair {receiverId,
//!   pairedId}`, GET and SUBSCRIBE), `/charge_pad/<id>/charge_control`
//!   (`devices.ChargeControl {value}`, `SET_CHARGE_CONTROL`, GET and
//!   SUBSCRIBE) and `/charge_pad/<id>/pairing_disconnect`
//!   (`SET_PAIRING_DISCONNECT`, no payload). Open G HUB knows the pad as a
//!   receiver (F-PAI-02): `<id>` is its receiver id, the paired device is
//!   the one behind it, and "disconnect" unpairs it (register 0xB2, as
//!   `REMOVE /receivers/pair`). Charge control is HID++ 0x1010
//!   ChargingControl, named by Solaar without its functions:
//!   NOT_SUPPORTED. The charge state itself is the mouse's battery
//!   (`/battery/<id>/state`, `charging` while on the pad).
//! * F-PAI-06 `/centurion/<id>/{start,stop}_pairing`
//!   (`PAIRING_TOOL_START/STOP_AUDIO_PAIRING`, renderer GET, and SUBSCRIBE
//!   on `start_pairing`): pairing of Centurion headsets, a protocol Open
//!   G HUB does not speak; no supported device is one: NO_SUCH_PATH.
//!
//! HYPOTHESES: the POWERPLAY is the receiver of type `LS_HYBRID` in the
//! pairing table; a pad without a paired device answers `{receiverId}`
//! only; NOT_SUPPORTED for a capability G HUB would drive (no such device
//! was observed).

use ogh_protocol::{AnyPayload, PathParams, Request, TypeUrl, Verb};
use serde_json::{json, Value};

use crate::agent::Inner;
use crate::api::device_id;
use crate::error::{ApiError, ApiResult};
use crate::receivers::Receiver;

/// `(template, verbs)` of these routes (letters of the main route table).
pub(crate) const ROUTES: &[(&str, &str)] = &[
    ("/multibattery/%(id)s/%(type)s/state", "G"),
    ("/battery/%(id)s/eco_mode", "GS"),
    ("/audio/%(id)s/power_mode_control", "GS"),
    (PAIRED_DEVICE, "GU"),
    (CHARGE_CONTROL, "GSU"),
    ("/charge_pad/%(id)s/pairing_disconnect", "S"),
    ("/centurion/%(id)s/start_pairing", "GU"),
    ("/centurion/%(id)s/stop_pairing", "G"),
];

const PAIRED_DEVICE: &str = "/charge_pad/%(id)s/paired_device";
const CHARGE_CONTROL: &str = "/charge_pad/%(id)s/charge_control";

/// Whether `tpl` is addressed by a POWERPLAY's receiver id.
pub(crate) fn is_charge_pad_route(tpl: &str) -> bool {
    tpl.starts_with("/charge_pad/")
}

/// Whether a receiver product id is a POWERPLAY pad (HYPOTHESIS, see the
/// module docs).
pub(crate) fn is_charge_pad(pid: u16) -> bool {
    crate::pairing::receiver(pid).is_some_and(|r| r.kind == "LS_HYBRID")
}

/// `devices.DevicePair` of a pad and the first device paired with it.
pub fn device_pair_body(receiver_id: &str, paired: Option<&str>) -> Value {
    match paired {
        Some(id) => json!({ "receiverId": receiver_id, "pairedId": id }),
        None => json!({ "receiverId": receiver_id }),
    }
}

/// Whether the device's capability `name` is announced (`true`, or an
/// object with entries).
fn announces(caps: &ogh_model::device::Capabilities, name: &str) -> bool {
    match caps.extra.get(name) {
        Some(Value::Bool(b)) => *b,
        Some(Value::Object(m)) => m.values().any(|v| v.as_array().is_some_and(|a| !a.is_empty())),
        _ => false,
    }
}

impl Inner {
    /// The POWERPLAY pad with receiver id `id`.
    pub(crate) fn charge_pad(&self, id: &str) -> Option<Receiver> {
        crate::db::lock(&self.receivers).iter().find(|r| r.id == id && is_charge_pad(r.hid.pid)).cloned()
    }

    /// `/charge_pad/<id>/paired_device` of pad `r`.
    pub(crate) fn charge_pad_pair(&self, r: &Receiver) -> Value {
        let paired = self.paired_of(r).into_iter().next().map(|(_, id)| id);
        device_pair_body(&r.id, paired.as_deref())
    }

    /// Announces the paired device of pad `r` (pairing changes).
    pub(crate) fn publish_charge_pad(&self, r: &Receiver) {
        if is_charge_pad(r.hid.pid) {
            let path = format!("/charge_pad/{}/paired_device", r.id);
            self.publish(&path, TypeUrl::logi("devices", "DevicePair"), &self.charge_pad_pair(r));
        }
    }

    /// Answers a route of [`ROUTES`].
    pub(crate) async fn battery_route(&self, tpl: &str, req: &Request, p: &PathParams) -> ApiResult<Option<AnyPayload>> {
        let id = device_id(p)?;
        if is_charge_pad_route(tpl) {
            return self.charge_pad_route(tpl, req, id).await;
        }
        let dev = self.devices.get(id)?;
        let caps = &dev.info.capabilities;
        match tpl {
            "/multibattery/%(id)s/%(type)s/state" if announces(caps, "multiBatterySupport") => {
                Err(ApiError::not_supported("multi-battery state: the earbuds' battery protocol is not public"))
            }
            "/battery/%(id)s/eco_mode" if announces(caps, "hasBatteryEcoMode") => Err(ApiError::not_supported(
                "charge capping: Centurion feature 0x0618 HeadsetBatterySaver is not public",
            )),
            "/audio/%(id)s/power_mode_control" if announces(caps, "hasEuPowerModeControl") => Err(
                ApiError::not_supported("low power mode: Centurion feature 0x0115 EUPowerModeControl is not public"),
            ),
            _ => Err(ApiError::no_such_path()),
        }
    }

    /// F-BAT-05 (see the module docs). Another device id: NO_SUCH_PATH.
    async fn charge_pad_route(&self, tpl: &str, req: &Request, id: &str) -> ApiResult<Option<AnyPayload>> {
        let Some(r) = self.charge_pad(id) else {
            // Another receiver, or a device: no pad there.
            if !crate::db::lock(&self.receivers).iter().any(|r| r.id == id) {
                self.devices.get(id)?;
            }
            return Err(ApiError::no_such_path());
        };
        match tpl {
            PAIRED_DEVICE => Ok(Some(AnyPayload::pack(&TypeUrl::logi("devices", "DevicePair"), &self.charge_pad_pair(&r))?)),
            CHARGE_CONTROL => Err(ApiError::not_supported(if req.verb == Verb::Set {
                "POWERPLAY charging cannot be switched: HID++ 0x1010 ChargingControl is not public"
            } else {
                "POWERPLAY charging state: HID++ 0x1010 ChargingControl is not public"
            })),
            _ => {
                let open = r.open.clone().ok_or_else(|| ApiError::not_supported("receiver not opened"))?;
                let (_, device) = self
                    .paired_of(&r)
                    .into_iter()
                    .next()
                    .ok_or_else(|| ApiError::invalid_arg(format!("no device is paired with {}", r.id)))?;
                self.unpair(&r, open, &device).await?;
                Ok(None)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{announces, device_pair_body, is_charge_pad, is_charge_pad_route, ROUTES};
    use serde_json::json;

    #[test]
    fn pads_and_their_pair() {
        assert!(is_charge_pad(0xC53A), "POWERPLAY");
        assert!(!is_charge_pad(0xC539) && !is_charge_pad(0xC52B));
        assert_eq!(device_pair_body("rcv00000000", None), json!({"receiverId": "rcv00000000"}));
        assert_eq!(
            device_pair_body("rcv00000000", Some("dev00000001")),
            json!({"receiverId": "rcv00000000", "pairedId": "dev00000001"})
        );
        let pads = ROUTES.iter().filter(|(t, _)| is_charge_pad_route(t)).count();
        assert_eq!(pads, 3);
    }

    #[test]
    fn capabilities_are_announced_by_value() {
        let caps = |v: serde_json::Value| serde_json::from_value::<ogh_model::device::Capabilities>(v).unwrap();
        assert!(!announces(&caps(json!({})), "hasBatteryEcoMode"));
        assert!(!announces(&caps(json!({"hasBatteryEcoMode": false})), "hasBatteryEcoMode"));
        assert!(announces(&caps(json!({"hasBatteryEcoMode": true})), "hasBatteryEcoMode"));
        assert!(!announces(&caps(json!({"multiBatterySupport": {}})), "multiBatterySupport"));
        let earbuds = json!({"multiBatterySupport": {"components": [{"type": "LEFT_EARBUD", "id": 1}]}});
        assert!(announces(&caps(earbuds), "multiBatterySupport"));
    }
}
