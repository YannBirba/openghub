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
