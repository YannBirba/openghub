//! Wireless receivers (F-PAI-02): `GET /receivers/list` and the
//! `/receivers/state/changed` broadcast, in G HUB's
//! `logi.protocol.devices.Receiver.Info(.List)` form (fields read in
//! lghub_agent.exe: id, pid, state, pairingSlots, deviceType, receiverType
//! LEGACY / LS1 / LS2 / LS_HYBRID, receiverModel, displayName,
//! activeInterfaces[{type, id, pid, path, serialNumber, pairingSlots}],
//! pairedDevices).
//!
//! Pairing (F-PAI-04, from G HUB's renderer): `SET /receivers/pair`
//! `{receiverId, method}` (method 1 = normal, 3 = force) opens the
//! receiver's pairing lock; `REMOVE /receivers/pair` `{receiverId,
//! deviceId}` unpairs. The progress is the receiver's `pairingState`
//! (`BEGIN_PAIRING`, `IN_PROGRESS`, `SUCCESS`, `FAILURE_TIMEOUT`,
//! `FAILURE_INCOMPATIBLE`, `FAILURE_UNKNOWN`) in `/receivers/state/changed`.
//!
//! HYPOTHESES (not observed: no receiver on the recording machine): the
//! receiver type of each product id, `pairedDevices` keyed by slot with the
//! device id as value, the display names.

use std::sync::Arc;
use std::time::Duration;

use ogh_hid::receiver::{LockStatus, PairingError};
use ogh_hid::transport::DeviceInfo as HidInfo;
use ogh_protocol::{AnyPayload, Broadcast, Request, TypeUrl};
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::agent::{Inner, OpenReceiver};
use crate::error::{ApiError, ApiResult};

/// Pairing window opened by `SET /receivers/pair`, in seconds.
const PAIRING_WINDOW_S: u8 = 30;

/// Broadcast path.
pub(crate) const PATH_CHANGED: &str = "/receivers/state/changed";

/// A receiver seen this session.
#[derive(Clone)]
pub(crate) struct Receiver {
    pub id: String,
    pub hid: HidInfo,
    /// Opens a new handle on the receiver (absent in unit tests).
    pub open: Option<Arc<OpenReceiver>>,
    /// G HUB `pairingState` of the current or last pairing.
    pub pairing: Option<&'static str>,
    /// A device connected while the lock was open.
    pub paired_new: bool,
}

/// `SET` / `REMOVE /receivers/pair` payload.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct PairPayload {
    receiver_id: String,
    device_id: String,
}

/// Bolt receivers pair with a passkey through other registers.
fn pairs_with_register(pid: u16) -> bool {
    pid != 0xC548
}

/// G HUB receiver type, display name and device type of a product id:
/// from the pairing table (F-PAI-03) when it knows the receiver.
fn kind(pid: u16) -> (&'static str, &'static str, &'static str) {
    if let Some(r) = crate::pairing::receiver(pid) {
        return (r.kind.as_str(), r.display_name.as_str(), r.device_type.as_str());
    }
    match pid {
        0xC54D => ("LS2", "LIGHTSPEED Receiver", "MOUSE"),
        0xC548 => ("LEGACY", "Bolt Receiver", "ADAPTER"),
        0xC534 => ("LEGACY", "Nano Receiver", "ADAPTER"),
        _ => ("LEGACY", "Unifying Receiver", "ADAPTER"),
    }
}

/// `Receiver.Info` of `r`; `paired` = `(slot, device id)`.
pub(crate) fn info(r: &Receiver, state: &str, paired: &[(u8, String)]) -> Value {
    let (receiver_type, name, device_type) = kind(r.hid.pid);
    let devices: Map<String, Value> = paired.iter().map(|(slot, id)| (slot.to_string(), json!(id))).collect();
    let mut v = json!({
        "id": r.id,
        "pid": r.hid.pid,
        "state": state,
        "pairingSlots": 6,
        "deviceType": device_type,
        "receiverType": receiver_type,
        "receiverModel": format!("{:04x}", r.hid.pid),
        "displayName": name,
        "activeInterfaces": [{
            "type": "HIDIO",
            "id": r.id,
            "pid": r.hid.pid,
            "path": r.hid.path,
            "pairingSlots": 6,
        }],
        "pairedDevices": devices,
    });
    if let Some(serial) = r.hid.serial.as_ref().filter(|s| !s.is_empty()) {
        v["activeInterfaces"][0]["serialNumber"] = json!(serial);
    }
    if let Some(state) = r.pairing {
        v["pairingState"] = json!(state);
    }
    v
}

