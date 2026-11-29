//! Lua runtime of profile scripts (F-PRO-16), G HUB's G-series API.
//!
//! The active profile's script runs on one thread (`ogh-script`), started
//! on first use, owning the Lua state and its own input injector. The
//! agent sends it the script to load and the events; Lua code runs
//! sequentially, like in G HUB: an event waits for the previous `OnEvent`.
//!
//! * Events: `PROFILE_ACTIVATED` / `PROFILE_DEACTIVATED` (arg 0) and
//!   `MOUSE_BUTTON_PRESSED` / `MOUSE_BUTTON_RELEASED` (arg = button
//!   number, 1 = left; button 1 only after
//!   `EnablePrimaryMouseButtonEvents(true)`), with family `"mouse"`.
//! * API: `OutputLogMessage`, `OutputDebugMessage`, `ClearLog`, `Sleep`,
//!   `GetRunningTime`, `GetDate`, `PressKey`, `ReleaseKey`,
//!   `PressAndReleaseKey`, `PressMouseButton`, `ReleaseMouseButton`,
//!   `PressAndReleaseMouseButton`, `IsMouseButtonPressed`,
//!   `MoveMouseRelative`, `MoveMouseWheel`, `EnablePrimaryMouseButtonEvents`,
//!   `GetMKeyState` / `SetMKeyState` (memory state 1). Other G HUB
//!   functions exist and log that they are not supported.
//! * Sandbox: base, string, table, math, utf8 and `os.time` / `os.clock` /
//!   `os.date` only: no files, processes, `require` or `load`.
//! * A new script, a profile change or the agent's end aborts the running
//!   code: an instruction-count hook and `Sleep` check an abort flag.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mlua::{HookTriggers, Lua, LuaOptions, MultiValue, StdLib, Value, VmState};
use ogh_input::{InputEvent, InputSynth, MouseButton, WheelAxis};
use ogh_protocol::{AnyPayload, Broadcast, TypeUrl};
use tokio::sync::broadcast;

use crate::config::InputBackend;

/// Broadcast path of the script console.
pub(crate) const PATH_OUTPUT: &str = "/script/editor/output";
/// Grace given to `PROFILE_DEACTIVATED` (G HUB: about a second).
const DEACTIVATE_BUDGET: Duration = Duration::from_secs(1);
/// Lua instructions between two abort checks.
const HOOK_EVERY: u32 = 10_000;

/// Message to the script thread.
enum Msg {
    /// Run `source` (`None`: no script) for profile activation; the load
    /// generation it belongs to.
    Load(Option<(String, String)>, u64),
    /// A button event: `(pressed, button number)`.
    Button(bool, u8),
    /// Macros a script can play by name (`PlayMacro`…), F-LUA-04.
    Macros(std::collections::HashMap<String, ogh_model::macros::Macro>),
}

/// The agent's handle on the script thread.
/// What a script asks of the agent (handled on the agent's runtime).
#[derive(Debug)]
pub(crate) enum ScriptRequest {
    /// `SetMouseDPITable(levels, index)` / `SetMouseDPITableIndex(index)`.
    Dpi { levels: Option<Vec<u16>>, index: Option<usize> },
}

pub(crate) struct ScriptHost {
    tx: Mutex<Option<mpsc::Sender<Msg>>>,
    abort: Arc<AtomicBool>,
    /// Latest load: a queued older load is skipped, and its start never
    /// clears the abort meant for the code a newer load replaces.
    generation: Arc<std::sync::atomic::AtomicU64>,
    /// `(script id, source)` loaded, to skip identical reloads.
    loaded: Mutex<Option<(String, String)>>,
    backend: InputBackend,
    out: broadcast::Sender<Broadcast>,
    /// Requests to the agent (DPI…).
    requests: tokio::sync::mpsc::UnboundedSender<ScriptRequest>,
}

impl ScriptHost {
    pub(crate) fn new(
        backend: InputBackend,
        out: broadcast::Sender<Broadcast>,
        requests: tokio::sync::mpsc::UnboundedSender<ScriptRequest>,
    ) -> Self {
        Self {
            tx: Mutex::new(None),
            abort: Arc::new(AtomicBool::new(false)),
            generation: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            requests,
            loaded: Mutex::new(None),
            backend,
            out,
        }
    }

