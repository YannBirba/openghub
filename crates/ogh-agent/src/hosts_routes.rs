//! Hosts of a multi-host device (F-PAI-05), G HUB's `/hosts_info/<id>/*`
//! routes (paths in its renderer and agent, messages in its agent's
//! descriptors):
//!
//! * `current` (`GET_CURRENT_HOST_INFO`) and `ble` (`GET_BLE_HOST_INFO`):
//!   `devices.HostInfo {hostIndex, status (EMPTY_SLOT / PAIRED), busType
//!   (INVALID / EQUAD / USB / BT / BLE)}`. The renderer reads both for a
//!   device with `hasWirelessInterface` and shows "Bluetooth pairing":
//!   a "forget" button when `ble.status` is `PAIRED`, disabled while
//!   `current.hostIndex` is the Bluetooth host.
//! * `remove` (`REMOVE_HOST`): `SET` with the `ble` `HostInfo` as payload,
//!   then the renderer reads `ble` again.
//! * `bluetooth`: `wireless.BluetoothHost {hosts: [{name, address}]}`, read
//!   by the renderer with `capabilities.wirelessSupport.btHostInfo`.
//!
//! Open G HUB reads them from HID++ 0x1815 HostsInfo (0x1814 ChangeHost
//! alone gives the current host), see [`ogh_hid::features::hosts`]. A
//! device without either answers NO_SUCH_PATH, like G HUB for the G502
//! (corpus).
//!
//! HYPOTHESES: `hostIndex` is the device's 0-based slot; `ble` is the first
//! paired Bluetooth slot (else the first Bluetooth slot, else empty);
//! `bluetooth` lists the names of the paired Bluetooth hosts (G HUB fills
//! it from the headsets' Centurion 0x0305 BtHostInfo, not public; no
//! address is known here). G HUB's answer to `remove` was not observed:
//! nothing is returned, and the new `current`, `ble` and `bluetooth` are
//! published on their paths.

use ogh_hid::features::hosts::{Bus, Host, Summary};
use ogh_hid::features::ids;
use ogh_protocol::{AnyPayload, PathParams, Request, TypeUrl};
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::agent::Inner;
use crate::api::{device_id, payload};
use crate::devices::Connected;
use crate::error::{ApiError, ApiResult};

/// `(template, verbs)` of these routes (letters of the main route table).
pub(crate) const ROUTES: &[(&str, &str)] = &[
    ("/hosts_info/%(id)s/current", "GU"),
    ("/hosts_info/%(id)s/ble", "GU"),
    ("/hosts_info/%(id)s/bluetooth", "GU"),
    ("/hosts_info/%(id)s/remove", "S"),
];

/// Capability member of a device with host slots (G HUB's
/// `Capabilities.host_infos`).
pub const CAP_HOST_INFOS: &str = "hostInfos";
/// Capability member of a device whose hosts can be forgotten (G HUB's
/// `Capabilities.host_removal_support`).
pub const CAP_HOST_REMOVAL: &str = "hostRemovalSupport";

fn host_info_url() -> TypeUrl {
    TypeUrl::logi("devices", "HostInfo")
}

fn bluetooth_host_url() -> TypeUrl {
    TypeUrl::logi("wireless", "BluetoothHost")
}

/// `devices.HostInfo` of a slot (proto3: default values omitted).
pub fn host_info_body(index: u8, paired: bool, bus: Bus) -> Value {
    let mut m = Map::new();
    if index != 0 {
        m.insert("hostIndex".into(), json!(index));
    }
    if paired {
        m.insert("status".into(), json!("PAIRED"));
    }
    if bus != Bus::Invalid {
        m.insert("busType".into(), json!(bus.name()));
    }
    Value::Object(m)
}

/// `current`: the host in use (its slot when 0x1815 lists it).
pub fn current_body(s: &Summary, list: &[Host]) -> Value {
    match list.get(usize::from(s.current)) {
        Some(h) => host_info_body(h.index, h.paired, h.bus),
        None => host_info_body(s.current, true, Bus::Invalid),
    }
}

/// The Bluetooth slot shown by G HUB (see the module docs).
pub fn bluetooth_slot(list: &[Host]) -> Option<&Host> {
    list.iter()
        .find(|h| h.paired && h.bus.is_bluetooth())
        .or_else(|| list.iter().find(|h| h.bus.is_bluetooth()))
}

/// `ble`.
pub fn ble_body(list: &[Host]) -> Value {
    bluetooth_slot(list).map_or_else(|| json!({}), |h| host_info_body(h.index, h.paired, h.bus))
}

/// `bluetooth`: the named, paired Bluetooth hosts.
pub fn bluetooth_body(list: &[Host]) -> Value {
    let hosts: Vec<Value> = list
        .iter()
        .filter(|h| h.paired && h.bus.is_bluetooth() && !h.name.is_empty())
        .map(|h| json!({ "name": h.name }))
        .collect();
    if hosts.is_empty() {
        json!({})
    } else {
        json!({ "hosts": hosts })
    }
}

/// `remove` payload: the `HostInfo` to forget (other members ignored).
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct HostRef {
    host_index: u32,
}

