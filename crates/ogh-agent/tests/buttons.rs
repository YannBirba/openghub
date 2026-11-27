//! Host-mode buttons against the simulated G502 HERO: 0x8110 events →
//! assignments executed by the agent (recorded, never injected).

use std::time::{Duration, Instant};

use ogh_agent::buttons::Handling;
use ogh_agent::{Agent, AgentConfig, AgentHandle, InputBackend};
use ogh_input::{InputEvent, RecordingSynth, WheelAxis};
use ogh_protocol::{ResultCode, Verb};
use serde_json::{json, Value};

const DEV: &str = "dev00000000";
/// Built-in keystroke cards (`01 VV MM`): A and B.
const KEY_A: &str = "0f82f693-5b78-4cf5-867e-010400000000";
const KEY_B: &str = "0f82f693-5b78-4cf5-867e-010500000000";
const G_SHIFT: &str = "0f82f693-5b78-4cf5-867e-090500000000";
const NO_ACTION: &str = "ffffffff-ffff-ffff-ffff-ffffffffffff";

async fn agent() -> (AgentHandle, RecordingSynth) {
    let rec = RecordingSynth::new();
    let cfg = AgentConfig {
        input: InputBackend::Recording(rec.clone()),
        ..AgentConfig::simulated()
    };
    (Agent::start(cfg).await.unwrap(), rec)
}

async fn set(a: &AgentHandle, path: &str, payload: Value) -> Value {
    let r = a.send(Verb::Set, path, &payload).await;
    assert_eq!(r.code(), ResultCode::Success, "{path}: {:?}", r.result);
    r.payload.map(|p| p.to_value()).unwrap_or(Value::Null)
}

async fn assign(a: &AgentHandle, slot: &str, card: &str) {
    set(a, "/assignment", json!({"slotId": slot, "cardId": card})).await;
}

/// Longest wait for something that must happen: generous because the
/// suite runs beside builds on a loaded machine, and only a failing test
/// waits that long.
const WAIT: Duration = Duration::from_secs(15);

