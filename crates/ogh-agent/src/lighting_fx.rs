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
//! (F-LGT-14/17) the task keeps its clock but writes nothing: it gives
//! back its capture leases and sleeps until the lights come back.
//!
//! G HUB's keyframe animations (F-LGT-08) are a function of time too
//! ([`ogh_model::lighting_keyframe`]: a fixed-size frame table, nothing
//! allocated per frame).
//!
//! G HUB's advanced effects (F-LGT-09/10/11) are played the same way:
//! STARLIGHT is a function of time; ECHO_PRESS follows the button presses
//! the agent receives ([`SoftFx::pressed`]: buttons seen through 0x8110,
//! HYPOTHESIS: a click left to the OS while no button is diverted is not
//! seen); SCREEN_SAMPLER and AUDIO_VISUALIZER read the capture threads of
//! [`crate::capture`], leased by the task while it runs.
//!
//! HYPOTHESIS: G HUB's frame rate is not observed; 30 Hz here.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ogh_hid::features::color_led::{effect_id, Rgb};
use ogh_model::lighting_adv::{audio_color, boosted, echo_color, quantize};
use ogh_model::lighting_fx::{color_at, Input, Rgb8};
pub(crate) use ogh_model::lighting_fx::SoftEffect;
use ogh_model::{EffectId, LightingEffect};
use tokio::sync::watch;

use crate::capture::audio::{level, range_db, BANDS, SILENCE_DB};
use crate::capture::hub::{AudioLease, Hub, ScreenLease};
use crate::db::lock;
use crate::devices::{DeviceWorker, FrameJob, FrameWriter};

/// Frame period (HYPOTHESIS: about 30 frames per second).
pub(crate) const FRAME: Duration = Duration::from_millis(33);
/// Zones animated per device, at most (a frame is a fixed-size array).
pub(crate) const MAX_ZONES: usize = 8;

/// Colours of the animated zones: `(zone index, colour)`, the first
/// [`Animation::len`] meaningful.
pub(crate) type Frame = [(u8, Rgb); MAX_ZONES];

/// Share of the way to a new screen colour covered per frame when
/// smoothing (about 150 ms to settle at 30 Hz; HYPOTHESIS).
const SMOOTHING: f32 = 0.2;
/// Fastest fall of a sound level per frame (attack is immediate).
const LEVEL_FALL: f32 = 0.08;
/// No press recorded yet.
const NEVER: u64 = u64::MAX;

/// Inputs of one frame, copied from the capture threads.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Live {
    /// Time since the last button press, ms.
    pub since_press_ms: Option<u64>,
    /// Sampled colour of each animated zone's region.
    pub screen: [Option<Rgb8>; MAX_ZONES],
    /// Sound bands (dBFS) and the adaptive reference, when heard.
    pub bands: Option<([f32; BANDS], f32)>,
}

impl Default for Live {
    fn default() -> Self {
        Self { since_press_ms: None, screen: [None; MAX_ZONES], bands: None }
    }
}

/// What carries over from one frame to the next.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct LiveState {
    smooth: [Option<[f32; 3]>; MAX_ZONES],
    levels: [f32; MAX_ZONES],
}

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

    /// Whether any zone follows `input`.
    pub(crate) fn uses(&self, input: Input) -> bool {
        self.zones[..self.len].iter().any(|(_, e)| e.input() == input)
    }

    /// Regions to sample (with their frequency) by zone rank.
    pub(crate) fn regions(&self) -> [Option<(ogh_model::lighting_adv::Region, u8)>; MAX_ZONES] {
        let mut out = [None; MAX_ZONES];
        for (o, (_, e)) in out.iter_mut().zip(&self.zones[..self.len]) {
            if let SoftEffect::ScreenSampler(s) = e {
                *o = Some((s.region, s.rate_hz));
            }
        }
        out
    }

    /// Colours at `t_ms` with the live inputs `live` (presses, screen,
    /// sound); `state` carries smoothing from frame to frame.
    pub(crate) fn frame_live(&self, t_ms: u64, live: &Live, state: &mut LiveState) -> Frame {
        let mut out = self.frame(t_ms);
        let overall = f32::from(self.brightness.min(100)) / 100.0;
        for (i, (o, (_, e))) in out.iter_mut().zip(&self.zones[..self.len]).enumerate() {
            let c = match e {
                SoftEffect::EchoPress(p) => quantize(echo_color(p, live.since_press_ms), overall),
                SoftEffect::ScreenSampler(s) => {
                    let target = match live.screen[i] {
                        Some(avg) => boosted(avg, s.color_boost),
                        None => s.background.map(|v| f32::from(v) / 255.0),
                    };
                    let shown = match (s.smoothing, state.smooth[i]) {
                        (true, Some(prev)) => [0, 1, 2].map(|k| prev[k] + (target[k] - prev[k]) * SMOOTHING),
                        _ => target,
                    };
                    state.smooth[i] = Some(shown);
                    quantize(shown, overall)
                }
                SoftEffect::AudioVisualizer(a) => {
                    let now = match &live.bands {
                        Some((bands, peak)) => {
                            let (lo, hi) = a.zone_band(i, self.len);
                            level(range_db(bands, lo, hi), *peak, a.max_amplitude, a.boost)
                        }
                        None => 0.0,
                    };
                    let l = now.max(state.levels[i] - LEVEL_FALL).max(0.0);
                    state.levels[i] = l;
                    quantize(audio_color(a, l), overall)
                }
                _ => continue,
            };
            o.1 = Rgb::new(c[0], c[1], c[2]);
        }
        out
    }
}

