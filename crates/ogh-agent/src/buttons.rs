//! Host-mode buttons: physical presses → the active profile's assignments.
//!
//! In host mode (0x8100 `onboardMode = host`) the firmware no longer runs
//! the onboard profile's button table: the host is expected to implement the
//! assignments. For each device with 0x8110 MouseButtonSpy the agent:
//!
//! 1. builds a *plan* from the active profile: a button whose effective
//!    assignment (profile, persistent assignment, or the model default) is
//!    its own native click (`G1` → primary click…) on both G-Shift layers
//!    keeps its identity mapping and is left to the OS; every other button
//!    is *diverted*: its mapping code is set to 0 (no HID report) and the
//!    agent runs its assignment;
//! 2. writes the mapping and starts the spy when at least one button is
//!    diverted, restores the identity mapping and stops the spy otherwise
//!    (also when the device goes to onboard mode and at shutdown);
//! 3. reads the 0x8110 events on a dedicated thread blocked on a second HID
//!    handle (`ogh_hid::NotificationListener`, no polling) and forwards them
//!    to the agent task, which resolves the slot (`<prefix>_g<N>_m<M>`, or
//!    its `_shifted` twin while G-Shift is held) and executes the card:
//!    keystrokes, mouse buttons / wheel, media keys and sequences through an
//!    `ogh_input::MacroPlayer` (on its own thread), DPI actions on the
//!    device, profile cycling and G-Shift in the agent.
//!
//! HYPOTHESIS (see `docs/hidpp-buttons.md`): spy bit *n* is the button of
//! onboard-profile index *n*, i.e. slot `g<n+1>`; mapping code *n + 1* is the
//! native click of button *n*.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc as std_mpsc, Arc, Mutex};
use std::time::Duration;

use ogh_hid::features::button_spy::{ButtonMapping, ButtonMask};
use ogh_hid::features::ids;
use ogh_hid::{Notification, NotificationListener};
use ogh_input::{InputSynth, MacroPlayer, NullSynth};
use ogh_model::card_id::G_SHIFT_DEFAULT_CARD_ID;
use ogh_model::slot::SlotId;
use ogh_model::{Card, Macro, MacroKind, MouseAction};
use ogh_protocol::{AnyPayload, Broadcast, TypeUrl};
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, watch};

use crate::agent::Inner;
use crate::config::InputBackend;
use crate::db::lock;
use crate::devices::Connected;
use crate::engine::card_for_slot;
use crate::types::{urls, DpiPayload};

/// Path of the button event broadcasts (Open G HUB extension).
pub const PATH_INPUT_EVENTS: &str = "/input_tracker/events";

/// Safety-net timeout of the listener threads: they normally wake only on
/// a report (the reply to `stopSpy` wakes them when they must exit).
const LISTENER_TIMEOUT: Duration = Duration::from_secs(60);
/// Events kept for `GET /input_tracker/events`.
const RECENT_EVENTS: usize = 32;

/// `input_tracker.ButtonEvent` (Open G HUB extension).
pub fn event_url() -> TypeUrl {
    TypeUrl::logi("input_tracker", "ButtonEvent")
}

/// `input_tracker.ButtonEvent.List` (Open G HUB extension).
pub fn event_list_url() -> TypeUrl {
    TypeUrl::logi("input_tracker", "ButtonEvent.List")
}

/// What the agent did with a button transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Handling {
    /// Left to the device / OS (native click).
    #[default]
    Native,
    /// Played by the macro player (keys, mouse, media, sequences).
    Macro,
    /// DPI change on the device.
    Dpi,
    /// Profile cycled.
    ProfileCycle,
    /// G-Shift layer engaged / released.
    GShift,
    /// Disabled button ("no action").
    None,
    /// System audio action (mute output / microphone).
    Audio,
    /// Lighting brightness stepped.
    Lighting,
    /// Application started.
    Launch,
    /// Battery level shown (F-ASG-09 `BATTERY_LIFE`).
    Battery,
    /// Integration action sent (OBS).
    Integration,
    /// Assignment the agent cannot execute (audio, lighting…).
    Unsupported,
}

/// A button transition, broadcast on [`PATH_INPUT_EVENTS`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ButtonEvent {
    /// Device id.
    pub device_id: String,
    /// Slot resolved (`g502hero_g6_m1`, `…_shifted`).
    pub slot_id: String,
    /// Card executed (empty for a native button).
    pub card_id: String,
    /// Pressed (`false` = released).
    pub pressed: bool,
    /// G-Shift layer active at press time.
    pub g_shift: bool,
    /// What was done.
    pub handling: Handling,
}

/// `GET /input_tracker/events` payload: the most recent events.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ButtonEventList {
    /// Oldest first.
    pub events: Vec<ButtonEvent>,
}

/// A 0x8110 event from a listener thread.
#[derive(Debug)]
pub(crate) struct SpyEvent {
    device: String,
    generation: u64,
    mask: ButtonMask,
    /// When the HID report was read (latency of the handling, logged).
    received: std::time::Instant,
}

