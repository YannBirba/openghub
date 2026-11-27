//! F-INT-05: reactive lighting of Counter-Strike, played by the agent like
//! its software effects (`crate::lighting_fx`: FIXED colour per zone,
//! 30 frames per second, only changed zones written).
//!
//! While the game posts its state ([`super::gsi`]) the lighting of every
//! device with lighting zones shows it, as a game driving the LED SDK
//! would (G HUB's `INTEGRATION_SDK_PRIORITY_LIGHTING`); it needs G HUB's
//! "allow games to control the lighting" setting (F-LGT-20). Without a
//! post for [`TIMEOUT`] (the game sends one at least every heartbeat) the
//! task ends and the profile's lighting is applied again. No task, no
//! timer, while the game does not post; no frame timer either while the
//! lights of every device are off after inactivity (F-LGT-14/17).
//!
//! Colours come from the integration's options (G HUB's CS:GO applet:
//! `colors/{terrorist, counterTerrorist, menu, ammo, chat}`,
//! `colors/{flash_winning_team, show_chat}`, `misc/{show_health,
//! flash_health, flash_health_percent, flash_ammo, flash_ammo_percent}`).
//! HYPOTHESIS (the applet's layout on a mouse is not observed): even zones
//! show the health in the team's colour (dimmed with it, blinking under
//! `flash_health_percent`), odd zones the active weapon's clip in the ammo
//! colour; a planted bomb pulses red, an exploded one is orange, a
//! flashbang whitens everything, the winner's colour blinks between rounds.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use ogh_hid::features::color_led::Rgb;

use super::gsi::{Bomb, CsState, Team};
use crate::agent::Inner;
use crate::db::lock;
use crate::devices::{FrameJob, FrameWriter};
use crate::lighting_fx::{FRAME, MAX_ZONES};

/// The game is considered gone after this long without a post.
pub(crate) const TIMEOUT: Duration = Duration::from_secs(super::gsi::HEARTBEAT_S as u64 * 3);
/// Frames between two refreshes of the device list (about a second).
const REFRESH_FRAMES: u32 = 30;

/// Colours and switches of the integration's options.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Look {
    pub terrorist: [u8; 3],
    pub counter_terrorist: [u8; 3],
    pub menu: [u8; 3],
    pub ammo: [u8; 3],
    pub chat: [u8; 3],
    pub show_chat: bool,
    pub flash_winner: bool,
    pub show_health: bool,
    pub flash_health: bool,
    pub flash_health_percent: u8,
    pub flash_ammo: bool,
    pub flash_ammo_percent: u8,
}

impl Default for Look {
    /// G HUB's defaults (corpus `get__api__v1__integrations`).
    fn default() -> Self {
        Self {
            terrorist: [163, 86, 0],
            counter_terrorist: [0, 0, 255],
            menu: [255; 3],
            ammo: [255; 3],
            chat: [255; 3],
            show_chat: true,
            flash_winner: true,
            show_health: true,
            flash_health: true,
            flash_health_percent: 30,
            flash_ammo: true,
            flash_ammo_percent: 20,
        }
    }
}

const BLACK: [u8; 3] = [0; 3];
const WHITE: [u8; 3] = [255; 3];
const RED: [u8; 3] = [255, 0, 0];
const ORANGE: [u8; 3] = [255, 80, 0];

fn scale(c: [u8; 3], k: f32) -> [u8; 3] {
    c.map(|v| (f32::from(v) * k.clamp(0.0, 1.0)).round() as u8)
}

fn mix(a: [u8; 3], b: [u8; 3], k: f32) -> [u8; 3] {
    let k = k.clamp(0.0, 1.0);
    [0, 1, 2].map(|i| (f32::from(a[i]) + (f32::from(b[i]) - f32::from(a[i])) * k).round() as u8)
}

/// On during the first half of each period of a `hz` blink.
fn blink_on(t_ms: u64, hz: u64) -> bool {
    (t_ms * hz * 2 / 1000).is_multiple_of(2)
}