/// `GET /receivers/compatible_devices` payload.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct CompatibilityQuery {
    receiver_id: String,
    device_model: String,
    method: u32,
}

impl Inner {
    /// F-PAI-03, G HUB's `Pairing.Compatibility`: the models a receiver
    /// takes (`receiverId`), or the connected receivers a model pairs with
    /// (`deviceModel`).
    pub(crate) fn compatible_devices(&self, req: &Request) -> ApiResult<Value> {
        // Without payload G HUB answers this, not the generic "Wrong payload
        // format!" (corpus `get__receivers__compatible_devices`).
        if req.payload.is_none() {
            return Err(ApiError::invalid_arg("Invalid Compatible Devices Request"));
        }
        let q: CompatibilityQuery = crate::api::payload(req)?;
        let method = if q.method == 0 { crate::pairing::METHOD_STANDARD } else { q.method };
        let receivers = crate::db::lock(&self.receivers).clone();
        if !q.receiver_id.is_empty() {
            let r = receivers
                .iter()
                .find(|r| r.id == q.receiver_id)
                .ok_or_else(|| ApiError::invalid_arg("Invalid Compatible Devices Request"))?;
            let devices: Vec<Value> =
                crate::pairing::compatible(r.hid.pid, method).into_iter().map(crate::pairing::device_entry).collect();
            return Ok(json!({ "receiverId": r.id, "method": method, "resultDevices": devices }));
        }
        let m = crate::pairing::models()
            .iter()
            .find(|m| m.model_id == q.device_model)
            .ok_or_else(|| ApiError::invalid_arg("Invalid Compatible Devices Request"))?;
        let fits: Vec<Value> = receivers
            .iter()
            .filter(|r| crate::pairing::receiver(r.hid.pid).is_some_and(|rm| crate::pairing::pairs_with(m, rm, method)))
            .map(|r| {
                let (kind, name, device_type) = kind(r.hid.pid);
                json!({ "id": r.id, "pid": r.hid.pid, "receiverType": kind, "displayName": name, "deviceType": device_type })
            })
            .collect();
        Ok(json!({ "deviceModel": m.model_id, "method": method, "resultReceivers": fits }))
    }

    /// Devices registered behind receiver `r`, by slot.
    pub(crate) fn paired_of(&self, r: &Receiver) -> Vec<(u8, String)> {
        let mut out: Vec<(u8, String)> = (1..=6u8)
            .filter_map(|slot| {
                let path = crate::devices::paired_path(&r.hid.path, slot);
                Some((slot, self.devices.id_of_path(&path)?))
            })
            .collect();
        out.sort_unstable();
        out
    }

    /// F-HOM-11, `GET /devices/subdevices/list {id}`: the renderer stores
    /// `payload.subdevicesInfo` as the parent's `globalSettings.subDevices`
    /// and reads `id` (and `type` as a fallback name) of each entry. A
    /// device without children answers the bare `Subdevice.List` (corpus,
    /// G502 / StreamCam). HYPOTHESIS: a receiver id lists the devices
    /// paired behind it as `{id, type, parentId}` (no receiver nor wheel on
    /// the recording machine, the entry form is inferred from the renderer).
    pub(crate) fn subdevices_of(&self, id: &str) -> Value {
        let Some(r) = crate::db::lock(&self.receivers).iter().find(|r| r.id == id).cloned() else {
            return json!({});
        };
        let list: Vec<Value> = self
            .paired_of(&r)
            .into_iter()
            .filter_map(|(_, dev)| {
                let c = self.devices.get(&dev).ok()?;
                Some(json!({ "id": dev, "type": c.info.device_type, "parentId": r.id }))
            })
            .collect();
        if list.is_empty() {
            json!({})
        } else {
            json!({ "subdevicesInfo": list })
        }
    }

    /// `Receiver.Info.List` of the connected receivers.
    pub(crate) fn receivers_list(&self) -> Value {
        let list: Vec<Value> = crate::db::lock(&self.receivers)
            .iter()
            .map(|r| info(r, "ACTIVE", &self.paired_of(r)))
            .collect();
        if list.is_empty() {
            json!({})
        } else {
            json!({ "receiverInfos": list })
        }
    }

    /// Announces receiver `r` (and the device paired with a POWERPLAY pad,
    /// F-BAT-05).
    fn announce(&self, r: &Receiver) {
        self.publish_receiver(&info(r, "ACTIVE", &self.paired_of(r)));
        self.publish_charge_pad(r);
    }

