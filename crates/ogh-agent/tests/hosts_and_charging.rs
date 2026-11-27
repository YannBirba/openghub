//! F-PAI-05 (hosts of a multi-host device), F-BAT-05 (POWERPLAY pad),
//! the refusals of F-BAT-04, F-BAT-06, F-PAI-06 and F-PAI-09, on simulated
//! devices and receivers only.

use std::time::Duration;

use ogh_agent::{Agent, AgentConfig, AgentHandle};
use ogh_hid::sim::{SimDevice, SimReceiver};
use ogh_protocol::{ResultCode, Verb};
use serde_json::{json, Value};

async fn agent(simulate_g502: bool) -> AgentHandle {
    Agent::start(AgentConfig { simulate_g502, ..AgentConfig::simulated() }).await.unwrap()
}

async fn ok(a: &AgentHandle, verb: Verb, path: &str, payload: Value) -> Value {
    let r = a.send(verb.clone(), path, &payload).await;
    assert_eq!(r.code(), ResultCode::Success, "{verb} {path}: {:?}", r.result);
    r.payload.map(|p| p.to_value()).unwrap_or(Value::Null)
}

async fn code(a: &AgentHandle, verb: Verb, path: &str, payload: Value) -> ResultCode {
    a.send(verb, path, &payload).await.code()
}

/// A mouse on its LIGHTSPEED host (slot 0) with a paired BLE host (slot
/// 1): G HUB's `current`, `ble` and `bluetooth`, then `REMOVE_HOST` of the
/// BLE host (the host in use and empty slots are refused).
#[tokio::test]
async fn hosts_are_listed_and_forgotten() {
    let a = agent(false).await;
    let mouse = SimDevice::g502_hero().with_hosts(0, &[(true, 1, ""), (true, 4, "Office laptop"), (false, 0, "")]);
    let info = a.attach_simulated_device(mouse).await.unwrap();
    let (id, h) = (info.id.clone(), a.sim_handle(&info.id).unwrap());
    assert_eq!(info.extra.get("hasWirelessInterface"), Some(&json!(true)));
    assert_eq!(info.capabilities.extra.get("hostInfos"), Some(&json!(true)));
    assert_eq!(info.capabilities.extra.get("hostRemovalSupport"), Some(&json!(true)));

    let current = ok(&a, Verb::Get, &format!("/hosts_info/{id}/current"), json!({})).await;
    assert_eq!(current["@type"], "type.googleapis.com/logi.protocol.devices.HostInfo");
    assert_eq!(current.get("hostIndex"), None, "slot 0 omitted (proto3)");
    assert_eq!((current["status"].as_str(), current["busType"].as_str()), (Some("PAIRED"), Some("EQUAD")));
    let ble_path = format!("/hosts_info/{id}/ble");
    let ble = ok(&a, Verb::Get, &ble_path, json!({})).await;
    assert_eq!((ble["hostIndex"].as_u64(), ble["status"].as_str()), (Some(1), Some("PAIRED")));
    let bt = ok(&a, Verb::Get, &format!("/hosts_info/{id}/bluetooth"), json!({})).await;
    assert_eq!(bt["@type"], "type.googleapis.com/logi.protocol.wireless.BluetoothHost");
    assert_eq!(bt["hosts"], json!([{"name": "Office laptop"}]));
    assert_eq!(code(&a, Verb::Subscribe, &ble_path, json!({})).await, ResultCode::Success);

    // The renderer sends the `ble` HostInfo back.
    let remove = format!("/hosts_info/{id}/remove");
    assert_eq!(code(&a, Verb::Set, &remove, json!({"hostIndex": 0, "status": "PAIRED"})).await, ResultCode::InvalidArg);
    assert_eq!(code(&a, Verb::Set, &remove, json!({"hostIndex": 2})).await, ResultCode::InvalidArg);
    assert!(h.with(|d| d.hosts[1].0), "nothing forgotten");
    let mut sub = a.subscribe("/hosts_info/%(id)s/ble").unwrap();
    let mut payload = ble.clone();
    payload.as_object_mut().unwrap().remove("@type");
    ok(&a, Verb::Set, &remove, payload).await;
    assert!(!h.with(|d| d.hosts[1].0), "forgotten on the device");
    let b = tokio::time::timeout(Duration::from_secs(5), sub.recv()).await.unwrap().unwrap();
    assert_eq!(b.path, ble_path);
    assert_eq!(b.payload.unwrap().to_value().get("status"), None, "now an empty slot");
    assert_eq!(ok(&a, Verb::Get, &format!("/hosts_info/{id}/bluetooth"), json!({})).await.get("hosts"), None);
    a.shutdown().await;
}

