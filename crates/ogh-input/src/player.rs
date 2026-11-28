//! Macro playback.
//!
//! [`MacroPlayer`] turns `ogh-model` macros into [`InputEvent`]s. Each
//! trigger (typically a slot id such as `g502hero_g4_m1`) is pressed and
//! released independently:
//!
//! * `KEYSTROKE`, mouse `BUTTON` and `MEDIA` macros hold their keys while
//!   the trigger is held (down on press, up on release);
//! * wheel notches and double clicks fire once on press;
//! * `SEQUENCE` macros run on a background thread according to their mode:
//!   - *simple* (`useSimpleActions`, the default): `simpleSequence` once;
//!   - *repeat* (`useRepeatActions`): `pressSequence` on press,
//!     `heldSequence` in a loop while held, `releaseSequence` on release;
//!   - *toggle* (`useToggleActions`): `toggleSequence` loops from one press
//!     to the next.
//!
//! A block marked `interruptible` stops between two steps (or during a
//! delay) as soon as it is asked to stop; a non-interruptible block always
//! runs to its end. Keys and buttons still held when a block stops are
//! released, so an aborted macro never leaves a key stuck.
//!
//! When `useDefaultDelay` is set, recorded delays are ignored and the
//! standard delay (`defaultDelay`, [`DEFAULT_DELAY_MS`] when 0) is inserted
//! between consecutive input steps, as the G HUB editor describes it.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use ogh_model::macros::{AppLaunch, ComponentKind, Keystroke, MouseMacro, Sequence, SequenceBlock};
use ogh_model::{Macro, MacroKind, MouseAction};

use crate::keymap::ConsumerKey;
use crate::synth::{InputEvent, InputSynth, MouseButton, WheelAxis};
use crate::{InputError, Result};

/// Standard delay between macro steps, in milliseconds (G HUB editor
/// default, `defaultDelay: 50`).
pub const DEFAULT_DELAY_MS: u32 = 50;

/// Timing knobs of the player.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaybackTiming {
    /// Time a button stays down for a click step (sequence mouse
    /// components, double clicks).
    ///
    /// HYPOTHESIS: G HUB's value is unknown; 10 ms is long enough for games
    /// that sample input once per frame-ish and short enough to feel instant.
    pub click_hold: Duration,
    /// Pause inserted between two repetitions of a repeating block that
    /// contains no delay at all (prevents a busy loop flooding the OS).
    ///
    /// HYPOTHESIS: G HUB behaviour unknown; the standard delay is used.
    pub min_repeat_interval: Duration,
}

impl Default for PlaybackTiming {
    fn default() -> Self {
        Self {
            click_hold: Duration::from_millis(10),
            min_repeat_interval: Duration::from_millis(u64::from(DEFAULT_DELAY_MS)),
        }
    }
}

type SharedSynth = Arc<Mutex<Box<dyn InputSynth>>>;

fn lock<T: ?Sized>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Debug, Default, Clone, Copy)]
struct SignalState {
    /// The trigger was released (repeat mode).
    released: bool,
    /// Stop requested (toggle off, re-trigger of an interruptible macro).
    cancelled: bool,
    /// Hard stop (player shutdown): stops even non-interruptible blocks.
    aborted: bool,
}

#[derive(Debug, Default)]
struct Signal {
    state: Mutex<SignalState>,
    cv: Condvar,
}

impl Signal {
    fn get(&self) -> SignalState {
        *lock(&self.state)
    }

    fn update(&self, f: impl FnOnce(&mut SignalState)) {
        f(&mut lock(&self.state));
        self.cv.notify_all();
    }

    /// Sleeps `d`, returning early (with `false`) when `stop` becomes true.
    fn sleep_unless(&self, d: Duration, stop: impl Fn(&SignalState) -> bool) -> bool {
        let deadline = Instant::now() + d;
        let mut guard = lock(&self.state);
        loop {
            if stop(&guard) {
                return false;
            }
            let now = Instant::now();
            if now >= deadline {
                return true;
            }
            guard = self
                .cv
                .wait_timeout(guard, deadline - now)
                .map(|(g, _)| g)
                .unwrap_or_else(|e| e.into_inner().0);
        }
    }

