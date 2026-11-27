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

/// Battery level asked by the `BATTERY_LIFE` card (F-ASG-09), `LEVEL`
/// like `42%`: G HUB's home tooltip string, reused (no OSD string exists).
pub(crate) const BATTERY_LEVEL: &str = "HOME_TOOLTIP_BATTERY_LEVEL";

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
        BATTERY_LEVEL => "Battery Level: {LEVEL}",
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

/// Settings key of a device model's notification preferences (F-NOT-08).
pub(crate) fn device_settings_key(model: &str) -> String {
    format!("notifications/devices/{model}")
}

/// G HUB's per-device notification settings of `model`, everything on
/// (the renderer's own default when `/notifications/devices/config`
/// answers nothing).
pub(crate) fn device_settings_default(model: &str) -> Value {
    json!({
        "deviceModel": model,
        "desktopNotifications": {
            "disabled": false,
            "equalizerDisabled": false,
            "surroundSoundDisabled": false,
            "firmwareUpdateDisabled": false,
            "quarantineDisabled": false,
        },
        "audioPromptNotifications": { "disabled": false, "batteryDisabled": false },
    })
}

/// `stored` overlaid on `base`, member by member, objects merged deeply.
pub(crate) fn merge(base: &mut Value, stored: &Value) {
    match (base, stored) {
        (Value::Object(b), Value::Object(s)) => {
            for (k, v) in s {
                match b.get_mut(k) {
                    Some(slot) if slot.is_object() && v.is_object() => merge(slot, v),
                    _ => {
                        b.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        (b, s) => *b = s.clone(),
    }
}

impl Inner {
    /// Per-device notification settings of `model` (defaults overlaid
    /// with what was stored).
    pub(crate) fn device_notification_settings(&self, model: &str) -> Value {
        let mut doc = device_settings_default(model);
        if let Some(saved) = self.db.read(|c| c.settings.get(&device_settings_key(model)).cloned()) {
            merge(&mut doc, &saved);
        }
        doc["deviceModel"] = json!(model);
        doc
    }

    /// Whether desktop notifications are allowed for device `model`
    /// (G HUB's `desktopNotifications.disabled`, F-NOT-08).
    pub(crate) fn device_notifications_enabled(&self, model: &str) -> bool {
        let saved = self.db.read(|c| c.settings.get(&device_settings_key(model)).cloned());
        !saved.is_some_and(|v| v["desktopNotifications"]["disabled"].as_bool() == Some(true))
    }

    /// Broadcasts notification `key` about device `model`, unless its
    /// notifications are turned off.
    pub(crate) fn notify_device(&self, model: &str, key: &str, data: &[(&str, String)]) {
        if self.device_notifications_enabled(model) {
            self.notify(key, data);
        } else {
            tracing::debug!(key, model, "notification muted for this device");
        }
    }

    /// Broadcasts notification `key` with its `data`.
    pub(crate) fn notify(&self, key: &str, data: &[(&str, String)]) {
        tracing::info!(key, "notification");
        let body = payload(key, data);
        // F-NOT-09: the native overlay, when the platform has one.
        self.show_osd(&body);
        if let Ok(p) = AnyPayload::pack(&TypeUrl::logi("notifications", "Notification"), &body) {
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
