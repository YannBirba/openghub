//! Store tests on temporary databases.

use ogh_model::{
    Application, Assignment, Card, CardAttribute, CardFilter, GhubSettingsDocument, Macro,
    PersistentFeatures, Profile, DESKTOP_APPLICATION_NAME,
};
use ogh_store::{read_ghub_document, schema, write_ghub_settings_db, Store, StoreError};
use rusqlite::Connection;
use serde_json::{json, Value};
use tempfile::TempDir;

fn fixture_text() -> String {
    let path = format!(
        "{}/../ogh-model/tests/fixtures/settings_doc_sample.json",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(path).unwrap()
}

fn app(id: &str, name: &str) -> Application {
    Application {
        application_id: id.into(),
        database_id: id.into(),
        name: name.into(),
        ..Default::default()
    }
}

fn profile(id: &str, app: &str, active: bool, assignments: &[(&str, &str)]) -> Profile {
    Profile {
        id: id.into(),
        application_id: app.into(),
        name: "PROFILE_NAME_DEFAULT".into(),
        active_for_application: active,
        assignments: assignments
            .iter()
            .map(|(s, c)| Assignment::new(*s, *c))
            .collect(),
        ..Default::default()
    }
}

/// Creates a G HUB-like settings.db with the given `file` values (in order).
fn synthetic_ghub_db(dir: &TempDir, rows: &[rusqlite::types::Value]) -> std::path::PathBuf {
    let path = dir.path().join("settings.db");
    let conn = Connection::open(&path).unwrap();
    conn.execute_batch(
        "CREATE TABLE data(_id INTEGER PRIMARY KEY, _date_created datetime default current_timestamp, file BLOB NOT NULL);
         CREATE TABLE snapshots(_id INTEGER PRIMARY KEY, _date_created datetime default current_timestamp,
                                uuid TEXT NOT NULL, label TEXT NOT NULL, file BLOB NOT NULL);",
    )
    .unwrap();
    for r in rows {
        conn.execute("INSERT INTO data (file) VALUES (?1)", [r])
            .unwrap();
    }
    path
}

#[test]
fn schema_is_migrated_and_persistent() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("ogh.db");
    {
        let store = Store::open(&path).unwrap();
        assert_eq!(store.schema_version().unwrap(), schema::SCHEMA_VERSION);
        store.set_setting("language", "fr-FR").unwrap();
    }
    let store = Store::open(&path).unwrap();
    assert_eq!(store.schema_version().unwrap(), schema::SCHEMA_VERSION);
    assert_eq!(
        store
            .get_setting_as::<String>("language")
            .unwrap()
            .as_deref(),
        Some("fr-FR")
    );
    drop(store);
    let conn = Connection::open(&path).unwrap();
    conn.pragma_update(None, "user_version", 99).unwrap();
    drop(conn);
    assert!(matches!(
        Store::open(&path),
        Err(StoreError::SchemaTooNew { found: 99, .. })
    ));
}

#[test]
fn applications_crud() {
    let mut s = Store::open_in_memory().unwrap();
    s.upsert_application(&app("desk", DESKTOP_APPLICATION_NAME))
        .unwrap();
    s.upsert_application(&app("game", "Game")).unwrap();
    let mut g = app("game", "Game 2");
    g.user_paths = vec![r"C:\g.exe".into()];
    s.upsert_application(&g).unwrap();
    let apps = s.list_applications().unwrap();
    assert_eq!(
        apps.iter().map(|a| a.id()).collect::<Vec<_>>(),
        ["desk", "game"]
    );
    assert_eq!(s.get_application("game").unwrap().unwrap(), g);
    assert!(s.get_application("nope").unwrap().is_none());
    s.upsert_profile(&profile("pg", "game", true, &[("x_g1_m1", "c")]))
        .unwrap();
    assert!(s.delete_application("game").unwrap());
    assert!(!s.delete_application("game").unwrap());
    assert!(
        s.get_profile("pg").unwrap().is_none(),
        "profiles removed with their application"
    );
}

