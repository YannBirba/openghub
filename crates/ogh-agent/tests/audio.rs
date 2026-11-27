//! F-AUD-01 – F-AUD-13, F-MIC-01 – F-MIC-07: G HUB's headset and
//! microphone routes, on simulated devices only (the G502 and a G535
//! headset driven by HeadsetControl's published sidetone command).

use ogh_agent::{Agent, AgentConfig, AgentHandle, StoreLocation};
use ogh_hid::sim::SimDevice;
use ogh_protocol::{ResultCode, Verb};
use serde_json::{json, Value};

async fn agent(store: StoreLocation) -> AgentHandle {
    Agent::start(AgentConfig { simulate_g502: false, store, ..AgentConfig::simulated() })
        .await
        .unwrap()
}

async fn ok(a: &AgentHandle, verb: Verb, path: &str, payload: Value) -> Value {
    let r = a.send(verb.clone(), path, &payload).await;
    assert_eq!(r.code(), ResultCode::Success, "{verb} {path}: {:?}", r.result);
    r.payload.map(|p| p.to_value()).unwrap_or(Value::Null)
}

/// Every device route answers NO_SUCH_PATH on the G502, whatever the verb
/// (G HUB 2025.3 on the G502: corpus), and refuses subscriptions.
#[tokio::test]
async fn a_mouse_has_no_audio_route() {
    let a = agent(StoreLocation::Memory).await;
    let id = a.attach_simulated_device(SimDevice::g502_hero()).await.unwrap().id;
    for (tpl, verbs) in ogh_agent::routes() {
        if !(tpl.starts_with("/audio/%(id)s/") || tpl.starts_with("/microphone/%(id)s/"))
            || tpl.ends_with("/volume")
            || tpl.ends_with("/lightspeed_connection")
            || tpl.ends_with("/power_mode_control")
        {
            continue;
        }
        let path = tpl.replace("%(id)s", &id);
        for verb in verbs {
            let r = a.send(verb.clone(), &path, &json!({})).await;
            assert_eq!(r.code(), ResultCode::NoSuchPath, "{verb} {path}: {:?}", r.result);
        }
    }
    for path in [format!("/audio/{id}/sidetone"), format!("/microphone/{id}/test/event/state_changed")] {
        let r = a.send(Verb::Subscribe, &path, &json!({})).await;
        assert_eq!(r.code(), ResultCode::NoSuchPath, "SUBSCRIBE {path}");
    }
    for path in ["/microphone/mode/changed", "/microphone/polar_pattern/changed"] {
        assert_eq!(a.send(Verb::Subscribe, path, &json!({})).await.code(), ResultCode::Success, "{path}");
    }
    let r = a.send(Verb::Get, "/audio/sample/card_validation", &json!({})).await;
    assert_eq!(r.code(), ResultCode::NoSuchPath, "G HUB: NO_SUCH_PATH");
    a.shutdown().await;
}

/// F-AUD-04: the G535's sidetone is written to the headset, read back
/// from the agent, broadcast-ready and restored when the headset comes
/// back after a restart.
#[tokio::test]
async fn headset_sidetone_is_set_kept_and_restored() {
    let dir = tempfile::tempdir().unwrap();
    let store = StoreLocation::File(dir.path().join("settings.db"));
    let a = agent(store.clone()).await;
    let info = a.attach_simulated_device(SimDevice::g535()).await.unwrap();
    assert_eq!(info.device_type, "HEADSET");
    assert_eq!(info.device_model, "g535");
    assert_eq!(info.display_name, "G535");
    assert_eq!(info.capabilities.extra["audio"], json!({"hasSidetoneInSettings": true}));
    let id = info.id;
    let path = format!("/audio/{id}/sidetone");
    let v = ok(&a, Verb::Get, &path, json!({"channel": "SIDETONE"})).await;
    assert_eq!(v["@type"], "type.googleapis.com/logi.protocol.audio.Volume");
    assert_eq!((v["muted"].clone(), v["gain"].as_f64()), (json!(true), Some(0.0)), "off until set: {v}");
    assert_eq!(a.send(Verb::Subscribe, &path, &json!({})).await.code(), ResultCode::Success);

    // G HUB's renderer: `{muted: 0 === t, gain: t / 100, channel: SIDETONE}`.
    let v = ok(&a, Verb::Set, &path, json!({"muted": false, "gain": 0.4, "channel": "SIDETONE"})).await;
    assert_eq!(v["muted"], false);
    assert!((v["gain"].as_f64().unwrap() - 0.4).abs() < 1e-6);
    assert_eq!(a.sim_handle(&id).unwrap().lock().headset_sidetone, Some(40));
    let v = ok(&a, Verb::Get, &path, json!({})).await;
    assert!((v["gain"].as_f64().unwrap() - 0.4).abs() < 1e-6, "{v}");

    let r = a.send(Verb::Set, &path, &json!({"gain": 1.5})).await;
    assert_eq!(r.code(), ResultCode::InvalidArg);
    let r = a.send(Verb::Set, &path, &json!({"gain": 0.2, "channel": "OUTPUT"})).await;
    assert_eq!(r.code(), ResultCode::InvalidArg);
    assert_eq!(a.sim_handle(&id).unwrap().lock().headset_sidetone, Some(40), "nothing written");

    // Functions the headset does not announce: as on the G502; audio
    // events of an audio device without known protocol: NOT_SUPPORTED.
    for tpl in ["/audio/{id}/headset_tones", "/audio/{id}/hardware_noise_reduction", "/microphone/{id}/mode"] {
        let r = a.send(Verb::Get, &tpl.replace("{id}", &id), &json!({})).await;
        assert_eq!(r.code(), ResultCode::NoSuchPath, "{tpl}");
    }
    let r = a.send(Verb::Subscribe, &format!("/audio/{id}/mute_notification"), &json!({})).await;
    assert_eq!(r.code(), ResultCode::NotSupported);
    a.shutdown().await;

    // A new session: the headset forgot its sidetone, the agent writes it.
    let a = agent(store).await;
    let id = a.attach_simulated_device(SimDevice::g535()).await.unwrap().id;
    assert_eq!(a.sim_handle(&id).unwrap().lock().headset_sidetone, Some(40), "restored on attach");
    let path = format!("/audio/{id}/sidetone");
    ok(&a, Verb::Set, &path, json!({"muted": true, "gain": 0.0, "channel": "SIDETONE"})).await;
    assert_eq!(a.sim_handle(&id).unwrap().lock().headset_sidetone, Some(0));
    a.shutdown().await;
}
