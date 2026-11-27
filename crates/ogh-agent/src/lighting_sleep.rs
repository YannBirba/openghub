//! Lighting off after inactivity.
//!
//! * F-LGT-14 (G HUB's `/lighting/turn_off_for_inactivity`): while the
//!   global setting is on, the LED zones of every connected device go off
//!   once the user has not touched the keyboard or mouse for
//!   [`IDLE_AFTER`].
//! * F-LGT-17 (G HUB's `/lighting/%(id)s/power_saving`, message
//!   `firmware_lighting.Power.Saving`): a device whose stored settings
//!   carry `sleep: {seconds}` uses that delay instead (`0`: never), whatever
//!   the global setting. G HUB's renderer sends it from its "Turn off all
//!   lighting after" list (`SET_POWER_SAVING_SETTINGS`, 1/2/5/10/15 min or
//!   never).
//!
//! What each zone showed comes back at the next input.
//!
//! HYPOTHESIS: G HUB's global delay is not observed; 5 minutes here. The
//! idle time comes from the system (`ogh_input::idle`); where it is unknown
//! nothing happens. Not done: the power-saving *effect* (`inactivity`
//! delay, dimmed `brightness`, `firmwareEffects`) is only stored.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use ogh_hid::device::SavedZone;
use serde_json::Value;

use crate::agent::Inner;

/// Inactivity before the lights go off when only the global setting is on.
pub(crate) const IDLE_AFTER: Duration = Duration::from_secs(5 * 60);
/// Check period (a few seconds of delay to wake the lights is fine).
const POLL: Duration = Duration::from_secs(3);

/// Settings key of a device's `Power.Saving` document (by signature, as
/// the other per-device compatibility settings).
pub(crate) fn settings_key(signature: &str) -> String {
    format!("devices/{signature}/power_saving")
}

/// Delay set for a device by its `Power.Saving` document: `None` when the
/// document has no `sleep` member (the global setting decides),
/// `Some(None)` for "never", `Some(Some(delay))` otherwise.
pub(crate) fn device_delay(doc: Option<&Value>) -> Option<Option<Duration>> {
    let sleep = doc?.get("sleep")?;
    // A protobuf zero is omitted: `sleep: {}` means 0 s, i.e. never.
    let seconds = sleep.get("seconds").and_then(Value::as_u64).unwrap_or(0);
    Some((seconds > 0).then(|| Duration::from_secs(seconds)))
}

/// Delay after which a device's lights go off, `None`: they stay on.
pub(crate) fn effective_delay(global: bool, doc: Option<&Value>) -> Option<Duration> {
    device_delay(doc).unwrap_or(global.then_some(IDLE_AFTER))
}

/// What to do for an idle time and the current state (`asleep`).
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Step {
    Sleep,
    Wake,
    Stay,
}

pub(crate) fn step(delay: Option<Duration>, idle: Option<Duration>, asleep: bool) -> Step {
    match (delay, idle, asleep) {
        (Some(d), Some(i), false) if i >= d => Step::Sleep,
        (Some(_), Some(i), true) if i < POLL * 2 => Step::Wake,
        (None, _, true) => Step::Wake,
        _ => Step::Stay,
    }
}

async fn idle_time(inner: &Inner) -> Option<Duration> {
    let forced = *crate::db::lock(&inner.idle_override);
    match forced {
        Some(i) => Some(i),
        None => ogh_input::idle::idle_time().await,
    }
}