    fn publish_receiver(&self, v: &Value) {
        let url = TypeUrl::logi("devices", "Receiver.Info");
        if let Ok(p) = AnyPayload::pack(&url, v) {
            self.bus.publish(Broadcast::new(PATH_CHANGED, Some(p)));
        }
    }

    /// Records receiver `hid` (once) and announces it.
    pub(crate) fn receiver_arrived(&self, hid: &HidInfo, open: Option<Arc<OpenReceiver>>) {
        let r = {
            let mut list = crate::db::lock(&self.receivers);
            if list.iter().any(|r| r.hid.path == hid.path) {
                return;
            }
            let n = (0..).find(|n| !list.iter().any(|r| r.id == format!("rcv{n:08}"))).unwrap_or(0);
            let r = Receiver { id: format!("rcv{n:08}"), hid: hid.clone(), open, pairing: None, paired_new: false };
            list.push(r.clone());
            r
        };
        tracing::info!(id = %r.id, pid = format!("{:04X}", r.hid.pid), "receiver attached");
        self.announce(&r);
    }

    /// Paired devices changed: the receiver's entry is announced again.
    pub(crate) fn receiver_changed(&self, path: &str) {
        let r = crate::db::lock(&self.receivers).iter().find(|r| r.hid.path == path).cloned();
        if let Some(r) = r {
            self.announce(&r);
        }
    }

    /// Updates receiver `path` with `f` and announces it.
    fn update_receiver(&self, path: &str, f: impl FnOnce(&mut Receiver)) {
        let r = {
            let mut list = crate::db::lock(&self.receivers);
            let Some(r) = list.iter_mut().find(|r| r.hid.path == path) else { return };
            f(r);
            r.clone()
        };
        self.announce(&r);
    }

    /// `SET` / `REMOVE /receivers/pair` (F-PAI-04).
    pub(crate) async fn receiver_pair(self: &Arc<Self>, req: &Request) -> ApiResult<Option<AnyPayload>> {
        let p: PairPayload = crate::api::payload(req)?;
        let r = crate::db::lock(&self.receivers)
            .iter()
            .find(|r| r.id == p.receiver_id)
            .cloned()
            .ok_or_else(|| ApiError::invalid_arg(format!("no receiver '{}'", p.receiver_id)))?;
        let open = r.open.clone().ok_or_else(|| ApiError::not_supported("receiver not opened"))?;
        if !pairs_with_register(r.hid.pid) {
            return Err(ApiError::not_supported("Bolt pairing is not supported"));
        }
        let remove = req.verb == ogh_protocol::Verb::Remove;
        // F-PAI-01: no device given: the pairing in progress is cancelled
        // (the receiver's lock closes).
        if remove && p.device_id.is_empty() {
            tracing::info!(receiver = %r.id, "pairing cancelled");
            run_on(open, ogh_hid::receiver::stop_pairing).await?;
            self.update_receiver(&r.hid.path, |r| r.pairing = None);
            return Ok(None);
        }
        if remove {
            self.unpair(&r, open, &p.device_id).await?;
            return Ok(None);
        }
        tracing::info!(receiver = %r.id, "pairing lock opened");
        self.update_receiver(&r.hid.path, |r| {
            r.pairing = Some("BEGIN_PAIRING");
            r.paired_new = false;
        });
        if let Err(e) = run_on(open, |ch| ogh_hid::receiver::start_pairing(ch, PAIRING_WINDOW_S)).await {
            self.update_receiver(&r.hid.path, |r| r.pairing = Some("FAILURE_UNKNOWN"));
            return Err(e);
        }
        // A receiver that never reports the lock closing still ends the
        // attempt.
        let (me, path) = (self.clone(), r.hid.path.clone());
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(u64::from(PAIRING_WINDOW_S) + 5)).await;
            me.update_receiver_if(&path, |r| matches!(r.pairing, Some("BEGIN_PAIRING" | "IN_PROGRESS")), |r| {
                r.pairing = Some(if r.paired_new { "SUCCESS" } else { "FAILURE_TIMEOUT" });
            });
        });
        Ok(None)
    }

    /// Unpairs `device_id` from receiver `r` (F-PAI-04, and F-BAT-05's
    /// "disconnect" of a POWERPLAY pad) and detaches it.
    pub(crate) async fn unpair(&self, r: &Receiver, open: Arc<OpenReceiver>, device_id: &str) -> ApiResult<()> {
        let slot = self
            .paired_of(r)
            .into_iter()
            .find(|(_, id)| id == device_id)
            .map(|(slot, _)| slot)
            .ok_or_else(|| ApiError::invalid_arg(format!("'{device_id}' is not paired to {}", r.id)))?;
        tracing::info!(receiver = %r.id, slot, device = %device_id, "unpairing");
        run_on(open, move |ch| ogh_hid::receiver::unpair(ch, slot)).await?;
        self.detach(device_id);
        self.update_receiver(&r.hid.path, |r| r.pairing = None);
        Ok(())
    }

    fn update_receiver_if(&self, path: &str, cond: impl Fn(&Receiver) -> bool, f: impl FnOnce(&mut Receiver)) {
        let hit = crate::db::lock(&self.receivers).iter().any(|r| r.hid.path == path && cond(r));
        if hit {
            self.update_receiver(path, f);
        }
    }

    /// Lock status notification (`0x4A`) of receiver `path`.
    pub(crate) fn pairing_lock(&self, path: &str, l: LockStatus) {
        tracing::info!(%path, open = l.open, error = l.error, "pairing lock");
        self.update_receiver_if(path, |r| r.pairing.is_some(), |r| {
            r.pairing = Some(if l.open {
                "IN_PROGRESS"
            } else {
                match PairingError::from_code(l.error) {
                    None if r.paired_new => "SUCCESS",
                    None | Some(PairingError::Timeout) => "FAILURE_TIMEOUT",
                    Some(PairingError::Unsupported) => "FAILURE_INCOMPATIBLE",
                    Some(_) => "FAILURE_UNKNOWN",
                }
            });
        });
    }

    /// A device connected to receiver `path`: counted as the newly paired
    /// one while the lock is open.
    pub(crate) fn pairing_connected(&self, path: &str) {
        let mut list = crate::db::lock(&self.receivers);
        if let Some(r) = list.iter_mut().find(|r| r.hid.path == path) {
            if matches!(r.pairing, Some("BEGIN_PAIRING" | "IN_PROGRESS")) {
                r.paired_new = true;
            }
        }
    }

    /// Forgets the receivers whose path is not in `present`, announcing
    /// them `ABSENT`.
    pub(crate) fn receivers_gone(&self, present: &[&str]) {
        let gone: Vec<Receiver> = {
            let mut list = crate::db::lock(&self.receivers);
            let (gone, kept) = list.drain(..).partition(|r| !present.contains(&r.hid.path.as_str()));
            *list = kept;
            gone
        };
        for r in gone {
            tracing::info!(id = %r.id, "receiver detached");
            self.publish_receiver(&info(&r, "ABSENT", &[]));
        }
    }
}

