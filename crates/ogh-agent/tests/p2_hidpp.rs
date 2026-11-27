//! P2 HID++ routes on simulated devices only: F-DPI-17 (hybrid engine,
//! mode status), F-DPI-15 (sensor calibration), F-DPI-14 (surface tuning),
//! F-PAI-07 (LIGHTSPEED connection of audio devices) and F-ONB-07
//! (defragmentation of the onboard memory).

use ogh_agent::{Agent, AgentConfig, AgentHandle};
use ogh_hid::features::ids;
use ogh_hid::features::onboard::{DirectoryEntry, ProfileDirectory};
use ogh_hid::sim::{SimDevice, SimReceiver};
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

/// Without 0x2400 / 0x8090 the routes answer NO_SUCH_PATH, like G HUB for
/// the G502 (corpus `get__mouse__*__hybrid_engine`, `*__mode_status`).
#[tokio::test]
async fn hybrid_engine_and_mode_status_are_refused_without_the_features() {
    let a = agent().await;
    let id = attach(&a, &[]).await;
    for route in ["hybrid_engine", "mode_status"] {
        let path = format!("/mouse/{id}/{route}");
        assert_eq!(code(&a, Verb::Get, &path, json!({})).await, ResultCode::NoSuchPath, "{path}");
        assert_eq!(code(&a, Verb::Set, &path, json!({})).await, ResultCode::NoSuchPath, "{path}");
    }
    assert_ne!(code(&a, Verb::Get, "/mouse/dev99999999/hybrid_engine", json!({})).await, ResultCode::Success);
    a.shutdown().await;
}

/// `{enabled}` (`false` omitted), kept per device.
#[tokio::test]
async fn hybrid_engine_is_kept_in_the_g_hub_format() {
    let a = agent().await;
    let id = attach(&a, &[ids::HYBRID_TRACKING]).await;
    let path = format!("/mouse/{id}/hybrid_engine");
    let v = ok(&a, Verb::Get, &path, json!({})).await;
    assert_eq!(v["@type"], "type.googleapis.com/logi.protocol.util.Enable");
    assert_eq!(v.get("enabled"), None);
    assert_eq!(ok(&a, Verb::Set, &path, json!({"enabled": true})).await["enabled"], true);
    assert_eq!(ok(&a, Verb::Get, &path, json!({})).await["enabled"], true);
    assert_eq!(ok(&a, Verb::Set, &path, json!({"enabled": false})).await.get("enabled"), None);
    assert_eq!(code(&a, Verb::Set, &path, json!({"enabled": "yes"})).await, ResultCode::InvalidArg);
    a.shutdown().await;
}

/// `{value, hybridMode, surfaceMode}` with enum names, defaults omitted.
#[tokio::test]
async fn mode_status_is_kept_in_the_g_hub_format() {
    let a = agent().await;
    let id = attach(&a, &[ids::MODE_STATUS]).await;
    let path = format!("/mouse/{id}/mode_status");
    let v = ok(&a, Verb::Get, &path, json!({})).await;
    assert_eq!(v["@type"], "type.googleapis.com/logi.protocol.mouse.ModeStatus");
    assert_eq!((v.get("value"), v.get("hybridMode"), v.get("surfaceMode")), (None, None, None));
    // The renderer sends the three members.
    let v = ok(
        &a,
        Verb::Set,
        &path,
        json!({"value": 1, "hybridMode": "POWER_SAVE", "surfaceMode": "LOD_MODE"}),
    )
    .await;
    assert_eq!((v["value"].clone(), v["hybridMode"].clone(), v["surfaceMode"].clone()), (json!(1), json!("POWER_SAVE"), json!("LOD_MODE")));
    // A member left out keeps its value; defaults are omitted.
    let v = ok(&a, Verb::Set, &path, json!({"hybridMode": "LOW_LATENCY"})).await;
    assert_eq!(v.get("hybridMode"), None);
    assert_eq!(v["surfaceMode"], "LOD_MODE");
    assert_eq!(ok(&a, Verb::Get, &path, json!({})).await, v);
    assert_eq!(code(&a, Verb::Set, &path, json!({"surfaceMode": "FAST"})).await, ResultCode::InvalidArg);
    assert!(a.subscribe("/mouse/%(id)s/mode_status").is_ok());
    a.shutdown().await;
}

/// No public spec for the calibration functions of 0x2202 nor for 0x2240:
/// NO_SUCH_PATH without the feature (as G HUB for the G502), NOT_SUPPORTED
/// with it; never a success.
#[tokio::test]
async fn sensor_calibration_and_surface_tuning_are_refused() {
    let a = agent().await;
    let plain = attach(&a, &[]).await;
    let able = attach(&a, &[ids::EXTENDED_ADJUSTABLE_DPI, ids::SURFACE_TUNING]).await;
    let routes = [
        (Verb::Set, "/mouse/{id}/dpi_tune/start", json!({"direction": "X", "samplesToCollect": 10})),
        (Verb::Set, "/mouse/{id}/dpi_tune/stop", json!({})),
        (Verb::Get, "/mouse/{id}/dpi_tune/factory", json!({})),
        (Verb::Set, "/mouse/{id}/dpi_tune/restore", json!({})),
        (Verb::Get, "/surface_tuning/{id}/surfaces", json!({})),
        (Verb::Set, "/surface_tuning/{id}/start", json!({"name": "Desk"})),
        (Verb::Set, "/surface_tuning/{id}/abort", json!({})),
        (Verb::Set, "/surface_tuning/{id}/save", json!({"uid": "u"})),
        (Verb::Set, "/surface_tuning/{id}/active", json!({"uid": "u"})),
        (Verb::Remove, "/surface_tuning/{id}/surface", json!({"uid": "u"})),
    ];
    for (verb, tpl, payload) in routes {
        let p = tpl.replace("{id}", &plain);
        assert_eq!(code(&a, verb.clone(), &p, payload.clone()).await, ResultCode::NoSuchPath, "{verb} {p}");
        let p = tpl.replace("{id}", &able);
        assert_eq!(code(&a, verb.clone(), &p, payload).await, ResultCode::NotSupported, "{verb} {p}");
    }
    for tpl in [
        "/mouse/%(id)s/dpi_tune/progress",
        "/mouse/%(id)s/dpi_tune/finished",
        "/surface_tuning/%(id)s/event",
    ] {
        assert!(a.subscribe(tpl).is_ok(), "{tpl}");
    }
    a.shutdown().await;
}

