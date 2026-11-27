//! Profile management (F-PRO-09): copy with its assignments, rename, and
//! deleting the copy, without touching the original profile.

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

fn ok(r: &ogh_protocol::Response) {
    assert_eq!(r.code(), ResultCode::Success, "{:?}", r.result);
}

fn profile(list: &Value, id: &str) -> Value {
    list["profiles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == id)
        .cloned()
        .unwrap_or_else(|| panic!("no profile {id}: {list}"))
}

#[tokio::test]
async fn profile_copy_keeps_assignments_and_can_be_renamed_and_deleted() {
    let a = agent().await;
    set(
        &a,
        "/card",
        json!({"id": "mouse-card", "name": "Mouse", "attribute": "MOUSE_SETTINGS",
               "mouseSettings": {"reportRate": {"value": 500},
                                 "dpiTable": {"levels": [1600], "defaultDpi": 1600,
                                              "shiftDpi": 1600, "activeDpi": 1600}}}),
    )
    .await;
    set(&a, "/assignment", json!({"slotId": "g502hero_mouse_settings", "cardId": "mouse-card"})).await;
    let original_id = get(&a, "/profile/active").await["id"].as_str().unwrap().to_string();
    let before = get(&a, "/profiles").await;
    let source = profile(&before, &original_id);
    let app = source["applicationId"].as_str().unwrap().to_string();
    let original_name = source["name"].as_str().unwrap().to_string();
    let assignments = source["assignments"].clone();
    assert!(assignments.to_string().contains("mouse-card"), "source assigns the card");

    // Copy: a new profile, named "<PROFILE> copy", with the same assignments.
    let copy = set(
        &a,
        "/profile",
        json!({"name": format!("{original_name} copy"), "applicationId": app,
               "assignments": assignments}),
    )
    .await;
    let copy_id = copy["id"].as_str().unwrap().to_string();
    assert_ne!(copy_id, original_id);
    assert_eq!(copy["activeForApplication"], false, "a copy is not activated");
    let after = get(&a, "/profiles").await;
    assert_eq!(after["profiles"].as_array().unwrap().len(), before["profiles"].as_array().unwrap().len() + 1);
    assert!(profile(&after, &copy_id)["assignments"].to_string().contains("mouse-card"));
    assert_eq!(profile(&after, &original_id)["name"], original_name.as_str(), "original untouched");

    // Rename the copy only.
    set(&a, "/profile", json!({"id": copy_id, "name": "Mon profil", "applicationId": app})).await;
    let renamed = get(&a, "/profiles").await;
    assert_eq!(profile(&renamed, &copy_id)["name"], "Mon profil");
    assert_eq!(profile(&renamed, &original_id)["name"], original_name.as_str());

    // Delete the copy: the original remains and is still the active profile.
    let r = a.send(Verb::Remove, "/profile", &json!({"id": copy_id})).await;
    assert_eq!(r.code(), ResultCode::Success, "{:?}", r.result);
    let end = get(&a, "/profiles").await;
    assert_eq!(end["profiles"].as_array().unwrap().len(), before["profiles"].as_array().unwrap().len());
    assert_eq!(get(&a, "/profile/active").await["id"], original_id.as_str());
    a.shutdown().await;
}

/// F-PRO-13: a persistent profile applies everywhere and turns automatic
/// switching off: a game coming to the foreground does not change it.
#[tokio::test]
async fn persistent_profile_disables_automatic_switching() {
    let a = agent().await;
    let desktop = get(&a, "/profile/active").await["id"].as_str().unwrap().to_string();
    let app = set(
        &a,
        "/application",
        json!({"name": "Some Game", "userPaths": ["C:\\Games\\Some\\game.exe"]}),
    )
    .await;
    let app_id = app["applicationId"].as_str().unwrap().to_string();
    let game = get(&a, "/profiles").await["profiles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["applicationId"] == app_id.as_str())
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();

    set(&a, "/profile/persistent", json!({"id": desktop})).await;
    assert_eq!(get(&a, "/profile/active").await["id"], desktop.as_str());

    a.set_foreground_executable(Some(r"C:\Games\Some\game.exe")).await;
    assert_eq!(
        get(&a, "/profile/active").await["id"],
        desktop.as_str(),
        "the game does not switch the persistent profile"
    );
    assert_ne!(game, desktop);

    // Releasing the lock lets the foreground application choose again.
    ok(&a.send(Verb::Remove, "/profile/persistent", &json!({})).await);
    a.set_foreground_executable(None).await;
    a.set_foreground_executable(Some(r"C:\Games\Some\game.exe")).await;
    assert_eq!(get(&a, "/profile/active").await["id"], game.as_str());
    a.shutdown().await;
}

/// F-PRO-14: locking the DPI (MOUSE_SETTINGS) keeps the master profile's
/// card in every profile; unlocking gives each profile its own again.
#[tokio::test]
async fn locked_feature_keeps_the_master_profile_settings() {
    let a = agent().await;
    let mouse = |id: &str, dpi: u32| {
        json!({"id": id, "name": id, "attribute": "MOUSE_SETTINGS",
               "mouseSettings": {"dpiTable": {"levels": [dpi], "defaultDpi": dpi, "shiftDpi": dpi, "activeDpi": dpi}}})
    };
    set(&a, "/card", mouse("dpi-1600", 1600)).await;
    set(&a, "/card", mouse("dpi-800", 800)).await;
    let desktop = get(&a, "/profile/active").await["id"].as_str().unwrap().to_string();
    set(&a, "/assignment", json!({"slotId": "g502hero_mouse_settings", "cardId": "dpi-1600"})).await;
    let app = set(&a, "/application", json!({"name": "Some Game", "userPaths": ["C:\\Games\\g.exe"]})).await;
    let game = app["applicationId"].as_str().unwrap().to_string();
    set(&a, "/assignment", json!({"profileId": game, "slotId": "g502hero_mouse_settings", "cardId": "dpi-800"})).await;

    let dpi = |v: Value| v["value"].as_u64().unwrap();
    set(&a, "/profile/active", json!({"id": game})).await;
    assert_eq!(dpi(get(&a, "/mouse/dev00000000/dpi").await), 800, "per-profile before the lock");

    // Lock while the desktop profile is the master.
    let feature = json!({"type": "MOUSE_SETTINGS", "configuringSlots": ["g502hero_mouse_settings"],
                         "masterProfile": desktop, "devicePrefix": "g502hero"});
    let pf = set(&a, "/profiles/persistent_features", json!({"features": [feature]})).await;
    let kept = pf["assignments"].as_array().unwrap().iter().find(|x| x["slotId"] == "g502hero_mouse_settings").cloned();
    assert_eq!(kept.map(|k| k["cardId"].clone()), Some(json!("dpi-1600")), "master card made persistent");
    assert_eq!(dpi(get(&a, "/mouse/dev00000000/dpi").await), 1600, "locked: master DPI in the game profile");

    // Unlock: the game's own DPI again.
    let r = a
        .send(
            Verb::Remove,
            "/profiles/persistent_features",
            &json!({"features": [{"type": "MOUSE_SETTINGS", "devicePrefix": "g502hero"}]}),
        )
        .await;
    assert_eq!(r.code(), ResultCode::Success);
    let pf = get(&a, "/profiles/persistent_features").await;
    assert!(pf["features"].as_array().is_none_or(Vec::is_empty));
    assert_eq!(dpi(get(&a, "/mouse/dev00000000/dpi").await), 800, "unlocked: per-profile again");
    a.shutdown().await;
}

/// F-PRO-16: the script library (G HUB renderer routes): create, rename,
/// describe, edit, duplicate, link to a profile, delete (the profile loses
/// it).
#[tokio::test]
async fn script_library_and_profile_script() {
    let a = agent().await;
    let mut sub = a.subscribe("/scripts").unwrap();
    let s = set(&a, "/script/new", json!({})).await;
    let id = s["scriptId"].as_str().unwrap().to_string();
    assert_eq!(s["name"], "Script");
    assert!(s["content"].as_str().unwrap().contains("function OnEvent"), "template");
    tokio::time::timeout(std::time::Duration::from_secs(2), sub.recv()).await.unwrap().unwrap();

    set(&a, "/script/name", json!({"scriptId": id, "name": "Rapid fire"})).await;
    set(&a, "/script/description", json!({"scriptId": id, "description": "G4 repeats"})).await;
    // G HUB's limits: 100-character names, 1000-character descriptions.
    set(&a, "/script/name", json!({"scriptId": id, "name": "n".repeat(100)})).await;
    let long = a.send(Verb::Set, "/script/name", &json!({"scriptId": id, "name": "n".repeat(101)})).await;
    assert_eq!(long.code(), ogh_protocol::ResultCode::InvalidArg);
    let long = a.send(Verb::Set, "/script/description", &json!({"scriptId": id, "description": "d".repeat(1001)})).await;
    assert_eq!(long.code(), ogh_protocol::ResultCode::InvalidArg);
    set(&a, "/script/name", json!({"scriptId": id, "name": "Rapid fire"})).await;
    set(&a, "/script/editor/content", json!({"scriptId": id, "content": "function OnEvent() end"})).await;
    let r = a.send(Verb::Get, "/script/editor/content", &json!({"scriptId": id})).await;
    assert_eq!(r.payload.unwrap().to_value()["content"], "function OnEvent() end");
    let dup = set(&a, "/script/duplicate", json!({"scriptId": id})).await;
    assert_eq!(dup["name"], "Rapid fire 2");
    let list = get(&a, "/scripts").await;
    let names: Vec<_> = list["scripts"].as_array().unwrap().iter().map(|s| s["name"].clone()).collect();
    assert_eq!(names, [json!("Rapid fire"), json!("Rapid fire 2")]);
    assert!(list["scripts"][0].get("content").is_none(), "listing without sources");

    let profile = get(&a, "/profile/active").await["id"].as_str().unwrap().to_string();
    set(&a, "/profile/script_id", json!({"id": profile, "scriptId": id})).await;
    let p = profile_of(&a, &profile).await;
    assert_eq!(p["scriptId"], id.as_str());
    let r = a.send(Verb::Set, "/profile/script_id", &json!({"id": profile, "scriptId": "nope"})).await;
    assert_eq!(r.code(), ResultCode::NotFound);

    set(&a, "/script/delete", json!({"scriptId": id})).await;
    assert_eq!(profile_of(&a, &profile).await["scriptId"], "", "deleting unlinks it");
    assert_eq!(get(&a, "/scripts").await["scripts"].as_array().unwrap().len(), 1);
    let r = a.send(Verb::Set, "/script/name", &json!({"scriptId": id, "name": "x"})).await;
    assert_eq!(r.code(), ResultCode::NotFound);
    a.shutdown().await;
}

async fn profile_of(a: &AgentHandle, id: &str) -> Value {
    let list = get(a, "/profiles").await;
    list["profiles"].as_array().unwrap().iter().find(|p| p["id"] == id).cloned().unwrap()
}

/// F-PRO-19: a device without configuration profiles (every simulated
/// device) answers `NO_SUCH_PATH` with G HUB's wording (corpus: G502), and
/// subscribing to the change stream is still acknowledged.
#[tokio::test]
async fn configuration_profiles_answer_no_such_path_without_the_capability() {
    let a = agent().await;
    let dev = get(&a, "/devices/list").await["deviceInfos"][0]["id"].as_str().unwrap().to_string();
    let path = format!("/configuration_profile/{dev}/info");
    let r = a.send(Verb::Get, &path, &json!({})).await;
    assert_eq!(r.code(), ResultCode::NoSuchPath);
    assert_eq!(r.result.as_ref().unwrap().what, format!("message path '{path}' not found."));
    for (p, body) in [
        ("active_profile", json!({"value": 1})),
        ("profile_names", json!({"profiles": [{"index": "1", "name": "Drift"}]})),
    ] {
        let r = a.send(Verb::Set, &format!("/configuration_profile/{dev}/{p}"), &body).await;
        assert_eq!(r.code(), ResultCode::NoSuchPath, "{p}");
    }
    let r = a.send(Verb::Get, "/configuration_profile/dev99999999/info", &json!({})).await;
    assert_eq!(r.code(), ResultCode::NoSuchPath);
    let r = a
        .send(Verb::Subscribe, &format!("/configuration_profile/{dev}/active_profile/changed"), &json!({}))
        .await;
    ok(&r);
}