    fn sender(&self) -> Option<mpsc::Sender<Msg>> {
        let mut guard = self.tx.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            let (tx, rx) = mpsc::channel();
            let abort = self.abort.clone();
            let generation = self.generation.clone();
            let backend = self.backend.clone();
            let out = self.out.clone();
            let requests = self.requests.clone();
            let spawned = std::thread::Builder::new()
                .name("ogh-script".into())
                .stack_size(1024 * 1024)
                .spawn(move || run(rx, abort, generation, backend, out, requests));
            if let Err(e) = spawned {
                tracing::warn!("script thread not started: {e}");
                return None;
            }
            *guard = Some(tx);
        }
        guard.clone()
    }

    /// Makes `script` (`(id, source)`, `None` = no script) the running
    /// one; the previous one gets `PROFILE_DEACTIVATED` first. Nothing
    /// happens when it is already running.
    pub(crate) fn load(&self, script: Option<(String, String)>) {
        {
            let mut loaded = self.loaded.lock().unwrap_or_else(|e| e.into_inner());
            if *loaded == script {
                return;
            }
            if loaded.is_none() && script.is_none() {
                return;
            }
            loaded.clone_from(&script);
        }
        // The running code stops at its next check.
        let generation = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
        self.abort.store(true, Ordering::Release);
        if let Some(tx) = self.sender() {
            let _ = tx.send(Msg::Load(script, generation));
        }
    }

    /// Macros scripts can play by name.
    pub(crate) fn set_macros(&self, macros: std::collections::HashMap<String, ogh_model::macros::Macro>) {
        if let Some(tx) = self.sender() {
            let _ = tx.send(Msg::Macros(macros));
        }
    }

    /// A button transition of a device; `number` is 1-based (1 = left).
    pub(crate) fn button(&self, pressed: bool, number: u8) {
        if self.loaded.lock().unwrap_or_else(|e| e.into_inner()).is_none() {
            return;
        }
        if let Some(tx) = self.sender() {
            let _ = tx.send(Msg::Button(pressed, number));
        }
    }
}

/// Error raised inside Lua to unwind an aborted script.
const ABORTED: &str = "script stopped";

/// State shared with the Lua functions.
struct Shared {
    synth: Box<dyn InputSynth>,
    primary_events: bool,
    pressed: HashSet<u8>,
    /// Macros by name (the active profile's game first).
    macros: std::collections::HashMap<String, ogh_model::macros::Macro>,
    /// Player of `PlayMacro` / `PressMacro`, opened on first use.
    player: Option<ogh_input::MacroPlayer>,
    backend: InputBackend,
    requests: tokio::sync::mpsc::UnboundedSender<ScriptRequest>,
}