/// Waits (without blocking the runtime) until `f` holds.
async fn until(what: &str, mut f: impl FnMut() -> bool) {
    let deadline = Instant::now() + WAIT;
    while !f() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

fn mapping(a: &AgentHandle) -> [u8; 16] {
    a.sim_handle(DEV).unwrap().lock().button_mapping
}

fn dpi(a: &AgentHandle) -> u16 {
    a.sim_handle(DEV).unwrap().lock().dpi
}

#[tokio::test]
async fn defaults_divert_only_the_non_click_buttons() {
    let (a, _) = agent().await;
    // G1–G5 are clicks; G6–G11 (DPI, profile cycle, tilt) run in the agent.
    assert_eq!(mapping(&a)[..11], [1, 2, 3, 4, 5, 0, 0, 0, 0, 0, 0]);
    assert!(a.sim_handle(DEV).unwrap().lock().spy_active);
    a.shutdown().await;
    assert_eq!(mapping(&a)[..11], [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]);
    assert!(!a.sim_handle(DEV).unwrap().lock().spy_active);
}

#[tokio::test]
async fn keystroke_assignment_is_typed() {
    let (a, rec) = agent().await;
    assign(&a, "g502hero_g4_m1", KEY_A).await;
    assert_eq!(mapping(&a)[3], 0, "back button diverted");
    let sim = a.sim_handle(DEV).unwrap();
    sim.press_button(3);
    until("key down", || rec.events() == [InputEvent::key(0x04, true)]).await;
    assert_eq!(sim.lock().native_buttons(), 0, "no native back click");
    sim.release_button(3);
    until("key up", || rec.events().len() == 2).await;
    assert_eq!(rec.events()[1], InputEvent::key(0x04, false));
    // Native buttons are left to the OS.
    sim.press_button(0);
    sim.release_button(0);
    until("events", || {
        a.button_events()
            .events
            .iter()
            .filter(|e| e.handling == Handling::Native)
            .count()
            == 2
    })
    .await;
    assert_eq!(rec.events().len(), 2);
    let ev = &a.button_events().events[0];
    assert_eq!(
        (ev.slot_id.as_str(), ev.card_id.as_str(), ev.pressed),
        ("g502hero_g4_m1", KEY_A, true)
    );
    // Back to default: native again.
    set(
        &a,
        "/assignment",
        json!({"slotId": "g502hero_g4_m1", "cardId": ""}),
    )
    .await;
    assert_eq!(mapping(&a)[3], 4);
    a.shutdown().await;
}

/// Unplugging and plugging the mouse back (20 times): the assignment still
/// types once it is back, from a fresh device (its remap re-applied).
#[tokio::test]
async fn assignment_survives_replugging() {
    let (a, rec) = agent().await;
    assign(&a, "g502hero_g4_m1", KEY_A).await;
    for _ in 0..20 {
        assert!(a.detach_device(DEV).is_some());
        let info = a.attach_simulated_g502().await.unwrap();
        assert_eq!(info.id, DEV);
    }
    until("back button diverted again", || mapping(&a)[3] == 0).await;
    let sim = a.sim_handle(DEV).unwrap();
    sim.press_button(3);
    until("key down", || rec.events() == [InputEvent::key(0x04, true)]).await;
    assert_eq!(sim.lock().native_buttons(), 0, "no native back click");
    sim.release_button(3);
    until("key up", || rec.events().len() == 2).await;
    a.shutdown().await;
}

/// The idle warm-up resolves every button and pushes a dead event through
/// the pipeline: nothing is ever typed or reported as a press.
#[tokio::test]
async fn warm_up_never_acts() {
    let (a, rec) = agent().await;
    assign(&a, "g502hero_g4_m1", KEY_A).await;
    for _ in 0..3 {
        a.trim_and_warm();
    }
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(rec.events().is_empty(), "typed: {:?}", rec.events());
    assert!(a.button_events().events.is_empty());
    // The real path still works right after.
    let sim = a.sim_handle(DEV).unwrap();
    sim.press_button(3);
    until("key down", || rec.events() == [InputEvent::key(0x04, true)]).await;
    sim.release_button(3);
    until("key up", || rec.events().len() == 2).await;
    a.shutdown().await;
}

/// Press → injected key latency stays low (20 presses on the simulator):
/// guards the host-mode path (spy event, resolution, input thread).
#[tokio::test]
async fn keystroke_latency_is_low() {
    let (a, rec) = agent().await;
    assign(&a, "g502hero_g4_m1", KEY_A).await;
    let sim = a.sim_handle(DEV).unwrap();
    let mut samples = Vec::new();
    for i in 0..20 {
        let before = rec.events().len();
        let t = Instant::now();
        sim.press_button(3);
        until("key down", || rec.events().len() > before).await;
        samples.push(t.elapsed());
        sim.release_button(3);
        until("key up", || rec.events().len() >= before + 2).await;
        assert_eq!(rec.events().len(), 2 * (i + 1));
    }
    samples.sort();
    let median = samples[samples.len() / 2];
    let worst = *samples.last().unwrap();
    println!("press → key: median {median:?}, worst {worst:?}");
    assert!(median < Duration::from_millis(20), "median {median:?}");
    assert!(worst < Duration::from_millis(100), "worst {worst:?}");
    a.shutdown().await;
}

/// A `MACRO_PLAYBACK` card as the UI stores it (Ctrl+C, no repeat): pressing
/// the bound button plays its simple sequence through the input backend.
#[tokio::test]
async fn macro_card_plays_its_sequence_on_press() {
    let (a, rec) = agent().await;
    let card = json!({
        "id": "macro-copy-1",
        "name": "Copier",
        "attribute": "MACRO_PLAYBACK",
        "macro": {
            "type": "SEQUENCE",
            "id": "macro-copy-1",
            "name": "Copier",
            "actionName": "Copier",
            "onboardable": true,
            "sequence": {
                "simpleSequence": {
                    "interruptible": false,
                    "components": [
                        {"keyboard": {"hidUsage": "224", "isDown": true, "displayName": "Ctrl"}, "type": "INVALID", "name": ""},
                        {"keyboard": {"hidUsage": "6", "isDown": true, "displayName": "c"}, "type": "INVALID", "name": ""},
                        {"keyboard": {"hidUsage": "6", "isDown": false, "displayName": "c"}, "type": "INVALID", "name": ""},
                        {"keyboard": {"hidUsage": "224", "isDown": false, "displayName": "Ctrl"}, "type": "INVALID", "name": ""}
                    ]
                },
                "useSimpleActions": true,
                "useDefaultDelay": false
            }
        }
    });
    set(&a, "/card", card).await;
    assign(&a, "g502hero_g4_m1", "macro-copy-1").await;
    let sim = a.sim_handle(DEV).unwrap();
    sim.press_button(3);
    until("macro played", || rec.events().len() == 4).await;
    assert_eq!(
        rec.events(),
        [
            InputEvent::key(0xE0, true),
            InputEvent::key(0x06, true),
            InputEvent::key(0x06, false),
            InputEvent::key(0xE0, false),
        ]
    );
    sim.release_button(3);
    a.shutdown().await;
}

/// A keystroke step of a sequence block (`hidUsage` as G HUB stores it).
fn key_step(usage: u16, down: bool) -> Value {
    json!({"keyboard": {"hidUsage": usage.to_string(), "isDown": down}, "type": "INVALID", "name": ""})
}

fn block(steps: Vec<Value>) -> Value {
    json!({"interruptible": true, "components": steps})
}

fn sequence_card(id: &str, sequence: Value) -> Value {
    json!({"id": id, "name": id, "attribute": "MACRO_PLAYBACK",
           "macro": {"type": "SEQUENCE", "id": id, "name": id, "sequence": sequence}})
}

/// F-MAC-02 "repeat while holding" (`useRepeatActions`): the press block
/// once, the held block in a loop while the button is held, the release
/// block once on release, then nothing.
#[tokio::test]
async fn repeat_macro_loops_while_held() {
    let (a, rec) = agent().await;
    let (press, held, release) = (0x13u16, 0x04u16, 0x15u16); // P, A, R
    let seq = json!({
        "useRepeatActions": true,
        "pressSequence": block(vec![key_step(press, true), key_step(press, false)]),
        "heldSequence": block(vec![key_step(held, true), key_step(held, false),
            json!({"delay": {"durationMs": 5}, "type": "INVALID", "name": ""})]),
        "releaseSequence": block(vec![key_step(release, true), key_step(release, false)]),
    });
    set(&a, "/card", sequence_card("repeat", seq)).await;
    assign(&a, "g502hero_g4_m1", "repeat").await;
    let sim = a.sim_handle(DEV).unwrap();
    sim.press_button(3);
    until("three repetitions", || {
        rec.events().iter().filter(|e| **e == InputEvent::key(held, true)).count() >= 3
    })
    .await;
    sim.release_button(3);
    until("release block", || rec.events().contains(&InputEvent::key(release, false))).await;
    let after = rec.events().len();
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert_eq!(rec.events().len(), after, "the loop stopped with the button");
    let ev = rec.events();
    assert_eq!(&ev[..2], [InputEvent::key(press, true), InputEvent::key(press, false)]);
    assert_eq!(&ev[ev.len() - 2..], [InputEvent::key(release, true), InputEvent::key(release, false)]);
    a.shutdown().await;
}

/// F-MAC-02 "toggle" (`useToggleActions`): one press starts the loop, the
/// next press stops it.
#[tokio::test]
async fn toggle_macro_starts_and_stops_on_presses() {
    let (a, rec) = agent().await;
    let key = 0x04u16;
    let seq = json!({
        "useToggleActions": true,
        "toggleSequence": block(vec![key_step(key, true), key_step(key, false),
            json!({"delay": {"durationMs": 5}, "type": "INVALID", "name": ""})]),
    });
    set(&a, "/card", sequence_card("toggle", seq)).await;
    assign(&a, "g502hero_g4_m1", "toggle").await;
    let sim = a.sim_handle(DEV).unwrap();
    sim.press_button(3);
    sim.release_button(3);
    until("looping after release", || {
        rec.events().iter().filter(|e| **e == InputEvent::key(key, true)).count() >= 3
    })
    .await;
    sim.press_button(3);
    sim.release_button(3);
    tokio::time::sleep(Duration::from_millis(40)).await;
    let stopped = rec.events().len();
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert_eq!(rec.events().len(), stopped, "second press stops the loop");
    assert_eq!(rec.events().last(), Some(&InputEvent::key(key, false)), "no key left down");
    a.shutdown().await;
}

#[tokio::test]
async fn dpi_buttons_drive_the_sensor() {
    let (a, _) = agent().await;
    // Default card: levels 1200/2400/3200/6400, default 2400, shift 1200.
    // Nothing is assigned, so the attach leaves the sensor as it was
    // (non-destructive start); the DPI buttons still use the default table.
    // F-DPI-10: DPI changes by button are announced on `/osd/dpi`, not
    // the held DPI shift.
    let mut osd = a.subscribe("/osd/dpi").unwrap();
    let mut notes = a.subscribe("/notifications").unwrap();
    let sim = a.sim_handle(DEV).unwrap();
    sim.press_button(5); // G6 DPI shift
    until("shift", || dpi(&a) == 1200).await;
    sim.release_button(5);
    until("unshift", || dpi(&a) == 2400).await;
    sim.press_button(7); // G8 DPI up
    sim.release_button(7);
    until("up", || dpi(&a) == 3200).await;
    let b = tokio::time::timeout(WAIT, osd.recv()).await.unwrap().unwrap();
    assert_eq!(b.payload.unwrap().to_value()["value"], 3200, "first announce is DPI up, not the shift");
    // F-NOT-07: the same change as a G HUB notification.
    let n = tokio::time::timeout(WAIT, notes.recv()).await.unwrap().unwrap();
    let n = n.payload.unwrap().to_value();
    assert_eq!((n["messageKey"].as_str(), n["data"]["DPI"].as_str()), (Some("OSD_DPI_CHANGED"), Some("3200")));
    for _ in 0..3 {
        sim.press_button(7);
        sim.release_button(7);
    }
    until("top", || dpi(&a) == 6400).await;
    sim.press_button(6); // G7 DPI down
    sim.release_button(6);
    until("down", || dpi(&a) == 3200).await;
    a.shutdown().await;
}

/// Records the OSD requests instead of drawing them.
#[derive(Default)]
struct OsdRecorder(std::sync::Mutex<Vec<ogh_agent::osd::OsdRequest>>);

impl ogh_agent::osd::OsdBackend for OsdRecorder {
    fn show(&self, req: &ogh_agent::osd::OsdRequest) {
        self.0.lock().unwrap().push(req.clone());
    }
}

impl OsdRecorder {
    fn headlines(&self) -> Vec<String> {
        self.0.lock().unwrap().iter().map(|r| r.headline.clone()).collect()
    }
}

/// F-NOT-09 / F-DPI-10: a DPI change by button shows the OSD, the held DPI
/// shift does not, and nothing shows once notifications are turned off.
#[tokio::test]
async fn dpi_buttons_show_the_osd() {
    let (a, _) = agent().await;
    let rec = std::sync::Arc::new(OsdRecorder::default());
    a.set_osd_backend(Some(rec.clone()));
    let sim = a.sim_handle(DEV).unwrap();
    sim.press_button(5); // G6 DPI shift
    until("shift", || dpi(&a) == 1200).await;
    sim.release_button(5);
    until("unshift", || dpi(&a) == 2400).await;
    assert!(rec.headlines().is_empty(), "the DPI shift shows no OSD");
    sim.press_button(7); // G8 DPI up
    sim.release_button(7);
    until("OSD", || !rec.headlines().is_empty()).await;
    assert_eq!(rec.headlines(), ["3200 DPI"]);
    let r = rec.0.lock().unwrap()[0].clone();
    assert!(r.caption.contains("3200"), "{}", r.caption);
    assert_eq!(r.duration, ogh_agent::osd::DURATION);
    set(&a, "/configuration", json!({"notificationsEnabled": false})).await;
    sim.press_button(7);
    sim.release_button(7);
    until("up", || dpi(&a) == 6400).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(rec.headlines().len(), 1, "notifications off: no OSD");
    a.shutdown().await;
}

#[tokio::test]
async fn g_shift_layer_and_wheel_tilt() {
    let (a, rec) = agent().await;
    assign(&a, "g502hero_g4_m1", G_SHIFT).await;
    assign(&a, "g502hero_g5_m1_shifted", KEY_B).await;
    // G5 differs between layers: diverted.
    assert_eq!(mapping(&a)[3..5], [0, 0]);
    let sim = a.sim_handle(DEV).unwrap();
    sim.press_button(3);
    sim.press_button(4);
    until("shifted B", || {
        rec.events() == [InputEvent::key(0x05, true)]
    })
    .await;
    sim.release_button(4);
    sim.release_button(3);
    until("B up", || rec.events().len() == 2).await;
    // Without G-Shift, G5 is "forward" (mouse button 5), synthesised.
    sim.press_button(4);
    sim.release_button(4);
    until("forward", || rec.events().len() == 4).await;
    // Tilt right (G10) is a horizontal wheel notch by default.
    sim.press_button(9);
    sim.release_button(9);
    until("tilt", || {
        rec.events().last()
            == Some(&InputEvent::Wheel {
                axis: WheelAxis::Horizontal,
                clicks: 1,
            })
    })
    .await;
    a.shutdown().await;
}

#[tokio::test]
async fn no_action_disables_and_profile_cycle_switches() {
    let (a, rec) = agent().await;
    assign(&a, "g502hero_g2_m1", NO_ACTION).await;
    assert_eq!(mapping(&a)[1], 0);
    let sim = a.sim_handle(DEV).unwrap();
    sim.press_button(1);
    sim.release_button(1);
    until("event", || a.button_events().events.len() == 2).await;
    assert_eq!(a.button_events().events[0].handling, Handling::None);
    assert!(rec.events().is_empty());

    // A second desktop profile, then G9 (profile cycle).
    let active = a.get("/profile/active").await.payload.unwrap().to_value()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let app = a.get("/applications").await.payload.unwrap().to_value()["applications"][0]
        ["applicationId"]
        .as_str()
        .unwrap()
        .to_owned();
    let p2 = set(
        &a,
        "/profile",
        json!({"name": "Second", "applicationId": app}),
    )
    .await;
    sim.press_button(8);
    sim.release_button(8);
    let p2 = p2["id"].as_str().unwrap().to_owned();
    let mut now = String::new();
    let deadline = Instant::now() + WAIT;
    while now != p2 && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(5)).await;
        now = a.get("/profile/active").await.payload.unwrap().to_value()["id"]
            .as_str()
            .unwrap()
            .to_owned();
    }
    assert_eq!(now, p2, "cycled from {active}");
    a.shutdown().await;
}