/// Colour of zone `rank` (of `zones`) at `t_ms` for game state `s`.
pub(crate) fn color(s: &CsState, look: &Look, t_ms: u64, rank: usize, zones: usize) -> [u8; 3] {
    let team = |t: Team| match t {
        Team::T => look.terrorist,
        Team::Ct => look.counter_terrorist,
        Team::None => look.menu,
    };
    if !s.playing {
        return look.menu;
    }
    let mut c = if s.chat && look.show_chat {
        look.chat
    } else if s.winner != Team::None && look.flash_winner {
        if blink_on(t_ms, 2) { team(s.winner) } else { BLACK }
    } else if zones > 1 && rank % 2 == 1 {
        match s.ammo {
            Some((clip, max)) if max > 0 => {
                let frac = f32::from(clip) / f32::from(max);
                let low = look.flash_ammo && frac * 100.0 <= f32::from(look.flash_ammo_percent);
                if low && !blink_on(t_ms, 2) { BLACK } else { scale(look.ammo, frac.max(0.1)) }
            }
            // A weapon without a clip (knife, grenade).
            _ => scale(team(s.team), 0.3),
        }
    } else if !look.show_health {
        team(s.team)
    } else if s.health == 0 {
        scale(team(s.team), 0.05)
    } else {
        let low = look.flash_health && s.health <= look.flash_health_percent;
        if low && !blink_on(t_ms, 2) { BLACK } else { scale(team(s.team), f32::from(s.health.max(10)) / 100.0) }
    };
    if s.winner == Team::None {
        match s.bomb {
            Bomb::Planted => {
                let pulse = 0.5 - 0.5 * (t_ms as f32 * std::f32::consts::TAU / 1000.0).cos();
                c = mix(c, RED, 0.8 * pulse);
            }
            Bomb::Exploded => c = ORANGE,
            Bomb::None | Bomb::Defused => {}
        }
    }
    if s.flashed > 0 {
        c = mix(c, WHITE, f32::from(s.flashed) / 255.0);
    }
    c
}

/// The last post and when it came.
struct Shared {
    state: Mutex<(CsState, Instant)>,
    look: Mutex<Look>,
    /// The game drives the lighting (the profile's is not written).
    active: AtomicBool,
}

/// The game's lighting.
pub(crate) struct GameFx {
    shared: Arc<Shared>,
    task: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

impl Default for GameFx {
    fn default() -> Self {
        Self {
            shared: Arc::new(Shared {
                state: Mutex::new((CsState::default(), Instant::now())),
                look: Mutex::new(Look::default()),
                active: AtomicBool::new(false),
            }),
            task: Mutex::new(None),
        }
    }
}

impl GameFx {
    /// Whether the game drives the lighting now.
    pub(crate) fn active(&self) -> bool {
        self.shared.active.load(Ordering::SeqCst)
    }

    /// New options.
    pub(crate) fn set_look(&self, look: Look) {
        *lock(&self.shared.look) = look;
    }

    /// A post of the game: shown, the lighting taken over if needed.
    pub(crate) fn post(&self, inner: Weak<Inner>, s: CsState) {
        *lock(&self.shared.state) = (s, Instant::now());
        let mut task = lock(&self.task);
        if self.active() && task.as_ref().is_some_and(|t| !t.is_finished()) {
            return;
        }
        self.shared.active.store(true, Ordering::SeqCst);
        *task = Some(tokio::spawn(run(inner, self.shared.clone())));
    }

