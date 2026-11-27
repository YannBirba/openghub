//! Battery of wireless devices (F-BAT-01): `GET /battery/<id>/state` and
//! the `/battery/state/changed` broadcast, in G HUB's
//! `logi.protocol.wireless.Battery` form (fields read in lghub_agent.exe:
//! deviceId, percentage, charging, fullyCharged, criticalLevel,
//! batteryStateOfChargeSupport…). Devices without a battery feature answer
//! `NO_SUCH_PATH`, like G HUB for the wired G502.
//!
//! The level is read on attach and then every [`POLL`]: a battery moves
//! slowly, and one HID++ request per minute and device costs nothing.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use ogh_hid::features::battery::{Battery, Charge};
use ogh_model::device::Capabilities;
use ogh_protocol::{AnyPayload, Broadcast, TypeUrl};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::agent::Inner;
use crate::devices::Connected;
use crate::error::ApiResult;

/// Broadcast path of level changes.
pub(crate) const PATH_CHANGED: &str = "/battery/state/changed";
/// Polling period.
const POLL: Duration = Duration::from_secs(60);

/// F-BAT-02: body of `/battery/<id>/sleep_timer`, G HUB's
/// `logi.protocol.devices.SleepTimer` (descriptor in lghub_agent.exe:
/// `shutdown` = 1, `shallow` = 2, `deep` = 3, all uint32), in minutes
/// ("Backing up shutdown timer value of %d minutes"). G HUB's renderer
/// (`SET_SLEEP_TIMER`) sends the whole message back with `shutdown` changed;
/// its simple mode offers 0 (never) / 5 / 15 / 30 / 60 min, its advanced mode
/// 0 / 1 / 2 / 5 / 10 / 15 / 30.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct SleepTimer {
    pub shutdown: u32,
    pub shallow: u32,
    pub deep: u32,
}

/// Capabilities under which G HUB's renderer shows a sleep timer
/// (`capabilities.sleepTimer || powerOffTimer`, with `advancedSleepTimer` /
/// `autoSleep` choosing the option list).
const SLEEP_TIMER_CAPABILITIES: [&str; 4] = ["sleepTimer", "advancedSleepTimer", "powerOffTimer", "autoSleep"];

/// `true` when the device announces a sleep timer.
///
/// G HUB drives it through the Centurion feature 0x0108 AutoSleep
/// (`feature_c0108_auto_sleep`: getSleepTimer / setSleepTimer /
/// getSleepState), which only Centurion devices (headsets) have; no HID++ 2.0
/// feature of the devices Open G HUB drives carries a sleep timer, so Open G
/// HUB announces none of these capabilities.
pub(crate) fn has_sleep_timer(caps: &Capabilities) -> bool {
    SLEEP_TIMER_CAPABILITIES
        .iter()
        .any(|k| caps.extra.get(*k).and_then(Value::as_bool) == Some(true))
}

/// Reads the battery of `dev` (`None`: no battery).
pub(crate) async fn read(dev: &Connected) -> ApiResult<Option<Battery>> {
    if !dev.info.capabilities.has_battery_status {
        return Ok(None);
    }
    Ok(dev.worker.call(|d| d.battery()).await??)
}

/// `wireless.Battery` body (proto3: false / zero members omitted).
pub(crate) fn payload(device_id: &str, b: &Battery) -> Value {
    let mut v = json!({ "deviceId": device_id });
    if let Some(p) = b.percent {
        v["percentage"] = json!(p);
        v["batteryStateOfChargeSupport"] = json!("STATE_OF_CHARGE_SUPPORTED");
    } else {
        v["batteryStateOfChargeSupport"] = json!("STATE_OF_CHARGE_NOT_SUPPORTED");
    }
    if b.charge == Charge::Charging {
        v["charging"] = json!(true);
    }
    if b.charge == Charge::Full {
        v["fullyCharged"] = json!(true);
    }
    if b.charge == Charge::Error {
        v["chargingError"] = json!(true);
    }
    if b.critical {
        v["criticalLevel"] = json!(true);
    }
    v
}

