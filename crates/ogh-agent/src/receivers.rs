//! Wireless receivers (F-PAI-02): `GET /receivers/list` and the
//! `/receivers/state/changed` broadcast, in G HUB's
//! `logi.protocol.devices.Receiver.Info(.List)` form (fields read in
//! lghub_agent.exe: id, pid, state, pairingSlots, deviceType, receiverType
//! LEGACY / LS1 / LS2 / LS_HYBRID, receiverModel, displayName,
//! activeInterfaces[{type, id, pid, path, serialNumber, pairingSlots}],
//! pairedDevices).
//!
//! HYPOTHESES (not observed: no receiver on the recording machine): the
//! receiver type of each product id, `pairedDevices` keyed by slot with the
//! device id as value, the display names.

use ogh_hid::transport::DeviceInfo as HidInfo;
use ogh_protocol::{AnyPayload, Broadcast, TypeUrl};
use serde_json::{json, Map, Value};

use crate::agent::Inner;

/// Broadcast path.
pub(crate) const PATH_CHANGED: &str = "/receivers/state/changed";

/// A receiver seen this session.
#[derive(Debug, Clone)]
pub(crate) struct Receiver {
    pub id: String,
    pub hid: HidInfo,
}

/// G HUB receiver type and display name of a product id.
fn kind(pid: u16) -> (&'static str, &'static str) {
    match pid {
        0xC539 | 0xC53A | 0xC53D | 0xC53F => ("LS1", "LIGHTSPEED Receiver"),
        0xC541 | 0xC545 | 0xC547 | 0xC54D => ("LS2", "LIGHTSPEED Receiver"),
        0xC548 => ("LEGACY", "Bolt Receiver"),
        0xC534 => ("LEGACY", "Nano Receiver"),
        _ => ("LEGACY", "Unifying Receiver"),
    }
}

/// `Receiver.Info` of `r`; `paired` = `(slot, device id)`.
pub(crate) fn info(r: &Receiver, state: &str, paired: &[(u8, String)]) -> Value {
    let (receiver_type, name) = kind(r.hid.pid);
    let devices: Map<String, Value> = paired.iter().map(|(slot, id)| (slot.to_string(), json!(id))).collect();
    let mut v = json!({
        "id": r.id,
        "pid": r.hid.pid,
        "state": state,
        "pairingSlots": 6,
        "deviceType": "ADAPTER",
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
    v
}

impl Inner {
    /// Devices registered behind receiver `r`, by slot.
    fn paired_of(&self, r: &Receiver) -> Vec<(u8, String)> {
        let mut out: Vec<(u8, String)> = (1..=6u8)
            .filter_map(|slot| {
                let path = crate::devices::paired_path(&r.hid.path, slot);
                Some((slot, self.devices.id_of_path(&path)?))
            })
            .collect();
        out.sort_unstable();
        out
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

    fn publish_receiver(&self, v: &Value) {
        let url = TypeUrl::logi("devices", "Receiver.Info");
        if let Ok(p) = AnyPayload::pack(&url, v) {
            self.bus.publish(Broadcast::new(PATH_CHANGED, Some(p)));
        }
    }

    /// Records receiver `hid` (once) and announces it.
    pub(crate) fn receiver_arrived(&self, hid: &HidInfo) {
        let r = {
            let mut list = crate::db::lock(&self.receivers);
            if list.iter().any(|r| r.hid.path == hid.path) {
                return;
            }
            let n = (0..).find(|n| !list.iter().any(|r| r.id == format!("rcv{n:08}"))).unwrap_or(0);
            let r = Receiver { id: format!("rcv{n:08}"), hid: hid.clone() };
            list.push(r.clone());
            r
        };
        tracing::info!(id = %r.id, pid = format!("{:04X}", r.hid.pid), "receiver attached");
        self.publish_receiver(&info(&r, "ACTIVE", &self.paired_of(&r)));
    }

    /// Paired devices changed: the receiver's entry is announced again.
    pub(crate) fn receiver_changed(&self, path: &str) {
        let r = crate::db::lock(&self.receivers).iter().find(|r| r.hid.path == path).cloned();
        if let Some(r) = r {
            self.publish_receiver(&info(&r, "ACTIVE", &self.paired_of(&r)));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn receiver_info_form() {
        let r = Receiver { id: "rcv00000000".into(), hid: ogh_hid::sim::SimReceiver::info() };
        let v = info(&r, "ACTIVE", &[(1, "dev00000000".into())]);
        assert_eq!((v["receiverType"].as_str(), v["pid"].as_u64()), (Some("LS1"), Some(0xC539)));
        assert_eq!(v["pairedDevices"]["1"], "dev00000000");
        assert_eq!(v["activeInterfaces"][0]["path"], "sim:receiver");
        assert_eq!(kind(0xC547).0, "LS2");
        assert_eq!(kind(0xC52B).1, "Unifying Receiver");
    }
}
