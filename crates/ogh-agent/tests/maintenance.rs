//! F-UPD-07: repairing and resetting the configuration; F-UPD-08: the
//! diagnostics of the About tab's debug block.

use ogh_agent::config::StoreLocation;
use ogh_agent::{Agent, AgentConfig, AgentHandle};
use ogh_protocol::Verb;
use serde_json::{json, Value};

async fn start(path: &std::path::Path) -> AgentHandle {
    Agent::start(AgentConfig { store: StoreLocation::File(path.to_path_buf()), ..AgentConfig::simulated() })
        .await
        .unwrap()
}

async fn get(a: &AgentHandle, path: &str) -> Value {
    let r = a.get(path).await;
    assert!(r.code().is_success(), "{path}: {r:?}");
    r.payload.map(|p| p.to_value()).unwrap_or(Value::Null)
}

async fn set(a: &AgentHandle, path: &str, body: Value) -> Value {
    let r = a.send(Verb::Set, path, &body).await;
    assert!(r.code().is_success(), "{path}: {r:?}");
    r.payload.map(|p| p.to_value()).unwrap_or(Value::Null)
}

fn desktop_profile(profiles: &Value) -> Value {
    profiles["profiles"].as_array().unwrap()[0].clone()
}

#[tokio::test]
async fn repair_purges_orphans_and_leaves_a_sound_base_alone() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("settings.db");
    let a = start(&db).await;
    // Sound configuration: nothing to fix, nothing changes.
    let before = get(&a, "/profiles").await;
    let r = get(&a, "/updates/repair_configuration").await;
    assert_eq!(r["integrity"], true, "{r}");
    assert_eq!(
        (r["removedProfiles"].as_u64(), r["removedAssignments"].as_u64(), r["restoredProfiles"].as_u64()),
        (Some(0), Some(0), Some(0)),
        "{r}"
    );
    assert_eq!(get(&a, "/profiles").await, before);
    let profile = desktop_profile(&before)["id"].as_str().unwrap().to_owned();
    a.shutdown().await;
    drop(a);

    // An assignment to a card that no longer exists (written behind the
    // agent's back, as an old or damaged configuration would hold).
    {
        let mut store = ogh_store::Store::open(&db).unwrap();
        store.set_assignment(&profile, "g502hero_mouse_settings", "no-such-card").unwrap();
    }
    let a = start(&db).await;
    let slots = |p: &Value| -> Vec<String> {
        desktop_profile(p)["assignments"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|x| x["cardId"].as_str().unwrap_or_default().to_owned())
            .collect()
    };
    assert!(slots(&get(&a, "/profiles").await).contains(&"no-such-card".to_owned()));
    let r = get(&a, "/updates/repair_configuration").await;
    assert_eq!(r["removedAssignments"], 1, "{r}");
    assert!(!slots(&get(&a, "/profiles").await).contains(&"no-such-card".to_owned()));
    a.shutdown().await;
    drop(a);
    // Saved.
    let a = start(&db).await;
    assert!(!slots(&get(&a, "/profiles").await).contains(&"no-such-card".to_owned()));
    a.shutdown().await;
}

#[tokio::test]
async fn reset_backs_up_then_restores_the_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("settings.db");
    let a = start(&db).await;
    set(&a, "/application", json!({"name": "Some Game", "userPaths": ["C:\\g\\game.exe"]})).await;
    set(&a, "/configuration", json!({"homeLayout": "list"})).await;
    let r = set(&a, "/updates/reset", json!({})).await;
    let backup = std::path::PathBuf::from(r["backupPath"].as_str().unwrap());
    assert!(backup.is_file(), "{r}");
    assert!(backup.file_name().unwrap().to_string_lossy().starts_with("settings.db.reset-"));
    // Defaults: only the desktop application, its default profile active.
    let apps = get(&a, "/applications").await;
    let names: Vec<_> = apps["applications"].as_array().unwrap().iter().map(|x| x["name"].clone()).collect();
    assert_eq!(names, [json!("APPLICATION_NAME_DESKTOP")]);
    assert_ne!(get(&a, "/configuration").await["homeLayout"], "list");
    assert!(!get(&a, "/profile/active").await["id"].as_str().unwrap().is_empty());
    a.shutdown().await;
    drop(a);
    // The copy holds the configuration from before the reset.
    let store = ogh_store::Store::open(&backup).unwrap();
    assert!(store.list_applications().unwrap().iter().any(|x| x.name == "Some Game"));
}

#[tokio::test]
async fn diagnostics_give_the_version_and_paths() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("settings.db");
    let a = start(&db).await;
    let d = get(&a, "/agent/diagnostics").await;
    assert_eq!(d["version"], env!("CARGO_PKG_VERSION"));
    // macOS: the temp dir is reached through /var → /private/var.
    let canon = |p: &std::path::Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    assert_eq!(canon(std::path::Path::new(d["settingsPath"].as_str().unwrap())), canon(&db));
    assert!(d["deviceCount"].is_u64() && d["uiLogPath"].is_string(), "{d}");
    a.shutdown().await;
}
