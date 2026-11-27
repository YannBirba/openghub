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
//! * F-LGT-17, power-saving effect: with `inactivity: {seconds}` (G HUB's
//!   "Start after" list, `SET_POWER_SAVING_SETTINGS`), the zones show the
//!   document's `firmwareEffects` (`firmware_lighting.Effects {effects}`,
//!   G HUB's effect list) after that idle time, or else what they showed,
//!   dimmed to `brightness` (0–1, G HUB's "Dim Active Effect" with 75 / 50 /
//!   25 / 0 %; proto3: absent is 0). The lights still go off at `sleep`.
//!
//! What each zone showed comes back at the next input.
//!
//! HYPOTHESIS: G HUB's global delay is not observed; 5 minutes here. The
//! idle time comes from the system (`ogh_input::idle`); where it is unknown
//! nothing happens. G HUB plays the power-saving effect in the firmware of
//! devices announcing `powerSavingEffect`; here the agent writes it (0x8070,
//! not persisted) for any device with LED zones.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use ogh_hid::device::SavedZone;
use ogh_hid::features::color_led::LedEffect;
use ogh_model::lighting::LightingEffect;
use serde_json::Value;

use crate::agent::Inner;
use crate::devices::convert::{dimmed, led_effect, zone_type};
use crate::devices::Connected;

/// Inactivity before the lights go off when only the global setting is on.
pub(crate) const IDLE_AFTER: Duration = Duration::from_secs(5 * 60);
/// Check period while a device rests (a few seconds of delay to wake the
/// lights is fine), and the shortest wait.
const POLL: Duration = Duration::from_secs(3);
/// Longest wait while every device is lit: a setting changed meanwhile is
/// seen within it (the idle time itself comes from the system, so no
/// inactivity is missed).
const MAX_WAIT: Duration = Duration::from_secs(60);

/// Settings key of a device's `Power.Saving` document (by signature, as
/// the other per-device compatibility settings).
pub(crate) fn settings_key(signature: &str) -> String {
    format!("devices/{signature}/power_saving")
}

/// `seconds` of a `util.Time` member of the document (`None`: no member;
/// a protobuf zero is omitted, `{}` means 0 s).
fn seconds(doc: Option<&Value>, member: &str) -> Option<u64> {
    let t = doc?.get(member)?;
    Some(t.get("seconds").and_then(Value::as_u64).unwrap_or(0))
}

/// Delay set for a device by its `Power.Saving` document: `None` when the
/// document has no `sleep` member (the global setting decides),
/// `Some(None)` for "never", `Some(Some(delay))` otherwise.
pub(crate) fn device_delay(doc: Option<&Value>) -> Option<Option<Duration>> {
    let s = seconds(doc, "sleep")?;
    Some((s > 0).then(|| Duration::from_secs(s)))
}

/// Delay after which a device's lights go off, `None`: they stay on.
pub(crate) fn effective_delay(global: bool, doc: Option<&Value>) -> Option<Duration> {
    device_delay(doc).unwrap_or(global.then_some(IDLE_AFTER))
}

/// Idle times after which a device's lighting changes.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Timers {
    /// Power-saving effect (`inactivity`).
    pub dim: Option<Duration>,
    /// Lights off (`sleep`, or the global setting).
    pub off: Option<Duration>,
}

impl Timers {
    pub(crate) fn of(global: bool, doc: Option<&Value>) -> Self {
        Self {
            dim: seconds(doc, "inactivity").filter(|s| *s > 0).map(Duration::from_secs),
            off: effective_delay(global, doc),
        }
    }

    fn is_none(&self) -> bool {
        self.dim.is_none() && self.off.is_none()
    }
}

/// What a device's lighting shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage {
    Lit,
    /// Power-saving effect.
    Dim,
    Off,
}

/// Stage to show for an idle time, from the current one (`now`).
pub(crate) fn target(t: Timers, idle: Option<Duration>, now: Stage) -> Stage {
    let Some(idle) = idle else {
        // Idle time unknown: nothing starts; turned-off settings wake.
        return if t.is_none() { Stage::Lit } else { now };
    };
    if now != Stage::Lit && idle < POLL * 2 {
        return Stage::Lit;
    }
    if t.off.is_some_and(|d| idle >= d) {
        Stage::Off
    } else if t.dim.is_some_and(|d| idle >= d) {
        Stage::Dim
    } else {
        Stage::Lit
    }
}