fn has_hosts(dev: &Connected) -> bool {
    dev.probe.identity.features.iter().any(|f| matches!(f.id, ids::HOSTS_INFO | ids::CHANGE_HOST))
}

impl Inner {
    /// Answers a route of [`ROUTES`].
    pub(crate) async fn hosts_route(&self, tpl: &str, req: &Request, p: &PathParams) -> ApiResult<Option<AnyPayload>> {
        let dev = self.devices.get(device_id(p)?)?;
        if !has_hosts(&dev) {
            return Err(ApiError::no_such_path());
        }
        if tpl == "/hosts_info/%(id)s/remove" {
            return self.remove_host(&dev, req).await;
        }
        let (s, list) = dev.worker.call(|d| d.hosts()).await??;
        let (url, body) = match tpl {
            "/hosts_info/%(id)s/current" => (host_info_url(), current_body(&s, &list)),
            "/hosts_info/%(id)s/ble" => (host_info_url(), ble_body(&list)),
            _ => (bluetooth_host_url(), bluetooth_body(&list)),
        };
        Ok(Some(AnyPayload::pack(&url, &body)?))
    }

    /// `REMOVE_HOST`: forgets a paired host other than the one in use.
    async fn remove_host(&self, dev: &Connected, req: &Request) -> ApiResult<Option<AnyPayload>> {
        let HostRef { host_index } = payload(req)?;
        let host = u8::try_from(host_index).map_err(|_| ApiError::invalid_arg(format!("bad host index {host_index}")))?;
        let removable = dev.info.capabilities.extra.get(CAP_HOST_REMOVAL).and_then(Value::as_bool) == Some(true);
        if !removable {
            return Err(ApiError::not_supported("this device does not announce host removal"));
        }
        // Safety: the removal function (HYPOTHESIS: 0x1815 fn 6) is not in
        // any public spec; until it is checked on a real device, only a
        // simulated one is changed (a wrong command could unpair a host).
        if self.devices.sim_handle(&dev.info.id).is_none() {
            return Err(ApiError::not_supported(
                "forgetting a host is only enabled on the simulator until its HID++ command is verified",
            ));
        }
        let (s, list) = dev.worker.call(|d| d.hosts()).await??;
        if !list.get(usize::from(host)).is_some_and(|h| h.paired) {
            return Err(ApiError::invalid_arg(format!("no host paired in slot {host}")));
        }
        if host == s.current {
            return Err(ApiError::invalid_arg("the host in use cannot be forgotten"));
        }
        dev.worker.call(move |d| d.delete_host(host)).await??;
        tracing::info!(id = %dev.info.id, host, "host forgotten");
        let (s, list) = dev.worker.call(|d| d.hosts()).await??;
        let id = &dev.info.id;
        self.publish(&format!("/hosts_info/{id}/current"), host_info_url(), &current_body(&s, &list));
        self.publish(&format!("/hosts_info/{id}/ble"), host_info_url(), &ble_body(&list));
        self.publish(&format!("/hosts_info/{id}/bluetooth"), bluetooth_host_url(), &bluetooth_body(&list));
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::{ble_body, bluetooth_body, current_body, host_info_body};
    use ogh_hid::features::hosts::{Bus, Host, Summary};
    use serde_json::json;

    fn host(index: u8, paired: bool, bus: Bus, name: &str) -> Host {
        Host { index, paired, bus, name: name.into() }
    }

    #[test]
    fn host_info_omits_defaults() {
        assert_eq!(host_info_body(0, false, Bus::Invalid), json!({}));
        assert_eq!(host_info_body(1, true, Bus::Ble), json!({"hostIndex": 1, "status": "PAIRED", "busType": "BLE"}));
    }

    /// The current host, the Bluetooth slot (paired first) and the names of
    /// the paired Bluetooth hosts.
    #[test]
    fn current_ble_and_bluetooth_bodies() {
        let list = [
            host(0, true, Bus::Equad, ""),
            host(1, false, Bus::Bluetooth, ""),
            host(2, true, Bus::Ble, "Laptop"),
        ];
        let s = Summary { capabilities: 0x0B, count: 3, current: 2 };
        assert_eq!(current_body(&s, &list), json!({"hostIndex": 2, "status": "PAIRED", "busType": "BLE"}));
        assert_eq!(ble_body(&list), json!({"hostIndex": 2, "status": "PAIRED", "busType": "BLE"}));
        assert_eq!(bluetooth_body(&list), json!({"hosts": [{"name": "Laptop"}]}));
        let unpaired = [host(0, true, Bus::Equad, ""), host(1, false, Bus::Bluetooth, "")];
        assert_eq!(ble_body(&unpaired), json!({"hostIndex": 1, "busType": "BT"}));
        assert_eq!(bluetooth_body(&unpaired), json!({}));
        assert_eq!(ble_body(&[]), json!({}));
        // 0x1814 only: the host in use without its slot.
        let s = Summary { capabilities: 0, count: 2, current: 1 };
        assert_eq!(current_body(&s, &[]), json!({"hostIndex": 1, "status": "PAIRED"}));
    }
}
