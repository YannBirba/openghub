//! Device connection type (F-PAI-08): the agent reports how the simulated
//! G502 is connected. Wireless types need a wireless device, not covered here.

use ogh_agent::{Agent, AgentConfig, AgentHandle, InputBackend};
use ogh_input::RecordingSynth;
use ogh_protocol::{ResultCode, Verb};
use serde_json::{json, Value};

async fn agent() -> AgentHandle {
    let cfg = AgentConfig {
        input: InputBackend::Recording(RecordingSynth::new()),
        ..AgentConfig::simulated()
    };
    Agent::start(cfg).await.unwrap()
}

async fn get(a: &AgentHandle, path: &str) -> Value {
    let r = a.send(Verb::Get, path, &json!({})).await;
    assert_eq!(r.code(), ResultCode::Success, "{path}: {:?}", r.result);
    r.payload.map(|p| p.to_value()).unwrap_or(Value::Null)
}

#[tokio::test]
async fn simulated_g502_reports_a_usb_connection() {
    let a = agent().await;
    let list = get(&a, "/devices/list").await;
    let dev = list["deviceInfos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["id"] == "dev00000000")
        .expect("G502 listed");
    assert_eq!(dev["connectionType"], "USB");
    assert_eq!(dev["displayConnectionType"], "USB");
    a.shutdown().await;
}

/// F-HOM-07: a name given to a device is listed, kept by signature, bounded,
/// and an empty name goes back to the model name.
#[tokio::test]
async fn devices_can_be_renamed() {
    let a = agent().await;
    let path = "/devices/dev00000000/given_name";
    let g = get(&a, path).await;
    assert_eq!(g["value"], "");
    let max = g["maxLength"].as_u64().unwrap();
    assert!(max >= 16);

    let r = a.send(Verb::Set, path, &json!({"value": "  Ma souris  "})).await;
    assert_eq!(r.code(), ResultCode::Success);
    assert_eq!(get(&a, path).await["value"], "Ma souris", "trimmed");
    let given = |list: &Value| {
        list["deviceInfos"].as_array().unwrap().iter().find(|d| d["id"] == "dev00000000").unwrap()["givenName"].clone()
    };
    assert_eq!(given(&get(&a, "/devices/list").await), "Ma souris");

    let long = "x".repeat(max as usize + 1);
    let r = a.send(Verb::Set, path, &json!({ "value": long })).await;
    assert_eq!(r.code(), ResultCode::InvalidArg);
    assert_eq!(get(&a, path).await["value"], "Ma souris", "refused names change nothing");

    let r = a.send(Verb::Set, path, &json!({"value": ""})).await;
    assert_eq!(r.code(), ResultCode::Success);
    assert_eq!(given(&get(&a, "/devices/list").await), "");

    let r = a.send(Verb::Set, "/devices/nope/given_name", &json!({"value": "x"})).await;
    assert_eq!(r.code(), ResultCode::NotFound);
    a.shutdown().await;
}
