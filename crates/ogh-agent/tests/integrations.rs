//! F-INT-01 / F-INT-02 / F-INT-05: the local integrations through G HUB's
//! integration API, on a simulated G502; the game state server runs on a
//! free local port and the cfg file goes to a temporary folder.

use std::time::Duration;

use ogh_agent::{Agent, AgentConfig, AgentHandle};
use ogh_hid::features::color_led::{LedEffect, Rgb};
use ogh_protocol::{ResultCode, Verb};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const OBS: &str = "ae67192054b1d99f";
const CS: &str = "d80729d7af63b9e";
const DEV: &str = "dev00000000";

async fn ok(a: &AgentHandle, verb: Verb, path: &str, payload: Value) -> Value {
    let r = a.send(verb.clone(), path, &payload).await;
    assert_eq!(r.code(), ResultCode::Success, "{verb} {path}: {:?}", r.result);
    r.payload.map(|p| p.to_value()).unwrap_or(Value::Null)
}

async fn code(a: &AgentHandle, path: &str, payload: Value) -> ResultCode {
    a.send(Verb::Set, path, &payload).await.code()
}

fn entry<'a>(list: &'a Value, guid: &str) -> &'a Value {
    list["integrations"].as_array().unwrap().iter().find(|i| i["guid"] == guid).unwrap()
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

fn zones(a: &AgentHandle) -> Vec<LedEffect> {
    let sim = a.sim_handle(DEV).unwrap();
    let sim = sim.lock();
    sim.zones.iter().map(|z| LedEffect::decode(z.effects[usize::from(z.effect_index)] as u8, &z.params)).collect()
}

