//! Software lighting effects (F-LGT-06): effects the device firmware cannot
//! run are computed by the agent and sent frame by frame, as a FIXED colour
//! per zone (0x8070 `setZoneEffect`, not persisted, ramp NO).
//!
//! * `COLORWAVE` / `COLORWAVE_S`, `COLOR_CYCLE_S`, `RIPPLE` / `RIPPLE_S`,
//!   `KITT` and `DECOMPOSITION` are always software effects (HYPOTHESIS for
//!   `RIPPLE`: the parameters of the 0x8070 ripple effect are not known).
//! * `CYCLE` / `BREATHING` run in software only on a zone whose firmware
//!   does not list them.
//!
//! Parameters and colours over time come from [`ogh_model::lighting_fx`],
//! which the UI's preview uses too.
//!
//! One tokio task per animated device, started by [`crate::engine`] when
//! the profile is applied and stopped when the effects change, the device
//! goes to onboard mode or the agent stops: no task, no CPU, when nothing
//! is animated. A frame only writes the zones whose colour changed, and
//! allocates nothing. While the lights are off after inactivity
//! (F-LGT-14/17) the task keeps its clock but writes nothing.
//!
//! HYPOTHESIS: G HUB's frame rate is not observed; 30 Hz here.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ogh_hid::features::color_led::{effect_id, ramp, LedEffect, Rgb};
use ogh_model::lighting_fx::color_at;
pub(crate) use ogh_model::lighting_fx::SoftEffect;
use ogh_model::{EffectId, LightingEffect};

use crate::db::lock;
use crate::devices::DeviceWorker;

/// Frame period (HYPOTHESIS: about 30 frames per second).
pub(crate) const FRAME: Duration = Duration::from_millis(33);
/// Zones animated per device, at most (a frame is a fixed-size array).
pub(crate) const MAX_ZONES: usize = 8;

/// Colours of the animated zones: `(zone index, colour)`, the first
/// [`Animation::len`] meaningful.
pub(crate) type Frame = [(u8, Rgb); MAX_ZONES];

/// The software effect for `e` on a zone, `None` when the firmware runs it
/// or it does not move (`firmware`: effect ids the zone's firmware lists).
pub(crate) fn soft_effect(e: &LightingEffect, firmware: &[u16]) -> Option<SoftEffect> {
    let runs = |id: u8| firmware.contains(&u16::from(id));
    let native = match e.id {
        EffectId::Cycle => runs(effect_id::CYCLE),
        EffectId::Breathing => runs(effect_id::BREATHING),
        _ => false,
    };
    if native {
        None
    } else {
        SoftEffect::of(e)
    }
}

/// What a device animates: `(zone index, effect)`, in their order along
/// the device.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Animation {
    zones: [(u8, SoftEffect); MAX_ZONES],
    len: usize,
    brightness: u8,
}

impl Animation {
    /// An animation of `zones` (beyond [`MAX_ZONES`] ignored); each zone's
    /// place along the device is its rank among them.
    pub(crate) fn new(zones: &[(u8, SoftEffect)], brightness: u8) -> Self {
        let none = SoftEffect::Cycle { period_ms: 1, intensity: 0, saturation: 0 };
        let mut out = [(0, none); MAX_ZONES];
        let len = zones.len().min(MAX_ZONES);
        out[..len].copy_from_slice(&zones[..len]);
        Self { zones: out, len, brightness }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Number of animated zones.
    pub(crate) fn len(&self) -> usize {
        self.len
    }

    /// Colours of the animated zones at `t_ms` (the first [`Self::len`]).
    pub(crate) fn frame(&self, t_ms: u64) -> Frame {
        let mut out = [(0, Rgb::default()); MAX_ZONES];
        for (i, (o, (zone, e))) in out.iter_mut().zip(&self.zones[..self.len]).enumerate() {
            let [r, g, b] = color_at(*e, t_ms, i, self.len, self.brightness);
            *o = (*zone, Rgb::new(r, g, b));
        }
        out
    }
}

struct Running {
    animation: Animation,
    /// Clock of the animation (frame times are counted from it).
    start: tokio::time::Instant,
    task: tokio::task::JoinHandle<()>,
}

/// Software effects running on the devices, and which devices have their
/// lights off (F-LGT-14/17).
#[derive(Default)]
pub(crate) struct SoftFx {
    running: Mutex<HashMap<String, Running>>,
    asleep: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

impl SoftFx {
    fn asleep_flag(&self, id: &str) -> Arc<AtomicBool> {
        lock(&self.asleep).entry(id.to_owned()).or_default().clone()
    }