fn run(
    rx: mpsc::Receiver<Msg>,
    abort: Arc<AtomicBool>,
    generation: Arc<std::sync::atomic::AtomicU64>,
    backend: InputBackend,
    out: broadcast::Sender<Broadcast>,
    requests: tokio::sync::mpsc::UnboundedSender<ScriptRequest>,
) {
    let synth: Box<dyn InputSynth> = match backend.clone() {
        InputBackend::Platform => ogh_input::platform_synth(),
        InputBackend::Recording(r) => Box::new(r),
        InputBackend::Disabled => Box::new(ogh_input::NullSynth),
    };
    let shared = Arc::new(Mutex::new(Shared {
        synth,
        primary_events: false,
        pressed: HashSet::new(),
        macros: std::collections::HashMap::new(),
        player: None,
        backend: backend.clone(),
        requests,
    }));
    let mut current: Option<(Lua, String)> = None;
    while let Ok(msg) = rx.recv() {
        match msg {
            Msg::Load(script, g) => {
                // Only the latest load matters. Clear the abort first, then
                // check: a load coming in between sets it again.
                abort.store(false, Ordering::Release);
                if g != generation.load(Ordering::Acquire) {
                    continue;
                }
                if let Some((lua, name)) = current.take() {
                    deadline_call(&lua, "PROFILE_DEACTIVATED", 0, &out, &name);
                    // A load that came during the deactivation takes over:
                    // its abort stays set (the next message clears it), so
                    // a looping script of this load could not be stopped.
                    if g != generation.load(Ordering::Acquire) {
                        continue;
                    }
                    abort.store(false, Ordering::Release);
                    if g != generation.load(Ordering::Acquire) {
                        abort.store(true, Ordering::Release);
                        continue;
                    }
                }
                if let Some((id, source)) = script {
                    match new_state(&source, &id, abort.clone(), shared.clone(), out.clone()) {
                        Ok(lua) => {
                            log(&out, &format!("[{id}] loaded\n"));
                            call(&lua, "PROFILE_ACTIVATED", 0, &out, &id);
                            current = Some((lua, id));
                        }
                        Err(e) => log(&out, &format!("[{id}] {e}\n")),
                    }
                }
            }
            Msg::Macros(m) => shared.lock().unwrap_or_else(|e| e.into_inner()).macros = m,
            Msg::Button(pressed, number) => {
                let Some((lua, id)) = &current else { continue };
                {
                    let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
                    if pressed {
                        s.pressed.insert(number);
                    } else {
                        s.pressed.remove(&number);
                    }
                    if number == 1 && !s.primary_events {
                        continue;
                    }
                }
                let event = if pressed { "MOUSE_BUTTON_PRESSED" } else { "MOUSE_BUTTON_RELEASED" };
                call(lua, event, i64::from(number), &out, id);
            }
        }
    }
}

/// The macro player of the script thread (own injector, opened once).
fn player_of(s: &mut Shared) -> &ogh_input::MacroPlayer {
    let backend = s.backend.clone();
    s.player.get_or_insert_with(|| {
        let synth: Box<dyn InputSynth> = match backend {
            InputBackend::Platform => ogh_input::platform_synth(),
            InputBackend::Recording(r) => Box::new(r),
            InputBackend::Disabled => Box::new(ogh_input::NullSynth),
        };
        ogh_input::MacroPlayer::new(synth)
    })
}

/// Calls `OnEvent(event, arg, "mouse")`, reporting errors to the console.
fn call(lua: &Lua, event: &str, arg: i64, out: &broadcast::Sender<Broadcast>, id: &str) {
    let Ok(f) = lua.globals().get::<mlua::Function>("OnEvent") else { return };
    if let Err(e) = f.call::<()>((event, arg, "mouse")) {
        let text = e.to_string();
        if !text.contains(ABORTED) {
            log(out, &format!("[{id}] {event}: {text}\n"));
        }
    }
}

/// `PROFILE_DEACTIVATED` with a time budget: past it, the call is aborted.
fn deadline_call(lua: &Lua, event: &str, arg: i64, out: &broadcast::Sender<Broadcast>, id: &str) {
    let until = Instant::now() + DEACTIVATE_BUDGET;
    lua.set_app_data(Deadline(until));
    call(lua, event, arg, out, id);
    lua.remove_app_data::<Deadline>();
}

/// Time limit of the call in progress.
struct Deadline(Instant);

fn stopped(lua: &Lua, abort: &AtomicBool) -> bool {
    abort.load(Ordering::Acquire) || lua.app_data_ref::<Deadline>().is_some_and(|d| Instant::now() >= d.0)
}

fn log(out: &broadcast::Sender<Broadcast>, text: &str) {
    let url = TypeUrl::logi("scripting", "Output");
    if let Ok(p) = AnyPayload::pack(&url, &serde_json::json!({ "text": text })) {
        let _ = out.send(Broadcast::new(PATH_OUTPUT, Some(p)));
    }
}

