//! Schema and migrations.
//!
//! The schema version lives in SQLite's `PRAGMA user_version`; migration *n*
//! upgrades from version *n − 1* to *n*. Migrations run in one transaction.

use rusqlite::Connection;

use crate::{Result, StoreError};

/// Ordered migrations; index 0 brings an empty database to version 1.
const MIGRATIONS: &[&str] = &[
    // v1: normalised tables. Entities keep their full JSON next to the
    // indexed columns so that unknown members survive.
    r#"
    CREATE TABLE applications (
        id          TEXT PRIMARY KEY NOT NULL,
        name        TEXT NOT NULL,
        is_desktop  INTEGER NOT NULL DEFAULT 0,
        json        TEXT NOT NULL
    );
    CREATE TABLE profiles (
        id                      TEXT PRIMARY KEY NOT NULL,
        application_id          TEXT NOT NULL,
        name                    TEXT NOT NULL,
        active_for_application  INTEGER NOT NULL DEFAULT 0,
        json                    TEXT NOT NULL
    );
    CREATE INDEX profiles_by_application ON profiles(application_id);
    CREATE TABLE assignments (
        profile_id  TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
        slot_id     TEXT NOT NULL,
        card_id     TEXT NOT NULL,
        position    INTEGER NOT NULL,
        PRIMARY KEY (profile_id, slot_id)
    );
    CREATE INDEX assignments_by_card ON assignments(card_id);
    CREATE TABLE cards (
        id                TEXT PRIMARY KEY NOT NULL,
        attribute         TEXT NOT NULL,
        application_id    TEXT NOT NULL DEFAULT '',
        profile_id        TEXT NOT NULL DEFAULT '',
        device_signature  TEXT NOT NULL DEFAULT '',
        json              TEXT NOT NULL
    );
    CREATE INDEX cards_by_profile ON cards(profile_id);
    CREATE INDEX cards_by_application ON cards(application_id);
    CREATE TABLE settings (
        key    TEXT PRIMARY KEY NOT NULL,
        value  TEXT NOT NULL
    );
    "#,
];

/// Latest schema version.
pub const SCHEMA_VERSION: i64 = MIGRATIONS.len() as i64;

/// Current schema version of `conn`.
pub fn version(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row("PRAGMA user_version", [], |r| r.get(0))?)
}

/// Brings `conn` to [`SCHEMA_VERSION`].
pub fn migrate(conn: &mut Connection) -> Result<()> {
    conn.execute_batch("PRAGMA foreign_keys = ON;")?;
    let current = version(conn)?;
    if current > SCHEMA_VERSION {
        return Err(StoreError::SchemaTooNew {
            found: current,
            supported: SCHEMA_VERSION,
        });
    }
    let tx = conn.transaction()?;
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(current.max(0) as usize) {
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", i as i64 + 1)?;
    }
    tx.commit()?;
    Ok(())
}