    /// Lights of `id` off (`true`, nothing written) or back.
    pub(crate) fn set_asleep(&self, id: &str, asleep: bool) {
        self.asleep_flag(id).store(asleep, Ordering::SeqCst);
    }

    /// Plays `animation` on device `id` (an empty one stops it). The same
    /// animation already running is left alone (same clock).
    pub(crate) fn play(
        &self,
        id: &str,
        worker: &DeviceWorker,
        animation: Animation,
        stop: tokio::sync::watch::Receiver<bool>,
    ) {
        let mut running = lock(&self.running);
        if let Some(r) = running.get(id) {
            if r.animation == animation && !r.task.is_finished() {
                return;
            }
        }
        if let Some(old) = running.remove(id) {
            old.task.abort();
        }
        if animation.is_empty() {
            return;
        }
        let start = tokio::time::Instant::now();
        let task = tokio::spawn(run(worker.clone(), animation, start, self.asleep_flag(id), stop));
        tracing::debug!(device = %id, zones = animation.len, "software lighting effect started");
        running.insert(id.to_owned(), Running { animation, start, task });
    }

    /// The colours device `id` shows now from its software effect, with the
    /// animation's clock (ms): `None` when nothing runs (F-LGT-13).
    pub(crate) fn frame_now(&self, id: &str) -> Option<(u64, usize, Frame)> {
        let running = lock(&self.running);
        let r = running.get(id).filter(|r| !r.task.is_finished())?;
        let t = r.start.elapsed().as_millis() as u64;
        Some((t, r.animation.len(), r.animation.frame(t)))
    }

    /// Stops the software effect of `id`, if any.
    pub(crate) fn stop(&self, id: &str) {
        if let Some(old) = lock(&self.running).remove(id) {
            old.task.abort();
            tracing::debug!(device = %id, "software lighting effect stopped");
        }
    }