/// Work for the agent task: button events, and the saved lighting effects
/// macros apply (F-MAC-09; the macro thread cannot reach the devices).
#[derive(Debug)]
pub(crate) enum EngineEvent {
    Spy(SpyEvent),
    ApplyEffect(String),
}

/// What a held button must undo on release.
#[derive(Debug, Clone)]
enum Held {
    Macro { trigger: String },
    DpiShift,
    GShift,
    Nothing,
}

/// DPI levels of the active profile, as the device can apply them.
#[derive(Debug, Clone, Default)]
struct DpiCursor {
    levels: Vec<u16>,
    index: usize,
    default_index: usize,
    shift: Option<u16>,
}

impl DpiCursor {
    fn current(&self) -> Option<u16> {
        self.levels.get(self.index).copied()
    }
}

/// Per-device state.
#[derive(Default)]
struct DeviceButtons {
    count: u8,
    /// Mapping last written (`None`: never written, identity assumed).
    mapping: Option<ButtonMapping>,
    spying: bool,
    generation: u64,
    listener_stop: Option<Arc<AtomicBool>>,
    prev: ButtonMask,
    gshift: bool,
    m_state: u32,
    held: HashMap<u8, Held>,
    dpi: DpiCursor,
}

enum InputJob {
    /// Trigger, macro, and when the button's HID report was read.
    Press(String, Box<Macro>, std::time::Instant),
    Release(String),
    StopAll,
    /// Opens the injector ahead of the first press (nothing sent).
    Open,
}

/// Host-mode button engine (one per agent).
pub(crate) struct Buttons {
    enabled: bool,
    backend: InputBackend,
    devices: Mutex<HashMap<String, DeviceButtons>>,
    events: mpsc::UnboundedSender<EngineEvent>,
    generation: AtomicU64,
    input: Mutex<Option<std_mpsc::Sender<InputJob>>>,
    recent: Mutex<VecDeque<ButtonEvent>>,
}

impl Buttons {
    pub(crate) fn new(
        enabled: bool,
        backend: InputBackend,
    ) -> (Self, mpsc::UnboundedReceiver<EngineEvent>) {
        let (events, rx) = mpsc::unbounded_channel();
        (
            Self {
                enabled,
                backend,
                devices: Mutex::new(HashMap::new()),
                events,
                generation: AtomicU64::new(1),
                input: Mutex::new(None),
                recent: Mutex::new(VecDeque::new()),
            },
            rx,
        )
    }

    /// Recent events, oldest first.
    pub(crate) fn recent(&self) -> ButtonEventList {
        ButtonEventList {
            events: lock(&self.recent).iter().cloned().collect(),
        }
    }

    /// Forgets a detached device (its listener thread exits on its own:
    /// the HID handle fails once the device is gone).
    pub(crate) fn forget(&self, id: &str) {
        if let Some(st) = lock(&self.devices).remove(id) {
            if let Some(stop) = st.listener_stop {
                stop.store(true, Ordering::Release);
            }
        }
        self.send_input(InputJob::StopAll);
    }

    /// Sends a job to the input thread, starting it on first use (the OS
    /// injector is only opened when a diverted button is pressed).
    fn send_input(&self, job: InputJob) {
        let mut guard = lock(&self.input);
        if guard.is_none() {
            if matches!(job, InputJob::StopAll) {
                return;
            }
            let (tx, rx) = std_mpsc::channel::<InputJob>();
            let backend = self.backend.clone();
            let effects = self.events.clone();
            let spawned = std::thread::Builder::new()
                .name("ogh-input".into())
                .stack_size(256 * 1024)
                .spawn(move || {
                    let synth: Box<dyn InputSynth> = match backend {
                        InputBackend::Platform => ogh_input::platform_synth(),
                        InputBackend::Recording(r) => Box::new(r),
                        InputBackend::Disabled => Box::new(NullSynth),
                    };
                    // F-MAC-09: lighting steps hand their effect to the agent
                    // task and go on (the device write is not awaited).
                    let apply: ogh_input::EffectApplier = Arc::new(move |id: &str| {
                        effects.send(EngineEvent::ApplyEffect(id.to_owned())).map_err(|_| "agent stopped".to_owned())
                    });
                    let player = MacroPlayer::new(synth)
                        .with_launcher(std::sync::Arc::new(crate::launch::start))
                        .with_effects(apply);
                    while let Ok(job) = rx.recv() {
                        let r = match job {
                            InputJob::Press(t, m, received) => {
                                let r = player.press(&t, &m);
                                // End to end: HID report read → input injected.
                                tracing::info!(trigger = %t, latency_us = received.elapsed().as_micros() as u64, "macro injected");
                                r
                            }
                            InputJob::Release(t) => player.release(&t),
                            InputJob::Open => Ok(()),
                            InputJob::StopAll => {
                                player.stop_all();
                                Ok(())
                            }
                        };
                        if let Err(e) = r {
                            tracing::warn!("assignment playback failed: {e}");
                        }
                    }
                    player.stop_all();
                });
            match spawned {
                Ok(_) => *guard = Some(tx),
                Err(e) => {
                    tracing::error!("cannot start the input thread: {e}");
                    return;
                }
            }
        }
        if let Some(tx) = guard.as_ref() {
            if tx.send(job).is_err() {
                *guard = None;
            }
        }
    }
}

