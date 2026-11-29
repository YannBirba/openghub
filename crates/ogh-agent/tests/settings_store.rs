//! F-SET-10: settings write failures and a damaged settings database.

use std::time::Duration;

use ogh_agent::config::StoreLocation;
use ogh_agent::{Agent, AgentConfig, AgentHandle};
use ogh_protocol::Verb;
use serde_json::{json, Value};

/// Starts an agent on `path`. Windows keeps the file locked for a moment
/// after the previous agent of the same test was dropped (its runtime
/// closes the database in the background): the open is retried then.
async fn start(path: &std::path::Path) -> AgentHandle {
    let mut tries = 0;
    loop {
        match Agent::start(AgentConfig { store: StoreLocation::File(path.to_path_buf()), ..AgentConfig::simulated() }).await {
            Ok(a) => return a,
            Err(e) if cfg!(windows) && tries < 50 => {
                tries += 1;
                eprintln!("settings file still locked ({e}), retrying");
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            Err(e) => panic!("agent start failed: {e}"),
        }
    }
}

async fn get(a: &AgentHandle, path: &str) -> Value {
    a.get(path).await.payload.unwrap().to_value()
}

async fn set(a: &AgentHandle, path: &str, body: Value) -> Value {
    let r = a.send(Verb::Set, path, &body).await;
    assert!(r.code().is_success(), "{path}: {r:?}");
    r.payload.map(|p| p.to_value()).unwrap_or(Value::Null)
}

#[tokio::test]
async fn a_failed_write_is_reported_and_retried() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("settings.db");
    let a = start(&db).await;
    assert_eq!(get(&a, "/settings/error").await["code"], "");
    let mut errors = a.subscribe("/settings/error").unwrap();
    a.simulate_read_only_settings(true);
    set(&a, "/configuration", json!({"homeLayout": "list"})).await;
    let b = tokio::time::timeout(Duration::from_secs(5), errors.recv()).await.expect("no /settings/error").unwrap();
    assert_eq!(b.payload.unwrap().to_value()["code"], "PERMISSIONS");
    assert_eq!(get(&a, "/settings/error").await["code"], "PERMISSIONS");
    // Still in memory meanwhile.
    assert_eq!(get(&a, "/configuration").await["homeLayout"], "list");
    // "Try to fix" once the file is writable again.
    a.simulate_read_only_settings(false);
    assert_eq!(set(&a, "/settings/error", json!({})).await["code"], "");
    a.shutdown().await;
    drop(a);
    let a = start(&db).await;
    assert_eq!(get(&a, "/configuration").await["homeLayout"], "list", "kept across the failure");
    a.shutdown().await;
}

#[tokio::test]
async fn a_damaged_database_is_replaced_by_its_backup() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("settings.db");
    let a = start(&db).await;
    set(&a, "/configuration", json!({"homeLayout": "list"})).await;
    a.shutdown().await;
    drop(a);
    // A sound start backs the settings up.
    let a = start(&db).await;
    assert_ne!(get(&a, "/configuration").await["settingsLoadedFromBackup"], true);
    a.shutdown().await;
    drop(a);
    assert!(dir.path().join("settings.db.bak").is_file());
    for side in ["settings.db-wal", "settings.db-shm"] {
        let _ = std::fs::remove_file(dir.path().join(side));
    }
    std::fs::write(&db, b"this is not a database, just damaged bytes").unwrap();

    let a = start(&db).await;
    let conf = get(&a, "/configuration").await;
    assert_eq!(conf["homeLayout"], "list", "settings back from the backup");
    assert_eq!(conf["settingsLoadedFromBackup"], true);
    let aside: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.starts_with("settings.db.corrupt-"))
        .collect();
    assert_eq!(aside.len(), 1, "damaged file kept aside: {aside:?}");
    // The UI acknowledges the notice.
    set(&a, "/configuration", json!({"settingsLoadedFromBackup": false})).await;
    a.shutdown().await;
}

/// F-ONG-02 / F-ONG-06: the onboarding and coach mark flags the UI writes
/// are kept across restarts (first launch: not shown yet).
#[tokio::test]
async fn onboarding_and_coach_marks_are_kept() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("settings.db");
    let a = start(&db).await;
    assert_ne!(get(&a, "/configuration").await["onboardingShown"], true);
    set(&a, "/configuration", json!({"onboardingShown": true})).await;
    set(&a, "/configuration", json!({"seenCoachMarks": ["DPI_CHANGE"]})).await;
    a.shutdown().await;
    drop(a);
    let a = start(&db).await;
    let c = get(&a, "/configuration").await;
    assert_eq!(c["onboardingShown"], true);
    assert_eq!(c["seenCoachMarks"], json!(["DPI_CHANGE"]));
    a.shutdown().await;
}