/// Look of the power-saving effect: `(brightness percent, firmwareEffects)`.
pub(crate) fn dim_look(doc: Option<&Value>) -> (u8, Vec<LightingEffect>) {
    let pct = doc
        .and_then(|d| d.get("brightness"))
        .and_then(Value::as_f64)
        .map_or(0, |b| (b.clamp(0.0, 1.0) * 100.0).round() as u8);
    let effects = doc
        .and_then(|d| d.get("firmwareEffects"))
        .and_then(|f| f.get("effects"))
        .and_then(|e| serde_json::from_value(e.clone()).ok())
        .unwrap_or_default();
    (pct, effects)
}

/// Effects of the power-saving stage for the saved zones: the zone's
/// `firmwareEffects` entry when it has a firmware equivalent, else what it
/// showed dimmed to `pct` %.
pub(crate) fn dim_effects(
    saved: &[SavedZone],
    zones: &[ogh_hid::device::LightingZone],
    pct: u8,
    effects: &[LightingEffect],
) -> Vec<(u8, LedEffect)> {
    saved
        .iter()
        .map(|z| {
            let given = zones
                .iter()
                .find(|l| l.index == z.zone)
                .and_then(|l| {
                    let zt = zone_type(l.location);
                    effects.iter().find(|e| e.zone_type == zt)
                })
                .and_then(led_effect);
            let fx = given.unwrap_or_else(|| dimmed(z.shown().unwrap_or(LedEffect::Off), pct));
            (z.zone, fx)
        })
        .collect()
}

/// Wait before the next check (idle wake-ups, docs/performance.md): every
/// [`POLL`] while a device rests (to wake it quickly) or the idle time is
/// forced (a test hook, it can jump); else until the nearest threshold not
/// reached yet, within [`POLL`]..=[`MAX_WAIT`].
pub(crate) fn next_check(timers: &[Timers], idle: Option<Duration>, resting: bool, forced: bool) -> Duration {
    if resting || forced {
        return POLL;
    }
    let Some(idle) = idle else { return MAX_WAIT };
    timers
        .iter()
        .flat_map(|t| [t.dim, t.off])
        .flatten()
        .filter(|d| *d > idle)
        .map(|d| d - idle)
        .min()
        .map_or(MAX_WAIT, |left| left.clamp(POLL, MAX_WAIT))
}

async fn idle_time(inner: &Inner) -> Option<Duration> {
    let forced = *crate::db::lock(&inner.idle_override);
    match forced {
        Some(i) => Some(i),
        None => ogh_input::idle::idle_time().await,
    }
}

/// A device out of its normal lighting, with what its zones showed.
struct Resting {
    stage: Stage,
    zones: Vec<SavedZone>,
}

/// Runs until the agent stops.
pub(crate) async fn task(inner: Arc<Inner>, mut stop: tokio::sync::watch::Receiver<bool>) {
    let mut resting: HashMap<String, Resting> = HashMap::new();
    let mut wait = POLL;
    loop {
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            _ = stop.changed() => break,
        }
        let forced = crate::db::lock(&inner.idle_override).is_some();
        wait = MAX_WAIT;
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
        let timers: Vec<Timers> = inner.db.read(|c| {
            let global = c.setting::<bool>(crate::keys::LIGHTING_SLEEP).unwrap_or(false);
            devices
                .iter()
                .map(|d| Timers::of(global, c.settings.get(&settings_key(&d.info.device_signature))))
                .collect()
        });
        if resting.is_empty() && timers.iter().all(Timers::is_none) {
            if forced {
                wait = POLL;
            }
            continue;
        }
        let idle = idle_time(&inner).await;
        for (dev, t) in devices.iter().zip(&timers) {
            let now = resting.get(&dev.info.id).map_or(Stage::Lit, |r| r.stage);
            let want = target(*t, idle, now);
            if want != now {
                change(&inner, dev, &mut resting, want).await;
            }
        }
        // Devices gone since, or no longer driven: lights back.
        let gone: Vec<String> = resting
            .keys()
            .filter(|id| !devices.iter().any(|d| d.info.id == **id))
            .cloned()
            .collect();
        for id in gone {
            if let Some(r) = resting.remove(&id) {
                restore(&inner, &id, r.zones).await;
            }
        }
        wait = next_check(&timers, idle, !resting.is_empty(), forced);
    }
    if inner.pc_shutting_down.load(std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    for (id, r) in resting.drain() {
        restore(&inner, &id, r.zones).await;
    }
}