    /// Devices with a software effect running (tests, logs).
    pub(crate) fn active(&self) -> usize {
        lock(&self.running).values().filter(|r| !r.task.is_finished()).count()
    }
}

/// Plays `animation` until aborted, the agent stops or the device is gone.
async fn run(
    worker: DeviceWorker,
    animation: Animation,
    start: tokio::time::Instant,
    asleep: Arc<AtomicBool>,
    mut stop: tokio::sync::watch::Receiver<bool>,
) {
    let mut tick = tokio::time::interval(FRAME);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut last: [Option<Rgb>; MAX_ZONES] = [None; MAX_ZONES];
    let n = animation.len;
    loop {
        tokio::select! {
            _ = tick.tick() => {}
            _ = stop.changed() => break,
        }
        if asleep.load(Ordering::SeqCst) {
            // Written again in full when the lights come back.
            last = [None; MAX_ZONES];
            continue;
        }
        let t = start.elapsed().as_millis() as u64;
        let frame = animation.frame(t);
        let mut changed = [false; MAX_ZONES];
        for i in 0..n {
            changed[i] = last[i] != Some(frame[i].1);
        }
        if !changed[..n].contains(&true) {
            continue;
        }
        let flag = asleep.clone();
        let r = worker
            .call(move |d| -> ogh_hid::Result<()> {
                for i in (0..n).filter(|i| changed[*i]) {
                    // Checked here too: a frame queued before the lights
                    // went off must not light them again.
                    if flag.load(Ordering::SeqCst) {
                        break;
                    }
                    let (zone, color) = frame[i];
                    let params = LedEffect::Fixed { color }.with_ramp(ramp::NO);
                    d.set_zone_effect_raw(zone, effect_id::FIXED, &params, false)?;
                }
                Ok(())
            })
            .await;
        match r {
            Ok(Ok(())) => {
                for i in 0..n {
                    last[i] = Some(frame[i].1);
                }
            }
            Ok(Err(e)) => tracing::debug!("software lighting frame not written: {e}"),
            Err(_) => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{soft_effect, Animation, SoftEffect, MAX_ZONES};
    use ogh_hid::features::color_led::{effect_id, Rgb};
    use ogh_model::LightingEffect;
    use serde_json::json;

    fn effect(v: serde_json::Value) -> LightingEffect {
        serde_json::from_value(v).unwrap()
    }

    const FIRMWARE: &[u16] = &[0, 1, 2, 3, 0x0A];

    #[test]
    fn firmware_effects_stay_on_the_device() {
        let cycle = effect(json!({"id": "CYCLE", "zoneType": "ZONE_PRIMARY", "cycleParams": {"periodInMs": 3000}}));
        assert_eq!(soft_effect(&cycle, FIRMWARE), None);
        // A zone without firmware cycle: software.
        assert_eq!(
            soft_effect(&cycle, &[0, 1]),
            Some(SoftEffect::Cycle { period_ms: 3000, intensity: 100, saturation: 255 })
        );
        let fixed = effect(json!({"id": "FIXED", "zoneType": "ZONE_PRIMARY"}));
        assert_eq!(soft_effect(&fixed, &[]), None, "FIXED is never animated");
        let breathing = effect(json!({"id": "BREATHING", "zoneType": "ZONE_PRIMARY",
            "breathingParams": {"color": {"hex": "#FF0000"}, "periodInMs": 2000, "intensity": 50}}));
        assert_eq!(
            soft_effect(&breathing, &[u16::from(effect_id::FIXED)]),
            Some(SoftEffect::Breathing { color: [255, 0, 0], period_ms: 2000, intensity: 50 })
        );
    }

    /// COLORWAVE, RIPPLE, KITT and DECOMPOSITION are software effects even
    /// on a firmware listing every 0x8070 effect.
    #[test]
    fn g_hub_software_effects() {
        let all: Vec<u16> = (0..=0x0C).collect();
        for id in ["COLORWAVE", "COLORWAVE_S", "RIPPLE", "RIPPLE_S", "KITT", "DECOMPOSITION", "COLOR_CYCLE_S"] {
            let e = effect(json!({"id": id, "zoneType": "ZONE_PRIMARY"}));
            assert!(soft_effect(&e, &all).is_some(), "{id}");
        }
        let unknown = effect(json!({"id": "KEYFRAME", "zoneType": "ZONE_PRIMARY"}));
        assert_eq!(soft_effect(&unknown, FIRMWARE), None);
    }

    #[test]
    fn frames_follow_the_zone_order() {
        let wave = SoftEffect::Colorwave { period_ms: 3000, intensity: 100, saturation: 255 };
        let a = Animation::new(&[(4, wave), (7, wave)], 100);
        let f = a.frame(0);
        assert_eq!(f[0], (4, Rgb::new(255, 0, 0)));
        assert_eq!(f[1], (7, Rgb::new(0, 255, 255)), "second zone half a turn ahead");
        assert_ne!(a.frame(0), a.frame(500), "moves");
        let kitt = SoftEffect::Kitt { color: [255, 0, 0], bg_color: [0; 3], period_ms: 1000, overlap: 0, intensity: 100 };
        let k = Animation::new(&[(0, kitt), (1, kitt), (2, kitt)], 50);
        assert_eq!(k.frame(1500)[1], (1, Rgb::new(128, 0, 0)), "middle zone lit, overall brightness");
    }

    #[test]
    fn animation_is_bounded() {
        let e = SoftEffect::Cycle { period_ms: 1000, intensity: 100, saturation: 255 };
        let many: Vec<(u8, SoftEffect)> = (0..20).map(|i| (i, e)).collect();
        let a = Animation::new(&many, 100);
        assert_eq!(a.len(), MAX_ZONES);
        assert!(Animation::new(&[], 100).is_empty());
    }
}