    /// Gives the lighting back (integration disabled): the task ends at
    /// its next frame, restoring what the devices showed.
    pub(crate) fn stop(&self) {
        self.shared.active.store(false, Ordering::SeqCst);
    }
}

/// A device lit by the game.
struct Target {
    id: String,
    worker: crate::devices::DeviceWorker,
    zones: [u8; MAX_ZONES],
    len: usize,
    last: [Option<Rgb>; MAX_ZONES],
    /// What the zones showed before the game (given back at the end).
    saved: Vec<ogh_hid::device::SavedZone>,
}

fn targets(inner: &Inner) -> Vec<Target> {
    inner
        .devices
        .connected_handles()
        .into_iter()
        .filter(|d| !d.probe.onboard_mode && !d.probe.zones.is_empty())
        .filter(|d| crate::api::require_feature(d, ogh_hid::features::ids::COLOR_LED_EFFECTS).is_ok())
        .map(|d| {
            let mut zones = [0u8; MAX_ZONES];
            let len = d.probe.zones.len().min(MAX_ZONES);
            for (z, p) in zones.iter_mut().zip(&d.probe.zones) {
                *z = p.index;
            }
            Target { id: d.info.id.clone(), worker: d.worker.clone(), zones, len, last: [None; MAX_ZONES], saved: Vec::new() }
        })
        .collect()
}

async fn run(inner: Weak<Inner>, shared: Arc<Shared>) {
    let Some((mut stop, mut woke)) = inner.upgrade().map(|i| (i.shutdown_signal(), i.soft_fx.wakes())) else {
        return;
    };
    tracing::info!("game lighting started");
    let start = tokio::time::Instant::now();
    let mut tick = tokio::time::interval(FRAME);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut devices: Vec<Target> = Vec::new();
    let mut frames = 0u32;
    let mut writer = FrameWriter::new();
    loop {
        tokio::select! {
            _ = tick.tick() => {}
            _ = stop.changed() => break,
        }
        let Some(agent) = inner.upgrade() else { return };
        let (state, at) = *lock(&shared.state);
        let stopped = !shared.active.load(Ordering::SeqCst);
        if stopped || at.elapsed() > TIMEOUT || agent.pc_shutting_down.load(Ordering::SeqCst) {
            break;
        }
        if frames.is_multiple_of(REFRESH_FRAMES) {
            if !agent.led_sdk_allowed() {
                break;
            }
            // Devices still there keep what they show and what they
            // showed before; new ones are saved first.
            let mut old = std::mem::replace(&mut devices, targets(&agent));
            for d in &mut devices {
                if let Some(o) = old.iter_mut().find(|o| o.id == d.id) {
                    d.last = o.last;
                    d.saved = std::mem::take(&mut o.saved);
                } else {
                    // The profile's animation would fight the game's frames.
                    agent.soft_fx.stop(&d.id);
                    d.saved = d.worker.call(|h| h.save_lights()).await.ok().and_then(Result::ok).unwrap_or_default();
                }
            }
        }
        frames = frames.wrapping_add(1);
        let look = *lock(&shared.look);
        let t = start.elapsed().as_millis() as u64;
        // Seen before the flags are read: a device waking after this is
        // not missed by the wait below.
        woke.mark_unchanged();
        let mut lit = false;
        for d in &mut devices {
            if d.len > 0 && agent.soft_fx.is_asleep(&d.id) {
                d.last = [None; MAX_ZONES];
                continue;
            }
            lit |= d.len > 0;
            let n = d.len;
            let mut frame = [(0u8, Rgb::default()); MAX_ZONES];
            let mut changed = [false; MAX_ZONES];
            for i in 0..n {
                let [r, g, b] = color(&state, &look, t, i, n);
                frame[i] = (d.zones[i], Rgb::new(r, g, b));
                changed[i] = d.last[i] != Some(frame[i].1);
            }
            if !changed[..n].contains(&true) {
                continue;
            }
            let job = FrameJob { frame, changed, len: n, asleep: None };
            match writer.write(&d.worker, job).await {
                Ok(Ok(())) => {
                    for (l, (_, c)) in d.last.iter_mut().zip(&frame[..n]) {
                        *l = Some(*c);
                    }
                }
                Ok(Err(e)) => tracing::debug!(device = %d.id, "game lighting frame not written: {e}"),
                Err(_) => d.len = 0,
            }
        }
        if !lit && devices.iter().any(|d| d.len > 0) {
            // Every device has its lights off: no frame until one comes
            // back, the device list and the game's timeout checked again
            // about every second.
            drop(agent);
            tokio::select! {
                _ = woke.changed() => {}
                _ = stop.changed() => break,
                _ = tokio::time::sleep(FRAME * REFRESH_FRAMES) => {}
            }
            frames = 0;
            tick.reset_immediately();
        }
    }
    tracing::info!("game lighting ended");
    shared.active.store(false, Ordering::SeqCst);
    let Some(agent) = inner.upgrade() else { return };
    if agent.pc_shutting_down.load(Ordering::SeqCst) {
        return;
    }
    // What the devices showed, then the profile's lighting where it has
    // some (a setting the profile does not assign is left alone).
    for d in devices.into_iter().filter(|d| !d.saved.is_empty()) {
        let saved = d.saved;
        if let Ok(Err(e)) = d.worker.call(move |h| h.restore_lights(&saved)).await {
            tracing::debug!(device = %d.id, "lighting not restored after the game: {e}");
        }
    }
    agent.apply_all().await;
}

#[cfg(test)]
mod tests {
    use super::{color, Look, BLACK, ORANGE};
    use crate::integrations::gsi::{Bomb, CsState, Team};