/// Live inputs leased by a running effect.
struct Leases {
    press: Arc<AtomicU64>,
    epoch: Instant,
    screen: Option<ScreenLease>,
    audio: Option<AudioLease>,
}

impl Leases {
    /// Takes the captures `animation` reads (none while the lights are
    /// off: the capture threads stop with their last lease).
    fn open(&mut self, animation: &Animation, live: &Arc<Hub>) {
        if animation.uses(Input::Screen) {
            self.screen = Some(live.screen(&animation.regions()));
        }
        if animation.uses(Input::Audio) {
            self.audio = Some(live.audio());
        }
    }

    /// Gives the captures back.
    fn close(&mut self) {
        self.screen.take();
        self.audio.take();
    }

    /// The inputs of this frame.
    fn read(&self, live: &mut Live) {
        let pressed = self.press.load(Ordering::Relaxed);
        live.since_press_ms = (pressed != NEVER)
            .then(|| (self.epoch.elapsed().as_millis() as u64).saturating_sub(pressed));
        if let Some(s) = &self.screen {
            for (i, c) in live.screen.iter_mut().enumerate() {
                *c = s.color(i);
            }
        }
        if let Some(a) = &self.audio {
            let (bands, peak) = live.bands.get_or_insert(([SILENCE_DB; BANDS], SILENCE_DB));
            *peak = a.bands(bands);
        }
    }
}

/// Colours last written by an effect with live inputs (`1 << 24 | rgb`,
/// 0 before the first frame), for the viewer.
type Shown = [AtomicU32; MAX_ZONES];

struct Running {
    animation: Animation,
    /// Clock of the animation (frame times are counted from it).
    start: tokio::time::Instant,
    task: tokio::task::JoinHandle<()>,
    shown: Arc<Shown>,
}

/// Software effects running on the devices, which devices have their
/// lights off (F-LGT-14/17), their last button press (ECHO_PRESS) and the
/// capture threads (SCREEN_SAMPLER, AUDIO_VISUALIZER).
pub(crate) struct SoftFx {
    running: Mutex<HashMap<String, Running>>,
    /// Lights off per device; its running effect waits on a receiver.
    asleep: Mutex<HashMap<String, watch::Sender<bool>>>,
    /// Bumped whenever the lights of a device come back (game lighting).
    woke: watch::Sender<()>,
    presses: Mutex<HashMap<String, Arc<AtomicU64>>>,
    epoch: Instant,
    live: Arc<Hub>,
}

impl SoftFx {
    pub(crate) fn new(sources: crate::capture::CaptureSources) -> Self {
        Self {
            running: Mutex::default(),
            asleep: Mutex::default(),
            woke: watch::Sender::new(()),
            presses: Mutex::default(),
            epoch: Instant::now(),
            live: Hub::new(sources),
        }
    }

    /// The capture threads.
    pub(crate) fn live(&self) -> &Arc<Hub> {
        &self.live
    }

    /// Whether the lights of `id` are off, as a receiver to wait on.
    fn asleep_flag(&self, id: &str) -> watch::Receiver<bool> {
        lock(&self.asleep).entry(id.to_owned()).or_insert_with(|| watch::Sender::new(false)).subscribe()
    }