#[test]
fn profiles_and_assignments() {
    let mut s = Store::open_in_memory().unwrap();
    let p1 = profile(
        "p1",
        "app",
        true,
        &[("g502hero_g2_m1", "b"), ("g502hero_g1_m1", "a")],
    );
    s.upsert_profile(&p1).unwrap();
    s.upsert_profile(&profile("p2", "app", false, &[])).unwrap();
    assert_eq!(
        s.get_profile("p1").unwrap().unwrap(),
        p1,
        "assignment order kept"
    );

    assert_eq!(
        s.set_assignment("p1", "g502hero_g1_m1", "z")
            .unwrap()
            .as_deref(),
        Some("a")
    );
    assert_eq!(s.set_assignment("p1", "g502hero_g3_m1", "c").unwrap(), None);
    let got = s.get_profile("p1").unwrap().unwrap();
    assert_eq!(
        got.assignments,
        vec![
            Assignment::new("g502hero_g2_m1", "b"),
            Assignment::new("g502hero_g1_m1", "z"),
            Assignment::new("g502hero_g3_m1", "c"),
        ]
    );
    assert_eq!(s.profiles_using_card("z").unwrap(), vec!["p1".to_string()]);
    assert_eq!(
        s.remove_assignment("p1", "g502hero_g2_m1")
            .unwrap()
            .as_deref(),
        Some("b")
    );
    assert_eq!(s.remove_assignment("p1", "g502hero_g2_m1").unwrap(), None);
    assert!(matches!(
        s.set_assignment("missing", "x", "y"),
        Err(StoreError::NotFound {
            kind: "profile",
            ..
        })
    ));

    s.set_active_profile("p2").unwrap();
    let ps = s.profiles_for_application("app").unwrap();
    assert_eq!(
        ps.iter()
            .map(|p| (p.id.as_str(), p.active_for_application))
            .collect::<Vec<_>>(),
        [("p1", false), ("p2", true)]
    );
    assert_eq!(
        ps[0].assignments.len(),
        2,
        "assignments untouched by activation"
    );
    assert!(matches!(
        s.set_active_profile("zz"),
        Err(StoreError::NotFound { .. })
    ));

    assert!(s.delete_profile("p1").unwrap());
    assert!(!s.delete_profile("p1").unwrap());
    assert!(
        s.profiles_using_card("z").unwrap().is_empty(),
        "assignments cascade"
    );
    assert_eq!(s.list_profiles().unwrap().len(), 1);
}

#[test]
fn cards_crud_and_filter() {
    let s = Store::open_in_memory().unwrap();
    let mut a = Card::new_macro("c1", "Copy", Macro::keystroke(6, vec![224]));
    a.application_id = "desk".into();
    let mut b = Card::new_mouse_settings("c2", Default::default());
    b.profile_id = "p".into();
    s.upsert_card(&a).unwrap();
    s.upsert_card(&b).unwrap();
    assert_eq!(s.get_card("c1").unwrap().unwrap(), a);
    assert_eq!(s.list_cards(&CardFilter::default()).unwrap().len(), 2);
    let f = CardFilter {
        attribute: CardAttribute::MouseSettings,
        ..Default::default()
    };
    assert_eq!(s.list_cards(&f).unwrap(), vec![b.clone()]);
    let f = CardFilter {
        application_id: "desk".into(),
        ..Default::default()
    };
    assert_eq!(s.list_cards(&f).unwrap(), vec![a.clone()]);
    a.name = "Copier".into();
    s.upsert_card(&a).unwrap();
    assert_eq!(
        s.list_cards(&CardFilter::default()).unwrap()[0].name,
        "Copier"
    );
    assert!(s.delete_card("c1").unwrap());
    assert!(!s.delete_card("c1").unwrap());
}

#[test]
fn settings_kv() {
    let s = Store::open_in_memory().unwrap();
    assert!(s.get_setting("x").unwrap().is_none());
    s.set_setting("x", &json!({"a": 1})).unwrap();
    s.set_setting("b", &true).unwrap();
    assert_eq!(s.get_setting("x").unwrap(), Some(json!({"a": 1})));
    assert_eq!(
        s.list_settings().unwrap(),
        vec![
            ("b".to_string(), json!(true)),
            ("x".to_string(), json!({"a": 1}))
        ]
    );
    assert!(s.delete_setting("x").unwrap());
    assert!(!s.delete_setting("x").unwrap());
    assert_eq!(
        s.persistent_features().unwrap(),
        PersistentFeatures::default()
    );
    let pf = PersistentFeatures {
        assignments: vec![Assignment::new("g502hero_mouse_settings", "c")],
        ..Default::default()
    };
    s.set_persistent_features(&pf).unwrap();
    assert_eq!(s.persistent_features().unwrap(), pf);
    assert!(s.get_setting_as::<u32>("b").is_err());
}