/// Runs until the agent stops.
pub(crate) async fn task(inner: Arc<Inner>, mut stop: tokio::sync::watch::Receiver<bool>) {
    let mut saved: HashMap<String, Vec<SavedZone>> = HashMap::new();
    loop {
        tokio::select! {
            () = tokio::time::sleep(POLL) => {}
            _ = stop.changed() => break,
        }
        // F-LGT-16: the shutdown effects own the lighting now.
        if inner.pc_shutting_down.load(std::sync::atomic::Ordering::SeqCst) {
            continue;
        }
        let devices: Vec<_> = inner
            .devices
            .connected_handles()
            .into_iter()
            .filter(|d| !d.probe.onboard_mode && !d.probe.zones.is_empty())
            .collect();
        let delays: HashMap<String, Option<Duration>> = inner.db.read(|c| {
            let global = c.setting::<bool>(crate::keys::LIGHTING_SLEEP).unwrap_or(false);
            devices
                .iter()
                .map(|d| {
                    let doc = c.settings.get(&settings_key(&d.info.device_signature));
                    (d.info.id.clone(), effective_delay(global, doc))
                })
                .collect()
        });
        if saved.is_empty() && delays.values().all(Option::is_none) {
            continue;
        }
        let idle = idle_time(&inner).await;
        let mut slept = 0;
        for dev in &devices {
            let delay = delays.get(&dev.info.id).copied().flatten();
            if step(delay, idle, saved.contains_key(&dev.info.id)) != Step::Sleep {
                continue;
            }
            // A software effect (F-LGT-06) stops writing first.
            inner.soft_fx.set_asleep(&dev.info.id, true);
            match dev.worker.call(|d| d.lights_off()).await {
                Ok(Ok(zones)) => {
                    saved.insert(dev.info.id.clone(), zones);
                    slept += 1;
                }
                Ok(Err(e)) => {
                    inner.soft_fx.set_asleep(&dev.info.id, false);
                    tracing::debug!(id = %dev.info.id, "lights not turned off: {e}");
                }
                Err(e) => {
                    inner.soft_fx.set_asleep(&dev.info.id, false);
                    tracing::debug!("worker: {e}");
                }
            }
        }
        if slept > 0 {
            tracing::info!(devices = slept, "lighting off after inactivity");
        }
        // Devices gone since, or whose setting no longer applies, wake too.
        let waking: Vec<String> = saved
            .keys()
            .filter(|id| step(delays.get(*id).copied().flatten(), idle, true) == Step::Wake)
            .cloned()
            .collect();
        for id in waking {
            let Some(zones) = saved.remove(&id) else { continue };
            let Ok(dev) = inner.devices.get(&id) else {
                inner.soft_fx.set_asleep(&id, false);
                continue;
            };
            if let Ok(Err(e)) = dev.worker.call(move |d| d.restore_lights(&zones)).await {
                tracing::debug!(%id, "lights not restored: {e}");
            }
            inner.soft_fx.set_asleep(&id, false);
            tracing::info!(%id, "lighting back");
        }
    }
    if inner.pc_shutting_down.load(std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    for (id, zones) in saved.drain() {
        if let Ok(dev) = inner.devices.get(&id) {
            let _ = dev.worker.call(move |d| d.restore_lights(&zones)).await;
        }
        inner.soft_fx.set_asleep(&id, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sleep_and_wake_rules() {
        let min = |m: u64| Some(Duration::from_secs(m * 60));
        let five = Some(IDLE_AFTER);
        assert_eq!(step(five, min(6), false), Step::Sleep);
        assert_eq!(step(five, min(1), false), Step::Stay);
        assert_eq!(step(five, min(6), true), Step::Stay, "still idle: stays off");
        assert_eq!(step(five, Some(Duration::from_secs(1)), true), Step::Wake);
        assert_eq!(step(None, min(6), true), Step::Wake, "turned off: lights back");
        assert_eq!(step(five, None, false), Step::Stay, "idle time unknown");
    }

    /// F-LGT-17: the per-device delay wins over the global setting.
    #[test]
    fn device_delay_overrides_the_global_setting() {
        let min = |m: u64| Some(Duration::from_secs(m * 60));
        let one = json!({"sleep": {"seconds": 60}});
        let never = json!({"sleep": {"seconds": 0}});
        let omitted = json!({"sleep": {}});
        let unset = json!({"inactivity": {"seconds": 300}});
        assert_eq!(effective_delay(false, Some(&one)), min(1));
        assert_eq!(effective_delay(true, Some(&never)), None);
        assert_eq!(effective_delay(true, Some(&omitted)), None, "protobuf zero");
        assert_eq!(effective_delay(true, Some(&unset)), Some(IDLE_AFTER));
        assert_eq!(effective_delay(true, None), Some(IDLE_AFTER));
        assert_eq!(effective_delay(false, None), None);
        // Two minutes idle: off with a 1 min delay, not with the global 5.
        assert_eq!(step(effective_delay(false, Some(&one)), min(2), false), Step::Sleep);
        assert_eq!(step(effective_delay(true, None), min(2), false), Step::Stay);
    }
}
