//! Keyboard routes on the simulated keyboard only: F-ASG-20 (Fn
//! inversion), F-ASG-19 (game mode, disabled keys), and the refusals of
//! F-ASG-18 (FKC), F-ASG-21 (analog keys) and F-ASG-23 (BHOP).

use std::time::Duration;

use ogh_agent::{Agent, AgentConfig, AgentHandle, StoreLocation};
use ogh_hid::features::ids;
use ogh_hid::sim::{SimDevice, SimHandle};
use ogh_protocol::{ResultCode, Verb};
use serde_json::{json, Value};

async fn agent(store: StoreLocation) -> AgentHandle {
    Agent::start(AgentConfig { simulate_g502: false, store, ..AgentConfig::simulated() }).await.unwrap()
}

async fn attach(a: &AgentHandle, dev: SimDevice) -> (String, SimHandle) {
    let info = a.attach_simulated_device(dev).await.unwrap();
    let h = a.sim_handle(&info.id).unwrap();
    (info.id, h)
}

async fn ok(a: &AgentHandle, verb: Verb, path: &str, payload: Value) -> Value {
    let r = a.send(verb.clone(), path, &payload).await;
    assert_eq!(r.code(), ResultCode::Success, "{verb} {path}: {:?}", r.result);
    r.payload.map(|p| p.to_value()).unwrap_or(Value::Null)
}

async fn code(a: &AgentHandle, verb: Verb, path: &str, payload: Value) -> ResultCode {
    a.send(verb, path, &payload).await.code()
}

/// The capability follows the feature; GET reads the keyboard, SET writes
/// it, answers the state read back and broadcasts it on `/changed`.
#[tokio::test]
async fn fn_inversion_is_read_and_written() {
    let a = agent(StoreLocation::Memory).await;
    for feature in [ids::FN_INVERSION, ids::NEW_FN_INVERSION, ids::MULTI_HOST_FN_INVERSION] {
        let info = a.attach_simulated_device(SimDevice::keyboard().with_fn_inversion(feature)).await.unwrap();
        assert_eq!(info.device_type, "KEYBOARD");
        assert_eq!(info.capabilities.extra.get("fnInversion"), Some(&json!(true)), "{feature:04X}");
        let (id, h) = (info.id.clone(), a.sim_handle(&info.id).unwrap());
        let path = format!("/input/{id}/fn_inversion");
        let v = ok(&a, Verb::Get, &path, json!({})).await;
        assert_eq!(v["@type"], "type.googleapis.com/logi.protocol.keyboard.FnInverted");
        assert_eq!(v.get("inversionState"), None, "false omitted");

        let mut sub = a.subscribe("/input/%(id)s/fn_inversion/changed").unwrap();
        let v = ok(&a, Verb::Set, &path, json!({"inversionState": true})).await;
        assert_eq!(v["inversionState"], true);
        assert!(h.with(|d| d.fn_inverted), "{feature:04X}: written to the keyboard");
        let b = tokio::time::timeout(Duration::from_secs(5), sub.recv()).await.unwrap().unwrap();
        assert_eq!(b.path, format!("{path}/changed"));
        assert_eq!(b.payload.unwrap().to_value()["inversionState"], true);

        h.with(|d| d.fn_inverted = false);
        assert_eq!(ok(&a, Verb::Get, &path, json!({})).await.get("inversionState"), None, "read from the keyboard");
        assert_eq!(code(&a, Verb::Set, &path, json!({"inversionState": 1})).await, ResultCode::InvalidArg);
    }
    a.shutdown().await;
}