/// Puts back what the zones of device `id` showed.
async fn restore(inner: &Inner, id: &str, zones: Vec<SavedZone>) {
    if let Ok(dev) = inner.devices.get(id) {
        if let Ok(Err(e)) = dev.worker.call(move |d| d.restore_lights(&zones)).await {
            tracing::debug!(%id, "lights not restored: {e}");
        }
    }
    inner.soft_fx.set_asleep(id, false);
}

/// Moves `dev` to stage `want`.
async fn change(inner: &Inner, dev: &Connected, resting: &mut HashMap<String, Resting>, want: Stage) {
    let id = dev.info.id.as_str();
    let before = resting.remove(id);
    if want == Stage::Lit {
        if let Some(r) = before {
            restore(inner, id, r.zones).await;
            tracing::info!(%id, "lighting back");
        }
        return;
    }
    // A software effect (F-LGT-06) stops writing first.
    inner.soft_fx.set_asleep(id, true);
    let done = match (want, before) {
        (Stage::Off, Some(r)) => dev.worker.call(|d| d.lights_off()).await.map(|w| w.map(|_| r.zones)),
        (_, Some(r)) => show_dimmed(inner, dev, r.zones).await,
        (Stage::Off, None) => dev.worker.call(|d| d.lights_off()).await,
        (_, None) => match dev.worker.call(|d| d.save_lights()).await {
            Ok(Ok(zones)) => show_dimmed(inner, dev, zones).await,
            other => other,
        },
    };
    match done {
        Ok(Ok(zones)) => {
            tracing::info!(%id, stage = ?want, "lighting at rest after inactivity");
            resting.insert(id.to_owned(), Resting { stage: want, zones });
        }
        Ok(Err(e)) => {
            inner.soft_fx.set_asleep(id, false);
            tracing::debug!(%id, "lighting not changed: {e}");
        }
        Err(e) => {
            inner.soft_fx.set_asleep(id, false);
            tracing::debug!("worker: {e}");
        }
    }
}

