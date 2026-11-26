//! F-SET-07: G HUB's logging routes.

use ogh_agent::{Agent, AgentConfig};
use ogh_protocol::{ResultCode, Verb};
use serde_json::json;

#[tokio::test]
async fn detailed_logging_and_log_archive() {
    let dir = tempfile::tempdir().unwrap();
    let a = Agent::start(AgentConfig { logs_dir: Some(dir.path().to_path_buf()), ..AgentConfig::simulated() })
        .await
        .unwrap();
    let status = |a: &ogh_agent::AgentHandle| {
        let a = a.clone();
        async move { a.get("/logging/ghub_backend/status").await.payload.unwrap().to_value() }
    };
    assert_eq!(status(&a).await["enabledByUser"], false);
    let trigger = |action: &'static str| {
        let a = a.clone();
        async move {
            let r = a.send(Verb::Set, "/logging/ghub_backend/trigger", &json!({"action": action, "agentLogsArchivePath": "", "agentLogsPaths": []})).await;
            assert!(r.code().is_success(), "{action}: {r:?}");
            r.payload.unwrap().to_value()
        }
    };
    trigger("ENABLE").await;
    assert_eq!(status(&a).await["enabledByUser"], true);
    trigger("DISABLE").await;
    let saved = trigger("SAVE").await;
    assert_eq!(status(&a).await["enabledByUser"], false);
    let path = std::path::PathBuf::from(saved["agentLogsArchivePath"].as_str().unwrap());
    assert_eq!(path.parent(), Some(dir.path()));
    let zip = std::fs::read(&path).unwrap();
    assert_eq!(&zip[..4], b"PK\x03\x04");
    let text = String::from_utf8_lossy(&zip);
    assert!(text.contains("system.txt") && text.contains("g502_hero"), "summary lists the devices");
    let bad = a.send(Verb::Set, "/logging/ghub_backend/trigger", &json!({"action": "NOPE"})).await;
    assert_eq!(bad.code(), ResultCode::InvalidArg);
    a.shutdown().await;
}