    /// Blocks until `cond` holds.
    fn wait_until(&self, cond: impl Fn(&SignalState) -> bool) {
        let guard = lock(&self.state);
        drop(
            self.cv
                .wait_while(guard, |s| !cond(s))
                .unwrap_or_else(|e| e.into_inner()),
        );
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Keys held while the trigger is held; no thread.
    Held,
    Simple,
    Repeat,
    Toggle,
}

struct Active {
    generation: u64,
    mode: Mode,
    /// For [`Mode::Simple`]: may a new press restart it?
    restartable: bool,
    signal: Arc<Signal>,
    /// Releases to send on trigger release ([`Mode::Held`]).
    releases: Vec<InputEvent>,
    thread: Option<JoinHandle<()>>,
}

/// Starts the application of a macro's launch step (given by the agent,
/// which knows how to start programs on each platform).
pub type Launcher = Arc<dyn Fn(&AppLaunch) -> std::result::Result<(), String> + Send + Sync>;

/// Applies a saved lighting effect, by id (F-MAC-09 lighting step; given by
/// the agent, which drives the devices). Must not block: the macro goes on
/// while the effect is written.
pub type EffectApplier = Arc<dyn Fn(&str) -> std::result::Result<(), String> + Send + Sync>;

/// What the agent lends to the player for the steps that are not input.
#[derive(Clone, Default)]
struct Hooks {
    launcher: Option<Launcher>,
    effects: Option<EffectApplier>,
}

/// Executes macros on an [`InputSynth`]. Cheap to share behind an `Arc`.
pub struct MacroPlayer {
    synth: SharedSynth,
    timing: PlaybackTiming,
    hooks: Hooks,
    active: Arc<Mutex<HashMap<String, Active>>>,
    generation: AtomicU64,
}

impl std::fmt::Debug for MacroPlayer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MacroPlayer")
            .field("timing", &self.timing)
            .field("playing", &lock(&self.active).len())
            .finish()
    }
}

impl MacroPlayer {
    /// Player with default timings.
    pub fn new(synth: impl InputSynth + 'static) -> Self {
        Self::with_timing(synth, PlaybackTiming::default())
    }

    /// Player with custom timings.
    pub fn with_timing(synth: impl InputSynth + 'static, timing: PlaybackTiming) -> Self {
        Self {
            synth: Arc::new(Mutex::new(Box::new(synth))),
            timing,
            hooks: Hooks::default(),
            active: Arc::new(Mutex::new(HashMap::new())),
            generation: AtomicU64::new(0),
        }
    }

    /// Lets launch steps start their application.
    #[must_use]
    pub fn with_launcher(mut self, launcher: Launcher) -> Self {
        self.hooks.launcher = Some(launcher);
        self
    }

    /// Lets lighting steps apply saved effects (F-MAC-09).
    #[must_use]
    pub fn with_effects(mut self, effects: EffectApplier) -> Self {
        self.hooks.effects = Some(effects);
        self
    }

    /// `true` while something is playing (or held) for `trigger`.
    pub fn is_active(&self, trigger: &str) -> bool {
        lock(&self.active).contains_key(trigger)
    }