/// Audio devices only (none supported): NO_SUCH_PATH, like G HUB for the
/// G502 and the G213 (corpus); SUBSCRIBE is accepted, as G HUB's renderer
/// sends it.
#[tokio::test]
async fn lightspeed_connection_is_refused_for_every_device() {
    let a = agent().await;
    let id = attach(&a, &[]).await;
    let path = format!("/audio/{id}/lightspeed_connection");
    assert_eq!(code(&a, Verb::Get, &path, json!({})).await, ResultCode::NoSuchPath);
    assert_ne!(code(&a, Verb::Get, "/audio/dev99999999/lightspeed_connection", json!({})).await, ResultCode::Success);
    assert!(a.subscribe("/audio/%(id)s/lightspeed_connection").is_ok());
    a.shutdown().await;
}

/// F-ONB-07 on the simulator: a fragmented directory is compacted, every
/// profile keeps its bytes and order, progress is broadcast, then `{}`.
#[tokio::test]
async fn defragmentation_keeps_the_profiles_on_the_simulator() {
    let a = agent().await;
    let id = attach(&a, &[]).await;
    let h = a.sim_handle(&id).expect("simulated");
    let e = |sector, enabled| DirectoryEntry { sector, enabled };
    let before = h.with(|d| {
        let size = usize::from(d.onboard.sector_size);
        let dir = ProfileDirectory { entries: vec![e(4, true), e(2, false), e(5, true)] };
        d.memory.insert(0, dir.to_sector(size).unwrap());
        d.write_log.clear();
        [4u16, 2, 5].map(|s| d.memory[&s].clone())
    });
    let mut sub = a.subscribe("/onboard_profiles/%(id)s/defragment").unwrap();
    let path = format!("/onboard_profiles/{id}/defragment");
    let dir = ok(&a, Verb::Set, &path, json!({})).await;
    assert_eq!(dir["@type"], "type.googleapis.com/logi.protocol.onboard_profiles.ProfileDirectory");
    assert_eq!(dir["directoryEntries"].as_array().unwrap().len(), 3, "{dir}");

    let (after, log) = h.with(|d| {
        let dir = ProfileDirectory::parse(&d.memory[&0]).unwrap();
        (dir, d.write_log.clone())
    });
    assert_eq!(after.entries, vec![e(1, true), e(2, false), e(3, true)]);
    assert_eq!(log, vec![1, 3, 0], "only the moved profiles, then the directory");
    h.with(|d| {
        for (n, old) in before.iter().enumerate() {
            assert_eq!(&d.memory[&(n as u16 + 1)], old, "slot {} kept its bytes", n + 1);
        }
    });

    let mut seen = Vec::new();
    loop {
        let b = tokio::time::timeout(std::time::Duration::from_secs(5), sub.recv()).await.unwrap().unwrap();
        let v = b.payload.unwrap().to_value();
        if v.get("active").is_none() {
            break;
        }
        assert_eq!(v["active"], true);
        seen.push(v["progress"].as_u64().unwrap());
    }
    assert_eq!(seen.first(), Some(&0));
    assert_eq!(seen.last(), Some(&100));

    // Already contiguous: success, nothing written.
    h.with(|d| d.write_log.clear());
    ok(&a, Verb::Set, &path, json!({})).await;
    assert!(h.with(|d| d.write_log.is_empty()));
    a.shutdown().await;
}

/// Never on a device that is not the simulator itself (here a G502 behind a
/// simulated receiver, reached like a real one): NOT_SUPPORTED and not a
/// single write. Without 0x8100: NO_SUCH_PATH.
#[tokio::test]
async fn defragmentation_is_refused_outside_the_simulator() {
    let a = agent().await;
    let rx = SimReceiver::new(vec![SimDevice::g502_hero().paired(1, 0x407F)]);
    a.attach_simulated_receiver(rx.clone()).await;
    let v = ok(&a, Verb::Get, "/devices/list", json!({})).await;
    let paired = v["deviceInfos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["pid"] == 0x407F)
        .map(|d| d["id"].as_str().unwrap().to_owned())
        .expect("paired mouse listed");
    assert!(a.sim_handle(&paired).is_none());
    let path = format!("/onboard_profiles/{paired}/defragment");
    assert_eq!(code(&a, Verb::Set, &path, json!({})).await, ResultCode::NotSupported);
    assert!(rx.device(1).unwrap().with(|d| d.write_log.is_empty()));

    let mut bare = SimDevice::g502_hero();
    bare.features.retain(|f| f.0 != ids::ONBOARD_PROFILES);
    let id = a.attach_simulated_device(bare).await.unwrap().id;
    let path = format!("/onboard_profiles/{id}/defragment");
    assert_eq!(code(&a, Verb::Set, &path, json!({})).await, ResultCode::NoSuchPath);
    a.shutdown().await;
}
