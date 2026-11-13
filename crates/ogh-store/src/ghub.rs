//! Import / export of G HUB's `settings.db`.
//!
//! G HUB schema (observed):
//! ```sql
//! CREATE TABLE data(_id INTEGER PRIMARY KEY, _date_created datetime default current_timestamp,
//!                   file BLOB NOT NULL);
//! CREATE TABLE snapshots(_id INTEGER PRIMARY KEY, _date_created datetime default current_timestamp,
//!                        uuid TEXT NOT NULL, label TEXT NOT NULL, file BLOB NOT NULL);
//! ```
//! The last row of `data` holds the whole settings document as JSON.

use std::path::Path;

use ogh_model::settings_doc::{KEY_APPLICATIONS, KEY_CARDS, KEY_PERSISTENT_FEATURES, KEY_PROFILES};
use ogh_model::{Applications, CardCollection, CardFilter, GhubSettingsDocument, Profiles};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags};
use serde_json::Map;

use crate::{
    set_setting, upsert_application, upsert_card, upsert_profile, Result, Store, StoreError,
};

/// Keys of the G HUB document that map to typed tables instead of `settings`.
const ENTITY_KEYS: &[&str] = &[KEY_APPLICATIONS, KEY_CARDS, KEY_PROFILES];

/// Counts of what an import wrote.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ImportReport {
    /// Applications imported.
    pub applications: usize,
    /// Profiles imported.
    pub profiles: usize,
    /// Assignments imported (all profiles).
    pub assignments: usize,
    /// Cards imported.
    pub cards: usize,
    /// Other top-level keys stored as settings (persistent features included).
    pub settings: usize,
}

/// Reads the settings document from a G HUB `settings.db` (last `data` row),
/// opening it read-only.
pub fn read_ghub_document(path: impl AsRef<Path>) -> Result<GhubSettingsDocument> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    let bytes: Option<Vec<u8>> = {
        let mut stmt = conn.prepare("SELECT file FROM data ORDER BY rowid DESC LIMIT 1")?;
        let mut rows = stmt.query([])?;
        match rows.next()? {
            None => None,
            Some(row) => Some(match row.get_ref(0)? {
                ValueRef::Blob(b) => b.to_vec(),
                ValueRef::Text(t) => t.to_vec(),
                _ => return Err(StoreError::NoGhubData),
            }),
        }
    };
    let bytes = bytes.ok_or(StoreError::NoGhubData)?;
    let text = String::from_utf8(bytes)?;
    // Tolerate a UTF-8 BOM.
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    Ok(GhubSettingsDocument::from_json(text)?)
}

/// Writes `doc` (sparse form) as a new G HUB-format `settings.db` at
/// `path`, creating the `data`/`snapshots` tables if needed and appending a
/// `data` row.
pub fn write_ghub_settings_db(path: impl AsRef<Path>, doc: &GhubSettingsDocument) -> Result<()> {
    let conn = Connection::open(path)?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS data(_id INTEGER PRIMARY KEY,
             _date_created datetime default current_timestamp, file BLOB NOT NULL);
         CREATE TABLE IF NOT EXISTS snapshots(_id INTEGER PRIMARY KEY,
             _date_created datetime default current_timestamp,
             uuid TEXT NOT NULL, label TEXT NOT NULL, file BLOB NOT NULL);",
    )?;
    let json = serde_json::to_vec(&doc.to_ghub_value()?)?;
    conn.execute("INSERT INTO data (file) VALUES (?1)", [json])?;
    Ok(())
}

impl Store {
    /// Imports G HUB's `settings.db`, **replacing** the store contents.
    pub fn import_ghub_settings_db(&mut self, path: impl AsRef<Path>) -> Result<ImportReport> {
        let doc = read_ghub_document(path)?;
        self.import_ghub_document(&doc)
    }

    /// Imports a G HUB document, replacing the store contents, in one
    /// transaction.
    pub fn import_ghub_document(&mut self, doc: &GhubSettingsDocument) -> Result<ImportReport> {
        self.in_tx(|c| {
            c.execute_batch(
                "DELETE FROM assignments; DELETE FROM profiles; DELETE FROM applications;
                 DELETE FROM cards; DELETE FROM settings;",
            )?;
            let mut report = ImportReport::default();
            for app in &doc.applications.applications {
                upsert_application(c, app)?;
                report.applications += 1;
            }
            for p in &doc.profiles.profiles {
                upsert_profile(c, p)?;
                report.profiles += 1;
                report.assignments += p.assignments.len();
            }
            for card in &doc.cards.cards {
                upsert_card(c, card)?;
                report.cards += 1;
            }
            set_setting(
                c,
                KEY_PERSISTENT_FEATURES,
                &serde_json::to_value(&doc.persistent_features)?,
            )?;
            report.settings += 1;
            for (k, v) in &doc.other {
                set_setting(c, k, v)?;
                report.settings += 1;
            }
            Ok(report)
        })
    }

    /// Rebuilds a G HUB settings document from the store (serialise it with
    /// [`GhubSettingsDocument::to_ghub_value`] or [`write_ghub_settings_db`]).
    pub fn export_ghub_document(&self) -> Result<GhubSettingsDocument> {
        let mut other = Map::new();
        for (k, v) in self.list_settings()? {
            if k != KEY_PERSISTENT_FEATURES && !ENTITY_KEYS.contains(&k.as_str()) {
                other.insert(k, v);
            }
        }
        Ok(GhubSettingsDocument {
            applications: Applications {
                applications: self.list_applications()?,
            },
            cards: CardCollection {
                cards: self.list_cards(&CardFilter::default())?,
                filter: None,
            },
            profiles: Profiles {
                profiles: self.list_profiles()?,
            },
            persistent_features: self.persistent_features()?,
            other,
        })
    }
}