/// A device without 0x1814 / 0x1815 answers NO_SUCH_PATH, like G HUB for
/// the G502 (corpus); so do the battery, charging and Centurion routes of
/// devices without the capability.
#[tokio::test]
async fn routes_without_the_capability_are_absent() {
    let a = agent(true).await;
    let id = ok(&a, Verb::Get, "/devices/list", json!({})).await["deviceInfos"][0]["id"].as_str().unwrap().to_string();
    for (verb, path) in [
        (Verb::Get, format!("/hosts_info/{id}/current")),
        (Verb::Get, format!("/hosts_info/{id}/ble")),
        (Verb::Get, format!("/hosts_info/{id}/bluetooth")),
        (Verb::Set, format!("/hosts_info/{id}/remove")),
        (Verb::Get, format!("/multibattery/{id}/LEFT_EARBUD/state")),
        (Verb::Get, format!("/battery/{id}/eco_mode")),
        (Verb::Set, format!("/battery/{id}/eco_mode")),
        (Verb::Get, format!("/audio/{id}/power_mode_control")),
        (Verb::Get, format!("/charge_pad/{id}/paired_device")),
        (Verb::Get, format!("/charge_pad/{id}/charge_control")),
        (Verb::Set, format!("/charge_pad/{id}/pairing_disconnect")),
        (Verb::Get, format!("/centurion/{id}/start_pairing")),
        (Verb::Get, format!("/centurion/{id}/stop_pairing")),
    ] {
        assert_eq!(code(&a, verb.clone(), &path, json!({})).await, ResultCode::NoSuchPath, "{verb} {path}");
    }
    // G HUB acknowledges the renderer's subscription (corpus).
    let start = format!("/centurion/{id}/start_pairing");
    assert_eq!(code(&a, Verb::Subscribe, &start, json!({})).await, ResultCode::Success);
    a.shutdown().await;
}

/// F-BAT-05: a POWERPLAY pad (receiver C53A) gives the mouse paired with
/// it, "disconnect" unpairs it; charging control is refused (0x1010 not
/// public). F-PAI-09: receiver firmware updates are refused.
#[tokio::test]
async fn powerplay_pad_pairing_and_refusals() {
    let a = agent(false).await;
    let rx = SimReceiver::new(vec![SimDevice::g502_hero().paired(1, 0x407F)]).with_pid(0xC53A);
    a.attach_simulated_receiver(rx.clone()).await;
    let pad = ok(&a, Verb::Get, "/receivers/list", json!({})).await["receiverInfos"][0].clone();
    assert_eq!(pad["displayName"], "POWERPLAY");
    let (pad_id, mouse) = (pad["id"].as_str().unwrap().to_string(), pad["pairedDevices"]["1"].as_str().unwrap().to_string());

    let pair_path = format!("/charge_pad/{pad_id}/paired_device");
    let pair = ok(&a, Verb::Get, &pair_path, json!({})).await;
    assert_eq!(pair["@type"], "type.googleapis.com/logi.protocol.devices.DevicePair");
    assert_eq!((pair["receiverId"].as_str(), pair["pairedId"].as_str()), (Some(pad_id.as_str()), Some(mouse.as_str())));
    assert_eq!(code(&a, Verb::Subscribe, &pair_path, json!({})).await, ResultCode::Success);
    let control = format!("/charge_pad/{pad_id}/charge_control");
    assert_eq!(code(&a, Verb::Get, &control, json!({})).await, ResultCode::NotSupported);
    assert_eq!(code(&a, Verb::Set, &control, json!({"value": true})).await, ResultCode::NotSupported);
    let dfu = a.send(Verb::Set, "/dfu/start", &json!({"entityIds": [pad_id]})).await;
    assert_eq!(dfu.code(), ResultCode::NotSupported, "{:?}", dfu.result);

    let mut sub = a.subscribe("/charge_pad/%(id)s/paired_device").unwrap();
    let disconnect = format!("/charge_pad/{pad_id}/pairing_disconnect");
    ok(&a, Verb::Set, &disconnect, json!({})).await;
    assert!(rx.device(1).is_none(), "the pad forgot the mouse");
    let b = tokio::time::timeout(Duration::from_secs(5), sub.recv()).await.unwrap().unwrap();
    assert_eq!(b.payload.unwrap().to_value().get("pairedId"), None);
    assert_eq!(ok(&a, Verb::Get, &pair_path, json!({})).await.get("pairedId"), None);
    assert_eq!(code(&a, Verb::Set, &disconnect, json!({})).await, ResultCode::InvalidArg, "nothing paired");
    a.shutdown().await;
}