/// Runs `f` on a new handle of the receiver (blocking I/O off the runtime).
async fn run_on<F>(open: Arc<OpenReceiver>, f: F) -> ApiResult<()>
where
    F: FnOnce(&mut ogh_hid::hidpp::Channel) -> ogh_hid::Result<()> + Send + 'static,
{
    tokio::task::spawn_blocking(move || {
        let t = open()?;
        let mut ch = ogh_hid::hidpp::Channel::new(t, ogh_hid::receiver::RECEIVER_INDEX);
        f(&mut ch)
    })
    .await
    .map_err(|e| ApiError::runtime(format!("receiver task: {e}")))?
    .map_err(ApiError::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn receiver_info_form() {
        let mut r = Receiver {
            id: "rcv00000000".into(),
            hid: ogh_hid::sim::SimReceiver::info(),
            open: None,
            pairing: None,
            paired_new: false,
        };
        let v = info(&r, "ACTIVE", &[(1, "dev00000000".into())]);
        assert!(v.get("pairingState").is_none());
        r.pairing = Some("IN_PROGRESS");
        assert_eq!(info(&r, "ACTIVE", &[])["pairingState"], "IN_PROGRESS");
        assert!(!pairs_with_register(0xC548) && pairs_with_register(0xC539));
        assert_eq!((v["receiverType"].as_str(), v["pid"].as_u64()), (Some("LS1"), Some(0xC539)));
        assert_eq!(v["pairedDevices"]["1"], "dev00000000");
        assert_eq!(v["activeInterfaces"][0]["path"], "sim:receiver");
        assert_eq!(kind(0xC547).0, "LS2");
        assert_eq!(kind(0xC53A), ("LS_HYBRID", "POWERPLAY", "MOUSE"));
        assert_eq!(kind(0xC541).2, "KEYBOARD");
        assert_eq!(kind(0xC52B).1, "Unifying Receiver");
    }
}