    /// Changes each time the lights of some device come back.
    pub(crate) fn wakes(&self) -> watch::Receiver<()> {
        self.woke.subscribe()
    }

    fn press_time(&self, id: &str) -> Arc<AtomicU64> {
        lock(&self.presses).entry(id.to_owned()).or_insert_with(|| Arc::new(AtomicU64::new(NEVER))).clone()
    }

    /// A button of `id` was pressed (ECHO_PRESS).
    pub(crate) fn pressed(&self, id: &str) {
        self.press_time(id).store(self.epoch.elapsed().as_millis() as u64, Ordering::Relaxed);
    }

    /// Whether the lights of `id` are off or dimmed after inactivity.
    pub(crate) fn is_asleep(&self, id: &str) -> bool {
        lock(&self.asleep).get(id).is_some_and(|f| *f.borrow())
    }

    /// Lights of `id` off (`true`, nothing written) or back.
    pub(crate) fn set_asleep(&self, id: &str, asleep: bool) {
        let changed = lock(&self.asleep)
            .entry(id.to_owned())
            .or_insert_with(|| watch::Sender::new(false))
            .send_if_modified(|v| std::mem::replace(v, asleep) != asleep);
        if changed && !asleep {
            self.woke.send_replace(());
        }
    }

    /// Plays `animation` on device `id` (an empty one stops it). The same
    /// animation already running is left alone (same clock).
    pub(crate) fn play(
        &self,
        id: &str,
        worker: &DeviceWorker,
        animation: Animation,
        stop: watch::Receiver<bool>,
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
        let shown: Arc<Shown> = Arc::new(std::array::from_fn(|_| AtomicU32::new(0)));
        let task = tokio::spawn(run(
            worker.clone(),
            animation,
            start,
            self.asleep_flag(id),
            Inputs { press: self.press_time(id), epoch: self.epoch, live: self.live.clone(), shown: shown.clone() },
            stop,
        ));
        tracing::debug!(device = %id, zones = animation.len, "software lighting effect started");
        running.insert(id.to_owned(), Running { animation, start, task, shown });
    }