#[tokio::test]
async fn onboard_mode_restores_native_buttons() {
    let (a, _) = agent().await;
    set(
        &a,
        &format!("/onboard_profiles/{DEV}/onboard_mode"),
        json!({"onboardMode": true}),
    )
    .await;
    until("identity and spy stopped", || {
        mapping(&a)[..11] == [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]
            && !a.sim_handle(DEV).unwrap().lock().spy_active
    })
    .await;
    set(
        &a,
        &format!("/onboard_profiles/{DEV}/onboard_mode"),
        json!({"onboardMode": false}),
    )
    .await;
    until("diverted", || mapping(&a)[5] == 0).await;
    a.shutdown().await;
}

#[tokio::test]
async fn remapping_can_be_disabled() {
    let cfg = AgentConfig {
        remap_buttons: false,
        ..AgentConfig::simulated()
    };
    let a = Agent::start(cfg).await.unwrap();
    assert_eq!(mapping(&a)[..11], [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]);
    assert!(!a.sim_handle(DEV).unwrap().lock().spy_active);
    a.shutdown().await;
}

#[tokio::test]
async fn events_are_broadcast_and_listed() {
    let (a, _) = agent().await;
    let mut sub = a.subscribe("/input_tracker/events").unwrap();
    a.sim_handle(DEV).unwrap().press_button(4);
    let b = tokio::time::timeout(WAIT, sub.recv())
        .await
        .unwrap()
        .unwrap();
    let v = b.payload.unwrap().to_value();
    assert_eq!(v["slotId"], "g502hero_g5_m1");
    assert_eq!(v["pressed"], true);
    assert_eq!(v["handling"], "NATIVE");
    let r = a.get("/input_tracker/events").await;
    assert_eq!(r.code(), ResultCode::Success);
    assert_eq!(r.payload.unwrap().to_value()["events"][0]["deviceId"], DEV);
    a.shutdown().await;
}