/// HID usage of a G-series key name (`"a"`, `"lshift"`, `"f5"`…).
pub(crate) fn key_usage(name: &str) -> Option<u16> {
    let n = name.to_ascii_lowercase();
    let b = n.as_bytes();
    if b.len() == 1 {
        return match b[0] {
            c @ b'a'..=b'z' => Some(0x04 + u16::from(c - b'a')),
            c @ b'1'..=b'9' => Some(0x1E + u16::from(c - b'1')),
            b'0' => Some(0x27),
            _ => None,
        };
    }
    if let Some(f) = n.strip_prefix('f').and_then(|d| d.parse::<u16>().ok()).filter(|f| (1..=24).contains(f)) {
        return Some(if f <= 12 { 0x3A + f - 1 } else { 0x68 + f - 13 });
    }
    if let Some(d) = n.strip_prefix("num").and_then(|d| d.parse::<u16>().ok()).filter(|d| *d <= 9) {
        return Some(if d == 0 { 0x62 } else { 0x59 + d - 1 });
    }
    Some(match n.as_str() {
        "escape" => 0x29,
        "enter" | "return" => 0x28,
        "backspace" => 0x2A,
        "tab" => 0x2B,
        "spacebar" | "space" => 0x2C,
        "minus" => 0x2D,
        "equal" => 0x2E,
        "lbracket" => 0x2F,
        "rbracket" => 0x30,
        "backslash" => 0x31,
        "semicolon" => 0x33,
        "quote" => 0x34,
        "tilde" => 0x35,
        "comma" => 0x36,
        "period" => 0x37,
        "slash" => 0x38,
        "capslock" => 0x39,
        "printscreen" => 0x46,
        "scrolllock" => 0x47,
        "pause" => 0x48,
        "insert" => 0x49,
        "home" => 0x4A,
        "pageup" => 0x4B,
        "delete" => 0x4C,
        "end" => 0x4D,
        "pagedown" => 0x4E,
        "right" => 0x4F,
        "left" => 0x50,
        "down" => 0x51,
        "up" => 0x52,
        "numlock" => 0x53,
        "numslash" => 0x54,
        "numminus" => 0x56,
        "numplus" => 0x57,
        "numenter" => 0x58,
        "numperiod" => 0x63,
        "non_us_slash" => 0x64,
        "appkey" => 0x65,
        "lctrl" => 0xE0,
        "lshift" => 0xE1,
        "lalt" => 0xE2,
        "lgui" => 0xE3,
        "rctrl" => 0xE4,
        "rshift" => 0xE5,
        "ralt" => 0xE6,
        "rgui" => 0xE7,
        _ => return None,
    })
}

/// G-series mouse button numbers: 1 left, 2 middle, 3 right, 4 back,
/// 5 forward.
fn mouse_button(n: i64) -> Option<MouseButton> {
    Some(match n {
        1 => MouseButton::Left,
        2 => MouseButton::Middle,
        3 => MouseButton::Right,
        4 => MouseButton::Back,
        5 => MouseButton::Forward,
        _ => return None,
    })
}

/// G HUB functions not provided here: they log once per call.
const UNSUPPORTED: &[&str] = &[
    "SetBacklightColor",
];