fn publish(inner: &Inner, device_id: &str, b: &Battery) {
    crate::db::lock(&inner.battery_levels)
        .insert(device_id.to_owned(), (b.percent, b.charge == Charge::Charging));
    let url = TypeUrl::logi("wireless", "Battery");
    if let Ok(p) = AnyPayload::pack(&url, &payload(device_id, b)) {
        inner.bus.publish(Broadcast::new(PATH_CHANGED, Some(p)));
    }
}

/// The "low battery notifications" setting (on unless turned off).
fn low_battery_notifications(inner: &Inner) -> bool {
    inner.db.read(|c| c.setting::<bool>("low_battery_notifications_enabled")).unwrap_or(true)
}

/// Reads every battery now and then every [`POLL`], announcing changes
/// and low levels (F-NOT-07).
pub(crate) async fn poll_task(inner: Arc<Inner>, mut stop: tokio::sync::watch::Receiver<bool>) {
    let mut last: HashMap<String, Battery> = HashMap::new();
    // F-NOT-07: alert already given per device (once per descent).
    let mut alerted: HashMap<String, &'static str> = HashMap::new();
    loop {
        for dev in inner.devices.connected_handles() {
            match read(&dev).await {
                Ok(Some(b)) => {
                    let alert = crate::notify::battery_alert(&b);
                    inner.low_battery_reading(&dev, alert.is_some()).await;
                    let before = alerted.get(&dev.info.id).copied();
                    let worse = alert.is_some() && alert != before && before != Some("OSD_BATTERY_CRITICAL");
                    if worse && low_battery_notifications(&inner) {
                        inner.notify_device(
                            &dev.info.device_model,
                            alert.unwrap_or_default(),
                            &[("DEVICE", dev.info.display_name.clone())],
                        );
                    }
                    match alert {
                        Some(a) if worse => {
                            alerted.insert(dev.info.id.clone(), a);
                        }
                        Some(_) => {}
                        None => {
                            alerted.remove(&dev.info.id);
                        }
                    }
                    if last.get(&dev.info.id) != Some(&b) {
                        publish(&inner, &dev.info.id, &b);
                        last.insert(dev.info.id.clone(), b);
                    }
                }
                Ok(None) => {}
                Err(e) => tracing::debug!(id = %dev.info.id, "battery not read: {e}"),
            }
        }
        last.retain(|id, _| inner.devices.get(id).is_ok());
        crate::db::lock(&inner.battery_levels).retain(|id, _| inner.devices.get(id).is_ok());
        tokio::select! {
            _ = tokio::time::sleep(POLL) => {}
            _ = inner.battery_poke.notified() => {}
            _ = stop.changed() => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// F-BAT-02: G HUB's `SleepTimer` (proto3: zero members omitted) and
    /// the capabilities that announce it.
    #[test]
    fn sleep_timer_format_and_capability() {
        let t: SleepTimer = serde_json::from_value(json!({"shutdown": 15, "deep": 30})).unwrap();
        assert_eq!(t, SleepTimer { shutdown: 15, shallow: 0, deep: 30 });
        let mut caps = Capabilities::default();
        assert!(!has_sleep_timer(&caps));
        caps.extra.insert("sleepTimer".into(), json!(false));
        assert!(!has_sleep_timer(&caps), "G502 HERO: announced false");
        caps.extra.insert("powerOffTimer".into(), json!(true));
        assert!(has_sleep_timer(&caps));
    }

    #[test]
    fn payload_like_g_hub() {
        let b = Battery { percent: Some(64), critical: false, charge: Charge::Discharging };
        assert_eq!(
            payload("dev00000001", &b),
            json!({"deviceId": "dev00000001", "percentage": 64, "batteryStateOfChargeSupport": "STATE_OF_CHARGE_SUPPORTED"})
        );
        let c = Battery { percent: None, critical: true, charge: Charge::Charging };
        let v = payload("d", &c);
        assert_eq!((v["charging"].clone(), v["criticalLevel"].clone()), (json!(true), json!(true)));
        assert_eq!(v["batteryStateOfChargeSupport"], "STATE_OF_CHARGE_NOT_SUPPORTED");
    }
}
