//! Configuration export / import through the API: a game created in one
//! agent survives an export and an import into another one.

use ogh_agent::{Agent, AgentConfig, AgentHandle};
use ogh_protocol::{Response, ResultCode, Verb};
use serde_json::{json, Value};

async fn agent() -> AgentHandle {
    Agent::start(AgentConfig::simulated()).await.unwrap()
}

fn ok(r: &Response) -> Value {
    assert_eq!(r.code(), ResultCode::Success, "{} {}: {:?}", r.verb, r.path, r.result);
    r.payload.as_ref().map(|p| p.to_value()).unwrap_or(Value::Null)
}

fn app_names(v: &Value) -> Vec<String> {
    v["applications"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["name"].as_str().unwrap_or_default().to_owned())
        .collect()
}

#[tokio::test]
async fn export_then_import_restores_the_games() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("mine.oghconfig");

    let a = agent().await;
    ok(&a
        .send(Verb::Set, "/application", &json!({"name": "Exported Game", "userPaths": ["C:\\g\\game.exe"]}))
        .await);
    let out = ok(&a
        .send(Verb::Set, "/config/export", &json!({"path": file.display().to_string()}))
        .await);
    assert_eq!(out["path"], file.display().to_string());
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("open-g-hub-config"));
    assert!(text.contains("Exported Game"));

    let b = agent().await;
    assert!(!app_names(&ok(&b.get("/applications").await)).contains(&"Exported Game".to_owned()));
    let res = ok(&b
        .send(Verb::Set, "/config/import", &json!({"path": file.display().to_string()}))
        .await);
    assert!(res["applications"].as_u64().unwrap() >= 2, "{res}");
    let names = app_names(&ok(&b.get("/applications").await));
    assert!(names.contains(&"Exported Game".to_owned()), "{names:?}");
    // The profiles came along, and one is active.
    let profiles = ok(&b.get("/profiles").await);
    assert!(profiles["profiles"].as_array().unwrap().len() >= 2);
    assert!(!ok(&b.get("/profile/active").await)["id"].as_str().unwrap().is_empty());
}

#[tokio::test]
async fn invalid_files_are_refused_and_nothing_changes() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("bad.oghconfig");
    std::fs::write(&file, b"{\"format\":\"something-else\"}").unwrap();
    let a = agent().await;
    let before = app_names(&ok(&a.get("/applications").await));
    let r = a
        .send(Verb::Set, "/config/import", &json!({"path": file.display().to_string()}))
        .await;
    assert_ne!(r.code(), ResultCode::Success);
    assert_eq!(app_names(&ok(&a.get("/applications").await)), before);
}

#[tokio::test]
async fn ghub_import_status_is_served() {
    let a = agent().await;
    let st = ok(&a.get("/ghub/import").await);
    assert!(st.get("available").is_some() && st.get("offered").is_some(), "{st}");
}
