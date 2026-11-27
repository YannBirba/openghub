//! F-DPI-13: angle snapping (`/mouse/<id>/angle_snapping`, G HUB's
//! `mouse.AngleSnapping {value}`) on simulated devices only.

use ogh_agent::{Agent, AgentConfig, AgentHandle, StoreLocation};
use ogh_hid::sim::SimDevice;
use ogh_protocol::{ResultCode, Verb};
use serde_json::{json, Value};

async fn start(store: StoreLocation) -> (AgentHandle, String) {
    let a = Agent::start(AgentConfig { simulate_g502: false, store, ..AgentConfig::simulated() })
        .await
        .unwrap();
    let info = a.attach_simulated_device(SimDevice::g502_hero().with_angle_snapping()).await.unwrap();
    assert!(info.capabilities.angle_snapping, "0x2230 announces the capability");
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

/// `angleSnapping.enabled` of the active onboard profile.
async fn onboard_angle_snapping(a: &AgentHandle, id: &str) -> bool {
    let dir = get(a, &format!("/onboard_profiles/{id}/profiles")).await;
    let active = dir["activeProfile"].as_str().unwrap().to_owned();
    let entry = dir["directoryEntries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["onboardSlotId"] == active)
        .cloned()
        .unwrap_or_else(|| panic!("no entry {active}: {dir}"));
    entry["angleSnapping"]["enabled"].as_bool().unwrap_or(false)
}

/// GET / SET in host mode: off by default (`value` omitted, proto3), the
/// choice is answered and kept across a restart.
#[tokio::test]
async fn angle_snapping_is_set_read_and_kept() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("settings.db");
    let (a, id) = start(StoreLocation::File(db.clone())).await;
    let path = format!("/mouse/{id}/angle_snapping");
    let v = get(&a, &path).await;
    assert_eq!(v["@type"], "type.googleapis.com/logi.protocol.mouse.AngleSnapping");
    assert_eq!(v.get("value"), None);
    assert_eq!(set(&a, &path, json!({"value": true})).await["value"], true);
    assert_eq!(get(&a, &path).await["value"], true);
    a.shutdown().await;

    let (a, id) = start(StoreLocation::File(db.clone())).await;
    let path = format!("/mouse/{id}/angle_snapping");
    assert_eq!(get(&a, &path).await["value"], true, "kept across a restart");
    assert_eq!(set(&a, &path, json!({"value": false})).await.get("value"), None);
    assert_eq!(set(&a, &path, json!({})).await.get("value"), None, "no value = false");
    a.shutdown().await;
    let (a, id) = start(StoreLocation::File(db)).await;
    assert_eq!(get(&a, &format!("/mouse/{id}/angle_snapping")).await.get("value"), None);
    a.shutdown().await;
}

/// In onboard mode the switch is byte 17 of the active onboard profile.
#[tokio::test]
async fn angle_snapping_goes_to_the_onboard_profile() {
    let (a, id) = start(StoreLocation::Memory).await;
    set(&a, &format!("/onboard_profiles/{id}/onboard_mode"), json!({"onboardMode": true})).await;
    let path = format!("/mouse/{id}/angle_snapping");
    assert!(!onboard_angle_snapping(&a, &id).await);
    assert_eq!(get(&a, &path).await.get("value"), None);
    assert_eq!(set(&a, &path, json!({"value": true})).await["value"], true);
    assert!(onboard_angle_snapping(&a, &id).await, "written to the active slot");
    assert_eq!(get(&a, &path).await["value"], true, "read from the active slot");
    assert_eq!(set(&a, &path, json!({"value": false})).await.get("value"), None);
    assert!(!onboard_angle_snapping(&a, &id).await);
    a.shutdown().await;
}

/// A device without the capability (the plain G502 HERO) answers
/// NO_SUCH_PATH, as G HUB (corpus); an unknown device and a SET without
/// payload are refused.
#[tokio::test]
async fn angle_snapping_is_refused_without_the_capability() {
    let a = Agent::start(AgentConfig::simulated()).await.unwrap();
    let r = a.get("/mouse/dev00000000/angle_snapping").await;
    assert_eq!(r.code(), ResultCode::NoSuchPath);
    let r = a.send(Verb::Set, "/mouse/dev00000000/angle_snapping", &json!({"value": true})).await;
    assert_eq!(r.code(), ResultCode::NoSuchPath);
    let r = a.get("/mouse/dev99999999/angle_snapping").await;
    assert_ne!(r.code(), ResultCode::Success);
    a.shutdown().await;

    let (a, id) = start(StoreLocation::Memory).await;
    let r = a.send(Verb::Set, &format!("/mouse/{id}/angle_snapping"), &Value::Null).await;
    assert_ne!(r.code(), ResultCode::Success);
    a.shutdown().await;
}