/// Mapping code keeping button `index` native, when its card is its own
/// click (`G<n>` → mouse button *n*).
fn native_code(card: Option<&Card>, index: u8) -> Option<u8> {
    let m = card?.macro_.as_ref()?;
    match m.kind() {
        MacroKind::Mouse(mm)
            if mm.action == MouseAction::Button && mm.hid_usage == u32::from(index) + 1 =>
        {
            Some(index + 1)
        }
        _ => None,
    }
}

/// Spawns the thread waiting for the device's 0x8110 events.
fn spawn_listener(
    device: String,
    generation: u64,
    mut listener: NotificationListener,
    tx: mpsc::UnboundedSender<EngineEvent>,
    stop: Arc<AtomicBool>,
) -> std::io::Result<()> {
    std::thread::Builder::new()
        .name(format!("ogh-spy-{device}"))
        .stack_size(128 * 1024)
        .spawn(move || {
            while !stop.load(Ordering::Acquire) {
                match listener.next(LISTENER_TIMEOUT) {
                    Ok(Some(Notification::Buttons(mask))) => {
                        if stop.load(Ordering::Acquire) {
                            break;
                        }
                        let ev = SpyEvent {
                            received: std::time::Instant::now(),
                            device: device.clone(),
                            generation,
                            mask,
                        };
                        if tx.send(EngineEvent::Spy(ev)).is_err() {
                            break;
                        }
                    }
                    Ok(_) => {}
                    Err(e) => {
                        tracing::debug!(%device, "button listener stops: {e}");
                        break;
                    }
                }
            }
        })
        .map(|_| ())
}

/// Receives the listener events and the onboard-mode changes.
pub(crate) async fn event_task(
    inner: Arc<Inner>,
    mut rx: mpsc::UnboundedReceiver<EngineEvent>,
    mut stop: watch::Receiver<bool>,
) {
    let mut bus = inner.bus.receiver();
    let onboard = crate::bus::PathFilter::new("/onboard_profiles/%(id)s/onboard_mode");
    loop {
        tokio::select! {
            ev = rx.recv() => match ev {
                Some(EngineEvent::Spy(ev)) => inner.on_spy_event(ev).await,
                Some(EngineEvent::ApplyEffect(id)) => inner.apply_saved_effect(&id).await,
                None => break,
            },
            b = bus.recv() => match b {
                Ok(b) if onboard.matches(&b.path) => {
                    if let Some(id) = b.path.split('/').nth(2) {
                        if let Ok(dev) = inner.devices.get(id) {
                            inner.configure_buttons(&dev, None).await;
                        }
                    }
                }
                Ok(_) => {}
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                Err(_) => break,
            },
            _ = stop.changed() => break,
        }
    }
}

impl Inner {
    /// Brings the device's button mapping and spy in line with the active
    /// profile (called after every profile application). `applied_dpi` is
    /// the DPI the profile just set, to position the DPI cursor.
    /// Memory bank (M1…Mn) of a device; 1 for one-bank devices.
    pub(crate) fn m_state(&self, id: &str) -> u32 {
        lock(&self.buttons.devices).get(id).map_or(1, |s| s.m_state.max(1))
    }

    /// F-ASG-13: switches the device to bank `m` (1-based, within its
    /// count): its buttons then run the `_m<m>` assignments; diversion is
    /// recomputed for the bank.
    pub(crate) async fn set_m_state(&self, dev: &Connected, m: u32) -> Result<(), String> {
        let count = dev.info.mstate_count();
        if !(1..=count).contains(&m) {
            return Err(format!("memory bank {m} outside 1..={count}"));
        }
        if let Some(st) = lock(&self.buttons.devices).get_mut(&dev.info.id) {
            st.m_state = m;
        }
        self.configure_buttons(dev, None).await;
        Ok(())
    }