    /// The trigger was pressed.
    ///
    /// Device-side actions (DPI, G-Shift, profile cycle…) and kinds that
    /// produce no OS input return [`InputError::Unsupported`]: the caller
    /// handles them.
    pub fn press(&self, trigger: &str, m: &Macro) -> Result<()> {
        // A restarted interruptible sequence finishes its stop (keys it
        // holds released) before the new run starts: otherwise the old
        // run's releases land in the middle of the new one. Joined without
        // the map lock, which the old thread takes on exit.
        let restarted = {
            let mut active = lock(&self.active);
            match active.get(trigger) {
                Some(cur) if cur.mode == Mode::Simple && cur.restartable => {
                    cur.signal.update(|s| s.cancelled = true);
                    active.remove(trigger)
                }
                _ => None,
            }
        };
        if let Some(handle) = restarted.and_then(|a| a.thread) {
            let _ = handle.join();
        }
        let mut active = lock(&self.active);
        if let Some(cur) = active.get(trigger) {
            match cur.mode {
                // HYPOTHESIS: a second press of a toggle macro stops it
                // (at the end of the iteration unless interruptible).
                Mode::Toggle => {
                    cur.signal.update(|s| s.cancelled = true);
                    return Ok(());
                }
                // HYPOTHESIS: re-triggering a playing simple sequence
                // restarts it only when it is interruptible; otherwise the
                // press is ignored.
                Mode::Simple if cur.restartable => {
                    cur.signal.update(|s| s.cancelled = true);
                    active.remove(trigger);
                }
                Mode::Simple | Mode::Repeat => return Ok(()),
                Mode::Held => {
                    // Missed release: release first.
                    let releases = cur.releases.clone();
                    active.remove(trigger);
                    self.send_all(&releases)?;
                }
            }
        }
        let generation = self.generation.fetch_add(1, Ordering::Relaxed);
        match m.kind() {
            MacroKind::Keystroke(k) => {
                // Held before the keys go down: a send that fails half-way
                // still has its release (no key stuck down).
                let (downs, ups) = keystroke_events(k);
                active.insert(trigger.to_owned(), Active::held(generation, ups));
                self.send_all(&downs)
            }
            MacroKind::Mouse(mm) => match mm.action {
                MouseAction::Button => {
                    let button = button_of(mm)?;
                    active.insert(
                        trigger.to_owned(),
                        Active::held(generation, vec![InputEvent::button(button, false)]),
                    );
                    self.send_all(&[InputEvent::button(button, true)])
                }
                _ => {
                    drop(active);
                    let mut synth = lock(&self.synth);
                    mouse_step(&mut **synth, mm, self.timing.click_hold)
                }
            },
            MacroKind::Media(media) => {
                let key = ConsumerKey::from_media_usage(&media.usage).ok_or_else(|| {
                    InputError::Unsupported(format!("media usage {}", media.usage))
                })?;
                active.insert(
                    trigger.to_owned(),
                    Active::held(generation, vec![InputEvent::Consumer { key, down: false }]),
                );
                self.send_all(&[InputEvent::Consumer { key, down: true }])
            }
            MacroKind::Sequence(seq) => {
                let (mode, restartable) = if seq.use_toggle_actions {
                    (Mode::Toggle, false)
                } else if seq.use_repeat_actions {
                    (Mode::Repeat, false)
                } else {
                    (Mode::Simple, seq.simple_sequence.interruptible)
                };
                let signal = Arc::new(Signal::default());
                let thread =
                    self.spawn_sequence(trigger, generation, mode, seq.clone(), &signal)?;
                active.insert(
                    trigger.to_owned(),
                    Active {
                        generation,
                        mode,
                        restartable,
                        signal,
                        releases: Vec::new(),
                        thread: Some(thread),
                    },
                );
                Ok(())
            }
            other => Err(InputError::Unsupported(format!(
                "macro kind {:?} does not produce OS input",
                kind_name(&other)
            ))),
        }
    }

    /// The trigger was released.
    pub fn release(&self, trigger: &str) -> Result<()> {
        let mut active = lock(&self.active);
        let Some(cur) = active.get(trigger) else {
            return Ok(());
        };
        match cur.mode {
            Mode::Held => {
                let releases = cur.releases.clone();
                active.remove(trigger);
                drop(active);
                self.send_all(&releases)
            }
            Mode::Repeat => {
                cur.signal.update(|s| s.released = true);
                Ok(())
            }
            Mode::Simple | Mode::Toggle => Ok(()),
        }
    }

    /// Plays a macro once, synchronously: press immediately followed by
    /// release (a sequence plays its simple block, or press + one held
    /// iteration + release, or one toggle iteration).
    pub fn play_once(&self, m: &Macro) -> Result<()> {
        let mut synth = lock(&self.synth);
        match m.kind() {
            MacroKind::Keystroke(k) => {
                let (downs, ups) = keystroke_events(k);
                for e in downs.into_iter().chain(ups) {
                    synth.send(e)?;
                }
                Ok(())
            }
            MacroKind::Mouse(mm) => match mm.action {
                MouseAction::Button => {
                    let b = button_of(mm)?;
                    synth.send(InputEvent::button(b, true))?;
                    synth.send(InputEvent::button(b, false))
                }
                _ => mouse_step(&mut **synth, mm, self.timing.click_hold),
            },
            MacroKind::Media(media) => {
                let key = ConsumerKey::from_media_usage(&media.usage).ok_or_else(|| {
                    InputError::Unsupported(format!("media usage {}", media.usage))
                })?;
                synth.send(InputEvent::Consumer { key, down: true })?;
                synth.send(InputEvent::Consumer { key, down: false })
            }
            MacroKind::Sequence(seq) => {
                drop(synth);
                let signal = Signal::default();
                let mut runner = Runner::new(&self.synth, &signal, self.timing, seq, &self.hooks);
                let result = if seq.use_toggle_actions {
                    runner.block(&seq.toggle_sequence, |_| false).map(|_| ())
                } else if seq.use_repeat_actions {
                    runner
                        .block(&seq.press_sequence, |_| false)
                        .and_then(|_| runner.block(&seq.held_sequence, |_| false))
                        .and_then(|_| runner.block(&seq.release_sequence, |_| false))
                        .map(|_| ())
                } else {
                    runner.block(&seq.simple_sequence, |_| false).map(|_| ())
                };
                runner.release_held();
                result
            }
            other => Err(InputError::Unsupported(format!(
                "macro kind {:?} does not produce OS input",
                kind_name(&other)
            ))),
        }
    }

