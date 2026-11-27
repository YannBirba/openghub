//! F-DPI-11: wireless report rate (`/wireless/<id>/report_rate`, G HUB's
//! `wireless.Wireless.ReportRate {reportRate, rateList}`) on simulated
//! devices with 0x8061 only.

use ogh_agent::{Agent, AgentConfig, AgentHandle, StoreLocation};
use ogh_hid::sim::{SimDevice, SimReceiver};
use ogh_protocol::{ResultCode, Verb};
use serde_json::{json, Value};

/// 0x8061 masks: wired up to 8 kHz, wireless up to 2 kHz.
const WIRED: u8 = 0x7F;
const WIRELESS: u8 = 0x1F;

async fn bare(store: StoreLocation) -> AgentHandle {
    Agent::start(AgentConfig { simulate_g502: false, store, ..AgentConfig::simulated() })
        .await
        .unwrap()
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

/// Ids of the attached devices, in order.
async fn ids(a: &AgentHandle) -> Vec<String> {
    let list = get(a, "/devices/list").await;
    list["deviceInfos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["id"].as_str().unwrap().to_owned())
        .collect()
}

/// A corded device: capability announced, rates listed, the choice kept
/// across a restart without touching the device's wireless rate.
#[tokio::test]
async fn corded_device_keeps_the_choice() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("settings.db");
    let a = bare(StoreLocation::File(db.clone())).await;
    let info = a
        .attach_simulated_device(SimDevice::g502_hero().with_extended_report_rate(WIRED, WIRELESS))
        .await
        .unwrap();
    assert!(info.capabilities.wireless_report_rate, "0x8061 with wireless rates");
    let list = get(&a, "/devices/list").await;
    let caps = &list["deviceInfos"][0]["capabilities"];
    assert_eq!(caps["wirelessReportRate"], true);
    assert_eq!(caps["wirelessSupport"]["supports2khz"], true);
    let mouse = get(&a, &format!("/mouse/{}/info", info.id)).await;
    assert_eq!(mouse["reportRates"]["wirelessRates"], json!([2000, 1000, 500, 250, 125]));

    let path = format!("/wireless/{}/report_rate", info.id);
    let v = get(&a, &path).await;
    assert_eq!(v["@type"], "type.googleapis.com/logi.protocol.wireless.Wireless.ReportRate");
    assert_eq!(v["reportRate"], 1000);
    assert_eq!(v["rateList"], json!([2000, 1000, 500, 250, 125]));
    assert_eq!(v.get("receiverLimited"), None, "no receiver in the way");
    assert_eq!(set(&a, &path, json!({"reportRate": 500})).await["reportRate"], 500);
    assert_eq!(get(&a, &path).await["reportRate"], 500);
    // Not a wireless rate of the device; no rate at all.
    let r = a.send(Verb::Set, &path, &json!({"reportRate": 4000})).await;
    assert_eq!(r.code(), ResultCode::InvalidArg);
    let r = a.send(Verb::Set, &path, &json!({})).await;
    assert_ne!(r.code(), ResultCode::Success);
    a.shutdown().await;

    let a = bare(StoreLocation::File(db)).await;
    let info = a
        .attach_simulated_device(SimDevice::g502_hero().with_extended_report_rate(WIRED, WIRELESS))
        .await
        .unwrap();
    assert_eq!(get(&a, &format!("/wireless/{}/report_rate", info.id)).await["reportRate"], 500, "kept");
    a.shutdown().await;
}

/// Through a receiver the rate goes to the device; a receiver that stops
/// at 1 kHz is reported and refuses 2 kHz.
#[tokio::test]
async fn wireless_device_gets_the_rate() {
    let a = bare(StoreLocation::Memory).await;
    let rx = SimReceiver::new(vec![
        SimDevice::g502_hero().paired(1, 0x407F).with_extended_report_rate(WIRED, WIRELESS),
        SimDevice::g502_hero()
            .paired(2, 0x4079)
            .with_extended_report_rate(WIRED, WIRELESS)
            .with_receiver_rate_limit(0x0F),
    ]);
    a.attach_simulated_receiver(rx.clone()).await;
    let ids = ids(&a).await;
    assert_eq!(ids.len(), 2);

    let fast = format!("/wireless/{}/report_rate", ids[0]);
    assert_eq!(get(&a, &fast).await.get("receiverLimited"), None);
    assert_eq!(set(&a, &fast, json!({"reportRate": 2000})).await["reportRate"], 2000);
    assert_eq!(rx.device(1).unwrap().lock().ext_rate_codes[1], 4, "2 kHz written");
    assert_eq!(get(&a, &fast).await["reportRate"], 2000, "read back from the device");

    let slow = format!("/wireless/{}/report_rate", ids[1]);
    let v = get(&a, &slow).await;
    assert_eq!(v["receiverLimited"], true);
    assert_eq!(v["rateList"], json!([2000, 1000, 500, 250, 125]));
    let r = a.send(Verb::Set, &slow, &json!({"reportRate": 2000})).await;
    assert_eq!(r.code(), ResultCode::InvalidArg, "the receiver cannot carry 2 kHz");
    assert_eq!(rx.device(2).unwrap().lock().ext_rate_codes[1], 3, "left at 1 kHz");
    set(&a, &slow, json!({"reportRate": 250})).await;
    assert_eq!(rx.device(2).unwrap().lock().ext_rate_codes[1], 1);
    a.shutdown().await;
}

/// A profile's `reportRate.wirelessRate` is applied to a device reached
/// through a receiver.
#[tokio::test]
async fn profile_wireless_rate_is_applied() {
    let a = bare(StoreLocation::Memory).await;
    let rx = SimReceiver::new(vec![SimDevice::g502_hero().paired(1, 0x407F).with_extended_report_rate(WIRED, WIRELESS)]);
    a.attach_simulated_receiver(rx.clone()).await;
    let card = |id: &str, hz: u32| {
        json!({
            "id": id,
            "name": "Rate",
            "attribute": "MOUSE_SETTINGS",
            "mouseSettings": {
                "reportRate": {"value": 1000, "wirelessRate": hz},
                "dpiTable": {"levels": [1600], "defaultDpi": 1600, "shiftDpi": 1600, "activeDpi": 1600}
            }
        })
    };
    set(&a, "/card", card("w500", 500)).await;
    set(&a, "/assignment", json!({"slotId": "p407f_mouse_settings", "cardId": "w500"})).await;
    assert_eq!(rx.device(1).unwrap().lock().ext_rate_codes[1], 2, "500 Hz");
    set(&a, "/card", card("w2k", 2000)).await;
    set(&a, "/assignment", json!({"slotId": "p407f_mouse_settings", "cardId": "w2k"})).await;
    assert_eq!(rx.device(1).unwrap().lock().ext_rate_codes[1], 4, "2 kHz");
    a.shutdown().await;
}

/// The plain G502 HERO (no 0x8061) and a device with 0x8061 but no
/// wireless rates answer NO_SUCH_PATH, as G HUB for the G502 (corpus); an
/// unknown device is refused.
#[tokio::test]
async fn refused_without_the_capability() {
    let a = Agent::start(AgentConfig::simulated()).await.unwrap();
    let r = a.get("/wireless/dev00000000/report_rate").await;
    assert_eq!(r.code(), ResultCode::NoSuchPath);
    let r = a.send(Verb::Set, "/wireless/dev00000000/report_rate", &json!({"reportRate": 1000})).await;
    assert_eq!(r.code(), ResultCode::NoSuchPath);
    let r = a.get("/wireless/dev99999999/report_rate").await;
    assert_ne!(r.code(), ResultCode::Success);
    let list = get(&a, "/devices/list").await;
    assert_eq!(list["deviceInfos"][0]["capabilities"]["wirelessReportRate"], false);
    a.shutdown().await;

    let a = bare(StoreLocation::Memory).await;
    let info = a
        .attach_simulated_device(SimDevice::g502_hero().with_extended_report_rate(WIRED, 0))
        .await
        .unwrap();
    assert!(!info.capabilities.wireless_report_rate, "corded-only 0x8061");
    let r = a.get(&format!("/wireless/{}/report_rate", info.id)).await;
    assert_eq!(r.code(), ResultCode::NoSuchPath);
    a.shutdown().await;
}