    pub(crate) async fn configure_buttons(&self, dev: &Connected, applied_dpi: Option<u16>) {
        if !self.buttons.enabled
            || !dev
                .probe
                .identity
                .features
                .iter()
                .any(|f| f.id == ids::MOUSE_BUTTON_SPY)
        {
            return;
        }
        let id = dev.info.id.clone();
        let count = {
            let known = lock(&self.buttons.devices).get(&id).map(|s| s.count);
            match known {
                Some(c) => c,
                None => match dev.worker.call(|d| d.spy_button_count()).await {
                    Ok(Ok(c)) => {
                        let c = c.min(16);
                        lock(&self.buttons.devices)
                            .entry(id.clone())
                            .or_insert_with(|| DeviceButtons {
                                m_state: 1,
                                ..Default::default()
                            })
                            .count = c;
                        c
                    }
                    Ok(Err(e)) => {
                        tracing::warn!(%id, "0x8110 getMouseButtonCount failed: {e}");
                        return;
                    }
                    Err(e) => {
                        tracing::warn!(%id, "{e}");
                        return;
                    }
                },
            }
        };
        let identity = ButtonMapping::identity(count);
        let wanted = if dev.probe.onboard_mode {
            identity
        } else {
            self.button_plan(dev, count)
        };
        if !dev.probe.onboard_mode {
            self.reset_dpi_cursor(dev, applied_dpi);
        }
        let need_spy = wanted != identity;
        let (write_mapping, toggle_spy) = {
            let devs = lock(&self.buttons.devices);
            let st = devs.get(&id);
            let current = st.and_then(|s| s.mapping).unwrap_or(identity);
            let spying = st.is_some_and(|s| s.spying);
            (current != wanted, spying != need_spy)
        };
        // A diverted button may play a macro: the OS injector is opened
        // now, so the first press is not lost while the compositor picks
        // up the new virtual device (Linux).
        if need_spy {
            self.buttons.send_input(InputJob::Open);
        }
        if !write_mapping && !toggle_spy {
            return;
        }
        tracing::info!(
            %id,
            diverted = ?wanted.disabled(count).collect::<Vec<_>>(),
            spy = need_spy,
            "button mapping"
        );
        // Order: mapping before starting the spy; when stopping, the
        // identity mapping is restored first so no button stays disabled.
        let r = dev
            .worker
            .call(move |d| -> ogh_hid::Result<()> {
                if write_mapping {
                    d.set_button_mapping(&wanted)?;
                }
                if toggle_spy {
                    d.set_button_spy(need_spy)?;
                }
                Ok(())
            })
            .await;
        match r {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                tracing::warn!(%id, "cannot configure 0x8110: {e}");
                return;
            }
            Err(e) => {
                tracing::warn!(%id, "{e}");
                return;
            }
        }
        let start_listener = {
            let mut devs = lock(&self.buttons.devices);
            let st = devs.entry(id.clone()).or_default();
            st.mapping = Some(wanted);
            st.spying = need_spy;
            if !need_spy {
                if let Some(stop) = st.listener_stop.take() {
                    // The stopSpy reply wakes the thread, which then exits.
                    stop.store(true, Ordering::Release);
                }
                st.prev = ButtonMask::NONE;
                st.gshift = false;
                false
            } else {
                st.listener_stop.is_none()
            }
        };
        if !need_spy {
            self.release_all(&id);
            return;
        }
        if start_listener {
            let listener = match dev.worker.call(|d| d.notification_listener()).await {
                Ok(Ok(l)) => l,
                Ok(Err(e)) => {
                    tracing::warn!(%id, "cannot open the notification listener: {e}");
                    return;
                }
                Err(e) => {
                    tracing::warn!(%id, "{e}");
                    return;
                }
            };
            let generation = self.buttons.generation.fetch_add(1, Ordering::Relaxed);
            let stop = Arc::new(AtomicBool::new(false));
            match spawn_listener(
                id.clone(),
                generation,
                listener,
                self.buttons.events.clone(),
                stop.clone(),
            ) {
                Ok(()) => {
                    let mut devs = lock(&self.buttons.devices);
                    let st = devs.entry(id).or_default();
                    st.generation = generation;
                    st.listener_stop = Some(stop);
                }
                Err(e) => tracing::error!(%id, "cannot start the button listener: {e}"),
            }
        }
    }

    /// Mapping wanted under the active profile: native code for buttons
    /// whose assignment is their own click on both layers, 0 otherwise.
    fn button_plan(&self, dev: &Connected, count: u8) -> ButtonMapping {
        let active = self.active_profile();
        let prefix = dev.info.slot_prefix.clone();
        let m = lock(&self.buttons.devices)
            .get(&dev.info.id)
            .map_or(1, |s| s.m_state.max(1));
        let mut mapping = ButtonMapping::identity(count);
        self.db.read(|c| {
            for i in 0..count {
                let g = u32::from(i) + 1;
                let base_slot = SlotId::button(&prefix, g, m, false).to_string();
                if !dev.info.slots.contains_key(&base_slot) {
                    continue; // not described by the model: leave it native
                }
                let base = card_for_slot(c, &active, dev, &base_slot);
                let shifted_slot = SlotId::button(&prefix, g, m, true).to_string();
                let shifted = card_for_slot(c, &active, dev, &shifted_slot);
                let same_when_shifted = shifted.as_ref().is_none_or(|s| {
                    s.id == G_SHIFT_DEFAULT_CARD_ID || base.as_ref().is_some_and(|b| b.id == s.id)
                });
                let native = native_code(base.as_ref(), i).filter(|_| same_when_shifted);
                mapping.set(i, native.unwrap_or(0));
            }
        });
        mapping
    }

    /// DPI levels of the active profile's mouse settings.
    fn reset_dpi_cursor(&self, dev: &Connected, applied: Option<u16>) {
        let Some(dpi) = dev.probe.dpi.as_ref() else {
            return;
        };
        let active = self.active_profile();
        let slot = SlotId::mouse_settings(&dev.info.slot_prefix).to_string();
        let table = self
            .db
            .read(|c| card_for_slot(c, &active, dev, &slot))
            .and_then(|c| c.mouse_settings)
            .map(|m| m.dpi_table);
        let snap = |v: u32| u16::try_from(v).ok().and_then(|v| dpi.supported.snap(v));
        let mut cursor = DpiCursor::default();
        if let Some(t) = table {
            cursor.levels = t
                .levels
                .iter()
                .filter(|v| **v != 0)
                .filter_map(|v| snap(*v))
                .collect();
            cursor.shift = (t.shift_dpi != 0).then(|| snap(t.shift_dpi)).flatten();
            let default = snap(t.default_dpi);
            cursor.default_index = default
                .and_then(|d| cursor.levels.iter().position(|l| *l == d))
                .unwrap_or(0);
            cursor.index = applied
                .and_then(|a| cursor.levels.iter().position(|l| *l == a))
                .unwrap_or(cursor.default_index);
        }
        if cursor.levels.is_empty() {
            cursor.levels.push(dpi.current);
        }
        if let Some(st) = lock(&self.buttons.devices).get_mut(&dev.info.id) {
            st.dpi = cursor;
        }
    }

    async fn on_spy_event(&self, ev: SpyEvent) {
        let Ok(dev) = self.devices.get(&ev.device) else {
            return;
        };
        let changes: Vec<(u8, bool)> = {
            let mut devs = lock(&self.buttons.devices);
            let Some(st) = devs.get_mut(&ev.device) else {
                return;
            };
            if st.generation != ev.generation || !st.spying {
                return;
            }
            let prev = std::mem::replace(&mut st.prev, ev.mask);
            ev.mask
                .changes_since(prev)
                .filter(|(i, _)| *i < st.count)
                .collect()
        };
        if dev.probe.onboard_mode {
            tracing::info!(device = %ev.device, "button event ignored: onboard memory mode");
            return;
        }
        for (index, down) in changes {
            if down {
                self.button_down(&dev, index, ev.received).await;
            } else {
                self.button_up(&dev, index).await;
            }
        }
    }

    /// Gives the idle agent's memory back to the system, then resolves every
    /// button of every device once (nothing is executed): the pages of the
    /// press path (settings database, cards, slot tables) are resident again,
    /// so the first press after a long idle is not slowed by page faults
    /// (9 ms of handling measured on a first press after 3 h idle).
    pub(crate) fn trim_and_warm(&self) {
        crate::agent::trim_memory();
        let started = std::time::Instant::now();
        let ids: Vec<(String, u8)> = lock(&self.buttons.devices)
            .iter()
            .map(|(id, st)| (id.clone(), st.count))
            .collect();
        let mut resolved = 0;
        for (id, count) in ids {
            let Ok(dev) = self.devices.get(&id) else { continue };
            for index in 0..count {
                std::hint::black_box(self.resolve(&dev, index));
                resolved += 1;
            }
        }
        // The event pipeline too (channel, task wake-up, device lookup): an
        // event of an impossible generation is dropped on arrival, so it can
        // never act as a press or a release.
        for id in lock(&self.buttons.devices).keys() {
            let _ = self.buttons.events.send(EngineEvent::Spy(SpyEvent {
                received: std::time::Instant::now(),
                device: id.clone(),
                generation: u64::MAX,
                mask: ButtonMask::default(),
            }));
        }
        tracing::debug!(resolved, us = started.elapsed().as_micros() as u64, "press path warmed");
    }

    /// Resolves the card of a physical button under the current layer.
    fn resolve(&self, dev: &Connected, index: u8) -> (String, Option<Card>, bool, bool) {
        let (m, gshift, native) = {
            let devs = lock(&self.buttons.devices);
            let st = devs.get(&dev.info.id);
            (
                st.map_or(1, |s| s.m_state.max(1)),
                st.is_some_and(|s| s.gshift),
                st.and_then(|s| s.mapping)
                    .is_some_and(|m| m.code(index) != 0),
            )
        };
        let active = self.active_profile();
        let prefix = &dev.info.slot_prefix;
        let g = u32::from(index) + 1;
        let base_slot = SlotId::button(prefix, g, m, false).to_string();
        self.db.read(|c| {
            if gshift {
                let shifted_slot = SlotId::button(prefix, g, m, true).to_string();
                if let Some(card) = card_for_slot(c, &active, dev, &shifted_slot)
                    .filter(|s| s.id != G_SHIFT_DEFAULT_CARD_ID)
                {
                    return (shifted_slot, Some(card), true, native);
                }
            }
            (
                base_slot.clone(),
                card_for_slot(c, &active, dev, &base_slot),
                gshift,
                native,
            )
        })
    }

    async fn button_down(&self, dev: &Connected, index: u8, received: std::time::Instant) {
        // F-LGT-11: ECHO_PRESS lights up on every press.
        self.soft_fx.pressed(&dev.info.id);
        // F-PRO-16: the profile script sees the button (1 = left).
        self.scripts_host.button(true, index.saturating_add(1));
        let (slot_id, card, gshift, native) = self.resolve(dev, index);
        let id = &dev.info.id;
        let trigger = format!("{id}/{index}");
        let card_id = card.as_ref().map(|c| c.id.clone()).unwrap_or_default();
        let (handling, held) = if native {
            (Handling::Native, Held::Nothing)
        } else {
            match card.as_ref().and_then(|c| c.macro_.as_ref()) {
                None => (Handling::None, Held::Nothing),
                Some(m) => self.execute(dev, &trigger, m, received).await,
            }
        };
        if let Some(st) = lock(&self.buttons.devices).get_mut(id) {
            st.held.insert(index, held);
        }
        // Native clicks (left / right button…) only at debug level: a game
        // session would flood the log.
        let level_native = matches!(handling, Handling::Native);
        if level_native {
            tracing::debug!(%id, %slot_id, "button down (native)");
        } else {
        tracing::info!(
            %id,
            %slot_id,
            card = %card.as_ref().map(|c| format!("{} {}", c.id, c.name)).unwrap_or_else(|| "(none)".into()),
            ?handling,
            profile = %self.active_profile(),
            // HID report read → action queued (macro, DPI, profile…).
            latency_us = received.elapsed().as_micros() as u64,
            "button down"
        );
        }
        self.record(ButtonEvent {
            device_id: id.clone(),
            slot_id,
            card_id,
            pressed: true,
            g_shift: gshift,
            handling,
        });
    }

    /// Runs the press of a macro card; returns what was done and what the
    /// release must undo.
    async fn execute(&self, dev: &Connected, trigger: &str, m: &Macro, received: std::time::Instant) -> (Handling, Held) {
        match m.kind() {
            MacroKind::Mouse(mm)
                if matches!(
                    mm.action,
                    MouseAction::DpiUp
                        | MouseAction::DpiDown
                        | MouseAction::DpiCycle
                        | MouseAction::DpiDefault
                        | MouseAction::DpiShift
                        | MouseAction::DpiGoToShift
                ) =>
            {
                let action = mm.action.clone();
                self.dpi_action(dev, &action).await;
                let held = if action == MouseAction::DpiShift {
                    Held::DpiShift
                } else {
                    Held::Nothing
                };
                (Handling::Dpi, held)
            }
            MacroKind::Keystroke(_)
            | MacroKind::Mouse(_)
            | MacroKind::Media(_)
            | MacroKind::Sequence(_) => {
                self.buttons
                    .send_input(InputJob::Press(trigger.to_owned(), Box::new(m.clone()), received));
                (
                    Handling::Macro,
                    Held::Macro {
                        trigger: trigger.to_owned(),
                    },
                )
            }
            MacroKind::Device(a) => match a.action.as_str() {
                "G_SHIFT" => {
                    if let Some(st) = lock(&self.buttons.devices).get_mut(&dev.info.id) {
                        st.gshift = true;
                    }
                    (Handling::GShift, Held::GShift)
                }
                "PROFILE_CYCLE" => {
                    self.cycle_profile().await;
                    (Handling::ProfileCycle, Held::Nothing)
                }
                // F-ASG-09: the firmware shows the level on the device's LEDs
                // (on-board special function); in host mode the agent shows
                // it as a notification / OSD instead.
                // HYPOTHESIS: G HUB's host-mode behaviour is not observed.
                "BATTERY_LIFE" => match self.show_battery_level(dev).await {
                    true => (Handling::Battery, Held::Nothing),
                    false => (Handling::Unsupported, Held::Nothing),
                },
                _ => (Handling::Unsupported, Held::Nothing),
            },
            MacroKind::Ghub(a) if a.action == "CYCLE_GHUB_PROFILE" => {
                self.cycle_profile().await;
                (Handling::ProfileCycle, Held::Nothing)
            }
            // Diverted and swallowed: the button does nothing.
            MacroKind::Ghub(a) if a.action == "DISABLE_GHUB_SLOT" => (Handling::None, Held::Nothing),
            // F-INT-02: actions of Open G HUB's local integrations (OBS).
            MacroKind::Action(a) if self.integration_action(a) => (Handling::Integration, Held::Nothing),
            // F-ASG-17: other integration actions need G HUB's applets
            // (Discord…), which Open G HUB does not have: the card is kept
            // as imported and the press is refused.
            MacroKind::Action(a) => {
                tracing::info!(integration = %a.integration_id, action = %a.action_id, "integration action not run: no applet");
                (Handling::Unsupported, Held::Nothing)
            }
            // F-ASG-11: start a program (tests and previews never do).
            MacroKind::Launch(app) => {
                if matches!(self.buttons.backend, InputBackend::Platform) {
                    match crate::launch::start(app) {
                        Ok(()) => tracing::info!(path = %app.executable_path, "application launched"),
                        Err(e) => tracing::warn!(path = %app.executable_path, "application not launched: {e}"),
                    }
                }
                (Handling::Launch, Held::Nothing)
            }
            // F-ASG-08: brightness of the device's lighting, by steps.
            MacroKind::Lighting(l) if matches!(l.action.as_str(), "CYCLE_FIRMWARE_BRIGHTNESS" | "CYCLE_SOFTWARE_BRIGHTNESS") => {
                let pct = self.cycle_brightness(dev).await;
                tracing::info!(device = %dev.info.id, pct, "lighting brightness");
                (Handling::Lighting, Held::Nothing)
            }
            // F-ASG-07: mute the default output / microphone, or switch to
            // the next one (tests and previews never touch the machine's
            // audio).
            MacroKind::Audio(a) => match crate::audio::card_action(&a.action) {
                Some(action) => {
                    if matches!(self.buttons.backend, InputBackend::Platform) {
                        tokio::task::spawn_blocking(move || match action {
                            crate::audio::AudioAction::Mute(dir) => match crate::audio::toggle_mute(dir) {
                                Ok(state) => tracing::info!(?dir, ?state, "audio mute toggled"),
                                Err(e) => tracing::warn!(?dir, "audio mute not toggled: {e}"),
                            },
                            crate::audio::AudioAction::Cycle(dir) => match crate::audio::cycle_default(dir) {
                                Ok(device) => tracing::info!(?dir, ?device, "default audio device cycled"),
                                Err(e) => tracing::warn!(?dir, "default audio device not cycled: {e}"),
                            },
                        });
                    }
                    (Handling::Audio, Held::Nothing)
                }
                None => (Handling::Unsupported, Held::Nothing),
            },
            _ => (Handling::Unsupported, Held::Nothing),
        }
    }

    async fn button_up(&self, dev: &Connected, index: u8) {
        self.scripts_host.button(false, index.saturating_add(1));
        let id = &dev.info.id;
        let held = lock(&self.buttons.devices)
            .get_mut(id)
            .and_then(|s| s.held.remove(&index))
            .unwrap_or(Held::Nothing);
        if !matches!(held, Held::Nothing) {
            tracing::info!(%id, button = index + 1, ?held, "button up");
        }
        let handling = match held {
            Held::Macro { trigger } => {
                self.buttons.send_input(InputJob::Release(trigger));
                Handling::Macro
            }
            Held::DpiShift => {
                self.dpi_shift_release(dev).await;
                Handling::Dpi
            }
            Held::GShift => {
                if let Some(st) = lock(&self.buttons.devices).get_mut(id) {
                    st.gshift = false;
                }
                Handling::GShift
            }
            Held::Nothing => Handling::Native,
        };
        let (slot_id, card, gshift, _) = self.resolve(dev, index);
        self.record(ButtonEvent {
            device_id: id.clone(),
            slot_id,
            card_id: card.map(|c| c.id).unwrap_or_default(),
            pressed: false,
            g_shift: gshift,
            handling,
        });
    }

    /// Releases everything held for a device (spy stopped).
    fn release_all(&self, id: &str) {
        let held: Vec<Held> = lock(&self.buttons.devices)
            .get_mut(id)
            .map(|s| s.held.drain().map(|(_, h)| h).collect())
            .unwrap_or_default();
        for h in held {
            if let Held::Macro { trigger } = h {
                self.buttons.send_input(InputJob::Release(trigger));
            }
        }
    }

    /// F-LUA-04: `SetMouseDPITable(levels, index)` / `SetMouseDPITableIndex`:
    /// replaces the DPI levels (until the profile is applied again) and/or
    /// selects one (1-based), on every mouse with DPI levels.
    pub(crate) async fn script_dpi(&self, levels: Option<Vec<u16>>, index: Option<usize>) {
        let ids: Vec<String> = lock(&self.buttons.devices).keys().cloned().collect();
        for id in ids {
            let Ok(dev) = self.devices.get(&id) else { continue };
            let target = {
                let mut devs = lock(&self.buttons.devices);
                let Some(st) = devs.get_mut(&id) else { continue };
                let c = &mut st.dpi;
                if let Some(l) = &levels {
                    c.levels.clone_from(l);
                    c.index = c.index.min(l.len().saturating_sub(1));
                }
                if let Some(i) = index {
                    if i == 0 || i > c.levels.len() {
                        continue;
                    }
                    c.index = i - 1;
                }
                c.current()
            };
            if let Some(v) = target {
                self.write_dpi(&dev, v).await;
            }
        }
    }

    async fn dpi_action(&self, dev: &Connected, action: &MouseAction) {
        let target = {
            let mut devs = lock(&self.buttons.devices);
            let Some(st) = devs.get_mut(&dev.info.id) else {
                return;
            };
            let c = &mut st.dpi;
            let last = c.levels.len().saturating_sub(1);
            match action {
                // HYPOTHESIS: up / down stop at the ends, cycle wraps (G HUB's
                // DPI indicator behaviour).
                MouseAction::DpiUp => c.index = (c.index + 1).min(last),
                MouseAction::DpiDown => c.index = c.index.saturating_sub(1),
                MouseAction::DpiCycle => c.index = if c.index >= last { 0 } else { c.index + 1 },
                MouseAction::DpiDefault => c.index = c.default_index,
                MouseAction::DpiShift | MouseAction::DpiGoToShift => {}
                _ => return,
            }
            match action {
                MouseAction::DpiShift | MouseAction::DpiGoToShift => c.shift.or(c.current()),
                _ => c.current(),
            }
        };
        if let Some(v) = target {
            if let Some(applied) = self.write_dpi(dev, v).await {
                // A held DPI shift is not announced (it lasts a press).
                if !matches!(action, MouseAction::DpiShift) {
                    let out = DpiPayload { value: u32::from(applied), default_dpi: 0 };
                    if let Ok(p) = AnyPayload::pack(&urls::mouse_dpi(), &out) {
                        self.bus.publish(Broadcast::new(crate::keys::PATH_OSD_DPI, Some(p)));
                    }
                    self.notify_device(&dev.info.device_model, "OSD_DPI_CHANGED", &[("DPI", applied.to_string())]);
                }
            }
        }
    }

    async fn dpi_shift_release(&self, dev: &Connected) {
        let back = lock(&self.buttons.devices)
            .get(&dev.info.id)
            .and_then(|s| s.dpi.current());
        if let Some(v) = back {
            self.write_dpi(dev, v).await;
        }
    }

    /// Writes the DPI; the value applied, if any.
    async fn write_dpi(&self, dev: &Connected, value: u16) -> Option<u16> {
        match dev.worker.call(move |d| d.set_dpi(value)).await {
            Ok(Ok(v)) => {
                let out = DpiPayload {
                    value: u32::from(v),
                    default_dpi: dev.probe.dpi.as_ref().map_or(0, |d| u32::from(d.default)),
                };
                if let Ok(p) = AnyPayload::pack(&urls::mouse_dpi(), &out) {
                    self.bus.publish(Broadcast::new(
                        format!("/mouse/{}/dpi", dev.info.id),
                        Some(p),
                    ));
                }
                Some(v)
            }
            Ok(Err(e)) => {
                tracing::warn!(id = %dev.info.id, "DPI {value} not applied: {e}");
                None
            }
            Err(e) => {
                tracing::warn!(id = %dev.info.id, "{e}");
                None
            }
        }
    }

    /// Announces the battery level of `dev` (`HOME_TOOLTIP_BATTERY_LEVEL`,
    /// level as `DEVICE_BATTERY_STATUS`); `false` when it has none.
    async fn show_battery_level(&self, dev: &Connected) -> bool {
        let percent = match crate::battery::read(dev).await {
            Ok(Some(b)) => b.percent,
            Ok(None) => None,
            Err(e) => {
                tracing::warn!(id = %dev.info.id, "battery not read: {e}");
                None
            }
        };
        let Some(p) = percent else { return false };
        self.notify_device(&dev.info.device_model, crate::notify::BATTERY_LEVEL, &[("LEVEL", format!("{p}%"))]);
        true
    }

    /// Next enabled profile of the application owning the active profile.
    async fn cycle_profile(&self) {
        let active = self.active_profile();
        let next = self.db.read(|c| {
            let app = &c.profile(&active)?.application_id;
            let list: Vec<&str> = c
                .profiles
                .iter()
                .filter(|p| &p.application_id == app && !p.disabled)
                .map(|p| p.id.as_str())
                .collect();
            let pos = list.iter().position(|p| *p == active)?;
            let next = list[(pos + 1) % list.len()];
            (next != active).then(|| next.to_owned())
        });
        if let Some(next) = next {
            self.activate_profile(&next).await;
        }
    }

    fn record(&self, ev: ButtonEvent) {
        {
            let mut r = lock(&self.buttons.recent);
            if r.len() >= RECENT_EVENTS {
                r.pop_front();
            }
            r.push_back(ev.clone());
        }
        if let Ok(p) = AnyPayload::pack(&event_url(), &ev) {
            self.bus.publish(Broadcast::new(PATH_INPUT_EVENTS, Some(p)));
        }
    }

    /// Restores the identity mapping and stops the spy on every device
    /// (shutdown).
    pub(crate) async fn restore_buttons(&self) {
        let spying: Vec<String> = lock(&self.buttons.devices)
            .iter()
            .filter(|(_, s)| {
                s.spying
                    || s.mapping
                        .is_some_and(|m| m != ButtonMapping::identity(s.count))
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in spying {
            let Ok(dev) = self.devices.get(&id) else {
                continue;
            };
            let count = lock(&self.buttons.devices).get(&id).map_or(0, |s| s.count);
            let identity = ButtonMapping::identity(count);
            let r = dev
                .worker
                .call(move |d| -> ogh_hid::Result<()> {
                    d.set_button_mapping(&identity)?;
                    d.set_button_spy(false)
                })
                .await;
            if !matches!(r, Ok(Ok(()))) {
                tracing::warn!(%id, "cannot restore the button mapping: {r:?}");
            }
            self.buttons.forget(&id);
        }
        self.buttons.send_input(InputJob::StopAll);
    }
}