/// Game mode disables the game-mode key set (Windows by default) and
/// enables every key when off; the set is kept across a restart and a
/// change applies at once while game mode is on.
#[tokio::test]
async fn game_mode_disables_the_chosen_keys() {
    let dir = tempfile::tempdir().unwrap();
    let store = || StoreLocation::File(dir.path().join("settings.db"));
    let a = agent(store()).await;
    let (id, h) = attach(&a, SimDevice::keyboard().with_disable_keys(0x1F)).await;
    let keys = format!("/disable_key/{id}/disabled");
    let mode = format!("/keyboard/{id}/game_mode");
    let v = ok(&a, Verb::Get, &keys, json!({})).await;
    assert_eq!(v["@type"], "type.googleapis.com/logi.protocol.keyboard.DisableKeys");
    assert_eq!(v["hidUsages"], json!([0xE3]), "Windows key by default");
    assert_eq!(v["maxDisabledKeys"], 5);
    assert_eq!(v["staticUsages"], json!([0x39, 0x53, 0x47, 0x49, 0xE3]));
    let v = ok(&a, Verb::Get, &mode, json!({})).await;
    assert_eq!(v["@type"], "type.googleapis.com/logi.protocol.keyboard.GameMode");
    assert_eq!(v.get("enabled"), None);

    let mut sub = a.subscribe("/keyboard/%(id)s/game_mode").unwrap();
    assert_eq!(ok(&a, Verb::Set, &mode, json!({"enabled": true})).await["enabled"], true);
    assert_eq!(h.with(|d| d.disabled_keys), 0x10);
    let b = tokio::time::timeout(Duration::from_secs(5), sub.recv()).await.unwrap().unwrap();
    assert_eq!(b.payload.unwrap().to_value()["enabled"], true);

    let v = ok(&a, Verb::Set, &format!("/disable_key/{id}/disable"), json!({"hidUsages": [0x39]})).await;
    assert_eq!(v["hidUsages"], json!([0x39, 0xE3]));
    assert_eq!(h.with(|d| d.disabled_keys), 0x11, "applied while game mode is on");
    ok(&a, Verb::Set, &format!("/disable_key/{id}/enable"), json!({"hidUsages": [0xE3]})).await;
    assert_eq!(h.with(|d| d.disabled_keys), 0x01);
    assert_eq!(
        code(&a, Verb::Set, &format!("/disable_key/{id}/disable"), json!({"hidUsages": [0x04]})).await,
        ResultCode::InvalidArg,
        "a key the keyboard cannot disable"
    );
    assert_eq!(ok(&a, Verb::Set, &mode, json!({})).await.get("enabled"), None);
    assert_eq!(h.with(|d| d.disabled_keys), 0, "every key enabled");
    a.shutdown().await;

    let a = agent(store()).await;
    let (id, h) = attach(&a, SimDevice::keyboard().with_disable_keys(0x1F)).await;
    assert_eq!(ok(&a, Verb::Get, &format!("/disable_key/{id}/info"), json!({})).await["hidUsages"], json!([0x39]));
    let v = ok(&a, Verb::Set, &format!("/disable_key/{id}/enable_all"), json!({})).await;
    assert_eq!(v.get("hidUsages"), None);
    assert_eq!(ok(&a, Verb::Set, &format!("/keyboard/{id}/game_mode"), json!({"enabled": true})).await.get("enabled"), None, "nothing to disable");
    assert_eq!(h.with(|d| d.disabled_keys), 0);
    a.shutdown().await;
}

/// G HUB answers NO_SUCH_PATH on the G502 and the G213 (corpus); the
/// features whose functions are not public answer NOT_SUPPORTED, without a
/// single HID++ call to them.
#[tokio::test]
async fn keyboard_routes_are_refused_without_a_known_protocol() {
    let a = agent(StoreLocation::Memory).await;
    let (mouse, _) = attach(&a, SimDevice::g502_hero()).await;
    let routes = [
        (Verb::Get, "/input/{id}/fn_inversion"),
        (Verb::Set, "/input/{id}/fn_inversion"),
        (Verb::Get, "/keyboard/{id}/game_mode"),
        (Verb::Get, "/disable_key/{id}/disabled"),
        (Verb::Set, "/disable_key/{id}/enable_all"),
        (Verb::Get, "/input/{id}/fkc/enabled"),
        (Verb::Get, "/input/{id}/fkc/maximum_trigger_count"),
        (Verb::Get, "/input/{id}/fkc/toggle_keys"),
        (Verb::Set, "/analog/{id}/rapid_trigger_state"),
        (Verb::Set, "/analog/{id}/key_travel_events_state"),
        (Verb::Get, "/mouse/{id}/bunny_hopping"),
    ];
    for (verb, tpl) in &routes {
        let path = tpl.replace("{id}", &mouse);
        assert_eq!(code(&a, verb.clone(), &path, json!({})).await, ResultCode::NoSuchPath, "{verb} {path}");
    }
    for tpl in ["/input/%(id)s/fkc/enabled", "/input/%(id)s/fn_inversion/changed", "/analog/%(id)s/key_travel_events"] {
        assert!(a.subscribe(tpl).is_ok(), "{tpl}");
    }

    let kb = SimDevice::keyboard()
        .announcing(ids::KEYBOARD_DISABLE_BY_USAGE)
        .announcing(ids::KEYBOARD_DISABLE_CONTROLS)
        .announcing(ids::ANALOG_KEYS);
    let (kb, h) = attach(&a, kb).await;
    let before = h.with(|d| d.request_count);
    for (verb, tpl, want) in [
        (Verb::Get, "/keyboard/{id}/game_mode", ResultCode::NotSupported),
        (Verb::Get, "/disable_key/{id}/disabled", ResultCode::NotSupported),
        (Verb::Set, "/analog/{id}/rapid_trigger_state", ResultCode::NotSupported),
        (Verb::Get, "/input/{id}/fkc/enabled", ResultCode::NoSuchPath),
        (Verb::Get, "/input/{id}/fn_inversion", ResultCode::NoSuchPath),
    ] {
        let path = tpl.replace("{id}", &kb);
        assert_eq!(code(&a, verb.clone(), &path, json!({"value": true})).await, want, "{verb} {path}");
    }
    assert_eq!(h.with(|d| d.request_count), before, "nothing sent to the keyboard");

    let (bhop, _) = attach(&a, SimDevice::g502_hero().announcing(ids::BUNNY_HOPPING)).await;
    let path = format!("/mouse/{bhop}/bunny_hopping");
    assert_eq!(code(&a, Verb::Get, &path, json!({})).await, ResultCode::NotSupported);
    a.shutdown().await;
}
