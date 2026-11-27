//! Racing wheel routes on the simulated G920 only (F-WHL-01 – F-WHL-07):
//! no real wheel is ever written.

use ogh_agent::{Agent, AgentConfig, AgentHandle};
use ogh_hid::features::ids;
use ogh_hid::sim::SimDevice;
use ogh_protocol::{ResultCode, Verb};
use serde_json::{json, Value};

async fn agent() -> AgentHandle {
    Agent::start(AgentConfig { simulate_g502: false, ..AgentConfig::simulated() }).await.unwrap()
}

async fn ok(a: &AgentHandle, verb: Verb, path: &str, payload: Value) -> Value {
    let r = a.send(verb.clone(), path, &payload).await;
    assert_eq!(r.code(), ResultCode::Success, "{verb} {path}: {:?}", r.result);
    r.payload.map(|p| p.to_value()).unwrap_or(Value::Null)
}

/// `(verb, path)` of every racing route but `wheel_settings`.
fn refused(id: &str) -> Vec<(Verb, String)> {
    [
        (Verb::Set, "/wheel/{id}/calibration/center_position"),
        (Verb::Get, "/wheel/{id}/calibration/current_position"),
        (Verb::Get, "/wheel/{id}/legacy_settings_for"),
        (Verb::Get, "/trueforce/{id}/settings"),
        (Verb::Get, "/pedals/{id}/pedal_settings"),
        (Verb::Get, "/pedals/{id}/status"),
        (Verb::Set, "/axis_monitor/{id}/packed_monitor"),
        (Verb::Get, "/axis_monitor/{id}/list"),
        (Verb::Get, "/banded_axis/{id}/info"),
        (Verb::Set, "/banded_axis/{id}/save"),
        (Verb::Get, "/gaming_attachments/{id}/current"),
        (Verb::Get, "/wheel/{id}/onboard_profile"),
        (Verb::Get, "/pedals/{id}/onboard_profile"),
        (Verb::Get, "/wheel/{id}/paddles_settings"),
        (Verb::Get, "/dual_clutch/{id}/settings"),
    ]
    .into_iter()
    .map(|(v, p)| (v, p.replace("{id}", id)))
    .collect()
}

/// A mouse answers NO_SUCH_PATH everywhere (G HUB's answer without the
/// capability); the G920 has range and centering spring, the rest is
/// NOT_SUPPORTED where the wheel has the kind or feature behind it.
#[tokio::test]
async fn racing_routes_follow_the_capabilities() {
    let a = agent().await;
    let mouse = a.attach_simulated_device(SimDevice::g502_hero()).await.unwrap();
    for (verb, path) in refused(&mouse.id).into_iter().chain([(Verb::Get, format!("/wheel/{}/wheel_settings", mouse.id))]) {
        assert_eq!(a.send(verb.clone(), &path, &json!({})).await.code(), ResultCode::NoSuchPath, "{verb} {path}");
    }
    let mut dev = SimDevice::wheel();
    for f in [ids::TRUEFORCE, ids::PEDAL_STATUS, ids::BANDED_AXIS, ids::GAMING_ATTACHMENTS, ids::CONFIGURATION_PROFILES, ids::DUAL_CLUTCH] {
        dev.features.push((f, 0, 0));
    }
    let wheel = a.attach_simulated_device(dev).await.unwrap();
    assert_eq!(wheel.device_type, "STEERING_WHEEL");
    let caps = serde_json::to_value(&wheel.capabilities).unwrap();
    assert_eq!(caps["operatingRange"], json!({"minimum": 180, "maximum": 900}));
    assert_eq!(caps["disableCenterSpring"], true);
    assert!(caps.get("trueforce").is_none() && caps.get("axes").is_none(), "nothing announced that is not driven");
    for (verb, path) in refused(&wheel.id) {
        assert_eq!(a.send(verb.clone(), &path, &json!({})).await.code(), ResultCode::NotSupported, "{verb} {path}");
    }
    // Without the features: the wheel's own paths stay NOT_SUPPORTED, the others are absent.
    let bare = a.attach_simulated_device(SimDevice::wheel()).await.unwrap();
    let code = |p: &str| p.replace("{id}", &bare.id);
    assert_eq!(a.send(Verb::Get, &code("/wheel/{id}/legacy_settings_for"), &json!({})).await.code(), ResultCode::NotSupported);
    assert_eq!(a.send(Verb::Get, &code("/trueforce/{id}/settings"), &json!({})).await.code(), ResultCode::NoSuchPath);
    assert_eq!(a.send(Verb::Get, &code("/dual_clutch/{id}/settings"), &json!({})).await.code(), ResultCode::NoSuchPath);
    a.shutdown().await;
}