    fn playing() -> CsState {
        CsState { playing: true, team: Team::Ct, health: 100, ammo: Some((20, 20)), ..CsState::default() }
    }

    #[test]
    fn game_colors() {
        let look = Look::default();
        assert_eq!(color(&CsState::default(), &look, 0, 0, 1), look.menu, "menus");
        let s = playing();
        assert_eq!(color(&s, &look, 0, 0, 2), look.counter_terrorist, "health zone");
        assert_eq!(color(&s, &look, 0, 1, 2), look.ammo, "ammo zone");
        let t = CsState { team: Team::T, health: 50, ..s };
        assert_eq!(color(&t, &look, 0, 0, 1), [82, 43, 0], "dimmed with the health");
        // Low health blinks at 2 Hz: on, then off a quarter second later.
        let low = CsState { health: 20, ..s };
        assert_eq!(color(&low, &look, 0, 0, 1), [0, 0, 51]);
        assert_eq!(color(&low, &look, 300, 0, 1), BLACK);
        assert_eq!(color(&CsState { health: 0, ..s }, &look, 0, 0, 1), [0, 0, 13], "dead");
        let empty = CsState { ammo: Some((2, 20)), ..s };
        assert_eq!(color(&empty, &look, 300, 1, 2), BLACK, "low ammo blinks");
        assert_eq!(color(&CsState { ammo: None, ..s }, &look, 0, 1, 2), [0, 0, 77], "no clip");
        // Bomb, flash, round over, chat.
        assert_eq!(color(&CsState { bomb: Bomb::Exploded, ..s }, &look, 0, 0, 1), ORANGE);
        let planted = CsState { bomb: Bomb::Planted, ..s };
        assert_eq!(color(&planted, &look, 0, 0, 1), look.counter_terrorist, "pulse at rest");
        assert_eq!(color(&planted, &look, 500, 0, 1), [204, 0, 51], "pulse at its peak");
        assert_eq!(color(&CsState { flashed: 255, ..s }, &look, 0, 0, 2), [255; 3]);
        let over = CsState { winner: Team::T, ..s };
        assert_eq!(color(&over, &look, 0, 1, 2), look.terrorist);
        assert_eq!(color(&over, &look, 300, 0, 2), BLACK);
        assert_eq!(color(&CsState { chat: true, ..s }, &Look { chat: [1, 2, 3], ..look }, 0, 0, 1), [1, 2, 3]);
        let no_health = Look { show_health: false, ..look };
        assert_eq!(color(&low, &no_health, 300, 0, 1), look.counter_terrorist);
    }
}
