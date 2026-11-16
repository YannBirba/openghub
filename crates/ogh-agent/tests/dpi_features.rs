//! DPI sensitivity rules (F-DPI-01 to F-DPI-05) on the simulated G502 HERO.

use ogh_agent::{Agent, AgentConfig, AgentHandle, InputBackend};
use ogh_input::RecordingSynth;
use ogh_protocol::{ResultCode, Verb};
use serde_json::{json, Value};

const DEV: &str = "dev00000000";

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

/// F-DPI-01: the levels of a DPI card are kept in ascending order, whatever
/// order the editor sent them in, and are read back that way.
#[tokio::test]
async fn dpi_levels_are_stored_ascending() {
    let a = agent().await;
    set(
        &a,
        "/card",
        json!({
            "id": "dpi-order",
            "name": "DPI",
            "attribute": "MOUSE_SETTINGS",
            "mouseSettings": {
                "reportRate": {"value": 1000},
                "dpiTable": {"levels": [3200, 800, 1600, 800], "defaultDpi": 1600, "shiftDpi": 400, "activeDpi": 1600}
            }
        }),
    )
    .await;
    let cards = get(&a, "/cards").await;
    let stored = cards["cards"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "dpi-order")
        .expect("card stored");
    assert_eq!(stored["mouseSettings"]["dpiTable"]["levels"], json!([800, 1600, 3200]));
    assert_eq!(stored["mouseSettings"]["dpiTable"]["defaultDpi"], 1600);
    // The device gets the active level (on the grid), not the stored order.
    set(&a, "/assignment", json!({"slotId": "g502hero_mouse_settings", "cardId": "dpi-order"})).await;
    assert_eq!(get(&a, &format!("/mouse/{DEV}/dpi")).await["value"], 1600);
    a.shutdown().await;
}

/// F-DPI-06: a profile's report rate is applied only when the device lists
/// it (G502: 1000, 500, 250, 125 Hz); an unlisted rate leaves the mouse as it is.
#[tokio::test]
async fn report_rate_is_applied_only_when_the_device_supports_it() {
    let a = agent().await;
    let info = get(&a, &format!("/mouse/{DEV}/info")).await;
    assert_eq!(info["reportRates"]["rates"], json!([1000, 500, 250, 125]));

    let sim = a.sim_handle(DEV).unwrap();
    let card = |id: &str, hz: u32| {
        json!({
            "id": id,
            "name": "Rate",
            "attribute": "MOUSE_SETTINGS",
            "mouseSettings": {
                "reportRate": {"value": hz},
                "dpiTable": {"levels": [1600], "defaultDpi": 1600, "shiftDpi": 1600, "activeDpi": 1600}
            }
        })
    };
    set(&a, "/card", card("rate-500", 500)).await;
    set(&a, "/assignment", json!({"slotId": "g502hero_mouse_settings", "cardId": "rate-500"})).await;
    assert_eq!(sim.lock().report_period_ms, 2, "500 Hz is period 2 ms");

    set(&a, "/card", card("rate-300", 300)).await;
    set(&a, "/assignment", json!({"slotId": "g502hero_mouse_settings", "cardId": "rate-300"})).await;
    assert_eq!(sim.lock().report_period_ms, 2, "300 Hz is not listed: the mouse keeps 500 Hz");
    a.shutdown().await;
}

/// F-DPI-07: DPI and report rate live in the profile's MOUSE_SETTINGS card.
/// Assigning a card changes the mouse, and assigning the first card again
/// brings its values back.
#[tokio::test]
async fn dpi_and_rate_are_persisted_as_the_profile_mouse_settings_card() {
    let a = agent().await;
    let sim = a.sim_handle(DEV).unwrap();
    let card = |id: &str, dpi: u32, hz: u32| {
        json!({
            "id": id,
            "name": "Mouse",
            "attribute": "MOUSE_SETTINGS",
            "mouseSettings": {
                "reportRate": {"value": hz},
                "dpiTable": {"levels": [dpi], "defaultDpi": dpi, "shiftDpi": dpi, "activeDpi": dpi}
            }
        })
    };
    set(&a, "/card", card("fast", 3200, 1000)).await;
    set(&a, "/card", card("slow", 800, 250)).await;
    set(&a, "/assignment", json!({"slotId": "g502hero_mouse_settings", "cardId": "fast"})).await;
    assert_eq!(get(&a, &format!("/mouse/{DEV}/dpi")).await["value"], 3200);
    assert_eq!(sim.lock().report_period_ms, 1);

    set(&a, "/assignment", json!({"slotId": "g502hero_mouse_settings", "cardId": "slow"})).await;
    assert_eq!(get(&a, &format!("/mouse/{DEV}/dpi")).await["value"], 800);
    assert_eq!(sim.lock().report_period_ms, 4);

    // The profile keeps the assignment, and the first card is still stored.
    let profile = get(&a, "/profile/active").await["id"].as_str().unwrap().to_string();
    let profiles = get(&a, "/profiles").await;
    let p = profiles["profiles"].as_array().unwrap().iter().find(|p| p["id"] == profile).unwrap();
    assert!(p.to_string().contains("slow"), "profile assigns the slow card: {p}");
    set(&a, "/assignment", json!({"slotId": "g502hero_mouse_settings", "cardId": "fast"})).await;
    assert_eq!(get(&a, &format!("/mouse/{DEV}/dpi")).await["value"], 3200);
    assert_eq!(sim.lock().report_period_ms, 1);
    a.shutdown().await;
}
