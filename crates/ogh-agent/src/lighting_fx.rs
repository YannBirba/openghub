//! Software lighting effects (F-LGT-06): effects the device firmware cannot
//! run are computed by the agent and sent frame by frame, as a FIXED colour
//! per zone (0x8070 `setZoneEffect`, not persisted, ramp NO).
//!
//! * `COLORWAVE` / `COLORWAVE_S` (`colorwaveParams`), `COLOR_CYCLE_S`
//!   (`cycleParams`) are always software effects.
//! * `CYCLE` / `BREATHING` run in software only on a zone whose firmware
//!   does not list them.
//!
//! One tokio task per animated device, started by [`crate::engine`] when
//! the profile is applied and stopped when the effects change, the device
//! goes to onboard mode or the agent stops: no task, no CPU, when nothing
//! is animated. A frame only writes the zones whose colour changed.
//! While the lights are off after inactivity (F-LGT-14/17) the task keeps
//! its clock but writes nothing.
//!
//! HYPOTHESIS: G HUB's frame rate and wave shapes are not observed; 30 Hz,
//! a sine breathing and a hue wave spread over the zones here.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ogh_hid::features::color_led::{effect_id, ramp, LedEffect, Rgb};
use ogh_model::{EffectId, LightingEffect};
use serde_json::Value;

use crate::db::lock;
use crate::devices::DeviceWorker;

/// Frame period (HYPOTHESIS: about 30 frames per second).
pub(crate) const FRAME: Duration = Duration::from_millis(33);
/// Zones animated per device, at most (a frame is a fixed-size array).
pub(crate) const MAX_ZONES: usize = 8;

/// A software effect with its parameters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum SoftEffect {
    /// Hue cycle, every zone the same colour.
    Cycle { period_ms: u32, intensity: u8, saturation: u8 },
    /// One colour fading in and out.
    Breathing { color: Rgb, period_ms: u32, intensity: u8 },
    /// Hue cycle shifted along the zones.
    Colorwave { period_ms: u32, intensity: u8, saturation: u8 },
}

/// Number member of a parameter block.
fn num<'a>(params: Option<&'a Value>, key: &str) -> Option<&'a Value> {
    params?.get(key)
}

fn period(v: Option<&Value>, default: u32) -> u32 {
    match v.and_then(Value::as_f64) {
        Some(ms) if ms >= 1.0 => (ms as u32).clamp(100, 60_000),
        _ => default,
    }
}

/// Brightness percent: an integer is a percent (cards, 1–100), a fraction
/// is a ratio (G HUB's renderer shows `round(100 × intensity)`); 0 or
/// absent is 100 % (protobuf zero).
fn percent(v: Option<&Value>) -> u8 {
    let pct = match v {
        Some(v) if v.as_u64().is_some() => v.as_u64().unwrap_or(0) as f64,
        Some(v) => v.as_f64().unwrap_or(0.0) * 100.0,
        None => 0.0,
    };
    if pct <= 0.0 {
        100
    } else {
        pct.round().clamp(1.0, 100.0) as u8
    }
}

/// Saturation 0–255; 0 or absent is full (protobuf zero).
fn saturation(v: Option<&Value>) -> u8 {
    match v.and_then(Value::as_u64) {
        Some(s) if s > 0 => s.min(255) as u8,
        _ => 255,
    }
}

fn color(params: Option<&Value>) -> Rgb {
    let c: Option<ogh_model::Color> = params
        .and_then(|p| p.get("color"))
        .and_then(|c| serde_json::from_value(c.clone()).ok());
    let [r, g, b] = c.and_then(|c| c.to_rgb8()).unwrap_or([255, 255, 255]);
    Rgb::new(r, g, b)
}

/// Parameter block `key` of an effect (typed blocks are turned back into
/// JSON, unknown ones come from `extra`).
fn block(e: &LightingEffect, key: &str) -> Option<Value> {
    match key {
        "cycleParams" => e.cycle_params.as_ref().and_then(|p| serde_json::to_value(p).ok()),
        "breathingParams" => e.breathing_params.as_ref().and_then(|p| serde_json::to_value(p).ok()),
        _ => e.extra.get(key).cloned(),
    }
}

