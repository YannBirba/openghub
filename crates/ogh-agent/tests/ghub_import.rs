//! First-run import of a (synthetic) G HUB `settings.db`.
//!
//! One test function only: it sets `OGH_GHUB_SETTINGS`, which is process
//! wide.

use ogh_agent::ghub_import::SETTINGS_ENV;
use ogh_agent::{Agent, AgentConfig, StoreLocation};
use ogh_model::{
    Application, Applications, Card, CardCollection, DpiTable, GhubSettingsDocument, MouseSettings,
    Profile, Profiles, ReportRate,
};
use ogh_protocol::ResultCode;

const DEV: &str = "dev00000000";
const DESK: &str = "4d1e55b2-0000-4000-8000-00000000d35c";

fn ghub_document() -> GhubSettingsDocument {
    let mut profile = Profile {
        id: DESK.into(),
        name: "PROFILE_NAME_DEFAULT".into(),
        application_id: DESK.into(),
        active_for_application: true,
        ..Default::default()
    };
    profile.assign(
        "g502hero_mouse_settings",
        "c0ffee00-0000-4000-8000-000000000001",
    );
    GhubSettingsDocument {
        applications: Applications {
            applications: vec![Application {
                application_id: DESK.into(),
                database_id: DESK.into(),
                name: "APPLICATION_NAME_DESKTOP".into(),
                ..Default::default()
            }],
        },
        cards: CardCollection {
            cards: vec![Card::new_mouse_settings(
                "c0ffee00-0000-4000-8000-000000000001",
                MouseSettings {
                    report_rate: ReportRate {
                        value: 500,
                        wireless_rate: None,
                    },
                    dpi_table: DpiTable {
                        levels: vec![800, 1600],
                        default_dpi: 800,
                        shift_dpi: 400,
                        active_dpi: 800,
                    },
                    ..Default::default()
                },
            )],
            filter: None,
        },
        profiles: Profiles {
            profiles: vec![profile],
        },
        ..Default::default()
    }
}

fn file_config(db: &std::path::Path) -> AgentConfig {
    AgentConfig {
        store: StoreLocation::File(db.to_path_buf()),
        auto_import_ghub: true,
        ..AgentConfig::simulated()
    }
}

async fn active_profile(a: &ogh_agent::AgentHandle) -> String {
    let r = a.get("/profile/active").await;
    assert_eq!(r.code(), ResultCode::Success);
    r.payload.unwrap().fields["id"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn first_run_imports_ghub_settings_read_only() {
    let dir = tempfile::tempdir().unwrap();
    let ghub = dir.path().join("LGHUB").join("settings.db");
    std::fs::create_dir_all(ghub.parent().unwrap()).unwrap();
    ogh_store::write_ghub_settings_db(&ghub, &ghub_document()).unwrap();
    let before = std::fs::read(&ghub).unwrap();
    std::env::set_var(SETTINGS_ENV, &ghub);

    // First run with a new settings file: G HUB's profile is imported and
    // applied (DPI 800, 500 Hz) instead of factory defaults.
    let db = dir.path().join("ogh").join("settings.db");
    let a = Agent::start(file_config(&db)).await.unwrap();
    assert_eq!(active_profile(&a).await, DESK);
    let sim = a.sim_handle(DEV).unwrap();
    assert_eq!(sim.lock().dpi, 800);
    assert_eq!(sim.lock().report_period_ms, 2);
    a.shutdown().await;
    drop(a);

    // G HUB's file is untouched, no journal was created next to it.
    assert_eq!(std::fs::read(&ghub).unwrap(), before);
    for suffix in ["-wal", "-shm", "-journal"] {
        let mut side = ghub.as_os_str().to_owned();
        side.push(suffix);
        assert!(!std::path::Path::new(&side).exists(), "{suffix} created");
    }

    // Second run: the store is not empty, nothing is re-imported.
    std::fs::write(&ghub, b"not a database").unwrap();
    let a = Agent::start(file_config(&db)).await.unwrap();
    assert_eq!(active_profile(&a).await, DESK);
    a.shutdown().await;
    drop(a);

    // Disabled import, or in-memory store: fresh desktop profile.
    std::fs::remove_file(&ghub).unwrap();
    ogh_store::write_ghub_settings_db(&ghub, &ghub_document()).unwrap();
    let disabled = AgentConfig {
        auto_import_ghub: false,
        ..file_config(&dir.path().join("other").join("settings.db"))
    };
    let a = Agent::start(disabled).await.unwrap();
    assert_ne!(active_profile(&a).await, DESK);
    a.shutdown().await;
    let memory = AgentConfig {
        auto_import_ghub: true,
        ..AgentConfig::simulated()
    };
    let a = Agent::start(memory).await.unwrap();
    assert_ne!(active_profile(&a).await, DESK);
    a.shutdown().await;

    // An unreadable G HUB file does not prevent the first start.
    std::fs::write(&ghub, b"garbage").unwrap();
    let a = Agent::start(file_config(&dir.path().join("third").join("settings.db")))
        .await
        .unwrap();
    assert_ne!(active_profile(&a).await, DESK);
    a.shutdown().await;
    std::env::remove_var(SETTINGS_ENV);
}