async fn wait_for(what: &str, mut cond: impl FnMut() -> bool) {
    for _ in 0..100 {
        if cond() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("timeout: {what}");
}

/// POSTs `body` to the game state server; the HTTP status line.
async fn post(port: u16, body: &str) -> String {
    let mut tcp = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!("POST / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len());
    tcp.write_all(req.as_bytes()).await.unwrap();
    let mut buf = [0u8; 128];
    let n = tcp.read(&mut buf).await.unwrap();
    String::from_utf8_lossy(&buf[..n]).lines().next().unwrap_or_default().to_owned()
}

/// The list has Open G HUB's two integrations in G HUB's shape; the
/// changes are kept, answered and broadcast; bad requests are refused.
#[tokio::test]
async fn integrations_are_listed_and_configured() {
    let a = Agent::start(AgentConfig::simulated()).await.unwrap();
    let list = ok(&a, Verb::Get, "/api/v1/integrations", Value::Null).await;
    assert_eq!(list["@type"], "type.googleapis.com/logi.protocol.integrations.Integrations");
    assert_eq!(list["integrations"].as_array().unwrap().len(), 2);
    let obs = entry(&list, OBS);
    assert_eq!((obs["name"].as_str(), obs["enabled"].as_bool()), (Some("APPLET_OBS_NAME"), Some(true)));
    assert!(obs["actionSdk"]["actions"].as_array().unwrap().iter().any(|x| x["actionId"] == "obs_scene_activate"));
    let cs = entry(&list, CS);
    assert_eq!((cs["launchType"].as_str(), cs["ledSdk"]["instantiatedOnce"].as_bool()), (Some("ON_FOCUS"), Some(false)));
    assert_eq!(cs["pluginPath"], "", "no Steam lookup outside the real machine");

    let mut sub = a.subscribe("/api/v1/integrations").unwrap();
    let r = ok(&a, Verb::Set, "/api/v1/integration/launch_type", json!({"guid": OBS, "launchType": "ON_STARTUP"})).await;
    assert_eq!(r["@type"], "type.googleapis.com/logi.protocol.integrations.Integration");
    assert_eq!(r["launchType"], "ON_STARTUP");
    let b = tokio::time::timeout(Duration::from_secs(2), sub.recv()).await.expect("broadcast").expect("open");
    assert_eq!(entry(&b.payload.unwrap().to_value(), OBS)["launchType"], "ON_STARTUP");

    let r = ok(&a, Verb::Set, "/api/v1/integration/enable", json!({"guid": OBS, "enabled": false, "applicationId": "", "sdkType": "ACTION"})).await;
    assert_eq!((r["enabled"].as_bool(), r["actionSdk"]["enabled"].as_bool()), (Some(true), Some(false)));
    let option = json!({"label": "Password", "key": "password", "fullKey": "connection/password", "stringVal": {"defaultValue": "", "value": "pw"}});
    ok(&a, Verb::Set, "/api/v1/integration/config_option", json!({"guid": OBS, "fullKeyPath": "connection/password", "configOption": option, "sdkType": "ACTION"})).await;
    let list = ok(&a, Verb::Get, "/api/v1/integrations", Value::Null).await;
    let opts = &entry(&list, OBS)["actionSdk"]["configOptions"][0]["groupVal"]["subValues"];
    assert_eq!(opts[1]["stringVal"]["value"], "pw");
    let r = ok(&a, Verb::Set, "/api/v1/integration/enable", json!({"guid": CS, "enabled": false})).await;
    assert_eq!(r["enabled"], false);

    assert_eq!(code(&a, "/api/v1/integration/enable", json!({"guid": "nope", "enabled": true})).await, ResultCode::InvalidArg);
    assert_eq!(code(&a, "/api/v1/integration/enable", json!({"guid": CS, "enabled": true, "sdkType": "ACTION"})).await, ResultCode::InvalidArg);
    assert_eq!(code(&a, "/api/v1/integration/launch_type", json!({"guid": CS, "launchType": "SOMETIMES"})).await, ResultCode::InvalidArg);
    let bad = json!({"guid": CS, "fullKeyPath": "colors/menu", "configOption": {"boolVal": {"value": true}}, "sdkType": "LIGHTING"});
    assert_eq!(code(&a, "/api/v1/integration/config_option", bad).await, ResultCode::InvalidArg);
    let missing = tempfile::tempdir().unwrap();
    let install = json!({"guid": CS, "customTags": {"plugin_path": missing.path().display().to_string()}});
    assert_ne!(code(&a, "/api/v1/integration/install", install).await, ResultCode::Success, "no cfg folder there");
    assert_eq!(a.game_state_port(), None);
    a.shutdown().await;
}

/// F-INT-05: installing writes the cfg file and starts the server; the
/// game's posts light the G502 (health in the team colour, ammo), a post
/// with another token is refused, and disabling gives the lighting back.
#[tokio::test]
async fn counter_strike_lights_the_devices() {
    let a = Agent::start(AgentConfig::simulated()).await.unwrap();
    let port = free_port();
    let option = json!({"fullKey": "gsi/port", "intVal": {"value": port}});
    ok(&a, Verb::Set, "/api/v1/integration/config_option", json!({"guid": CS, "fullKeyPath": "gsi/port", "configOption": option, "sdkType": "LIGHTING"})).await;
    assert_eq!(a.game_state_port(), None, "not installed yet");

    let game = tempfile::tempdir().unwrap();
    let cfg_dir = game.path().join("game").join("csgo").join("cfg");
    std::fs::create_dir_all(&cfg_dir).unwrap();
    let r = ok(&a, Verb::Set, "/api/v1/integration/install", json!({"guid": CS, "customTags": {"plugin_path": game.path().display().to_string()}})).await;
    assert_eq!(r["pluginPath"], cfg_dir.display().to_string());
    let cfg = std::fs::read_to_string(cfg_dir.join("gamestate_integration_openghub.cfg")).unwrap();
    assert!(cfg.contains(&format!("http://127.0.0.1:{port}/")), "{cfg}");
    let token = cfg.split("\"token\" \"").nth(1).unwrap().split('"').next().unwrap().to_owned();
    assert_eq!(a.game_state_port(), Some(port));

    let state = |token: &str| {
        json!({
            "map": {"phase": "live"}, "round": {"phase": "live"},
            "player": {"team": "CT", "activity": "playing", "state": {"health": 100, "flashed": 0},
                "weapons": {"weapon_0": {"state": "active", "ammo_clip": 30, "ammo_clip_max": 30}}},
            "auth": {"token": token},
        })
        .to_string()
    };
    assert!(post(port, &state("wrong")).await.contains("403"));
    assert!(!a.game_lighting_active());
    assert!(post(port, &state(&token)).await.contains("200"));
    assert!(a.game_lighting_active());
    let blue = LedEffect::Fixed { color: Rgb::new(0, 0, 255) };
    let white = LedEffect::Fixed { color: Rgb::new(255, 255, 255) };
    wait_for("game colours", || zones(&a) == [blue, white]).await;

    // A colour option changes the frames at once.
    let red = json!({"fullKey": "colors/counterTerrorist", "colorVal": {"value": {"rgba": {"red": 1, "green": 0, "blue": 0, "alpha": 1}}}});
    ok(&a, Verb::Set, "/api/v1/integration/config_option", json!({"guid": CS, "fullKeyPath": "colors/counterTerrorist", "configOption": red, "sdkType": "LIGHTING"})).await;
    let red = LedEffect::Fixed { color: Rgb::new(255, 0, 0) };
    wait_for("new team colour", || zones(&a).first() == Some(&red)).await;

    // Lights off after inactivity: no game frame until they come back.
    ok(&a, Verb::Set, &format!("/lighting/{DEV}/power_saving"), json!({"sleep": {"seconds": 60}})).await;
    a.simulate_idle_time(Some(Duration::from_secs(120)));
    let off = || zones(&a).iter().all(|z| *z == LedEffect::Off);
    for _ in 0..60 {
        if off() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    assert!(off(), "lights not turned off: {:?}", zones(&a));
    let green = json!({"fullKey": "colors/counterTerrorist", "colorVal": {"value": {"rgba": {"red": 0, "green": 1, "blue": 0, "alpha": 1}}}});
    ok(&a, Verb::Set, "/api/v1/integration/config_option", json!({"guid": CS, "fullKeyPath": "colors/counterTerrorist", "configOption": green, "sdkType": "LIGHTING"})).await;
    assert!(post(port, &state(&token)).await.contains("200"));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(off(), "a game frame lit the zones: {:?}", zones(&a));
    a.simulate_idle_time(Some(Duration::ZERO));
    let green = LedEffect::Fixed { color: Rgb::new(0, 255, 0) };
    for _ in 0..60 {
        if zones(&a).first() == Some(&green) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    assert_eq!(zones(&a).first(), Some(&green), "game frames again");
    assert!(post(port, &state(&token)).await.contains("200"));

    ok(&a, Verb::Set, "/api/v1/integration/enable", json!({"guid": CS, "enabled": false, "sdkType": "LIGHTING"})).await;
    assert_eq!(a.game_state_port(), None);
    assert!(!a.game_lighting_active());
    wait_for("profile lighting back", || zones(&a).first() != Some(&red)).await;
    assert!(tokio::net::TcpStream::connect(("127.0.0.1", port)).await.is_err(), "server stopped");
    a.shutdown().await;
}