    /// The colours device `id` shows now from its software effect, with the
    /// animation's clock (ms): `None` when nothing runs (F-LGT-13). Live
    /// effects show the colours last written.
    pub(crate) fn frame_now(&self, id: &str) -> Option<(u64, usize, Frame)> {
        let running = lock(&self.running);
        let r = running.get(id).filter(|r| !r.task.is_finished())?;
        let t = r.start.elapsed().as_millis() as u64;
        let mut frame = r.animation.frame(t);
        let live = [Input::Press, Input::Screen, Input::Audio].iter().any(|i| r.animation.uses(*i));
        if live {
            for (f, s) in frame.iter_mut().zip(r.shown.iter()).take(r.animation.len()) {
                let v = s.load(Ordering::Relaxed);
                if v != 0 {
                    f.1 = Rgb::new((v >> 16) as u8, (v >> 8) as u8, v as u8);
                }
            }
        }
        Some((t, r.animation.len(), frame))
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

/// What a running effect reads besides its clock.
struct Inputs {
    press: Arc<AtomicU64>,
    epoch: Instant,
    live: Arc<Hub>,
    shown: Arc<Shown>,
}

/// Plays `animation` until aborted, the agent stops or the device is gone.
/// The capture leases live as long as the task (dropped with it), and are
/// given back while the lights are off.
async fn run(
    worker: DeviceWorker,
    animation: Animation,
    start: tokio::time::Instant,
    mut asleep: watch::Receiver<bool>,
    inputs: Inputs,
    mut stop: watch::Receiver<bool>,
) {
    let mut tick = tokio::time::interval(FRAME);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut last: [Option<Rgb>; MAX_ZONES] = [None; MAX_ZONES];
    let n = animation.len;
    let mut leases = Leases { screen: None, audio: None, press: inputs.press, epoch: inputs.epoch };
    let live_inputs = [Input::Press, Input::Screen, Input::Audio].iter().any(|i| animation.uses(*i));
    let mut live = Live::default();
    let mut state = LiveState::default();
    let mut leased = false;
    let mut writer = FrameWriter::new();
    loop {
        if *asleep.borrow_and_update() {
            // No frame, no capture, no timer until the lights come back;
            // then written again in full.
            leases.close();
            leased = false;
            last = [None; MAX_ZONES];
            state = LiveState::default();
            tokio::select! {
                r = asleep.wait_for(|a| !*a) => if r.is_err() { break },
                _ = stop.changed() => break,
            }
            tick.reset_immediately();
            continue;
        }
        if !leased {
            leases.open(&animation, &inputs.live);
            leased = true;
        }
        tokio::select! {
            _ = tick.tick() => {}
            _ = stop.changed() => break,
        }
        if *asleep.borrow() {
            continue;
        }
        let t = start.elapsed().as_millis() as u64;
        let frame = if live_inputs {
            leases.read(&mut live);
            let f = animation.frame_live(t, &live, &mut state);
            for (s, (_, c)) in inputs.shown.iter().zip(&f[..n]) {
                s.store(1 << 24 | u32::from(c.r) << 16 | u32::from(c.g) << 8 | u32::from(c.b), Ordering::Relaxed);
            }
            f
        } else {
            animation.frame(t)
        };
        let mut changed = [false; MAX_ZONES];
        for i in 0..n {
            changed[i] = last[i] != Some(frame[i].1);
        }
        if !changed[..n].contains(&true) {
            continue;
        }
        let job = FrameJob { frame, changed, len: n, asleep: Some(asleep.clone()) };
        match writer.write(&worker, job).await {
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
    use super::{soft_effect, Animation, Live, LiveState, SoftEffect, MAX_ZONES};
    use crate::capture::audio::{BANDS, SILENCE_DB};
    use ogh_hid::features::color_led::{effect_id, Rgb};
    use ogh_model::lighting_adv::{AudioVisualizer, EchoPress, Region, ScreenSampler};
    use ogh_model::lighting_fx::Input;
    use ogh_model::LightingEffect;
    use serde_json::json;

    /// F-LGT-09/10/11: presses, screen colours and sound levels make the
    /// colours of their zones; the others keep their clock.
    #[test]
    fn live_inputs_drive_the_frame() {
        let echo = SoftEffect::EchoPress(EchoPress { rest: [0; 3], echo: [255, 0, 0], speed_ms: 1000 });
        let screen = SoftEffect::ScreenSampler(ScreenSampler {
            region: Region::FULL,
            color_boost: 0.0,
            smoothing: true,
            background: [0, 0, 9],
            rate_hz: 20,
        });
        let audio = SoftEffect::AudioVisualizer(AudioVisualizer::of(None));
        let a = Animation::new(&[(0, echo), (1, screen), (2, audio)], 100);
        assert!(a.uses(Input::Press) && a.uses(Input::Screen) && a.uses(Input::Audio) && !a.uses(Input::Clock));
        assert_eq!(a.regions()[1], Some((Region::FULL, 20)));
        let mut state = LiveState::default();
        let mut live = Live::default();
        let f = a.frame_live(0, &live, &mut state);
        assert_eq!([f[0].1, f[1].1, f[2].1], [Rgb::new(0, 0, 0), Rgb::new(0, 0, 9), Rgb::new(0, 0, 0)], "at rest");
        live.since_press_ms = Some(0);
        live.screen[1] = Some([200, 100, 0]);
        live.bands = Some(([0.0; BANDS], 0.0));
        let f = a.frame_live(33, &live, &mut state);
        assert_eq!(f[0], (0, Rgb::new(255, 0, 0)), "echo at the press");
        assert_eq!(f[1], (1, Rgb::new(40, 20, 7)), "smoothed towards the screen colour");
        assert_eq!(f[2], (2, Rgb::new(0, 255, 255)), "loud: full colour");
        live.bands = Some(([SILENCE_DB; BANDS], 0.0));
        let g = a.frame_live(66, &live, &mut state).map(|z| z.1.g)[2];
        assert!((200..255).contains(&g), "the level falls gradually: {g}");
    }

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
        for id in ["COLORWAVE", "COLORWAVE_S", "RIPPLE", "RIPPLE_S", "KITT", "DECOMPOSITION", "COLOR_CYCLE_S", "KEYFRAME"] {
            let e = effect(json!({"id": id, "zoneType": "ZONE_PRIMARY"}));
            assert!(soft_effect(&e, &all).is_some(), "{id}");
        }
        let unknown = effect(json!({"id": "SNIPE_PULSE_CP", "zoneType": "ZONE_PRIMARY"}));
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