fn new_state(
    source: &str,
    id: &str,
    abort: Arc<AtomicBool>,
    shared: Arc<Mutex<Shared>>,
    out: broadcast::Sender<Broadcast>,
) -> mlua::Result<Lua> {
    let lua = Lua::new_with(StdLib::STRING | StdLib::TABLE | StdLib::MATH | StdLib::UTF8 | StdLib::OS, LuaOptions::default())?;
    let g = lua.globals();
    // Sandbox: os keeps its clock functions only; no file or code loading.
    let os: mlua::Table = g.get("os")?;
    let safe_os = lua.create_table()?;
    for f in ["time", "clock", "date", "difftime"] {
        safe_os.set(f, os.get::<Value>(f)?)?;
    }
    g.set("os", safe_os)?;
    for name in ["dofile", "loadfile", "load", "require", "collectgarbage"] {
        g.set(name, Value::Nil)?;
    }
    {
        let abort = abort.clone();
        lua.set_hook(HookTriggers::new().every_nth_instruction(HOOK_EVERY), move |lua, _| {
            if stopped(lua, &abort) {
                return Err(mlua::Error::runtime(ABORTED));
            }
            Ok(VmState::Continue)
        })?;
    }
    let started = Instant::now();
    let send = {
        let shared = shared.clone();
        move |ev: InputEvent| -> mlua::Result<()> {
            shared
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .synth
                .send(ev)
                .map_err(|e| mlua::Error::runtime(e.to_string()))
        }
    };
    let key = |v: Value| -> mlua::Result<u16> {
        match v {
            Value::String(s) => {
                let name = s.to_str()?.to_owned();
                key_usage(&name).ok_or_else(|| mlua::Error::runtime(format!("unknown key '{name}'")))
            }
            other => Err(mlua::Error::runtime(format!("key name expected, got {}", other.type_name()))),
        }
    };
    let button = |n: i64| mouse_button(n).ok_or_else(|| mlua::Error::runtime(format!("unknown mouse button {n}")));

    let out_log = out.clone();
    g.set(
        "__ogh_log",
        lua.create_function(move |_, text: String| {
            log(&out_log, &text);
            Ok(())
        })?,
    )?;
    let out_clear = out.clone();
    g.set(
        "ClearLog",
        lua.create_function(move |_, ()| {
            let url = TypeUrl::logi("scripting", "Output");
            if let Ok(p) = AnyPayload::pack(&url, &serde_json::json!({ "clear": true })) {
                let _ = out_clear.send(Broadcast::new(PATH_OUTPUT, Some(p)));
            }
            Ok(())
        })?,
    )?;
    {
        let abort = abort.clone();
        g.set(
            "Sleep",
            lua.create_function(move |lua, ms: Option<i64>| {
                let until = Instant::now() + Duration::from_millis(u64::try_from(ms.unwrap_or(0)).unwrap_or(0));
                loop {
                    if stopped(lua, &abort) {
                        return Err(mlua::Error::runtime(ABORTED));
                    }
                    let left = until.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return Ok(());
                    }
                    std::thread::sleep(left.min(Duration::from_millis(10)));
                }
            })?,
        )?;
    }
    g.set(
        "GetRunningTime",
        lua.create_function(move |_, ()| Ok(i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX)))?,
    )?;
    for (name, down, up) in [("PressKey", true, false), ("ReleaseKey", false, true), ("PressAndReleaseKey", true, true)] {
        let send = send.clone();
        g.set(
            name,
            lua.create_function(move |_, keys: MultiValue| {
                let usages = keys.into_iter().map(key).collect::<mlua::Result<Vec<u16>>>()?;
                if down {
                    for u in &usages {
                        send(InputEvent::key(*u, true))?;
                    }
                }
                if up {
                    for u in usages.iter().rev() {
                        send(InputEvent::key(*u, false))?;
                    }
                }
                Ok(())
            })?,
        )?;
    }
    for (name, down, up) in [
        ("PressMouseButton", true, false),
        ("ReleaseMouseButton", false, true),
        ("PressAndReleaseMouseButton", true, true),
    ] {
        let send = send.clone();
        g.set(
            name,
            lua.create_function(move |_, n: i64| {
                let b = button(n)?;
                if down {
                    send(InputEvent::button(b, true))?;
                }
                if up {
                    send(InputEvent::button(b, false))?;
                }
                Ok(())
            })?,
        )?;
    }
    {
        let shared = shared.clone();
        g.set(
            "IsMouseButtonPressed",
            lua.create_function(move |_, n: i64| {
                let s = shared.lock().unwrap_or_else(|e| e.into_inner());
                Ok(u8::try_from(n).is_ok_and(|n| s.pressed.contains(&n)))
            })?,
        )?;
    }
    {
        let shared = shared.clone();
        g.set(
            "EnablePrimaryMouseButtonEvents",
            lua.create_function(move |_, on: bool| {
                shared.lock().unwrap_or_else(|e| e.into_inner()).primary_events = on;
                Ok(())
            })?,
        )?;
    }
    {
        let send = send.clone();
        g.set(
            "MoveMouseRelative",
            lua.create_function(move |_, (dx, dy): (i32, i32)| send(InputEvent::MouseMove { dx, dy }))?,
        )?;
    }
    {
        let send = send.clone();
        g.set(
            "MoveMouseWheel",
            lua.create_function(move |_, clicks: i32| send(InputEvent::Wheel { axis: WheelAxis::Vertical, clicks }))?,
        )?;
    }
    // F-LUA-04: macros of the profile's game by name. `PlayMacro` starts
    // one playback and returns (G HUB queues it); `PressMacro` /
    // `ReleaseMacro` hold it like a button; `AbortMacro` stops them all.
    for (fname, op) in [("PlayMacro", 0u8), ("PressMacro", 1), ("ReleaseMacro", 2)] {
        let (shared, out) = (shared.clone(), out.clone());
        g.set(
            fname,
            lua.create_function(move |_, name: String| {
                let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
                let Some(m) = s.macros.get(&name).cloned() else {
                    log(&out, &format!("{fname}: no macro named \"{name}\"\n"));
                    return Ok(());
                };
                let player = player_of(&mut s);
                let trigger = format!("lua:{name}");
                let r = match op {
                    0 => player.press(&trigger, &m).and_then(|()| player.release(&trigger)),
                    1 => player.press(&trigger, &m),
                    _ => player.release(&trigger),
                };
                if let Err(e) = r {
                    log(&out, &format!("{fname}(\"{name}\"): {e}\n"));
                }
                Ok(())
            })?,
        )?;
    }
    {
        let shared = shared.clone();
        g.set(
            "AbortMacro",
            lua.create_function(move |_, _: MultiValue| {
                if let Some(p) = shared.lock().unwrap_or_else(|e| e.into_inner()).player.as_ref() {
                    p.stop_all();
                }
                Ok(())
            })?,
        )?;
    }
    // F-LUA-04: DPI levels of the mice (handled by the agent).
    {
        let shared = shared.clone();
        g.set(
            "SetMouseDPITable",
            lua.create_function(move |_, (levels, index): (Vec<i64>, Option<i64>)| {
                let levels = levels.into_iter().filter_map(|v| u16::try_from(v).ok()).filter(|&v| v > 0).collect();
                let index = index.and_then(|i| usize::try_from(i).ok());
                let s = shared.lock().unwrap_or_else(|e| e.into_inner());
                let _ = s.requests.send(ScriptRequest::Dpi { levels: Some(levels), index });
                Ok(())
            })?,
        )?;
    }
    {
        let shared = shared.clone();
        g.set(
            "SetMouseDPITableIndex",
            lua.create_function(move |_, index: i64| {
                let s = shared.lock().unwrap_or_else(|e| e.into_inner());
                let _ = s.requests.send(ScriptRequest::Dpi { levels: None, index: usize::try_from(index).ok() });
                Ok(())
            })?,
        )?;
    }
    // F-LUA-04: absolute pointer moves (0–65535 on each axis).
    for (fname, all_screens) in [("MoveMouseTo", false), ("MoveMouseToVirtual", true)] {
        let send = send.clone();
        g.set(
            fname,
            lua.create_function(move |_, (x, y): (i64, i64)| {
                let c = |v: i64| u16::try_from(v.clamp(0, 65535)).unwrap_or(u16::MAX);
                send(InputEvent::MouseMoveTo { x: c(x), y: c(y), all_screens })
            })?,
        )?;
    }
    // F-LUA-04: system pointer speed (1–20, Windows; elsewhere logged).
    {
        let out = out.clone();
        g.set(
            "GetMouseSpeed",
            lua.create_function(move |_, ()| {
                Ok(ogh_input::input_state::mouse_speed().unwrap_or_else(|| {
                    log(&out, "GetMouseSpeed is not available here\n");
                    10
                }))
            })?,
        )?;
    }
    for (fname, step) in [("SetMouseSpeed", 0i32), ("IncrementMouseSpeed", 1), ("DecrementMouseSpeed", -1)] {
        let out = out.clone();
        g.set(
            fname,
            lua.create_function(move |_, n: Option<i32>| {
                let target = match step {
                    0 => n.unwrap_or(10),
                    s => ogh_input::input_state::mouse_speed().unwrap_or(10) + s * n.unwrap_or(1),
                };
                if !ogh_input::input_state::set_mouse_speed(target) {
                    log(&out, &format!("{fname} is not available here\n"));
                }
                Ok(())
            })?,
        )?;
    }
    // F-LUA-04: keyboard and pointer state (ogh_input::input_state);
    // unknown on this system: false / (0, 0), logged once per call.
    {
        let out = out.clone();
        g.set(
            "IsModifierPressed",
            lua.create_function(move |_, name: String| {
                Ok(ogh_input::input_state::modifier_pressed(&name).unwrap_or_else(|| {
                    log(&out, &format!("IsModifierPressed(\"{name}\") is not available here\n"));
                    false
                }))
            })?,
        )?;
    }
    {
        let out = out.clone();
        g.set(
            "IsKeyLockOn",
            lua.create_function(move |_, name: String| {
                Ok(ogh_input::input_state::lock_on(&name).unwrap_or_else(|| {
                    log(&out, &format!("IsKeyLockOn(\"{name}\") is not available here\n"));
                    false
                }))
            })?,
        )?;
    }
    {
        let out = out.clone();
        g.set(
            "GetMousePosition",
            lua.create_function(move |_, ()| {
                Ok(ogh_input::input_state::cursor_position().unwrap_or_else(|| {
                    log(&out, "GetMousePosition is not available here\n");
                    (0, 0)
                }))
            })?,
        )?;
    }
    g.set("GetMKeyState", lua.create_function(|_, _: MultiValue| Ok(1))?)?;
    g.set("SetMKeyState", lua.create_function(|_, _: MultiValue| Ok(()))?)?;
    for name in UNSUPPORTED {
        let out = out.clone();
        let name = (*name).to_owned();
        g.set(
            name.clone(),
            lua.create_function(move |_, _: MultiValue| {
                log(&out, &format!("{name} is not supported by Open G HUB\n"));
                Ok(())
            })?,
        )?;
    }
    lua.load(
        r#"
function OutputLogMessage(fmt, ...) __ogh_log(string.format(fmt, ...)) end
OutputDebugMessage = OutputLogMessage
function GetDate(fmt, t) return os.date(fmt, t) end
"#,
    )
    .set_name("=prelude")
    .exec()?;
    lua.load(source).set_name(format!("={id}")).exec()?;
    Ok(lua)
}