/// The software effect for `e` on a zone, `None` when the firmware runs it
/// (`firmware`: effect ids the zone's firmware lists).
pub(crate) fn soft_effect(e: &LightingEffect, firmware: &[u16]) -> Option<SoftEffect> {
    let has = |id: u8| firmware.contains(&u16::from(id));
    let wave = |key: &str| {
        let p = block(e, key);
        (
            period(num(p.as_ref(), "periodInMs"), 10_000),
            percent(num(p.as_ref(), "intensity")),
            saturation(num(p.as_ref(), "saturation")),
        )
    };
    match &e.id {
        EffectId::Cycle if !has(effect_id::CYCLE) => {
            let (period_ms, intensity, saturation) = wave("cycleParams");
            Some(SoftEffect::Cycle { period_ms, intensity, saturation })
        }
        EffectId::Breathing if !has(effect_id::BREATHING) => {
            let p = block(e, "breathingParams");
            Some(SoftEffect::Breathing {
                color: color(p.as_ref()),
                period_ms: period(num(p.as_ref(), "periodInMs"), 4_000),
                intensity: percent(num(p.as_ref(), "intensity")),
            })
        }
        EffectId::Unknown(id) => match id.as_str() {
            "COLOR_CYCLE_S" => {
                let (period_ms, intensity, saturation) = wave("cycleParams");
                Some(SoftEffect::Cycle { period_ms, intensity, saturation })
            }
            "COLORWAVE" | "COLORWAVE_S" => {
                let (period_ms, intensity, saturation) = wave("colorwaveParams");
                Some(SoftEffect::Colorwave { period_ms, intensity, saturation })
            }
            _ => None,
        },
        _ => None,
    }
}

/// HSV (all in 0..1) to RGB.
fn hsv(h: f32, s: f32, v: f32) -> [f32; 3] {
    let h = h.rem_euclid(1.0) * 6.0;
    let c = v * s;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [r + m, g + m, b + m]
}

fn rgb(c: [f32; 3], scale: f32) -> Rgb {
    let q = |v: f32| (v * scale * 255.0).round().clamp(0.0, 255.0) as u8;
    Rgb::new(q(c[0]), q(c[1]), q(c[2]))
}

fn phase(t_ms: u64, period_ms: u32) -> f32 {
    let p = u64::from(period_ms.max(1));
    (t_ms % p) as f32 / p as f32
}

/// Colour of `effect` at `t_ms` for a zone at `position` (0..1 along the
/// device), scaled by the overall `brightness` percent.
pub(crate) fn color_at(effect: SoftEffect, t_ms: u64, position: f32, brightness: u8) -> Rgb {
    let overall = f32::from(brightness.min(100)) / 100.0;
    let level = |i: u8| f32::from(i) / 100.0 * overall;
    match effect {
        SoftEffect::Cycle { period_ms, intensity, saturation } => {
            rgb(hsv(phase(t_ms, period_ms), f32::from(saturation) / 255.0, 1.0), level(intensity))
        }
        SoftEffect::Colorwave { period_ms, intensity, saturation } => rgb(
            hsv(phase(t_ms, period_ms) + position, f32::from(saturation) / 255.0, 1.0),
            level(intensity),
        ),
        SoftEffect::Breathing { color, period_ms, intensity } => {
            let wave = 0.5 - 0.5 * (phase(t_ms, period_ms) * std::f32::consts::TAU).cos();
            let c = [color.r, color.g, color.b].map(|v| f32::from(v) / 255.0);
            rgb(c, wave * level(intensity))
        }
    }
}

/// What a device animates: `(zone index, effect, position)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Animation {
    zones: [(u8, SoftEffect, f32); MAX_ZONES],
    len: usize,
    brightness: u8,
}

