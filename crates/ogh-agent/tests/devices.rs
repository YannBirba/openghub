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

/// F-HOM-14: a device the agent cannot use is listed `BLOCKED`, with G HUB's
/// blocker shape (`{blockers: [{type, recoverable}]}`).
#[tokio::test]
async fn blocked_devices_are_listed_with_their_blocker() {
    let cfg = AgentConfig {
        input: InputBackend::Recording(RecordingSynth::new()),
        simulate_blocked: Some("MISSING_DRIVER"),
        ..AgentConfig::simulated()
    };
    let a = Agent::start(cfg).await.unwrap();
    let list = get(&a, "/devices/list").await;
    let blocked = list["deviceInfos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["state"] == "BLOCKED")
        .expect("blocked device listed")
        .clone();
    let id = blocked["id"].as_str().unwrap();
    let b = get(&a, &format!("/devices/{id}/blockers")).await;
    assert_eq!(b["blockers"][0]["type"], "MISSING_DRIVER");
    assert_eq!(b["blockers"][0]["recoverable"], false);
    // The usable G502 has no blocker.
    let ok = get(&a, "/devices/dev00000000/blockers").await;
    assert!(ok.get("blockers").is_none_or(|v| v.as_array().is_none_or(Vec::is_empty)));
    a.shutdown().await;
}

/// F-ASG-13: the memory-bank route exists for multi-bank devices only: the
/// G502 (one bank) answers NO_SUCH_PATH, as with G HUB.
#[tokio::test]
async fn one_bank_devices_have_no_mstate() {
    let a = agent().await;
    let r = a.send(Verb::Get, "/input/dev00000000/mstate", &json!({})).await;
    assert_eq!(r.code(), ResultCode::NoSuchPath);
    let r = a.send(Verb::Set, "/input/dev00000000/mstate", &json!({"mState": 2})).await;
    assert_eq!(r.code(), ResultCode::NoSuchPath);
    assert!(a.subscribe("/input/mstate/changed").is_ok());
    a.shutdown().await;
}

/// F-BAT-02: no device Open G HUB drives has a sleep timer (G HUB drives
/// it through the Centurion feature 0x0108 of headsets): the route answers
/// NO_SUCH_PATH with G HUB's wording, whatever the payload, also for a
/// wireless mouse.
#[tokio::test]
async fn sleep_timer_needs_the_capability() {
    use ogh_hid::sim::SimDevice;
    let a = Agent::start(AgentConfig { simulate_g502: false, ..AgentConfig::simulated() }).await.unwrap();
    let wired = a.attach_simulated_device(SimDevice::g502_hero()).await.unwrap();
    let wireless = a.attach_simulated_device(SimDevice::g502_hero().with_unified_battery(64, 0)).await.unwrap();
    for info in [&wired, &wireless] {
        assert_eq!(info.capabilities.extra.get("sleepTimer"), Some(&json!(false)), "not announced");
        let path = format!("/battery/{}/sleep_timer", info.id);
        for (verb, body) in [(Verb::Get, json!({})), (Verb::Set, json!({"shutdown": 5})), (Verb::Set, json!({"shutdown": "x"}))] {
            let label = format!("{verb:?} {body}");
            let r = a.send(verb, &path, &body).await;
            assert_eq!(r.code(), ResultCode::NoSuchPath, "{label}");
            assert_eq!(r.result.unwrap().what, format!("message path '{path}' not found."));
        }
    }
    a.shutdown().await;
}

/// F-BAT-01: a wireless device's battery is served in G HUB's form and
/// announced on change; the wired G502 answers NO_SUCH_PATH like G HUB.
#[tokio::test]
async fn battery_of_wireless_devices() {
    use ogh_hid::sim::SimDevice;
    let wired = Agent::start(AgentConfig::simulated()).await.unwrap();
    let r = wired.get("/battery/dev00000000/state").await;
    assert_eq!(r.code(), ResultCode::NoSuchPath);
    wired.shutdown().await;

    let a = Agent::start(AgentConfig { simulate_g502: false, ..AgentConfig::simulated() }).await.unwrap();
    let mut changed = a.subscribe("/battery/state/changed").unwrap();
    let info = a.attach_simulated_device(SimDevice::g502_hero().with_unified_battery(64, 0)).await.unwrap();
    assert!(info.capabilities.has_battery_status);
    let b = tokio::time::timeout(std::time::Duration::from_secs(5), changed.recv()).await.unwrap().unwrap();
    let v = b.payload.unwrap().to_value();
    assert_eq!((v["deviceId"].as_str(), v["percentage"].as_u64()), (Some(info.id.as_str()), Some(64)));
    let r = a.get(&format!("/battery/{}/state", info.id)).await;
    assert_eq!(r.code(), ResultCode::Success);
    let v = r.payload.unwrap().to_value();
    assert_eq!(v["percentage"], 64);
    assert_eq!(v["@type"], "type.googleapis.com/logi.protocol.wireless.Battery");
    a.shutdown().await;
}

/// F-PAI-08: devices behind a LIGHTSPEED receiver are listed one by one
/// (wireless product id, own id), and their battery is read through it.
#[tokio::test]
async fn devices_behind_a_receiver_are_listed() {
    use ogh_hid::sim::{SimDevice, SimReceiver};
    let a = Agent::start(AgentConfig { simulate_g502: false, ..AgentConfig::simulated() }).await.unwrap();
    let rx = SimReceiver::new(vec![
        SimDevice::g502_hero().paired(1, 0x407F).with_unified_battery(42, 1),
        SimDevice::g502_hero().paired(2, 0x4079),
    ]);
    a.attach_simulated_receiver(rx.clone()).await;
    let list = a.get("/devices/list").await.payload.unwrap().to_value();
    let infos = list["deviceInfos"].as_array().unwrap();
    let pids: Vec<u64> = infos.iter().map(|d| d["pid"].as_u64().unwrap()).collect();
    assert_eq!(pids, [0x407F, 0x4079]);
    let ids: Vec<&str> = infos.iter().map(|d| d["id"].as_str().unwrap()).collect();
    assert_ne!(ids[0], ids[1]);
    assert!(infos.iter().all(|d| d["displayConnectionType"] == "LIGHTSPEED"), "shown as wireless");
    let b = a.get(&format!("/battery/{}/state", ids[0])).await.payload.unwrap().to_value();
    assert_eq!((b["percentage"].as_u64(), b["charging"].as_bool()), (Some(42), Some(true)));
    assert_eq!(a.get(&format!("/battery/{}/state", ids[1])).await.code(), ResultCode::NoSuchPath);
    a.shutdown().await;
}

/// F-HOM-11: `GET /devices/subdevices/list {id}` lists the devices paired
/// behind a receiver; a corded device answers the bare `Subdevice.List`.
#[tokio::test]
async fn receiver_lists_its_subdevices() {
    use ogh_hid::sim::{SimDevice, SimReceiver};
    let a = Agent::start(AgentConfig::simulated()).await.unwrap();
    let rx = SimReceiver::new(vec![
        SimDevice::g502_hero().paired(1, 0x407F),
        SimDevice::g502_hero().paired(2, 0x4079),
    ]);
    a.attach_simulated_receiver(rx).await;
    let receivers = get(&a, "/receivers/list").await;
    let rcv = receivers["receiverInfos"][0]["id"].as_str().unwrap().to_string();
    let r = a.send(Verb::Get, "/devices/subdevices/list", &json!({ "id": rcv })).await;
    assert_eq!(r.code(), ResultCode::Success);
    let v = r.payload.unwrap().to_value();
    assert_eq!(v["@type"], "type.googleapis.com/logi.protocol.devices.Subdevice.List");
    let subs = v["subdevicesInfo"].as_array().unwrap();
    assert_eq!(subs.len(), 2);
    assert!(subs.iter().all(|s| s["type"] == "MOUSE" && s["parentId"] == rcv.as_str()));
    let list = get(&a, "/devices/list").await;
    let corded = list["deviceInfos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["connectionType"] == "USB")
        .map(|d| d["id"].as_str().unwrap().to_string())
        .unwrap();
    assert!(subs.iter().all(|s| s["id"] != corded.as_str()));
    let v = a.send(Verb::Get, "/devices/subdevices/list", &json!({ "id": corded })).await.payload.unwrap().to_value();
    assert!(v.get("subdevicesInfo").is_none(), "{v}");
    let r = a.request(ogh_protocol::Request::new("9", Verb::Get, "/devices/subdevices/list")).await;
    assert_eq!(r.code(), ResultCode::InvalidArg);
    a.shutdown().await;
}

/// F-PAI-08: a paired device switched on later is attached when the
/// receiver announces it (HID++ 1.0 0x41, notifications turned on by the
/// agent), and detached when it disconnects.
#[tokio::test]
async fn receiver_connections_attach_and_detach() {
    use ogh_hid::sim::{SimDevice, SimReceiver};
    let a = Agent::start(AgentConfig { simulate_g502: false, ..AgentConfig::simulated() }).await.unwrap();
    let rx = SimReceiver::new(vec![SimDevice::g502_hero().paired(1, 0x407F)]);
    a.attach_simulated_receiver(rx.clone()).await;
    let connected = |a: &AgentHandle| {
        let a = a.clone();
        async move {
            let v = a.get("/devices/list").await.payload.unwrap().to_value();
            v["deviceInfos"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|d| d["state"] == "ACTIVE")
                .map(|d| d["pid"].as_u64().unwrap())
                .collect::<Vec<_>>()
        }
    };
    assert_eq!(connected(&a).await, [0x407F]);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !rx.notifications_enabled() {
        assert!(std::time::Instant::now() < deadline, "notifications never enabled");
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    rx.connect(SimDevice::g502_hero().paired(3, 0x4079).with_unified_battery(55, 0));
    let wait = |want: Vec<u64>| {
        let a = a.clone();
        async move {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            loop {
                let mut now = connected(&a).await;
                now.sort_unstable();
                if now == want {
                    return;
                }
                assert!(std::time::Instant::now() < deadline, "devices {now:x?}, want {want:x?}");
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        }
    };
    wait(vec![0x4079, 0x407F]).await;
    rx.disconnect(1);
    wait(vec![0x4079]).await;
    a.shutdown().await;
}

/// F-PAI-02: `/receivers/list` is empty without a receiver (as G HUB
/// answers), then lists the receiver with its paired devices; a device
/// connecting later re-announces it on `/receivers/state/changed`.
#[tokio::test]
async fn receivers_are_listed_with_their_devices() {
    use ogh_hid::sim::{SimDevice, SimReceiver};
    let a = Agent::start(AgentConfig { simulate_g502: false, ..AgentConfig::simulated() }).await.unwrap();
    let empty = a.get("/receivers/list").await.payload.unwrap().to_value();
    assert_eq!(empty.get("receiverInfos"), None);
    let mut changed = a.subscribe("/receivers/state/changed").unwrap();
    let rx = SimReceiver::new(vec![SimDevice::g502_hero().paired(1, 0x407F)]);
    a.attach_simulated_receiver(rx.clone()).await;
    let list = a.get("/receivers/list").await.payload.unwrap().to_value();
    let r = &list["receiverInfos"][0];
    assert_eq!((r["id"].as_str(), r["state"].as_str(), r["receiverType"].as_str()), (Some("rcv00000000"), Some("ACTIVE"), Some("LS1")));
    let dev1 = r["pairedDevices"]["1"].as_str().unwrap().to_owned();
    assert!(dev1.starts_with("dev"));
    while !rx.notifications_enabled() {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    rx.connect(SimDevice::g502_hero().paired(4, 0x4079));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let b = tokio::time::timeout_at(deadline.into(), changed.recv()).await.expect("announced").unwrap();
        let v = b.payload.unwrap().to_value();
        if v["pairedDevices"].get("4").is_some() {
            assert_eq!(v["pairedDevices"]["1"], dev1.as_str());
            break;
        }
    }
    a.shutdown().await;
}

/// A G mouse over Bluetooth is listed with the BLUETOOTH connection type
/// and its Bluetooth product id, and its battery is read.
#[tokio::test]
async fn bluetooth_devices_are_listed() {
    use ogh_hid::sim::SimDevice;
    let a = Agent::start(AgentConfig { simulate_g502: false, ..AgentConfig::simulated() }).await.unwrap();
    let info = a.attach_simulated_device(SimDevice::g502_hero().over_bluetooth(0xB01A).with_unified_battery(70, 0)).await.unwrap();
    assert_eq!((info.display_connection_type.as_str(), info.pid), ("BLUETOOTH", 0xB01A));
    let b = a.get(&format!("/battery/{}/state", info.id)).await.payload.unwrap().to_value();
    assert_eq!(b["percentage"], 70);
    a.shutdown().await;
}

/// F-PAI-04: `SET /receivers/pair` opens the pairing lock, a mouse switched
/// on in pairing mode takes a free slot and the receiver ends in
/// `SUCCESS`; a window without a device ends in `FAILURE_TIMEOUT`;
/// `REMOVE /receivers/pair` unpairs and detaches.
#[tokio::test]
async fn pairing_and_unpairing_through_a_receiver() {
    use ogh_hid::sim::{SimDevice, SimReceiver};
    use std::time::{Duration, Instant};
    let a = Agent::start(AgentConfig { simulate_g502: false, ..AgentConfig::simulated() }).await.unwrap();
    let rx = SimReceiver::new(vec![SimDevice::g502_hero().paired(1, 0x407F)]);
    a.attach_simulated_receiver(rx.clone()).await;
    let deadline = Instant::now() + Duration::from_secs(5);
    while !rx.notifications_enabled() {
        assert!(Instant::now() < deadline, "notifications never enabled");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let receiver = |a: &AgentHandle| {
        let a = a.clone();
        async move { get(&a, "/receivers/list").await["receiverInfos"][0].clone() }
    };
    let wait_state = |want: &'static str| {
        let a = a.clone();
        async move {
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                let r = receiver(&a).await;
                if r["pairingState"] == want {
                    return r;
                }
                assert!(Instant::now() < deadline, "pairing state {}, want {want}", r["pairingState"]);
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }
    };
    let id = receiver(&a).await["id"].as_str().unwrap().to_string();

    // Pairing: the lock opens, then a new mouse comes in pairing mode.
    let r = a.send(Verb::Set, "/receivers/pair", &json!({"receiverId": id, "method": 1})).await;
    assert!(r.code().is_success(), "{r:?}");
    wait_state("IN_PROGRESS").await;
    assert!(rx.pairing_open());
    rx.offer(SimDevice::g502_hero().paired(0, 0x4079));
    let done = wait_state("SUCCESS").await;
    let deadline = Instant::now() + Duration::from_secs(5);
    let new_id = loop {
        let r = receiver(&a).await;
        if let Some(id) = r["pairedDevices"]["2"].as_str() {
            break id.to_string();
        }
        assert!(Instant::now() < deadline, "new device not attached: {done}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    };

    // A search cancelled before a device comes.
    a.send(Verb::Set, "/receivers/pair", &json!({"receiverId": id, "method": 1})).await;
    wait_state("IN_PROGRESS").await;
    let r = a.send(Verb::Remove, "/receivers/pair", &json!({"receiverId": id})).await;
    assert!(r.code().is_success(), "{r:?}");
    assert!(!rx.pairing_open(), "lock closed");
    assert!(receiver(&a).await.get("pairingState").is_none());

    // A window that ends without a device.
    a.send(Verb::Set, "/receivers/pair", &json!({"receiverId": id, "method": 1})).await;
    wait_state("IN_PROGRESS").await;
    rx.pairing_times_out();
    wait_state("FAILURE_TIMEOUT").await;

    // Unpairing.
    let r = a.send(Verb::Remove, "/receivers/pair", &json!({"receiverId": id, "deviceId": new_id})).await;
    assert!(r.code().is_success(), "{r:?}");
    let r = receiver(&a).await;
    assert!(r["pairedDevices"].get("2").is_none(), "{r}");
    assert!(r.get("pairingState").is_none(), "the last attempt is forgotten: {r}");
    assert!(rx.device(2).is_none(), "the receiver forgot the slot");
    let bad = a.send(Verb::Remove, "/receivers/pair", &json!({"receiverId": id, "deviceId": new_id})).await;
    assert_eq!(bad.code(), ResultCode::InvalidArg);
    let bad = a.send(Verb::Set, "/receivers/pair", &json!({"receiverId": "rcv99999999"})).await;
    assert_eq!(bad.code(), ResultCode::InvalidArg);
    a.shutdown().await;
}

/// F-PAI-03: models a receiver takes, receivers a model pairs with, every
/// pairable model, and G HUB's names for a known wireless product id.
#[tokio::test]
async fn compatible_and_pairable_devices() {
    use ogh_hid::sim::{SimDevice, SimReceiver};
    let a = Agent::start(AgentConfig { simulate_g502: false, ..AgentConfig::simulated() }).await.unwrap();
    a.attach_simulated_receiver(SimReceiver::new(vec![SimDevice::g502_hero().paired(1, 0x407F)])).await;
    let rx = get(&a, "/receivers/list").await["receiverInfos"][0].clone();
    assert_eq!((rx["receiverType"].as_str(), rx["deviceType"].as_str()), (Some("LS1"), Some("MOUSE")));
    let id = rx["id"].as_str().unwrap().to_string();

    let r = a.send(Verb::Get, "/receivers/compatible_devices", &json!({"id": id, "receiverId": id, "method": 1})).await;
    let v = r.payload.unwrap().to_value();
    let models: Vec<&str> = v["resultDevices"].as_array().unwrap().iter().map(|d| d["modelInfo"]["modelId"].as_str().unwrap()).collect();
    assert!(models.contains(&"g502_wireless") && !models.contains(&"g915"), "{models:?}");
    assert_eq!(v["resultDevices"][0]["pairingInfo"]["pairingAction"], "ACTION_POWER_CYCLE");

    let r = a.send(Verb::Get, "/receivers/compatible_devices", &json!({"deviceModel": "g903_hero", "method": 1})).await;
    assert_eq!(r.payload.unwrap().to_value()["resultReceivers"][0]["id"], id.as_str());
    let r = a.send(Verb::Get, "/receivers/compatible_devices", &json!({"deviceModel": "g915", "method": 1})).await;
    assert!(r.payload.unwrap().to_value()["resultReceivers"].as_array().unwrap().is_empty());
    let bad = a.send(Verb::Get, "/receivers/compatible_devices", &json!({"receiverId": "rcv99999999"})).await;
    assert_eq!(bad.code(), ResultCode::InvalidArg);

    let list = get(&a, "/devices/pairable").await["list"].as_array().unwrap().len();
    assert!(list >= 16, "{list}");
    // The paired mouse (wireless pid 0x407F) gets G HUB's model and name.
    let d = get(&a, "/devices/list").await["deviceInfos"][0].clone();
    assert_eq!((d["deviceModel"].as_str(), d["displayName"].as_str()), (Some("g502_wireless"), Some("G502 LIGHTSPEED")));
    a.shutdown().await;
}

/// F-NOT-07: a mouse at 10 % gets one "battery low" notification; the
/// setting turns them off.
#[tokio::test]
async fn low_battery_is_notified_once() {
    use ogh_hid::sim::{SimDevice, SimReceiver};
    let a = Agent::start(AgentConfig { simulate_g502: false, ..AgentConfig::simulated() }).await.unwrap();
    let mut notes = a.subscribe("/notifications").unwrap();
    a.attach_simulated_receiver(SimReceiver::new(vec![SimDevice::g502_hero().paired(1, 0x407F).with_unified_battery(10, 0)])).await;
    let n = tokio::time::timeout(std::time::Duration::from_secs(5), notes.recv()).await.expect("no notification").unwrap();
    let n = n.payload.unwrap().to_value();
    assert_eq!(n["messageKey"], "OSD_BATTERY_LOW");
    assert_eq!(n["data"]["DEVICE"], "G502 LIGHTSPEED");
    // Not repeated at the next reading.
    a.send(Verb::Get, "/battery/dev00000000/state", &json!({})).await;
    a.resumed();
    assert!(tokio::time::timeout(std::time::Duration::from_millis(2500), notes.recv()).await.is_err(), "notified twice");
    a.shutdown().await;
}

/// F-NOT-08: G HUB's per-device settings (`/notifications/devices/config`)
/// are kept per model, and a device whose desktop notifications are off
/// gets no low battery notification.
#[tokio::test]
async fn muted_device_gets_no_notification() {
    use ogh_hid::sim::{SimDevice, SimReceiver};
    let a = Agent::start(AgentConfig { simulate_g502: false, ..AgentConfig::simulated() }).await.unwrap();
    let path = "/notifications/devices/config";
    // Defaults: everything on.
    let r = a.send(Verb::Get, path, &json!({ "deviceModel": "g502_wireless" })).await;
    assert_eq!(r.code(), ResultCode::Success, "{:?}", r.result);
    let s = r.payload.unwrap().to_value()["deviceNotificationSettings"].clone();
    assert_eq!(s["deviceModel"], "g502_wireless");
    assert_eq!(s["desktopNotifications"]["disabled"], false);
    assert_eq!(s["audioPromptNotifications"]["batteryDisabled"], false);
    // No model: G HUB's error.
    assert_eq!(a.send(Verb::Get, path, &json!({})).await.code(), ResultCode::InvalidArg);
    // The renderer sends the whole settings object back.
    let mut off = s.clone();
    off["desktopNotifications"]["disabled"] = json!(true);
    let r = a.send(Verb::Set, path, &off).await;
    assert_eq!(r.code(), ResultCode::Success, "{:?}", r.result);
    let r = a.send(Verb::Get, path, &json!({ "deviceModel": "g502_wireless" })).await;
    let s = r.payload.unwrap().to_value()["deviceNotificationSettings"].clone();
    assert_eq!(s["desktopNotifications"]["disabled"], true);
    assert_eq!(s["desktopNotifications"]["equalizerDisabled"], false);
    // Also listed by `/notifications/config`.
    let all = get(&a, "/notifications/config").await;
    assert_eq!(all["deviceNotificationSettings"]["g502_wireless"]["desktopNotifications"]["disabled"], true);

    let mut notes = a.subscribe("/notifications").unwrap();
    a.attach_simulated_receiver(SimReceiver::new(vec![SimDevice::g502_hero().paired(1, 0x407F).with_unified_battery(10, 0)])).await;
    let list = get(&a, "/devices/list").await;
    assert_eq!(list["deviceInfos"][0]["deviceModel"], "g502_wireless");
    assert!(tokio::time::timeout(std::time::Duration::from_secs(3), notes.recv()).await.is_err(), "muted device notified");
    a.shutdown().await;
}

/// F-LGT-18: a wireless mouse at 10 % breathes red until the alert is
/// dismissed; turned off, it does not play; after a recharge, a new low
/// battery plays it again.
#[tokio::test]
async fn low_battery_plays_the_lighting_alert() {
    use ogh_hid::features::color_led::{LedEffect, Rgb};
    use ogh_hid::sim::{SimDevice, SimHandle, SimReceiver};
    let a = Agent::start(AgentConfig { simulate_g502: false, ..AgentConfig::simulated() }).await.unwrap();
    let rx = SimReceiver::new(vec![SimDevice::g502_hero().paired(1, 0x407F).with_unified_battery(10, 0)]);
    a.attach_simulated_receiver(rx.clone()).await;
    let sim = rx.device(1).unwrap();
    let id = get(&a, "/devices/list").await["deviceInfos"][0]["id"].as_str().unwrap().to_string();
    let red = LedEffect::Breathing { color: Rgb::new(0xFF, 0, 0), period_ms: 2000, waveform: 0, intensity: 100 };
    let effects = |sim: &SimHandle| {
        sim.lock()
            .zones
            .iter()
            .map(|z| LedEffect::decode(z.effects[usize::from(z.effect_index)] as u8, &z.params))
            .collect::<Vec<_>>()
    };
    let wait = |alert: bool| {
        let sim = sim.clone();
        async move {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            loop {
                let now = effects(&sim);
                if now.iter().all(|e| *e == red) == alert {
                    return;
                }
                assert!(std::time::Instant::now() < deadline, "alert {alert}: {now:?}");
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        }
    };
    wait(true).await;
    assert_eq!(get(&a, &format!("/lighting/{id}/low_battery")).await["enabled"], true);
    assert_eq!(get(&a, &format!("/lighting/{id}/firmware/battery/warning")).await["effect"], "BREATHING");

    // Dismissed: the profile's lighting comes back, and stays at the next reading.
    let r = a.send(Verb::Set, &format!("/lighting/{id}/low_battery/dismiss"), &json!({"enabled": true})).await;
    assert_eq!(r.code(), ResultCode::Success, "{:?}", r.result);
    wait(false).await;
    a.resumed();
    tokio::time::sleep(std::time::Duration::from_millis(3000)).await; // RESUME_SETTLE, then a reading
    wait(false).await;

    // Charged, then low again: the alert is back, in the chosen effect.
    sim.with(|d| d.battery = Some((80, 1)));
    a.resumed();
    tokio::time::sleep(std::time::Duration::from_millis(3000)).await; // RESUME_SETTLE, then a reading
    sim.with(|d| d.battery = Some((10, 0)));
    a.resumed();
    wait(true).await;
    let r = a.send(Verb::Set, &format!("/lighting/{id}/firmware/battery/warning"), &json!({"effect": "FIXED"})).await;
    assert_eq!(r.code(), ResultCode::Success, "{:?}", r.result);
    let fixed = LedEffect::Fixed { color: Rgb::new(0xFF, 0, 0) };
    assert!(effects(&sim).iter().all(|e| *e == fixed), "{:?}", effects(&sim));
    let r = a.send(Verb::Set, &format!("/lighting/{id}/firmware/battery/warning"), &json!({"effect": "RAINBOW"})).await;
    assert_eq!(r.code(), ResultCode::InvalidArg, "{:?}", r.result);

    // Turned off for this device: no alert.
    let r = a.send(Verb::Set, &format!("/lighting/{id}/low_battery"), &json!({"enabled": false})).await;
    assert_eq!(r.code(), ResultCode::Success, "{:?}", r.result);
    assert!(!effects(&sim).contains(&fixed), "{:?}", effects(&sim));
    assert_eq!(get(&a, &format!("/lighting/{id}/low_battery")).await["enabled"], false);
    a.shutdown().await;
}