#[cfg(test)]
mod tests {
    use super::key_usage;

    /// F-LUA-04: state functions answer with Lua types (false / 0 where the
    /// system does not tell).
    #[test]
    fn state_functions() {
        use std::sync::atomic::AtomicBool;
        use std::sync::{Arc, Mutex};
        let shared = Arc::new(Mutex::new(super::Shared {
            synth: Box::new(ogh_input::RecordingSynth::default()),
            primary_events: false,
            pressed: Default::default(),
            macros: Default::default(),
            player: None,
            backend: crate::config::InputBackend::Disabled,
            requests: tokio::sync::mpsc::unbounded_channel().0,
        }));
        let (out, _rx) = tokio::sync::broadcast::channel(16);
        let lua = super::new_state("", "t", Arc::new(AtomicBool::new(false)), shared, out).unwrap();
        let (m, l, x, y): (bool, bool, i32, i32) = lua
            .load("local x, y = GetMousePosition() return IsModifierPressed('hyper'), IsKeyLockOn('capslock'), x, y")
            .eval()
            .unwrap();
        assert!(!m, "unknown modifier");
        let _ = l;
        assert!((0..=65535).contains(&x) && (0..=65535).contains(&y));
    }

    #[test]
    fn g_series_key_names() {
        assert_eq!(key_usage("a"), Some(0x04));
        assert_eq!(key_usage("Z"), Some(0x1D));
        assert_eq!(key_usage("1"), Some(0x1E));
        assert_eq!(key_usage("0"), Some(0x27));
        assert_eq!(key_usage("f1"), Some(0x3A));
        assert_eq!(key_usage("f12"), Some(0x45));
        assert_eq!(key_usage("f13"), Some(0x68));
        assert_eq!(key_usage("num0"), Some(0x62));
        assert_eq!(key_usage("num7"), Some(0x5F));
        assert_eq!(key_usage("lshift"), Some(0xE1));
        assert_eq!(key_usage("spacebar"), Some(0x2C));
        assert_eq!(key_usage("nope"), None);
        assert_eq!(key_usage("f25"), None);
    }
}