impl Animation {
    /// An animation of `zones` (beyond [`MAX_ZONES`] ignored); each zone's
    /// position is its rank among them (the wave crosses the device once).
    pub(crate) fn new(zones: &[(u8, SoftEffect)], brightness: u8) -> Self {
        let none = SoftEffect::Cycle { period_ms: 1, intensity: 0, saturation: 0 };
        let mut out = [(0, none, 0.0); MAX_ZONES];
        let len = zones.len().min(MAX_ZONES);
        for (i, (zone, e)) in zones.iter().take(len).enumerate() {
            out[i] = (*zone, *e, i as f32 / len as f32);
        }
        Self { zones: out, len, brightness }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Colours of the animated zones at `t_ms`.
    pub(crate) fn frame(&self, t_ms: u64) -> [(u8, Rgb); MAX_ZONES] {
        let mut out = [(0, Rgb::default()); MAX_ZONES];
        for (o, (zone, e, pos)) in out.iter_mut().zip(&self.zones[..self.len]) {
            *o = (*zone, color_at(*e, t_ms, *pos, self.brightness));
        }
        out
    }
}

struct Running {
    animation: Animation,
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
        let task = tokio::spawn(run(worker.clone(), animation, self.asleep_flag(id), stop));
        tracing::debug!(device = %id, zones = animation.len, "software lighting effect started");
        running.insert(id.to_owned(), Running { animation, task });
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
    asleep: Arc<AtomicBool>,
    mut stop: tokio::sync::watch::Receiver<bool>,
) {
    let start = tokio::time::Instant::now();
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
    use super::{color_at, soft_effect, Animation, SoftEffect, MAX_ZONES};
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
            Some(SoftEffect::Breathing { color: Rgb::new(255, 0, 0), period_ms: 2000, intensity: 50 })
        );
    }

    /// G HUB's `colorwaveParams` (`periodInMs`, `intensity` 0–1, `saturation`
    /// 0–255) is always a software effect.
    #[test]
    fn colorwave_is_a_software_effect() {
        let wave = effect(json!({"id": "COLORWAVE", "zoneType": "ZONE_PRIMARY",
            "colorwaveParams": {"periodInMs": 5000, "intensity": 0.5, "saturation": 128}}));
        assert_eq!(
            soft_effect(&wave, FIRMWARE),
            Some(SoftEffect::Colorwave { period_ms: 5000, intensity: 50, saturation: 128 })
        );
        let bare = effect(json!({"id": "COLORWAVE_S", "zoneType": "ZONE_PRIMARY"}));
        assert_eq!(
            soft_effect(&bare, FIRMWARE),
            Some(SoftEffect::Colorwave { period_ms: 10_000, intensity: 100, saturation: 255 })
        );
        let unknown = effect(json!({"id": "KEYFRAME", "zoneType": "ZONE_PRIMARY"}));
        assert_eq!(soft_effect(&unknown, FIRMWARE), None);
    }

    #[test]
    fn colours_over_time() {
        let cycle = SoftEffect::Cycle { period_ms: 3000, intensity: 100, saturation: 255 };
        assert_eq!(color_at(cycle, 0, 0.0, 100), Rgb::new(255, 0, 0));
        assert_eq!(color_at(cycle, 1000, 0.0, 100), Rgb::new(0, 255, 0));
        assert_eq!(color_at(cycle, 2000, 0.0, 100), Rgb::new(0, 0, 255));
        assert_eq!(color_at(cycle, 3000, 0.0, 100), Rgb::new(255, 0, 0), "periodic");
        assert_eq!(color_at(cycle, 1000, 0.0, 50), Rgb::new(0, 128, 0), "overall brightness");
        let grey = SoftEffect::Cycle { period_ms: 3000, intensity: 100, saturation: 0 };
        assert_eq!(color_at(grey, 1234, 0.0, 100), Rgb::new(255, 255, 255));

        let breathing = SoftEffect::Breathing { color: Rgb::new(200, 100, 0), period_ms: 2000, intensity: 100 };
        assert_eq!(color_at(breathing, 0, 0.0, 100), Rgb::new(0, 0, 0));
        assert_eq!(color_at(breathing, 1000, 0.0, 100), Rgb::new(200, 100, 0));
        assert_eq!(color_at(breathing, 500, 0.0, 100), Rgb::new(100, 50, 0));

        // The wave: the second of two zones is half a turn ahead.
        let wave = SoftEffect::Colorwave { period_ms: 3000, intensity: 100, saturation: 255 };
        let a = Animation::new(&[(0, wave), (1, wave)], 100);
        let f = a.frame(0);
        assert_eq!(f[0], (0, Rgb::new(255, 0, 0)));
        assert_eq!(f[1], (1, Rgb::new(0, 255, 255)));
        assert_ne!(a.frame(0), a.frame(500), "moves");
    }

    #[test]
    fn animation_is_bounded() {
        let e = SoftEffect::Cycle { period_ms: 1000, intensity: 100, saturation: 255 };
        let many: Vec<(u8, SoftEffect)> = (0..20).map(|i| (i, e)).collect();
        let a = Animation::new(&many, 100);
        assert_eq!(a.len, MAX_ZONES);
        assert!(Animation::new(&[], 100).is_empty());
    }
}
