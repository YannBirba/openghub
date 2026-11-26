//! Lighting off after inactivity (F-LGT-14, G HUB's
//! `/lighting/turn_off_for_inactivity`): while the setting is on, the LED
//! zones of every connected device go off once the user has not touched
//! the keyboard or mouse for [`IDLE_AFTER`]; what each zone showed comes
//! back at the next input.
//!
//! HYPOTHESIS: G HUB's delay is not observed; 5 minutes here. The idle
//! time comes from the system (`ogh_input::idle`); where it is unknown
//! nothing happens.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use ogh_hid::device::SavedZone;

use crate::agent::Inner;

/// Inactivity before the lights go off.
pub(crate) const IDLE_AFTER: Duration = Duration::from_secs(5 * 60);
/// Check period (a few seconds of delay to wake the lights is fine).
const POLL: Duration = Duration::from_secs(3);

/// What to do for an idle time and the current state (`asleep`).
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Step {
    Sleep,
    Wake,
    Stay,
}

pub(crate) fn step(enabled: bool, idle: Option<Duration>, asleep: bool) -> Step {
    match (enabled, idle, asleep) {
        (true, Some(i), false) if i >= IDLE_AFTER => Step::Sleep,
        (true, Some(i), true) if i < POLL * 2 => Step::Wake,
        (false, _, true) => Step::Wake,
        _ => Step::Stay,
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
        let enabled = inner.db.read(|c| c.setting::<bool>(crate::keys::LIGHTING_SLEEP)).unwrap_or(false);
        if !enabled && saved.is_empty() {
            continue;
        }
        let idle = ogh_input::idle::idle_time().await;
        match step(enabled, idle, !saved.is_empty()) {
            Step::Sleep => {
                for dev in inner.devices.connected_handles() {
                    if dev.probe.onboard_mode || dev.probe.zones.is_empty() {
                        continue;
                    }
                    match dev.worker.call(|d| d.lights_off()).await {
                        Ok(Ok(zones)) => {
                            saved.insert(dev.info.id.clone(), zones);
                        }
                        Ok(Err(e)) => tracing::debug!(id = %dev.info.id, "lights not turned off: {e}"),
                        Err(e) => tracing::debug!("worker: {e}"),
                    }
                }
                tracing::info!(devices = saved.len(), "lighting off after inactivity");
            }
            Step::Wake => {
                for (id, zones) in saved.drain() {
                    let Ok(dev) = inner.devices.get(&id) else { continue };
                    if let Ok(Err(e)) = dev.worker.call(move |d| d.restore_lights(&zones)).await {
                        tracing::debug!(%id, "lights not restored: {e}");
                    }
                }
                tracing::info!("lighting back");
            }
            Step::Stay => {}
        }
    }
    for (id, zones) in saved.drain() {
        if let Ok(dev) = inner.devices.get(&id) {
            let _ = dev.worker.call(move |d| d.restore_lights(&zones)).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sleep_and_wake_rules() {
        let min = |m: u64| Some(Duration::from_secs(m * 60));
        assert_eq!(step(true, min(6), false), Step::Sleep);
        assert_eq!(step(true, min(1), false), Step::Stay);
        assert_eq!(step(true, min(6), true), Step::Stay, "still idle: stays off");
        assert_eq!(step(true, Some(Duration::from_secs(1)), true), Step::Wake);
        assert_eq!(step(false, min(6), true), Step::Wake, "turned off: lights back");
        assert_eq!(step(true, None, false), Step::Stay, "idle time unknown");
    }
}
