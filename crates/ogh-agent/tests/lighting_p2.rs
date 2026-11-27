//! P2 lighting routes on simulated devices only: F-LGT-20 (games' LED
//! SDK switch), F-LGT-21 (Windows Dynamic Lighting state), F-LGT-23 (RPM
//! LEDs of wheels) and F-LGT-24 (Litra lights).

use ogh_agent::{Agent, AgentConfig, AgentHandle};
use ogh_hid::features::ids;
use ogh_hid::sim::SimDevice;
use ogh_protocol::{ResultCode, Verb};
use serde_json::{json, Value};

async fn agent() -> AgentHandle {
    Agent::start(AgentConfig { simulate_g502: false, ..AgentConfig::simulated() }).await.unwrap()
}

/// A simulated G502 HERO that also announces `features`.
async fn attach(a: &AgentHandle, features: &[u16]) -> String {
    let mut dev = SimDevice::g502_hero();
    for f in features {
        dev.features.push((*f, 0, 0));
    }
    a.attach_simulated_device(dev).await.unwrap().id
}

async fn ok(a: &AgentHandle, verb: Verb, path: &str, payload: Value) -> Value {
    let r = a.send(verb.clone(), path, &payload).await;
    assert_eq!(r.code(), ResultCode::Success, "{verb} {path}: {:?}", r.result);
    r.payload.map(|p| p.to_value()).unwrap_or(Value::Null)
}

async fn code(a: &AgentHandle, verb: Verb, path: &str, payload: Value) -> ResultCode {
    a.send(verb, path, &payload).await.code()
}

const LITRA: [&str; 3] = ["color_range", "color_settings", "power_settings"];
const RPM: [&str; 9] = [
    "/rpm_indicator/{id}/capabilities",
    "/rpm_indicator/{id}/leds",
    "/rpm_indicator/{id}/mode",
    "/rpm_indicator/{id}/mode_list",
    "/rpm_indicator/{id}/rpm",
    "/rpm_led_pattern/{id}/info",
    "/rpm_led_pattern/{id}/name",
    "/rpm_led_pattern/{id}/pattern",
    "/wheel/{id}/rpm_pattern_settings",
];

/// F-LGT-23 / F-LGT-24: without the HID++ feature every route answers
/// NO_SUCH_PATH, like G HUB for the G502 (corpus
/// `get__illumination_light__*__color_range`); with it the functions are
/// not known: NOT_SUPPORTED, nothing written.
#[tokio::test]
async fn litra_and_rpm_routes_need_the_capability() {
    let a = agent().await;
    let plain = attach(&a, &[]).await;
    let lit = attach(&a, &[ids::ILLUMINATION_LIGHT, ids::RPM_INDICATOR]).await;
    let paths = |id: &str| -> Vec<(Verb, String)> {
        let litra = LITRA.iter().map(|r| (Verb::Get, format!("/illumination_light/{id}/{r}")));
        let rpm = RPM.iter().map(|r| {
            let verb = if r.ends_with("/rpm") || r.ends_with("/leds") || r.ends_with("/name") { Verb::Set } else { Verb::Get };
            (verb, r.replace("{id}", id))
        });
        litra.chain(rpm).collect()
    };
    for (verb, path) in paths(&plain) {
        assert_eq!(code(&a, verb.clone(), &path, json!({})).await, ResultCode::NoSuchPath, "{verb} {path}");
    }
    for (verb, path) in paths(&lit) {
        assert_eq!(code(&a, verb.clone(), &path, json!({})).await, ResultCode::NotSupported, "{verb} {path}");
    }
    assert_ne!(code(&a, Verb::Get, "/illumination_light/dev99999999/color_range", json!({})).await, ResultCode::Success);
    a.shutdown().await;
}

/// F-LGT-21: G HUB's `Lamparray.Device {status, deviceId}`; a GET without
/// payload is G HUB's `INVALID_ARG` (corpus). No Windows Dynamic Lighting
/// here: `INACTIVE`.
#[tokio::test]
async fn lamparray_state_answers_g_hub_message() {
    let a = agent().await;
    let id = attach(&a, &[]).await;
    assert_eq!(code(&a, Verb::Get, "/lighting/lamparray/state", Value::Null).await, ResultCode::InvalidArg);
    let v = ok(&a, Verb::Get, "/lighting/lamparray/state", json!({"deviceId": id})).await;
    assert_eq!(v["@type"], "type.googleapis.com/logi.protocol.software_lighting.Lamparray.Device");
    assert_eq!((v["deviceId"].as_str(), v["status"].as_str()), (Some(id.as_str()), Some("INACTIVE")));
    a.shutdown().await;
}

/// F-LGT-20: `{allowLedSdk}`, on by default as G HUB (corpus), kept and
/// broadcast; anything but a boolean is refused.
#[tokio::test]
async fn led_sdk_switch_is_kept() {
    let a = agent().await;
    let path = "/integration_manager/settings/led_sdk_enabled";
    let v = ok(&a, Verb::Get, path, Value::Null).await;
    assert_eq!(v["@type"], "type.googleapis.com/logi.protocol.integrations.IntegrationManagerSettings");
    assert_eq!(v["allowLedSdk"], true);
    let mut sub = a.subscribe(path).unwrap();
    assert_eq!(ok(&a, Verb::Set, path, json!({"allowLedSdk": false})).await["allowLedSdk"], false);
    let b = tokio::time::timeout(std::time::Duration::from_secs(2), sub.recv()).await.expect("broadcast").expect("open");
    assert_eq!(b.payload.map(|p| p.to_value()).unwrap_or_default()["allowLedSdk"], false);
    assert_eq!(ok(&a, Verb::Get, path, Value::Null).await["allowLedSdk"], false);
    assert_eq!(code(&a, Verb::Set, path, json!({"allowLedSdk": "no"})).await, ResultCode::InvalidArg);
    a.shutdown().await;
}