#[test]
fn import_synthetic_ghub_db_and_export() {
    let text = fixture_text();
    let raw: Value = serde_json::from_str(&text).unwrap();
    let dir = TempDir::new().unwrap();
    // An older row first: the importer must take the last one.
    let path = synthetic_ghub_db(
        &dir,
        &[
            rusqlite::types::Value::Blob(br#"{"language":"en-US"}"#.to_vec()),
            rusqlite::types::Value::Blob(text.into_bytes()),
        ],
    );

    let mut store = Store::open(dir.path().join("ogh.db")).unwrap();
    store
        .upsert_card(&Card::new_macro("stale", "", Macro::default()))
        .unwrap();
    let report = store.import_ghub_settings_db(&path).unwrap();
    let doc: GhubSettingsDocument = serde_json::from_value(raw.clone()).unwrap();
    assert_eq!(report.applications, doc.applications.applications.len());
    assert_eq!(report.profiles, 2);
    assert_eq!(
        report.assignments,
        doc.profiles
            .profiles
            .iter()
            .map(|p| p.assignments.len())
            .sum::<usize>()
    );
    assert_eq!(report.cards, doc.cards.cards.len());
    assert_eq!(report.settings, doc.other.len() + 1);
    assert!(
        store.get_card("stale").unwrap().is_none(),
        "import replaces contents"
    );
    assert_eq!(
        store
            .get_setting_as::<String>("language")
            .unwrap()
            .as_deref(),
        Some("fr-FR")
    );
    assert_eq!(
        store.persistent_features().unwrap(),
        doc.persistent_features
    );

    let exported = store.export_ghub_document().unwrap();
    assert_eq!(exported, doc);
    assert_eq!(
        exported.to_ghub_value().unwrap(),
        raw,
        "byte-compatible export"
    );

    // Export to a G HUB-format file and read it back.
    let out = dir.path().join("export.db");
    write_ghub_settings_db(&out, &exported).unwrap();
    assert_eq!(read_ghub_document(&out).unwrap(), doc);
}

#[test]
fn import_accepts_text_column_and_reports_empty_db() {
    let dir = TempDir::new().unwrap();
    let path = synthetic_ghub_db(
        &dir,
        &[rusqlite::types::Value::Text(format!(
            "\u{feff}{}",
            fixture_text()
        ))],
    );
    let doc = read_ghub_document(&path).unwrap();
    assert_eq!(doc.profiles.profiles.len(), 2);

    let empty_dir = TempDir::new().unwrap();
    let empty = synthetic_ghub_db(&empty_dir, &[]);
    let mut store = Store::open_in_memory().unwrap();
    assert!(matches!(
        store.import_ghub_settings_db(&empty),
        Err(StoreError::NoGhubData)
    ));

    let bad_dir = TempDir::new().unwrap();
    let bad = synthetic_ghub_db(
        &bad_dir,
        &[rusqlite::types::Value::Blob(b"{not json".to_vec())],
    );
    assert!(matches!(read_ghub_document(&bad), Err(StoreError::Json(_))));
}

/// Imports a real G HUB `settings.db` given by `OGH_GHUB_SETTINGS_DB`
/// (`cargo test -p ogh-store -- --ignored`) and checks the export is
/// identical to the source document.
#[test]
#[ignore = "needs OGH_GHUB_SETTINGS_DB pointing to a real settings.db"]
fn import_real_ghub_settings_db() {
    let Ok(path) = std::env::var("OGH_GHUB_SETTINGS_DB") else {
        return;
    };
    let original = read_ghub_document(&path).unwrap();
    let mut store = Store::open_in_memory().unwrap();
    let report = store.import_ghub_settings_db(&path).unwrap();
    assert!(report.cards > 0 && report.profiles > 0);
    let exported = store.export_ghub_document().unwrap();
    assert_eq!(exported, original);
    let conn =
        Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let file: Vec<u8> = conn
        .query_row(
            "SELECT file FROM data ORDER BY rowid DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let raw: Value = serde_json::from_slice(&file).unwrap();
    assert_eq!(exported.to_ghub_value().unwrap(), raw);
}

/// First start: a new file database switched to WAL is backed up at once
/// (seen failing with "database table is locked" on Linux).
#[test]
fn a_new_database_is_backed_up_at_first_open() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.db");
    let s = Store::open(&path).unwrap();
    assert!(s.quick_check().unwrap());
    s.enable_wal().unwrap();
    s.backup_to(&dir.path().join("settings.db.bak")).expect("backup at first open");
    assert!(dir.path().join("settings.db.bak").is_file());
}

