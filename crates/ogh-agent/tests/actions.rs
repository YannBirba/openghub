//! Button actions on the simulated G502 (F-ASG-05 mouse, F-ASG-06 media):
//! a card assigned to a button drives the input backend on press and release.

use ogh_agent::{Agent, AgentConfig, AgentHandle, InputBackend};
use ogh_input::{ConsumerKey, InputEvent, MouseButton, RecordingSynth};
use ogh_protocol::{ResultCode, Verb};
use serde_json::{json, Value};

async fn agent() -> (AgentHandle, RecordingSynth) {
    let rec = RecordingSynth::new();
    let cfg = AgentConfig {
        input: InputBackend::Recording(rec.clone()),
        ..AgentConfig::simulated()
    };
    (Agent::start(cfg).await.unwrap(), rec)
}

async fn set(a: &AgentHandle, path: &str, payload: Value) {
    let r = a.send(Verb::Set, path, &payload).await;
    assert_eq!(r.code(), ResultCode::Success, "{path}: {:?}", r.result);
}

/// Waits (without blocking the runtime) until `f` holds.
async fn until(what: &str, mut f: impl FnMut() -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while !f() {
        assert!(std::time::Instant::now() < deadline, "timed out waiting for {what}");
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
}

#[tokio::test]
async fn a_mouse_button_card_clicks_on_press_and_releases_with_the_button() {
    let (a, rec) = agent().await;
    set(
        &a,
        "/card",
        json!({"id": "right-click", "name": "Clic droit", "attribute": "MACRO_PLAYBACK",
               "macro": {"type": "MOUSE", "id": "right-click", "name": "Clic droit",
                         "mouse": {"action": "BUTTON", "hidUsage": 2}}}),
    )
    .await;
    set(&a, "/assignment", json!({"slotId": "g502hero_g4_m1", "cardId": "right-click"})).await;
    let sim = a.sim_handle("dev00000000").unwrap();
    sim.press_button(3);
    until("right button down", || rec.events() == [InputEvent::button(MouseButton::Right, true)]).await;
    sim.release_button(3);
    until("right button up", || rec.events().len() == 2).await;
    assert_eq!(rec.events()[1], InputEvent::button(MouseButton::Right, false));
    a.shutdown().await;
}

#[tokio::test]
async fn a_media_card_presses_and_releases_the_consumer_key() {
    let (a, rec) = agent().await;
    set(
        &a,
        "/card",
        json!({"id": "play", "name": "Lecture", "attribute": "MACRO_PLAYBACK",
               "macro": {"type": "MEDIA", "id": "play", "name": "Lecture",
                         "media": {"usage": "PLAY_PAUSE"}}}),
    )
    .await;
    set(&a, "/assignment", json!({"slotId": "g502hero_g4_m1", "cardId": "play"})).await;
    let sim = a.sim_handle("dev00000000").unwrap();
    sim.press_button(3);
    until("play down", || rec.events() == [InputEvent::Consumer { key: ConsumerKey::PlayPause, down: true }]).await;
    sim.release_button(3);
    until("play up", || rec.events().len() == 2).await;
    assert_eq!(rec.events()[1], InputEvent::Consumer { key: ConsumerKey::PlayPause, down: false });
    a.shutdown().await;
}

/// F-ASG-05: the built-in "Double click" card (G HUB `BUTTON_DOUBLE_CLICK`,
/// id `0f82f693-…-040800000000`) clicks the left button twice per press.
#[tokio::test]
async fn the_double_click_card_clicks_twice() {
    let (a, rec) = agent().await;
    set(
        &a,
        "/assignment",
        json!({"slotId": "g502hero_g4_m1", "cardId": "0f82f693-5b78-4cf5-867e-040800000000"}),
    )
    .await;
    let sim = a.sim_handle("dev00000000").unwrap();
    sim.press_button(3);
    until("two clicks", || rec.events().len() >= 4).await;
    sim.release_button(3);
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    let left = |down| InputEvent::button(MouseButton::Left, down);
    assert_eq!(rec.events(), [left(true), left(false), left(true), left(false)]);
    a.shutdown().await;
}