/// F-WHL-01: the settings in effect are read, then written to the wheel
/// (0x8123 range and autocenter spring) and kept in the active profile's
/// `WHEEL_SETTINGS` card, which applies again on the next profile change.
#[tokio::test]
async fn wheel_settings_are_stored_and_applied() {
    let a = agent().await;
    let wheel = a.attach_simulated_device(SimDevice::wheel()).await.unwrap();
    let h = a.sim_handle(&wheel.id).unwrap();
    let path = format!("/wheel/{}/wheel_settings", wheel.id);
    let now = ok(&a, Verb::Get, &path, json!({})).await;
    assert_eq!(now["wheelAperture"], json!({"value": 900, "minimum": 180, "maximum": 900}));
    assert_eq!(now["wheelSensitivity"]["value"], 50);
    let set = json!({
        "wheelAperture": {"value": 540},
        "wheelSensitivity": {"value": 60},
        "centerSpringStrength": {"value": 50},
        "useCenterSpringStrength": true
    });
    let back = ok(&a, Verb::Set, &path, set).await;
    assert_eq!(back["wheelAperture"]["maximum"], 900);
    let w = h.with(|d| d.wheel.clone()).unwrap();
    assert_eq!(w.range, 540);
    assert_eq!(w.autocenter.map(|(_, m)| m), Some(32768));
    let read = ok(&a, Verb::Get, &path, json!({})).await;
    assert_eq!(read["wheelSensitivity"]["value"], 60, "kept in the card");
    // The card is the profile's; editing it again updates the same card.
    let cards = ok(&a, Verb::Get, "/cards", json!({})).await;
    let wheel_cards = |v: &Value| v["cards"].as_array().unwrap().iter().filter(|c| c["attribute"] == "WHEEL_SETTINGS").count();
    assert_eq!(wheel_cards(&cards), 1);
    ok(&a, Verb::Set, &path, json!({"wheelAperture": {"value": 2000}, "useCenterSpringStrength": false})).await;
    assert_eq!(wheel_cards(&ok(&a, Verb::Get, "/cards", json!({})).await), 1);
    let w = h.with(|d| d.wheel.clone()).unwrap();
    assert_eq!((w.range, w.autocenter, w.used), (900, None, 0), "range clamped, spring destroyed");
    a.shutdown().await;
}

/// F-WHL-01: applying the profile again and again keeps one spring slot
/// at most, and none while the spring is off.
#[tokio::test]
async fn wheel_spring_slots_do_not_leak() {
    let a = agent().await;
    let wheel = a.attach_simulated_device(SimDevice::wheel()).await.unwrap();
    let h = a.sim_handle(&wheel.id).unwrap();
    let path = format!("/wheel/{}/wheel_settings", wheel.id);
    ok(&a, Verb::Set, &path, json!({"useCenterSpringStrength": false})).await;
    for _ in 0..10 {
        a.reapply(&wheel.id).await.unwrap();
    }
    assert_eq!(h.with(|d| d.wheel.as_ref().map(|w| w.used)), Some(0), "nothing downloaded at force 0");
    ok(&a, Verb::Set, &path, json!({"centerSpringStrength": {"value": 30}, "useCenterSpringStrength": true})).await;
    for _ in 0..10 {
        a.reapply(&wheel.id).await.unwrap();
    }
    let w = h.with(|d| d.wheel.clone()).unwrap();
    assert_eq!(w.used.count_ones(), 1, "one slot: {:#b}", w.used);
    assert!(w.autocenter.is_some_and(|(_, m)| m > 0));
    a.shutdown().await;
}

/// F-WHL-01: a wheel that refuses its settings does not stop the rest of
/// the profile.
#[tokio::test]
async fn a_refusing_wheel_does_not_fail_the_profile() {
    let a = agent().await;
    let wheel = a.attach_simulated_device(SimDevice::wheel()).await.unwrap();
    let h = a.sim_handle(&wheel.id).unwrap();
    let path = format!("/wheel/{}/wheel_settings", wheel.id);
    ok(&a, Verb::Set, &path, json!({"wheelAperture": {"value": 540}})).await;
    // The wheel now refuses every 0x8123 call.
    h.with(|d| d.wheel = None);
    let applied = a.reapply(&wheel.id).await.expect("profile applied");
    assert_eq!(applied.wheel_range, None);
    a.shutdown().await;
}
