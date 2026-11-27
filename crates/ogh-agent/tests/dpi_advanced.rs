//! F-DPI-12 (advanced DPI: X / Y / LOD through 0x2202) and F-DPI-16 (named
//! DPI corrections) on simulated devices only.

use ogh_agent::{Agent, AgentConfig, AgentHandle, StoreLocation};
use ogh_hid::sim::SimDevice;
use ogh_protocol::{ResultCode, Verb};
use serde_json::{json, Value};

/// An agent with one simulated G502 HERO that also announces 0x2202.
async fn start() -> (AgentHandle, String) {
    let a = Agent::start(AgentConfig { simulate_g502: false, store: StoreLocation::Memory, ..AgentConfig::simulated() })
        .await
        .unwrap();
    let info = a.attach_simulated_device(SimDevice::g502_hero().with_extended_dpi()).await.unwrap();
    (a, info.id)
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

fn advanced_card(id: &str, advanced: bool) -> Value {
    json!({
        "id": id,
        "name": "Advanced",
        "attribute": "MOUSE_SETTINGS",
        "mouseSettings": {
            "reportRate": {"value": 1000},
            "dpiTable": {"levels": [1600], "defaultDpi": 1600, "shiftDpi": 1600, "activeDpi": 1600},
            "advancedDpiTable": {
                "advancedEnabled": advanced, "defaultIndex": 2, "shiftIndex": 1,
                "entries": {
                    "1": {"dpi": 400, "dpiX": 400, "dpiY": 400, "lod": 1},
                    "2": {"dpi": 2400, "dpiX": 3200, "dpiY": 1600, "asymmetric": true, "lod": 3},
                    "3": {"dpi": 6400, "dpiX": 6400, "dpiY": 6400, "lod": 2, "disabled": true}
                }
            }
        }
    })
}

/// `mouse/info` exposes the per-axis ranges and the X/Y and LOD
/// capabilities only when 0x2202 is announced.
#[tokio::test]
async fn mouse_info_announces_the_advanced_capabilities() {
    let (a, id) = start().await;
    let info = get(&a, &format!("/mouse/{id}/info")).await;
    let dpi = &info["dpiInfo"];
    assert_eq!(dpi["supportsAsymmetric"], json!({"value": true}));
    assert_eq!(dpi["supportsLod"], json!({"value": true}));
    assert_eq!(dpi["ranges"]["rangesX"]["1"], json!({"min": 100, "max": 25600, "steps": 50, "maxLevels": 0}));
    assert_eq!(dpi["ranges"]["rangesY"]["1"]["max"], 25600);
    a.shutdown().await;

    let a = Agent::start(AgentConfig::simulated()).await.unwrap();
    let info = get(&a, "/mouse/dev00000000/info").await;
    for k in ["ranges", "supportsAsymmetric", "supportsLod", "supportsTuning"] {
        assert!(info["dpiInfo"].get(k).is_none(), "plain G502 HERO: no {k}");
    }
    a.shutdown().await;
}

/// The default level of an advanced card goes to the sensor as separate X
/// and Y with its LOD (card 3 = high = wire 2); the card is kept as sent.
#[tokio::test]
async fn advanced_card_sets_x_y_and_lod() {
    let (a, id) = start().await;
    let sim = a.sim_handle(&id).unwrap();
    set(&a, "/card", advanced_card("adv", true)).await;
    set(&a, "/assignment", json!({"slotId": "g502hero_mouse_settings", "cardId": "adv"})).await;
    assert_eq!(sim.with(|d| (d.dpi, d.dpi_ext.as_ref().map(|e| (e.dpi_y, e.lod)))), (3200, Some((1600, 2))));
    assert_eq!(get(&a, &format!("/mouse/{id}/dpi")).await["value"], 3200, "0x2201 reads X");

    let cards = get(&a, "/cards").await;
    let stored = cards["cards"].as_array().unwrap().iter().find(|c| c["id"] == "adv").unwrap().clone();
    let table = &stored["mouseSettings"]["advancedDpiTable"];
    assert_eq!(table["entries"]["2"]["dpiY"], 1600);
    assert_eq!(table["entries"]["2"]["lod"], 3);

    // Advanced mode off: the single `dpi` of the level, on both axes, LOD
    // left as the sensor has it.
    set(&a, "/card", advanced_card("adv", false)).await;
    assert_eq!(sim.with(|d| (d.dpi, d.dpi_ext.as_ref().map(|e| (e.dpi_y, e.lod)))), (2400, Some((2400, 2))));
    a.shutdown().await;
}

/// Without 0x2202 (the real G502 HERO) an advanced card still applies, as
/// a plain table of its X values.
#[tokio::test]
async fn advanced_card_falls_back_to_a_single_dpi() {
    let a = Agent::start(AgentConfig::simulated()).await.unwrap();
    let sim = a.sim_handle("dev00000000").unwrap();
    set(&a, "/card", advanced_card("adv", true)).await;
    set(&a, "/assignment", json!({"slotId": "g502hero_mouse_settings", "cardId": "adv"})).await;
    assert_eq!(sim.with(|d| (d.dpi, d.dpi_ext.is_some())), (3200, false));
    a.shutdown().await;
}

/// F-DPI-16: corrections are listed, added, renamed (names unique) and
/// removed (`REMOVE` or the renderer's `SET {delete: true}`).
#[tokio::test]
async fn dpi_corrections_are_kept_with_unique_names() {
    let (a, id) = start().await;
    let list = format!("/mouse/{id}/dpi_corrections");
    let one = format!("/mouse/{id}/dpi_correction");
    let v = get(&a, &list).await;
    assert_eq!(v["@type"], "type.googleapis.com/logi.protocol.mouse.Dpi.Corrections");
    assert_eq!(v["corrections"], json!({}));

    let pad = json!({"id": "c1", "name": "Pad", "sourceMouseName": "G502", "sourceDpi": 800, "tuning": {"dpiCorrection": 12}, "delete": false});
    let v = set(&a, &one, pad).await;
    assert_eq!(v["corrections"]["c1"]["tuning"]["dpiCorrection"], 12);
    assert!(v["corrections"]["c1"].get("delete").is_none());

    let dup = a.send(Verb::Set, &one, &json!({"id": "c2", "name": " pad ", "tuning": {"dpiCorrection": 3}})).await;
    assert_eq!(dup.code(), ResultCode::InvalidArg, "name already used");
    set(&a, &one, json!({"id": "c2", "name": "Desk", "tuning": {"dpiCorrection": -4}})).await;
    set(&a, &one, json!({"id": "c1", "name": "Pad 2", "tuning": {"dpiCorrection": 12}})).await;
    let v = get(&a, &list).await;
    assert_eq!(v["corrections"].as_object().unwrap().len(), 2);
    assert_eq!(v["corrections"]["c1"]["name"], "Pad 2");

    set(&a, &one, json!({"id": "c1", "delete": true})).await;
    let r = a.send(Verb::Remove, &one, &json!({"id": "c2"})).await;
    assert_eq!(r.code(), ResultCode::Success, "{:?}", r.result);
    assert_eq!(get(&a, &list).await["corrections"], json!({}));
    let r = a.send(Verb::Remove, &one, &json!({"id": "c2"})).await;
    assert_eq!(r.code(), ResultCode::InvalidArg, "unknown id");
    a.shutdown().await;
}

/// As G HUB on the G502 HERO: no corrections without the capability.
#[tokio::test]
async fn dpi_corrections_are_refused_without_the_capability() {
    let a = Agent::start(AgentConfig::simulated()).await.unwrap();
    let r = a.get("/mouse/dev00000000/dpi_corrections").await;
    assert_eq!(r.code(), ResultCode::NoSuchPath);
    let r = a.send(Verb::Set, "/mouse/dev00000000/dpi_correction", &json!({"id": "c", "name": "n"})).await;
    assert_eq!(r.code(), ResultCode::NoSuchPath);
    a.shutdown().await;
}
