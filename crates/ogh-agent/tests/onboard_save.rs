//! F-ONB-03: a software profile (DPI, report rate, buttons) saved into an
//! onboard slot is stored on the simulated G502 and read back unchanged.

use ogh_agent::{Agent, AgentConfig, AgentHandle, InputBackend};
use ogh_input::RecordingSynth;
use ogh_protocol::{ResultCode, Verb};
use serde_json::{json, Value};

const DEV: &str = "dev00000000";
/// Built-in keystroke card: A.
const KEY_A: &str = "0f82f693-5b78-4cf5-867e-010400000000";

async fn agent() -> AgentHandle {
    let cfg = AgentConfig {
        input: InputBackend::Recording(RecordingSynth::new()),
        ..AgentConfig::simulated()
    };
    Agent::start(cfg).await.unwrap()
}

async fn set(a: &AgentHandle, path: &str, payload: Value) -> Value {
    let r = a.send(Verb::Set, path, &payload).await;
    assert_eq!(r.code(), ResultCode::Success, "{path}: {:?}", r.result);
    r.payload.map(|p| p.to_value()).unwrap_or(Value::Null)
}

async fn get(a: &AgentHandle, path: &str) -> Value {
    let r = a.send(Verb::Get, path, &json!({})).await;
    assert_eq!(r.code(), ResultCode::Success, "{path}: {:?}", r.result);
    r.payload.map(|p| p.to_value()).unwrap_or(Value::Null)
}

/// Entry of the onboard directory for `slot` (e.g. `PROFILE_3`).
fn slot_entry(directory: &Value, slot: &str) -> Value {
    directory["directoryEntries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["onboardSlotId"] == slot)
        .cloned()
        .unwrap_or_else(|| panic!("no entry {slot}: {directory}"))
}

#[tokio::test]
async fn software_profile_is_saved_into_an_onboard_slot_and_read_back() {
    let a = agent().await;
    // Software profile: 3 DPI levels (default 1600), 500 Hz, G4 = A.
    set(
        &a,
        "/card",
        json!({
            "id": "dpi-card",
            "name": "DPI",
            "attribute": "MOUSE_SETTINGS",
            "mouseSettings": {
                "reportRate": {"value": 500},
                "dpiTable": {
                    "levels": [800, 1600, 3200],
                    "defaultDpi": 1600,
                    "shiftDpi": 400,
                    "activeDpi": 1600
                }
            }
        }),
    )
    .await;
    set(
        &a,
        "/assignment",
        json!({"slotId": "g502hero_mouse_settings", "cardId": "dpi-card"}),
    )
    .await;
    set(
        &a,
        "/assignment",
        json!({"slotId": "g502hero_g4_m1", "cardId": KEY_A}),
    )
    .await;
    let profile = get(&a, "/profile/active").await.get("id").unwrap().as_str().unwrap().to_string();

    set(
        &a,
        &format!("/onboard_profiles/{DEV}/profile"),
        json!({"onboardSlotId": "PROFILE_3", "profileId": profile}),
    )
    .await;

    let directory = get(&a, &format!("/onboard_profiles/{DEV}/profiles")).await;
    let entry = slot_entry(&directory, "PROFILE_3");
    assert_eq!(entry["mouseSettings"]["reportRate"]["value"], 500);
    let levels: Vec<u64> = entry["mouseSettings"]["dpiTable"]["levels"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap())
        .filter(|v| *v != 0)
        .collect();
    assert_eq!(levels, [800, 1600, 3200]);
    // Bindings are listed by button position: G1 is index 0, G4 is index 3.
    let g4 = &entry["buttonMappings"].as_array().unwrap()[3];
    assert_eq!(g4["macro"]["keystroke"]["code"], 4, "G4 holds the A key");
    let g9 = &entry["buttonMappings"].as_array().unwrap()[8];
    assert_eq!(g9["macro"]["device"]["action"], "PROFILE_CYCLE", "G9 keeps its default");
    a.shutdown().await;
}

#[tokio::test]
async fn a_button_action_the_memory_cannot_store_is_refused() {
    let a = agent().await;
    // A macro is not an onboard binding in this implementation.
    set(
        &a,
        "/card",
        json!({
            "id": "macro-copy",
            "name": "Copier",
            "attribute": "MACRO_PLAYBACK",
            "macro": {
                "type": "SEQUENCE",
                "id": "macro-copy",
                "sequence": {"simpleSequence": {"components": []}, "useSimpleActions": true}
            }
        }),
    )
    .await;
    set(
        &a,
        "/assignment",
        json!({"slotId": "g502hero_g4_m1", "cardId": "macro-copy"}),
    )
    .await;
    let profile = get(&a, "/profile/active").await.get("id").unwrap().as_str().unwrap().to_string();
    let r = a
        .send(
            Verb::Set,
            &format!("/onboard_profiles/{DEV}/profile"),
            &json!({"onboardSlotId": "PROFILE_3", "profileId": profile}),
        )
        .await;
    assert_eq!(r.code(), ResultCode::InvalidArg, "{:?}", r.result);
    assert!(r.result.as_ref().unwrap().what.contains("G4"), "{:?}", r.result);
    a.shutdown().await;
}
