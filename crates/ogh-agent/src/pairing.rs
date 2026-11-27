//! Pairable models and receiver compatibility (F-PAI-03), from
//! `assets/pairing.json`: facts read from G HUB's plain-text device
//! descriptions (receivers: product id, name, LIGHTSPEED generation,
//! mouse or keyboard, restricted; devices: model, name, product ids,
//! receiver generation, pairing gesture, force pairing, dedicated
//! receiver).
//!
//! Compatibility (HYPOTHESIS on the exact rule, observed fields only): a
//! model pairs with a receiver of the same generation (`LS_HYBRID`, the
//! POWERPLAY pad, takes `LS1` mice) and the same kind (mouse / keyboard);
//! a restricted receiver takes only the models naming it
//! (`receiverPid`), and such a model only that receiver. Method 3 (force
//! pairing) is offered to the models that have it.

use std::sync::OnceLock;

use serde::Deserialize;
use serde_json::{json, Value};

/// A receiver model.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReceiverModel {
    pub pid: u16,
    pub display_name: String,
    /// `LS1`, `LS2`, `LS_HYBRID`.
    #[serde(rename = "type")]
    pub kind: String,
    /// `MOUSE` or `KEYBOARD`.
    pub device_type: String,
    #[serde(default)]
    pub restricted: bool,
}

/// A wireless model that pairs with a receiver.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PairableModel {
    pub model_id: String,
    pub display_name: String,
    pub extended_display_name: String,
    #[serde(rename = "type")]
    pub device_type: String,
    #[serde(default)]
    pub slot_prefix: String,
    pub receiver_type: String,
    pub pairing_action: String,
    #[serde(default)]
    pub has_force_pairing: bool,
    /// The only receiver this model pairs with.
    #[serde(default)]
    pub receiver_pid: Option<u16>,
    /// Product ids (wired, wireless, Bluetooth).
    #[serde(default)]
    pub pids: Vec<u16>,
}

#[derive(Debug, Deserialize)]
struct Table {
    receivers: Vec<ReceiverModel>,
    devices: Vec<PairableModel>,
}

fn table() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| {
        serde_json::from_str(include_str!("../assets/pairing.json")).unwrap_or_else(|e| {
            tracing::error!("invalid pairing table: {e}");
            Table { receivers: Vec::new(), devices: Vec::new() }
        })
    })
}

/// Receiver model of a product id.
pub(crate) fn receiver(pid: u16) -> Option<&'static ReceiverModel> {
    table().receivers.iter().find(|r| r.pid == pid)
}

/// Every pairable model.
pub(crate) fn models() -> &'static [PairableModel] {
    &table().devices
}

/// The G HUB model of a product id (wired, wireless or Bluetooth).
pub(crate) fn model_for_pid(pid: u16) -> Option<&'static PairableModel> {
    models().iter().find(|m| m.pids.contains(&pid))
}

/// G HUB pairing method: standard.
pub(crate) const METHOD_STANDARD: u32 = 1;
/// G HUB pairing method: force pairing.
pub(crate) const METHOD_FORCE: u32 = 3;

/// Whether `m` pairs with receiver `r` by `method`.
pub(crate) fn pairs_with(m: &PairableModel, r: &ReceiverModel, method: u32) -> bool {
    let generation = m.receiver_type == r.kind || (r.kind == "LS_HYBRID" && m.receiver_type == "LS1");
    let kind = m.device_type == r.device_type;
    let dedicated = match m.receiver_pid {
        Some(pid) => pid == r.pid,
        None => !r.restricted,
    };
    let method_ok = method != METHOD_FORCE || m.has_force_pairing;
    generation && kind && dedicated && method_ok
}

/// Models receiver `pid` takes by `method` (none for an unknown receiver).
pub(crate) fn compatible(pid: u16, method: u32) -> Vec<&'static PairableModel> {
    receiver(pid).map_or_else(Vec::new, |r| models().iter().filter(|m| pairs_with(m, r, method)).collect())
}

/// `Pairing.Device` entry of `m`: `{modelInfo, pairingInfo, wirelessInfo}`,
/// every member present as G HUB sends it (corpus `get__devices__pairable`).
/// `thumbnail` is empty: no Logitech images (D-011). The `wirelessInfo`
/// flags are `false` for every model of `pairing.json`, as in G HUB's
/// answer (only the PRO 2 / PRO X 2 / PRO X R mice, not listed here, have
/// `supports2khz`).
pub(crate) fn device_entry(m: &PairableModel) -> Value {
    json!({
        "modelInfo": {
            "modelId": m.model_id,
            "displayName": m.display_name,
            "extendedDisplayName": m.extended_display_name,
            "type": m.device_type,
            "slotPrefix": m.slot_prefix,
            "thumbnail": "",
            "derivatives": [],
        },
        "pairingInfo": {
            "receiverType": m.receiver_type,
            "receiverPid": m.receiver_pid.unwrap_or(0),
            "pairingAction": m.pairing_action,
            "hasForcePairing": m.has_force_pairing,
        },
        "wirelessInfo": {
            "supports2khz": false,
            "supportsBluetooth": false,
            "wirelessDfu": false,
            "btHostInfo": false,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_and_rules() {
        assert_eq!(table().receivers.len(), 7);
        assert!(models().len() >= 16);
        let names = |pid, method| compatible(pid, method).iter().map(|m| m.model_id.as_str()).collect::<Vec<_>>();
        // LS1 mouse receiver: LS1 mice, not the keyboards, not the G305
        // (dedicated to C53F), not the LS2 mice.
        let c539 = names(0xC539, METHOD_STANDARD);
        assert!(c539.contains(&"g502_wireless") && c539.contains(&"g903_hero"), "{c539:?}");
        assert!(!c539.contains(&"g613") && !c539.contains(&"g305") && !c539.contains(&"pro_x_wireless_mouse"));
        // Restricted G304 / G305 receiver: only the G305.
        assert_eq!(names(0xC53F, METHOD_STANDARD), ["g305"]);
        // LS2 mouse receiver; force pairing only for the models that have it.
        assert!(names(0xC547, METHOD_STANDARD).contains(&"pro_x_wireless_mouse"));
        assert!(names(0xC547, METHOD_FORCE).iter().all(|m| ["pro_x_wireless_mouse", "g303_wireless"].contains(m)));
        // LS2 keyboard receiver: keyboards only.
        assert!(names(0xC541, METHOD_STANDARD).iter().all(|m| m.starts_with("g915")));
        // POWERPLAY (LS_HYBRID) takes LS1 mice.
        assert!(names(0xC53A, METHOD_STANDARD).contains(&"g703_hero"));
        assert!(names(0xC52B, METHOD_STANDARD).is_empty(), "unknown receiver");
        assert_eq!(receiver(0xC53D).map(|r| r.device_type.as_str()), Some("KEYBOARD"));
        assert_eq!(model_for_pid(0x407F).map(|m| m.model_id.as_str()), Some("g502_wireless"));
        assert_eq!(model_for_pid(0xC08D).map(|m| m.model_id.as_str()), Some("g502_wireless"));
        assert!(model_for_pid(0xC08B).is_none(), "wired G502 HERO: own template");
        let e = device_entry(models().iter().find(|m| m.model_id == "g915").unwrap());
        assert_eq!(e["pairingInfo"]["pairingAction"], "ACTION_LONG_PRESS_LIGHTSPEED");
    }
}
