//! Hosts of a multi-host device in its settings (F-PAI-05), from the
//! agent's G HUB routes: `/hosts_info/<id>/current` and `/ble`
//! (`devices.HostInfo {hostIndex, status, busType}`, `{}` for an empty
//! answer), `/bluetooth` (`wireless.BluetoothHost {hosts: [{name}]}`).
//!
//! As in G HUB's "Bluetooth pairing" section, the Bluetooth host can be
//! forgotten (after a confirmation) unless it is the host in use: `SET
//! /hosts_info/<id>/remove` with the `ble` `HostInfo`.

use serde_json::{json, Value};

/// How a host is reached (`HostInfo.busType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Bus {
    #[default]
    Unknown,
    /// LIGHTSPEED / Unifying receiver (`EQUAD`).
    Receiver,
    Usb,
    Bluetooth,
}

impl Bus {
    fn of(name: &str) -> Self {
        match name {
            "EQUAD" => Self::Receiver,
            "USB" => Self::Usb,
            "BT" | "BLE" => Self::Bluetooth,
            _ => Self::Unknown,
        }
    }

    /// Label key (G HUB's connection type strings).
    pub fn label_key(self) -> &'static str {
        match self {
            Self::Unknown => "CONNECTION_TYPE_WIRELESS",
            Self::Receiver => "CONNECTION_TYPE_LIGHTSPEED",
            Self::Usb => "CONNECTION_TYPE_USB",
            Self::Bluetooth => "CONNECTION_TYPE_BLUETOOTH",
        }
    }
}

/// One host slot (`HostInfo`, proto3: absent members are defaults).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HostSlot {
    /// 0-based slot (shown 1-based).
    pub index: u32,
    pub paired: bool,
    pub bus: Bus,
}

impl HostSlot {
    /// Slot of a `HostInfo` answer; `None` for `{}` (G HUB keeps `null`).
    pub fn of(v: &Value) -> Option<Self> {
        let m = v.as_object()?;
        if !m.keys().any(|k| k != "@type") {
            return None;
        }
        Some(Self {
            index: m.get("hostIndex").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).unwrap_or(0),
            paired: m.get("status").and_then(Value::as_str) == Some("PAIRED"),
            bus: m.get("busType").and_then(Value::as_str).map_or(Bus::Unknown, Bus::of),
        })
    }

    /// Number shown to the user.
    pub fn number(self) -> u32 {
        self.index + 1
    }
}

/// What the device settings show.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Hosts {
    /// Host in use.
    pub current: Option<HostSlot>,
    /// Bluetooth host slot.
    pub ble: Option<HostSlot>,
    /// Names of the paired Bluetooth hosts.
    pub names: Vec<String>,
}

impl Hosts {
    /// State from the three answers.
    pub fn of(current: Option<&Value>, ble: Option<&Value>, bluetooth: Option<&Value>) -> Self {
        let names = bluetooth
            .and_then(|v| v.get("hosts"))
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|h| h.get("name").and_then(Value::as_str))
                    .filter(|n| !n.is_empty())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        Self { current: current.and_then(HostSlot::of), ble: ble.and_then(HostSlot::of), names }
    }

    /// The Bluetooth host slot, when a host is paired in it.
    pub fn paired_ble(&self) -> Option<HostSlot> {
        self.ble.filter(|b| b.paired)
    }

    /// G HUB's rule: the paired Bluetooth host can be forgotten unless it is
    /// the host in use.
    pub fn can_forget(&self) -> bool {
        self.paired_ble().is_some_and(|b| self.current.is_none_or(|c| c.index != b.index))
    }

    /// The Bluetooth host was forgotten: shown as an empty slot.
    pub fn forgotten(&mut self) {
        if let Some(b) = self.ble.as_mut() {
            b.paired = false;
        }
        self.names.clear();
    }
}

/// `SET /hosts_info/<id>/remove` payload: the `HostInfo` of slot `index`.
pub fn remove_payload(index: u32) -> Value {
    json!({ "hostIndex": index, "status": "PAIRED" })
}

#[cfg(test)]
mod tests {
    use super::{remove_payload, Bus, HostSlot, Hosts};
    use serde_json::json;

    #[test]
    fn slots_from_host_info() {
        assert_eq!(HostSlot::of(&json!({"@type": "x"})), None, "empty answer");
        let s = HostSlot::of(&json!({"hostIndex": 1, "status": "PAIRED", "busType": "BLE"})).unwrap();
        assert_eq!(s, HostSlot { index: 1, paired: true, bus: Bus::Bluetooth });
        assert_eq!(s.number(), 2);
        let s = HostSlot::of(&json!({"status": "PAIRED", "busType": "EQUAD"})).unwrap();
        assert_eq!((s.index, s.bus.label_key()), (0, "CONNECTION_TYPE_LIGHTSPEED"));
        assert!(!HostSlot::of(&json!({"busType": "BT"})).unwrap().paired);
    }

    /// Forgetting follows G HUB: a paired Bluetooth host other than the
    /// host in use.
    #[test]
    fn forget_rules() {
        let current = json!({"status": "PAIRED", "busType": "EQUAD"});
        let ble = json!({"hostIndex": 1, "status": "PAIRED", "busType": "BLE"});
        let names = json!({"hosts": [{"name": "Laptop"}, {"name": ""}]});
        let mut h = Hosts::of(Some(&current), Some(&ble), Some(&names));
        assert_eq!(h.names, ["Laptop"]);
        assert!(h.can_forget());
        let on_bt = Hosts::of(Some(&json!({"hostIndex": 1, "status": "PAIRED"})), Some(&ble), None);
        assert!(!on_bt.can_forget(), "connected through it");
        assert!(Hosts::of(None, Some(&ble), None).can_forget(), "host in use unknown");
        h.forgotten();
        assert!(!h.can_forget() && h.paired_ble().is_none() && h.names.is_empty());
        assert!(!Hosts::of(Some(&current), Some(&json!({})), None).can_forget());
        assert_eq!(remove_payload(1), json!({"hostIndex": 1, "status": "PAIRED"}));
    }
}
