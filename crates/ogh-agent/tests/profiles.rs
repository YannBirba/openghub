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