#[tokio::test]
async fn pausing_automatic_switching_freezes_the_profile() {
    let (a, _) = agent().await;
    let active = |r: ogh_protocol::Response| r.payload.unwrap().to_value()["id"].clone();
    let desktop = active(a.get("/profile/active").await);
    let game = set(
        &a,
        "/application",
        json!({"name": "Some Game", "userPaths": ["C:\\Games\\Some\\game.exe"]}),
    )
    .await["applicationId"]
        .clone();
    a.set_auto_switch_paused(true).await;
    assert!(a.auto_switch_paused());
    a.set_foreground_executable(Some(r"c:/games/some/GAME.exe"))
        .await;
    assert_eq!(active(a.get("/profile/active").await), desktop, "paused");
    a.set_auto_switch_paused(false).await;
    assert_eq!(active(a.get("/profile/active").await), game, "resumed");
    a.shutdown().await;
}

#[tokio::test]
async fn quit_request_wakes_the_host() {
    let (a, _) = agent().await;
    let waiter = {
        let a = a.clone();
        tokio::spawn(async move { a.quit_requested().await })
    };
    a.request_quit();
    tokio::time::timeout(Duration::from_secs(2), waiter)
        .await
        .expect("woken")
        .unwrap();
    a.shutdown().await;
}

/// F-PRO-15: G HUB's "Profile cycle" card (CYCLE_GHUB_PROFILE) goes to the
/// application's next profile on each press, back to the first after the
/// last.
#[tokio::test]
async fn ghub_profile_cycle_card_wraps_around() {
    const CYCLE_GHUB_PROFILE: &str = "0f82f693-5b78-4cf5-867e-080100000000";
    let (a, _rec) = agent().await;
    let active = || async {
        a.get("/profile/active").await.payload.unwrap().to_value()["id"].as_str().unwrap().to_owned()
    };
    let first = active().await;
    let app = a.get("/applications").await.payload.unwrap().to_value()["applications"][0]["applicationId"]
        .as_str()
        .unwrap()
        .to_owned();
    let second = set(&a, "/profile", json!({"name": "Second", "applicationId": app})).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assign(&a, "g502hero_g4_m1", CYCLE_GHUB_PROFILE).await;
    until("G4 diverted", || mapping(&a)[3] == 0).await;
    let sim = a.sim_handle(DEV).unwrap();
    for expected in [&second, &first] {
        sim.press_button(3);
        sim.release_button(3);
        let deadline = Instant::now() + WAIT;
        let mut now = active().await;
        while &now != expected && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(5)).await;
            now = active().await;
        }
        assert_eq!(&now, expected);
        // The second profile copies no assignment: G4 must keep cycling.
        if expected == &second {
            // Its profile applied first (G4 back to native), then assigned.
            until("G4 native on the second profile", || mapping(&a)[3] != 0).await;
            assign(&a, "g502hero_g4_m1", CYCLE_GHUB_PROFILE).await;
            until("G4 diverted on the second profile", || mapping(&a)[3] == 0).await;
        }
    }
    a.shutdown().await;
}