/// Writes the power-saving effect over the saved zones (kept as they were).
async fn show_dimmed(
    inner: &Inner,
    dev: &Connected,
    zones: Vec<SavedZone>,
) -> crate::error::ApiResult<ogh_hid::Result<Vec<SavedZone>>> {
    let (pct, effects) = inner
        .db
        .read(|c| dim_look(c.settings.get(&settings_key(&dev.info.device_signature))));
    let lighting = dev.probe.zones.clone();
    dev.worker
        .call(move |d| {
            for (zone, fx) in dim_effects(&zones, &lighting, pct, &effects) {
                d.set_zone_effect(zone, &fx, false)?;
            }
            Ok(zones)
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::{dim_effects, dim_look, effective_delay, next_check, target, Stage, Timers, IDLE_AFTER, MAX_WAIT, POLL};
    use ogh_hid::device::{LightingZone, SavedZone};
    use ogh_hid::features::color_led::{LedEffect, Rgb, ZoneLocation};
    use serde_json::json;
    use std::time::Duration;

    fn min(m: u64) -> Option<Duration> {
        Some(Duration::from_secs(m * 60))
    }

    fn off_after(d: Option<Duration>) -> Timers {
        Timers { dim: None, off: d }
    }

    #[test]
    fn sleep_and_wake_rules() {
        let five = off_after(Some(IDLE_AFTER));
        assert_eq!(target(five, min(6), Stage::Lit), Stage::Off);
        assert_eq!(target(five, min(1), Stage::Lit), Stage::Lit);
        assert_eq!(target(five, min(6), Stage::Off), Stage::Off, "still idle: stays off");
        assert_eq!(target(five, Some(Duration::from_secs(1)), Stage::Off), Stage::Lit);
        assert_eq!(target(Timers::default(), min(6), Stage::Off), Stage::Lit, "turned off: lights back");
        assert_eq!(target(five, None, Stage::Lit), Stage::Lit, "idle time unknown");
        assert_eq!(target(five, None, Stage::Off), Stage::Off);
    }

    /// F-LGT-17: the power-saving effect first, then off.
    #[test]
    fn power_saving_effect_comes_before_the_lights_off() {
        let t = Timers::of(false, Some(&json!({"inactivity": {"seconds": 60}, "sleep": {"seconds": 300}})));
        assert_eq!(t, Timers { dim: min(1), off: min(5) });
        assert_eq!(target(t, Some(Duration::from_secs(30)), Stage::Lit), Stage::Lit);
        assert_eq!(target(t, min(2), Stage::Lit), Stage::Dim);
        assert_eq!(target(t, min(2), Stage::Dim), Stage::Dim);
        assert_eq!(target(t, min(6), Stage::Dim), Stage::Off);
        assert_eq!(target(t, Some(Duration::ZERO), Stage::Dim), Stage::Lit);
        // "Never" (0) and no member: no power-saving effect.
        assert_eq!(Timers::of(false, Some(&json!({"inactivity": {}}))).dim, None);
        assert_eq!(Timers::of(true, None), off_after(Some(IDLE_AFTER)));
    }

    /// F-LGT-17: the per-device delay wins over the global setting.
    #[test]
    fn device_delay_overrides_the_global_setting() {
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
        assert_eq!(target(Timers::of(false, Some(&one)), min(2), Stage::Lit), Stage::Off);
        assert_eq!(target(Timers::of(true, None), min(2), Stage::Lit), Stage::Lit);
    }

    /// F-LGT-17: dimmed to `brightness`, or the given firmware effects.
    #[test]
    fn dimmed_or_given_effects() {
        let red = LedEffect::Fixed { color: Rgb::new(200, 100, 0) };
        let saved = [
            SavedZone { zone: 0, raw: None, effect: Some(red) },
            SavedZone { zone: 1, raw: None, effect: Some(red) },
        ];
        let zone = |index, location| LightingZone {
            index,
            location,
            effects: Vec::new(),
            current: None,
            current_source: None,
            current_raw: None,
        };
        let zones = [zone(0, ZoneLocation::Primary), zone(1, ZoneLocation::Logo)];
        let (pct, none) = dim_look(Some(&json!({"brightness": 0.5})));
        assert_eq!((pct, none.len()), (50, 0));
        let half = LedEffect::Fixed { color: Rgb::new(100, 50, 0) };
        assert_eq!(dim_effects(&saved, &zones, pct, &none), [(0, half), (1, half)]);
        assert_eq!(dim_look(Some(&json!({"inactivity": {"seconds": 60}}))).0, 0, "proto3 zero");
        let doc = json!({"brightness": 0.25, "firmwareEffects": {"effects": [
            {"id": "BREATHING", "zoneType": "ZONE_BRANDING",
             "breathingParams": {"color": {"hex": "#00FF00"}, "periodInMs": 5000, "intensity": 100}}]}});
        let (pct, given) = dim_look(Some(&doc));
        let out = dim_effects(&saved, &zones, pct, &given);
        assert_eq!(out[0], (0, LedEffect::Fixed { color: Rgb::new(50, 25, 0) }), "no entry: dimmed");
        assert!(matches!(out[1].1, LedEffect::Breathing { color, .. } if color == Rgb::new(0, 255, 0)), "{out:?}");
    }

    /// Lit devices are checked when their nearest threshold can be reached,
    /// not every few seconds; a resting device (or a forced idle time) is
    /// checked every `POLL`.
    #[test]
    fn checks_only_when_a_threshold_can_be_reached() {
        let min = |m: u64| Some(Duration::from_secs(m * 60));
        let t = [Timers { dim: min(1), off: min(10) }, Timers { dim: None, off: min(5) }];
        let idle = |s: u64| Some(Duration::from_secs(s));
        assert_eq!(next_check(&t, idle(30), false, false), Duration::from_secs(30), "dim at 60 s");
        assert_eq!(next_check(&t, idle(90), false, false), MAX_WAIT, "off at 5 min, beyond the longest wait");
        assert_eq!(next_check(&t, idle(299), false, false), POLL, "never shorter than POLL");
        assert_eq!(next_check(&t, idle(700), false, false), MAX_WAIT, "every threshold passed");
        assert_eq!(next_check(&[], idle(0), false, false), MAX_WAIT, "nothing to watch");
        assert_eq!(next_check(&t, None, false, false), MAX_WAIT, "idle time unknown");
        assert_eq!(next_check(&t, idle(30), true, false), POLL, "a resting device wakes fast");
        assert_eq!(next_check(&t, idle(30), false, true), POLL, "forced idle time");
    }
}