    /// Stops everything: held keys are released, sequences abort (even
    /// non-interruptible ones) and their threads are joined.
    pub fn stop_all(&self) {
        let drained: Vec<Active> = lock(&self.active).drain().map(|(_, a)| a).collect();
        for a in &drained {
            a.signal.update(|s| {
                s.aborted = true;
                s.cancelled = true;
                s.released = true;
            });
        }
        for mut a in drained {
            if let Err(e) = self.send_all(&a.releases) {
                tracing::warn!("releasing keys failed: {e}");
            }
            if let Some(t) = a.thread.take() {
                if t.join().is_err() {
                    tracing::warn!("macro thread panicked");
                }
            }
        }
    }

    /// Waits until no sequence is playing any more (held keystrokes do not
    /// count) or `timeout` elapses; returns `true` when idle.
    pub fn wait_idle(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            let busy = lock(&self.active).values().any(|a| a.mode != Mode::Held);
            if !busy {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn send_all(&self, events: &[InputEvent]) -> Result<()> {
        let mut synth = lock(&self.synth);
        for &e in events {
            synth.send(e)?;
        }
        Ok(())
    }

    fn spawn_sequence(
        &self,
        trigger: &str,
        generation: u64,
        mode: Mode,
        seq: Sequence,
        signal: &Arc<Signal>,
    ) -> Result<JoinHandle<()>> {
        let synth = self.synth.clone();
        let active = self.active.clone();
        let hooks = self.hooks.clone();
        let timing = self.timing;
        let signal = signal.clone();
        let trigger_owned = trigger.to_owned();
        std::thread::Builder::new()
            .name(format!("ogh-macro-{trigger}"))
            .spawn(move || {
                let mut runner = Runner::new(&synth, &signal, timing, &seq, &hooks);
                let result = match mode {
                    Mode::Simple | Mode::Held => runner.run_simple(),
                    Mode::Repeat => runner.run_repeat(),
                    Mode::Toggle => runner.run_toggle(),
                };
                runner.release_held();
                if let Err(e) = result {
                    tracing::warn!(trigger = %trigger_owned, "macro playback failed: {e}");
                }
                let mut map = lock(&active);
                if map
                    .get(&trigger_owned)
                    .is_some_and(|a| a.generation == generation)
                {
                    map.remove(&trigger_owned);
                }
            })
            .map_err(|e| InputError::Os(format!("cannot spawn macro thread: {e}")))
    }
}

impl Drop for MacroPlayer {
    fn drop(&mut self) {
        self.stop_all();
    }
}

impl Active {
    fn held(generation: u64, releases: Vec<InputEvent>) -> Self {
        Self {
            generation,
            mode: Mode::Held,
            restartable: false,
            signal: Arc::new(Signal::default()),
            releases,
            thread: None,
        }
    }
}

fn kind_name(k: &MacroKind<'_>) -> &'static str {
    match k {
        MacroKind::Keystroke(_) => "KEYSTROKE",
        MacroKind::Mouse(_) => "MOUSE",
        MacroKind::Media(_) => "MEDIA",
        MacroKind::Sequence(_) => "SEQUENCE",
        MacroKind::Action(_) => "ACTION",
        MacroKind::Device(_) => "DEVICE",
        MacroKind::Audio(_) => "AUDIO",
        MacroKind::Lighting(_) => "LIGHTING",
        MacroKind::Ghub(_) => "GHUB",
        MacroKind::Launch(_) => "LAUNCH_APPLICATION",
        MacroKind::Other => "OTHER",
    }
}

/// Press events (modifiers in order, then the key) and the matching
/// releases (reverse order).
fn keystroke_events(k: &Keystroke) -> (Vec<InputEvent>, Vec<InputEvent>) {
    let mut downs: Vec<InputEvent> = k
        .modifiers
        .iter()
        .filter_map(|&m| u16::try_from(m).ok())
        .map(|u| InputEvent::key(u, true))
        .collect();
    if let Ok(code) = u16::try_from(k.code) {
        if code != 0 {
            downs.push(InputEvent::key(code, true));
        }
    }
    let ups = downs
        .iter()
        .rev()
        .filter_map(InputEvent::release_of)
        .collect();
    (downs, ups)
}

fn button_of(m: &MouseMacro) -> Result<MouseButton> {
    MouseButton::from_number(m.hid_usage)
        .ok_or_else(|| InputError::Unsupported(format!("mouse button {}", m.hid_usage)))
}

/// One "atomic" mouse step: a click, a double click or a wheel notch.
fn mouse_step(synth: &mut dyn InputSynth, m: &MouseMacro, hold: Duration) -> Result<()> {
    let wheel = |axis, clicks| InputEvent::Wheel { axis, clicks };
    match m.action {
        MouseAction::Button => {
            let b = button_of(m)?;
            synth.send(InputEvent::button(b, true))?;
            std::thread::sleep(hold);
            synth.send(InputEvent::button(b, false))
        }
        MouseAction::ButtonDoubleClick => {
            let b = MouseButton::from_number(m.hid_usage).unwrap_or(MouseButton::Left);
            for i in 0..2 {
                if i == 1 {
                    std::thread::sleep(hold);
                }
                synth.send(InputEvent::button(b, true))?;
                std::thread::sleep(hold);
                synth.send(InputEvent::button(b, false))?;
            }
            Ok(())
        }
        MouseAction::WheelUp => synth.send(wheel(WheelAxis::Vertical, 1)),
        MouseAction::WheelDown => synth.send(wheel(WheelAxis::Vertical, -1)),
        MouseAction::WheelRight => synth.send(wheel(WheelAxis::Horizontal, 1)),
        MouseAction::WheelLeft => synth.send(wheel(WheelAxis::Horizontal, -1)),
        ref other => Err(InputError::Unsupported(format!(
            "mouse action {other} is handled by the device"
        ))),
    }
}

/// Plays sequence blocks on the calling thread.
struct Runner<'a> {
    synth: &'a SharedSynth,
    signal: &'a Signal,
    timing: PlaybackTiming,
    seq: &'a Sequence,
    hooks: &'a Hooks,
    /// Presses not yet released.
    held: Vec<InputEvent>,
}

impl<'a> Runner<'a> {
    fn new(
        synth: &'a SharedSynth,
        signal: &'a Signal,
        timing: PlaybackTiming,
        seq: &'a Sequence,
        hooks: &'a Hooks,
    ) -> Self {
        Self {
            synth,
            signal,
            timing,
            seq,
            hooks,
            held: Vec::new(),
        }
    }

    fn standard_delay(&self) -> Option<Duration> {
        self.seq.use_default_delay.then(|| {
            let ms = if self.seq.default_delay == 0 {
                DEFAULT_DELAY_MS
            } else {
                self.seq.default_delay
            };
            Duration::from_millis(u64::from(ms))
        })
    }

    /// `true` when the block takes time (a delay step or standard delays).
    fn block_takes_time(&self, block: &SequenceBlock) -> bool {
        let inputs = block
            .components
            .iter()
            .filter(|c| {
                matches!(
                    c.kind(),
                    ComponentKind::Keyboard(_)
                        | ComponentKind::Mouse(_)
                        | ComponentKind::Button(_)
                        | ComponentKind::Wheel(_)
                        | ComponentKind::Text(_)
                        | ComponentKind::Keystroke(_)
                        | ComponentKind::Media(_)
                )
            })
            .count();
        if self.standard_delay().is_some() {
            return inputs > 1;
        }
        block
            .components
            .iter()
            .any(|c| matches!(c.kind(), ComponentKind::Delay(d) if d.duration_ms > 0))
    }

    fn send(&mut self, e: InputEvent) -> Result<()> {
        lock(self.synth).send(e)?;
        match e {
            InputEvent::Key { down: true, .. }
            | InputEvent::MouseButton { down: true, .. }
            | InputEvent::Consumer { down: true, .. }
            | InputEvent::Char { down: true, .. } => {
                if !self.held.contains(&e) {
                    self.held.push(e);
                }
            }
            InputEvent::Key { usage, down: false } => {
                self.held.retain(|h| *h != InputEvent::key(usage, true));
            }
            InputEvent::MouseButton {
                button,
                down: false,
            } => self.held.retain(|h| *h != InputEvent::button(button, true)),
            InputEvent::Consumer { key, down: false } => {
                self.held.retain(|h| *h != InputEvent::Consumer { key, down: true });
            }
            InputEvent::Char { ch, down: false } => {
                self.held.retain(|h| *h != InputEvent::Char { ch, down: true });
            }
            _ => {}
        }
        Ok(())
    }

    /// Releases whatever is still held (reverse press order).
    fn release_held(&mut self) {
        let held = std::mem::take(&mut self.held);
        let mut synth = lock(self.synth);
        for e in held.iter().rev().filter_map(InputEvent::release_of) {
            if let Err(err) = synth.send(e) {
                tracing::warn!("cannot release {e:?}: {err}");
            }
        }
    }

    /// Plays one block. `stop` is consulted between steps and during delays
    /// when the block is interruptible (an abort always stops). Returns
    /// `Ok(false)` when the block was interrupted.
    fn block(
        &mut self,
        block: &SequenceBlock,
        stop: impl Fn(&SignalState) -> bool,
    ) -> Result<bool> {
        let should_stop = |s: &SignalState| s.aborted || (block.interruptible && stop(s));
        let standard = self.standard_delay();
        let mut first_input = true;
        for comp in &block.components {
            if should_stop(&self.signal.get()) {
                return Ok(false);
            }
            match comp.kind() {
                ComponentKind::Delay(d) => {
                    if standard.is_none()
                        && d.duration_ms > 0
                        && !self.signal.sleep_unless(
                            Duration::from_millis(u64::from(d.duration_ms)),
                            should_stop,
                        )
                    {
                        return Ok(false);
                    }
                }
                ComponentKind::Keyboard(k) => {
                    if let Some(d) = standard.filter(|_| !first_input) {
                        if !self.signal.sleep_unless(d, should_stop) {
                            return Ok(false);
                        }
                    }
                    first_input = false;
                    let usage = k.usage().ok_or_else(|| {
                        InputError::InvalidMacro(format!("bad hidUsage {:?}", k.hid_usage))
                    })?;
                    self.send(InputEvent::key(usage, k.is_down))?;
                }
                ComponentKind::Mouse(m) => {
                    if let Some(d) = standard.filter(|_| !first_input) {
                        if !self.signal.sleep_unless(d, should_stop) {
                            return Ok(false);
                        }
                    }
                    first_input = false;
                    let mut synth = lock(self.synth);
                    mouse_step(&mut **synth, m, self.timing.click_hold)?;
                }
                ComponentKind::Button(b) => {
                    if !self.pace(standard, &mut first_input, should_stop) {
                        return Ok(false);
                    }
                    let button = MouseButton::from_number(b.hid_usage)
                        .ok_or_else(|| InputError::Unsupported(format!("mouse button {}", b.hid_usage)))?;
                    self.send(InputEvent::button(button, b.is_down))?;
                }
                ComponentKind::Wheel(w) => {
                    if !self.pace(standard, &mut first_input, should_stop) {
                        return Ok(false);
                    }
                    let axis = if w.hid_usage == ogh_model::macros::WheelEvent::HORIZONTAL {
                        WheelAxis::Horizontal
                    } else {
                        WheelAxis::Vertical
                    };
                    let clicks = if w.is_positive { 1 } else { -1 };
                    lock(self.synth).send(InputEvent::Wheel { axis, clicks })?;
                }
                ComponentKind::Text(text) => {
                    if !self.pace(standard, &mut first_input, should_stop) {
                        return Ok(false);
                    }
                    for ch in text.chars() {
                        if should_stop(&self.signal.get()) {
                            return Ok(false);
                        }
                        self.send(InputEvent::Char { ch, down: true })?;
                        self.send(InputEvent::Char { ch, down: false })?;
                    }
                }
                ComponentKind::Keystroke(k) => {
                    if !self.pace(standard, &mut first_input, should_stop) {
                        return Ok(false);
                    }
                    let (downs, ups) = keystroke_events(k);
                    for e in downs.into_iter().chain(ups) {
                        self.send(e)?;
                    }
                }
                ComponentKind::Media(media) => {
                    if !self.pace(standard, &mut first_input, should_stop) {
                        return Ok(false);
                    }
                    let key = ConsumerKey::from_media_usage(&media.usage).ok_or_else(|| {
                        InputError::Unsupported(format!("media usage {}", media.usage))
                    })?;
                    self.send(InputEvent::Consumer { key, down: true })?;
                    self.send(InputEvent::Consumer { key, down: false })?;
                }
                ComponentKind::Launch(app) => match &self.hooks.launcher {
                    Some(launch) => {
                        if let Err(e) = launch(app) {
                            tracing::warn!(path = %app.executable_path, "launch step failed: {e}");
                        }
                    }
                    None => tracing::debug!("launch step skipped: no launcher"),
                },
                ComponentKind::Lighting(l) => match (l.saved_effect(), &self.hooks.effects) {
                    (Some(id), Some(apply)) => {
                        if let Err(e) = apply(id) {
                            tracing::warn!(effect = %id, "lighting effect step failed: {e}");
                        }
                    }
                    (Some(id), None) => tracing::debug!(effect = %id, "lighting effect step skipped: no lighting"),
                    // HYPOTHESIS: G HUB's lighting actions in a macro
                    // (brightness cycles…) act on its software lighting,
                    // which Open G HUB does not run from macros.
                    (None, _) => tracing::info!(action = %l.action, name = %comp.name, "lighting macro step not played"),
                },
                ComponentKind::Kept(kind) => {
                    // HYPOTHESIS: these need an integration, a Blue VO!CE
                    // microphone or G HUB's sampler, none of which Open
                    // G HUB has; the step is kept in the macro, not played.
                    tracing::info!(?kind, name = %comp.name, "macro step not played");
                }
                ComponentKind::Unknown => {
                    tracing::debug!(name = %comp.name, "unknown sequence step skipped");
                }
            }
        }
        Ok(true)
    }

    /// The standard delay before an input step (not before the first one).
    /// `false` when interrupted.
    fn pace(
        &self,
        standard: Option<Duration>,
        first_input: &mut bool,
        should_stop: impl Fn(&SignalState) -> bool,
    ) -> bool {
        let wait = standard.filter(|_| !*first_input);
        *first_input = false;
        wait.is_none_or(|d| self.signal.sleep_unless(d, should_stop))
    }

    fn run_simple(&mut self) -> Result<()> {
        let block = &self.seq.simple_sequence;
        self.block(block, |s| s.cancelled).map(|_| ())
    }

    fn run_repeat(&mut self) -> Result<()> {
        let seq = self.seq;
        self.block(&seq.press_sequence, |s| s.cancelled)?;
        let held = &seq.held_sequence;
        if held.components.is_empty() {
            self.signal.wait_until(|s| s.released || s.cancelled);
        } else {
            let takes_time = self.block_takes_time(held);
            loop {
                let st = self.signal.get();
                if st.released || st.cancelled {
                    break;
                }
                if !self.block(held, |s| s.released || s.cancelled)? {
                    break;
                }
                if !takes_time
                    && !self
                        .signal
                        .sleep_unless(self.timing.min_repeat_interval, |s| {
                            s.released || s.cancelled
                        })
                {
                    break;
                }
            }
        }
        if self.signal.get().aborted {
            return Ok(());
        }
        self.block(&seq.release_sequence, |s| s.cancelled)
            .map(|_| ())
    }

    fn run_toggle(&mut self) -> Result<()> {
        let block = &self.seq.toggle_sequence;
        if block.components.is_empty() {
            return Ok(());
        }
        let takes_time = self.block_takes_time(block);
        loop {
            if !self.block(block, |s| s.cancelled)? || self.signal.get().cancelled {
                return Ok(());
            }
            if !takes_time
                && !self
                    .signal
                    .sleep_unless(self.timing.min_repeat_interval, |s| s.cancelled)
            {
                return Ok(());
            }
        }
    }
}
