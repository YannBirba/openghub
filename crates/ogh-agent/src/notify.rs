//! System notifications (F-NOT-07), as G HUB: the agent broadcasts
//! `/notifications` `{messageKey, data, timeout: {seconds}}` (G HUB's
//! tray process subscribes, translates `messageKey` and fills `{KEY}`
//! from `data`), and our tray shows them as OS notifications (Windows
//! balloon / toast, `org.freedesktop.Notifications` on Linux).
//!
//! Keys used: `OSD_DPI_CHANGED` (`DPI`), `OSD_BATTERY_LOW` and
//! `OSD_BATTERY_CRITICAL` (`DEVICE`), strings of G HUB's catalogues.

use ogh_hid::features::battery::{Battery, Charge};
use ogh_protocol::{AnyPayload, Broadcast, TypeUrl};
use serde_json::{json, Map, Value};

use crate::agent::Inner;
use crate::locale::{tr, Table};

/// Broadcast path.
pub(crate) const PATH: &str = "/notifications";
/// How long a notification stays.
const TIMEOUT_S: u64 = 5;

/// `/notifications` body.
pub(crate) fn payload(key: &str, data: &[(&str, String)]) -> Value {
    let data: Map<String, Value> = data.iter().map(|(k, v)| ((*k).to_owned(), json!(v))).collect();
    json!({ "messageKey": key, "data": data, "timeout": { "seconds": TIMEOUT_S } })
}

/// English text of the keys the agent sends (when no catalogue is found).
fn fallback(key: &str) -> &'static str {
    match key {
        "OSD_DPI_CHANGED" => "Device DPI set to {DPI}",
        "OSD_BATTERY_LOW" => "{DEVICE} battery is low!",
        "OSD_BATTERY_CRITICAL" => "{DEVICE} battery is critically low!",
        _ => "",
    }
}

/// Text of a `/notifications` body in catalogue `t` (empty if unknown).
pub(crate) fn text(t: &Table, body: &Value) -> String {
    let Some(key) = body["messageKey"].as_str() else { return String::new() };
    let mut s = tr(t, key, fallback(key));
    if let Some(data) = body["data"].as_object() {
        for (k, v) in data {
            s = s.replace(&format!("{{{k}}}"), v.as_str().unwrap_or_default());
        }
    }
    s
}

/// Battery alert of `b`: `OSD_BATTERY_CRITICAL` when the device says so or
/// at 5 % or less, `OSD_BATTERY_LOW` at 15 % or less; none while charging.
/// HYPOTHESIS: G HUB's thresholds are not observed.
pub(crate) fn battery_alert(b: &Battery) -> Option<&'static str> {
    if matches!(b.charge, Charge::Charging | Charge::Full) {
        return None;
    }
    match b.percent {
        _ if b.critical => Some("OSD_BATTERY_CRITICAL"),
        Some(p) if p <= 5 => Some("OSD_BATTERY_CRITICAL"),
        Some(p) if p <= 15 => Some("OSD_BATTERY_LOW"),
        _ => None,
    }
}

impl Inner {
    /// Broadcasts notification `key` with its `data`.
    pub(crate) fn notify(&self, key: &str, data: &[(&str, String)]) {
        tracing::info!(key, "notification");
        if let Ok(p) = AnyPayload::pack(&TypeUrl::logi("notifications", "Notification"), &payload(key, data)) {
            self.bus.publish(Broadcast::new(PATH, Some(p)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_and_alerts() {
        let fr = crate::locale::table("fr-FR");
        let body = payload("OSD_BATTERY_LOW", &[("DEVICE", "G502 LIGHTSPEED".into())]);
        assert_eq!(text(&fr, &body), "Le niveau de batterie du dispositif G502 LIGHTSPEED est faible!");
        assert_eq!(text(&Table::default(), &payload("OSD_DPI_CHANGED", &[("DPI", "1600".into())])), "Device DPI set to 1600");
        assert_eq!(body["timeout"]["seconds"], 5);
        let b = |percent, critical, charge| Battery { percent, critical, charge };
        assert_eq!(battery_alert(&b(Some(50), false, Charge::Discharging)), None);
        assert_eq!(battery_alert(&b(Some(12), false, Charge::Discharging)), Some("OSD_BATTERY_LOW"));
        assert_eq!(battery_alert(&b(Some(4), false, Charge::Discharging)), Some("OSD_BATTERY_CRITICAL"));
        assert_eq!(battery_alert(&b(None, true, Charge::Discharging)), Some("OSD_BATTERY_CRITICAL"));
        assert_eq!(battery_alert(&b(Some(4), false, Charge::Charging)), None);
    }
}