/// F-PRO-16: the active profile's Lua script gets PROFILE_ACTIVATED and the
/// buttons the agent sees (G HUB numbers, 1 = left), prints to the console
/// and injects keys and mouse motion; a script stuck in a loop is stopped
/// when another one replaces it.
#[cfg(feature = "lua")]
#[tokio::test]
async fn profile_script_runs_on_button_events() {
    let (a, rec) = agent().await;
    let mut console = a.subscribe("/script/editor/output").unwrap();
    // G4 does nothing by itself: diverted, so the agent (and the script) sees it.
    assign(&a, "g502hero_g4_m1", NO_ACTION).await;
    let script = set(&a, "/script/new", json!({"name": "Test"})).await;
    let id = script["scriptId"].as_str().unwrap().to_owned();
    set(
        &a,
        "/script/editor/content",
        json!({"scriptId": id, "content": r#"
function OnEvent(event, arg, family)
    OutputLogMessage("%s %d %s\n", event, arg, family)
    if event == "MOUSE_BUTTON_PRESSED" and arg == 4 then
        PressAndReleaseKey("lshift", "a")
        MoveMouseRelative(5, -3)
        MoveMouseTo(32768, 70000)
    end
end"#}),
    )
    .await;
    let profile = a.get("/profile/active").await.payload.unwrap().to_value()["id"].as_str().unwrap().to_owned();
    set(&a, "/profile/script_id", json!({"id": profile, "scriptId": id})).await;

    let mut lines = String::new();
    read_until(&mut console, &mut lines, "PROFILE_ACTIVATED 0 mouse").await;

    let sim = a.sim_handle(DEV).unwrap();
    sim.press_button(3);
    sim.release_button(3);
    read_until(&mut console, &mut lines, "MOUSE_BUTTON_RELEASED 4 mouse").await;
    assert!(lines.contains("MOUSE_BUTTON_PRESSED 4 mouse"), "{lines}");
    let events: Vec<InputEvent> = rec.events();
    assert_eq!(
        events,
        [
            InputEvent::key(0xE1, true),
            InputEvent::key(0x04, true),
            InputEvent::key(0x04, false),
            InputEvent::key(0xE1, false),
            InputEvent::MouseMove { dx: 5, dy: -3 },
            InputEvent::MouseMoveTo { x: 32768, y: 65535, all_screens: false },
        ]
    );

    // A script that never returns is stopped by the next one.
    set(&a, "/script/editor/content", json!({"scriptId": id, "content": "function OnEvent(e) while true do end end"})).await;
    set(
        &a,
        "/script/editor/content",
        json!({"scriptId": id, "content": "function OnEvent(e, arg) OutputLogMessage('again %s\\n', e) end"}),
    )
    .await;
    read_until(&mut console, &mut lines, "again PROFILE_ACTIVATED").await;

    // Errors are reported, not fatal.
    set(&a, "/script/editor/content", json!({"scriptId": id, "content": "function OnEvent(e) PressKey('nope') end"})).await;
    read_until(&mut console, &mut lines, "unknown key 'nope'").await;
    a.shutdown().await;
}

/// Reads the script console into `lines` until it contains `want`.
#[cfg(feature = "lua")]
async fn read_until(console: &mut ogh_agent::Subscription, lines: &mut String, want: &str) {
    let deadline = Instant::now() + WAIT;
    while !lines.contains(want) {
        let left = deadline.saturating_duration_since(Instant::now());
        let b = tokio::time::timeout(left, console.recv())
            .await
            .unwrap_or_else(|_| panic!("console never showed {want:?}: {lines}"))
            .unwrap();
        lines.push_str(b.payload.unwrap().to_value()["text"].as_str().unwrap_or_default());
    }
}

/// F-ASG-07: a mute card is handled as an audio action (the simulated agent
/// leaves the machine's audio alone); a headset action is not supported.
#[tokio::test]
async fn audio_mute_cards_are_handled() {
    const MUTE_MIC: &str = "0f82f693-5b78-4cf5-867e-060200000000";
    const BASS_UP: &str = "0f82f693-5b78-4cf5-867e-060700000000";
    let (a, rec) = agent().await;
    assign(&a, "g502hero_g4_m1", MUTE_MIC).await;
    assign(&a, "g502hero_g5_m1", BASS_UP).await;
    let sim = a.sim_handle(DEV).unwrap();
    for b in [3, 4] {
        sim.press_button(b);
        sim.release_button(b);
    }
    until("4 events", || a.button_events().events.len() == 4).await;
    let ev = a.button_events().events;
    assert_eq!(ev[0].handling, Handling::Audio);
    assert_eq!(ev[2].handling, Handling::Unsupported);
    assert!(rec.events().is_empty(), "no key injected");
    a.shutdown().await;
}

/// F-ASG-07: the output / input cycle cards are handled as audio actions
/// (the simulated agent leaves the machine's default devices alone).
#[tokio::test]
async fn audio_cycle_cards_are_handled() {
    const OUTPUT_CYCLE: &str = "0f82f693-5b78-4cf5-867e-060e00000000";
    const INPUT_CYCLE: &str = "0f82f693-5b78-4cf5-867e-060f00000000";
    let (a, rec) = agent().await;
    assign(&a, "g502hero_g4_m1", OUTPUT_CYCLE).await;
    assign(&a, "g502hero_g5_m1", INPUT_CYCLE).await;
    let sim = a.sim_handle(DEV).unwrap();
    for b in [3, 4] {
        sim.press_button(b);
        sim.release_button(b);
    }
    until("4 events", || a.button_events().events.len() == 4).await;
    let ev = a.button_events().events;
    assert_eq!(ev[0].handling, Handling::Audio);
    assert_eq!(ev[2].handling, Handling::Audio);
    assert!(rec.events().is_empty(), "no key injected");
    a.shutdown().await;
}

/// F-ASG-11: a G HUB "launch application" card keeps its shape and is
/// handled as a launch (the simulated agent starts nothing).
#[tokio::test]
async fn launch_application_card_is_handled() {
    let (a, rec) = agent().await;
    let card = set(
        &a,
        "/card",
        json!({"name": "Notepad", "attribute": "MACRO_PLAYBACK",
               "macro": {"type": "LAUNCH_APPLICATION",
                         "app": {"executablePath": "C:\\\\Windows\\\\notepad.exe", "argumentList": ["a.txt"]}}}),
    )
    .await;
    assert_eq!(card["macro"]["app"]["argumentList"][0], "a.txt", "shape kept");
    assign(&a, "g502hero_g4_m1", card["id"].as_str().unwrap()).await;
    let sim = a.sim_handle(DEV).unwrap();
    sim.press_button(3);
    sim.release_button(3);
    until("2 events", || a.button_events().events.len() == 2).await;
    assert_eq!(a.button_events().events[0].handling, Handling::Launch);
    assert!(rec.events().is_empty());
    a.shutdown().await;
}

/// F-LUA-04: `PlayMacro("name")` plays a macro of the profile's game by
/// name; an unknown name is reported in the console.
#[cfg(feature = "lua")]
#[tokio::test]
async fn script_plays_a_macro_by_name() {
    let (a, rec) = agent().await;
    let mut console = a.subscribe("/script/editor/output").unwrap();
    let copy = json!({
        "id": "macro-lua-1", "name": "Copier", "attribute": "MACRO_PLAYBACK",
        "macro": {"type": "SEQUENCE", "id": "macro-lua-1", "name": "Copier", "actionName": "Copier",
            "sequence": {"simpleSequence": {"components": [
                {"keyboard": {"hidUsage": "224", "isDown": true}, "type": "INVALID", "name": ""},
                {"keyboard": {"hidUsage": "6", "isDown": true}, "type": "INVALID", "name": ""},
                {"keyboard": {"hidUsage": "6", "isDown": false}, "type": "INVALID", "name": ""},
                {"keyboard": {"hidUsage": "224", "isDown": false}, "type": "INVALID", "name": ""}
            ]}, "useSimpleActions": true}}
    });
    set(&a, "/card", copy).await;
    let script = set(&a, "/script/new", json!({"name": "Macros"})).await;
    let id = script["scriptId"].as_str().unwrap().to_owned();
    set(
        &a,
        "/script/editor/content",
        json!({"scriptId": id, "content": r#"
function OnEvent(event, arg)
    if event == "PROFILE_ACTIVATED" then
        PlayMacro("Copier")
        PlayMacro("Nope")
    end
end"#}),
    )
    .await;
    let profile = a.get("/profile/active").await.payload.unwrap().to_value()["id"].as_str().unwrap().to_owned();
    set(&a, "/profile/script_id", json!({"id": profile, "scriptId": id})).await;
    let mut lines = String::new();
    read_until(&mut console, &mut lines, "no macro named \"Nope\"").await;
    until("macro played", || rec.events().len() == 4).await;
    assert_eq!(rec.events()[1], InputEvent::key(0x06, true));
    a.shutdown().await;
}

/// F-LUA-04: `SetMouseDPITableIndex` selects a DPI level of the profile
/// (1-based) and `SetMouseDPITable` replaces the levels.
#[cfg(feature = "lua")]
#[tokio::test]
async fn script_sets_the_dpi_level() {
    let (a, _) = agent().await;
    let mut console = a.subscribe("/script/editor/output").unwrap();
    let script = set(&a, "/script/new", json!({"name": "Dpi"})).await;
    let id = script["scriptId"].as_str().unwrap().to_owned();
    set(
        &a,
        "/script/editor/content",
        json!({"scriptId": id, "content": r#"
function OnEvent(event, arg)
    if event == "PROFILE_ACTIVATED" then
        SetMouseDPITableIndex(4)
        OutputLogMessage("index set\n")
    elseif event == "MOUSE_BUTTON_PRESSED" and arg == 4 then
        SetMouseDPITable({800, 1600}, 2)
    end
end"#}),
    )
    .await;
    assign(&a, "g502hero_g4_m1", NO_ACTION).await;
    let profile = a.get("/profile/active").await.payload.unwrap().to_value()["id"].as_str().unwrap().to_owned();
    set(&a, "/profile/script_id", json!({"id": profile, "scriptId": id})).await;
    let mut lines = String::new();
    read_until(&mut console, &mut lines, "index set").await;
    until("level 4", || dpi(&a) == 6400).await;
    let sim = a.sim_handle(DEV).unwrap();
    sim.press_button(3);
    sim.release_button(3);
    until("new table", || dpi(&a) == 1600).await;
    a.shutdown().await;
}

/// F-PRO-14: locking ASSIGNMENTS (no slot named, as the UI sends it) makes
/// the master profile's buttons apply in every profile; unlocking gives
/// each profile its own buttons again.
#[tokio::test]
async fn locked_assignments_follow_the_master_profile() {
    let (a, rec) = agent().await;
    let desktop = a.get("/profile/active").await.payload.unwrap().to_value()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assign(&a, "g502hero_g4_m1", KEY_A).await;
    let app = set(&a, "/application", json!({"name": "Some Game", "userPaths": ["C:\\Games\\g.exe"]})).await;
    let game = app["applicationId"].as_str().unwrap().to_owned();
    set(&a, "/assignment", json!({"profileId": game, "slotId": "g502hero_g4_m1", "cardId": KEY_B})).await;
    set(&a, "/profile/active", json!({"id": game})).await;
    let sim = a.sim_handle(DEV).unwrap();
    let click = async |n: usize| {
        sim.press_button(3);
        sim.release_button(3);
        until("key events", || rec.events().len() == n).await;
        rec.events()[n - 2]
    };
    assert_eq!(click(2).await, InputEvent::key(0x05, true), "per-profile before the lock");

    let pf = set(
        &a,
        "/profiles/persistent_features",
        json!({"features": [{"type": "ASSIGNMENTS", "configuringSlots": [],
                             "masterProfile": desktop, "devicePrefix": "g502hero"}]}),
    )
    .await;
    let slots = pf["features"][0]["configuringSlots"].as_array().unwrap();
    assert!(slots.contains(&json!("g502hero_g4_m1")), "master's button slots locked: {slots:?}");
    assert!(!slots.contains(&json!("g502hero_mouse_settings")), "not the DPI");
    assert_eq!(click(4).await, InputEvent::key(0x04, true), "locked: master's button in the game profile");

    let r = a
        .send(
            Verb::Remove,
            "/profiles/persistent_features",
            &json!({"features": [{"type": "ASSIGNMENTS", "devicePrefix": "g502hero"}]}),
        )
        .await;
    assert_eq!(r.code(), ResultCode::Success);
    assert_eq!(click(6).await, InputEvent::key(0x05, true), "unlocked: the game's own button");
    a.shutdown().await;
}

/// F-MAC-09: a macro's lighting step applies a saved effect (F-LGT-22) to
/// the device while the macro goes on; G HUB's preset / voice-effect /
/// sample steps are kept and skipped.
#[tokio::test]
async fn macro_lighting_step_applies_a_saved_effect() {
    let (a, rec) = agent().await;
    let info = json!({"effects": [
        {"id": "FIXED", "zoneType": "ZONE_PRIMARY", "fixedParams": {"color": {"hex": "#2D7D99"}}}]});
    let saved = set(&a, "/lighting/effect/save", json!({"prefab": {"name": "Bleu", "type": "FIXED"}, "info": info})).await;
    let effect_id = saved["id"].as_str().unwrap().to_owned();
    let before = a.sim_handle(DEV).unwrap().lock().zones.clone();
    let steps = vec![
        key_step(0x04, true),
        key_step(0x04, false),
        json!({"type": "LIGHTING", "name": "Bleu",
               "lighting": {"action": "APPLY_SAVED_EFFECT", "effectId": effect_id}}),
        json!({"type": "AUDIO_SETTINGS", "name": "Robot", "audioSettings": {"type": "EFFECT", "cardId": "c"}}),
        key_step(0x05, true),
        key_step(0x05, false),
    ];
    let card = sequence_card(
        "macro-fx",
        json!({"simpleSequence": block(steps), "useSimpleActions": true}),
    );
    set(&a, "/card", card.clone()).await;
    // The stored card keeps both steps (answered in the full form).
    let r = a.send(Verb::Get, "/cards", &json!({"ids": ["macro-fx"]})).await;
    let stored = r.payload.unwrap().to_value();
    let comps = &stored["cards"][0]["macro"]["sequence"]["simpleSequence"]["components"];
    assert_eq!(comps[2]["lighting"]["effectId"], effect_id.as_str());
    assert_eq!(comps[3], card["macro"]["sequence"]["simpleSequence"]["components"][3]);
    assign(&a, "g502hero_g4_m1", "macro-fx").await;
    let sim = a.sim_handle(DEV).unwrap();
    sim.press_button(3);
    until("macro played", || rec.events().len() == 4).await;
    until("effect written", || sim.lock().zones != before).await;
    let zone = sim.lock().zones.iter().find(|z| z.location == 1).cloned().unwrap();
    assert_eq!(zone.params[..3], [0x2D, 0x7D, 0x99], "{zone:?}");
    assert!(zone.persisted.is_none() || before.iter().any(|z| z.persisted == zone.persisted), "not saved to the device");
    sim.release_button(3);
    a.shutdown().await;
}

/// F-ASG-09: the "Battery Level" card announces the level (notification
/// and OSD) on a device with a battery; on a wired one it does nothing.
#[tokio::test]
async fn battery_level_card_announces_the_level() {
    const BATTERY_LIFE: &str = "0f82f693-5b78-4cf5-867e-090600000000";
    use ogh_hid::sim::SimDevice;
    let rec = RecordingSynth::new();
    let a = Agent::start(AgentConfig {
        input: InputBackend::Recording(rec.clone()),
        simulate_g502: false,
        ..AgentConfig::simulated()
    })
    .await
    .unwrap();
    let osd = std::sync::Arc::new(OsdRecorder::default());
    a.set_osd_backend(Some(osd.clone()));
    let mut notes = a.subscribe("/notifications").unwrap();
    let info = a.attach_simulated_device(SimDevice::g502_hero().with_unified_battery(64, 0)).await.unwrap();
    assign(&a, "g502hero_g4_m1", BATTERY_LIFE).await;
    let sim = a.sim_handle(&info.id).unwrap();
    sim.press_button(3);
    sim.release_button(3);
    let n = tokio::time::timeout(WAIT, async {
        loop {
            let b = notes.recv().await.unwrap();
            let v = b.payload.unwrap().to_value();
            if v["messageKey"] == "HOME_TOOLTIP_BATTERY_LEVEL" {
                return v;
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(n["data"]["LEVEL"], "64%");
    until("OSD", || osd.headlines() == ["64%"]).await;
    assert!(a.button_events().events.iter().any(|e| e.pressed && e.handling == Handling::Battery));
    assert!(rec.events().is_empty(), "nothing typed");
    a.shutdown().await;

    // Wired G502: no battery, the card is refused at run time.
    let (a, _) = agent().await;
    assign(&a, "g502hero_g4_m1", BATTERY_LIFE).await;
    let sim = a.sim_handle(DEV).unwrap();
    sim.press_button(3);
    sim.release_button(3);
    until("event", || a.button_events().events.len() == 2).await;
    assert_eq!(a.button_events().events[0].handling, Handling::Unsupported);
    a.shutdown().await;
}

/// F-INT-02: an OBS action card is run by Open G HUB's local OBS
/// integration (enabled by default; the simulated agent does not connect),
/// not refused like the actions of G HUB's applets.
#[tokio::test]
async fn obs_action_cards_are_run_by_the_integration() {
    let card = json!({"id": "0b5e0000-0000-4000-8000-000000000001", "name": "APPLET_OBS_TOGGLE_STREAM",
        "attribute": "MACRO_PLAYBACK", "category": "",
        "macro": {"type": "ACTION", "action": {"actionId": "obs_stream_toggle", "parameters": {},
            "integrationId": "ae67192054b1d99f"}}});
    let (a, rec) = agent().await;
    set(&a, "/card", card).await;
    assign(&a, "g502hero_g4_m1", "0b5e0000-0000-4000-8000-000000000001").await;
    let sim = a.sim_handle(DEV).unwrap();
    sim.press_button(3);
    sim.release_button(3);
    until("events", || a.button_events().events.len() == 2).await;
    let pressed: Vec<Handling> = a.button_events().events.iter().filter(|e| e.pressed).map(|e| e.handling).collect();
    assert_eq!(pressed, [Handling::Integration]);
    assert!(rec.events().is_empty(), "nothing typed");
    a.shutdown().await;
}

/// F-ASG-17 / F-ASG-25: an integration action (applet) and an audio sample
/// card are kept exactly as G HUB stores them, and refused when pressed
/// (no applet, no sampler): nothing is typed.
#[tokio::test]
async fn applet_and_sample_cards_are_kept_and_refused() {
    // Corpus card (G HUB 2025.3).
    let action = json!({"id": "e99e579a-e4ee-4e31-ba09-2e01b88e1742", "name": "APPLET_SLOBS_TOGGLE_STREAM",
        "attribute": "MACRO_PLAYBACK", "category": "", "readOnly": false,
        "macro": {"type": "ACTION", "action": {"actionId": "slobs_stream_toggle", "parameters": {"scene": "Live"},
            "erroneousParameters": {}, "integrationId": "7264dd41c5d6c6f6"}}});
    // HYPOTHESIS: body of a sample card (G HUB's renderer only shows its
    // `Sample` category); kept member for member whatever it holds.
    let sample = json!({"id": "5a3b0c1e-0000-4000-8000-000000000001", "name": "Applause",
        "attribute": "MACRO_PLAYBACK", "category": "Sample",
        "macro": {"type": "SAMPLE", "sample": {"fileName": "applause.wav", "volume": 80}}});
    let (a, rec) = agent().await;
    set(&a, "/card", action.clone()).await;
    set(&a, "/card", sample.clone()).await;
    let cards = a.send(Verb::Get, "/cards", &json!({})).await.payload.unwrap().to_value();
    let find = |id: &str| cards["cards"].as_array().unwrap().iter().find(|c| c["id"] == id).cloned().unwrap();
    let kept = find("e99e579a-e4ee-4e31-ba09-2e01b88e1742");
    assert_eq!(kept["macro"]["type"], "ACTION");
    assert_eq!(kept["macro"]["action"], action["macro"]["action"]);
    let kept = find("5a3b0c1e-0000-4000-8000-000000000001");
    assert_eq!((kept["category"].as_str(), kept["macro"]["type"].as_str()), (Some("Sample"), Some("SAMPLE")));
    assert_eq!(kept["macro"]["sample"], sample["macro"]["sample"]);

    assign(&a, "g502hero_g4_m1", "e99e579a-e4ee-4e31-ba09-2e01b88e1742").await;
    assign(&a, "g502hero_g5_m1", "5a3b0c1e-0000-4000-8000-000000000001").await;
    let sim = a.sim_handle(DEV).unwrap();
    for b in [3, 4] {
        sim.press_button(b);
        sim.release_button(b);
    }
    until("events", || a.button_events().events.len() == 4).await;
    let pressed: Vec<Handling> = a.button_events().events.iter().filter(|e| e.pressed).map(|e| e.handling).collect();
    assert_eq!(pressed, [Handling::Unsupported, Handling::Unsupported]);
    assert!(rec.events().is_empty(), "nothing typed");
    a.shutdown().await;
}
