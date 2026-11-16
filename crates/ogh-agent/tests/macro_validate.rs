//! F-MAC-13: the agent checks keystroke pairing of a macro (per lane) and
//! answers with the issues, on the simulated G502 agent.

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

fn key(code: &str, down: bool) -> Value {
    json!({"keyboard": {"hidUsage": code, "isDown": down, "displayName": code}, "type": "INVALID", "name": ""})
}

fn macro_with(simple: Vec<Value>) -> Value {
    json!({"type": "SEQUENCE", "id": "m", "name": "m", "actionName": "m", "onboardable": true,
           "sequence": {"simpleSequence": {"interruptible": false, "components": simple},
                        "useSimpleActions": true}})
}

async fn validate(a: &AgentHandle, m: Value) -> Value {
    let r = a.send(Verb::Get, "/macros/validate", &json!({"macro": m})).await;
    assert_eq!(r.code(), ResultCode::Success, "{:?}", r.result);
    r.payload.unwrap().to_value()
}

#[tokio::test]
async fn a_complete_keystroke_pair_is_valid() {
    let a = agent().await;
    let v = validate(
        &a,
        macro_with(vec![key("224", true), key("6", true), key("6", false), key("224", false)]),
    )
    .await;
    assert_eq!(v["valid"], true, "{v}");
    assert_eq!(v["issues"], json!([]));
    a.shutdown().await;
}

#[tokio::test]
async fn release_before_press_and_press_without_release_are_reported() {
    let a = agent().await;
    let v = validate(&a, macro_with(vec![key("6", false), key("4", true)])).await;
    assert_eq!(v["valid"], false);
    assert_eq!(
        v["issues"],
        json!([
            {"code": "KEY_UP_BEFORE_DOWN", "lane": "SIMPLE", "step": 0},
            {"code": "KEY_DOWN_NO_UP", "lane": "SIMPLE", "step": 1},
        ])
    );
    a.shutdown().await;
}

#[tokio::test]
async fn a_request_without_a_macro_is_refused() {
    let a = agent().await;
    let r = a.send(Verb::Get, "/macros/validate", &json!({})).await;
    assert_eq!(r.code(), ResultCode::InvalidArg, "{:?}", r.result);
    a.shutdown().await;
}
