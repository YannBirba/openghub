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
