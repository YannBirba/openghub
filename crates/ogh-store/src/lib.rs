//! SQLite persistence for Open G HUB, with import/export of G HUB's
//! `settings.db`.
//!
//! G HUB keeps one big JSON document in `settings.db`; Open G HUB instead
//! stores normalised tables (applications, profiles, assignments, cards as
//! typed JSON, key/value settings) — a design choice, not an observation —
//! and converts from/to the G HUB document on import/export.
//!
//! [`Store`] wraps a single [`rusqlite::Connection`]; share it behind a
//! mutex if several tasks need it.

#![warn(missing_docs)]

mod error;
mod ghub;
pub mod schema;

use std::path::Path;

use ogh_model::{Application, Assignment, Card, CardFilter, PersistentFeatures, Profile};
use rusqlite::{params, Connection, OptionalExtension};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;

pub use rusqlite;
pub use error::{Result, StoreError};
pub use ghub::{read_ghub_document, write_ghub_settings_db, ImportReport};

/// Settings key holding the [`PersistentFeatures`] document.
pub const SETTING_PERSISTENT_FEATURES: &str = "persistent_features";

/// The Open G HUB database.
#[derive(Debug)]
pub struct Store {
    conn: Connection,
}

impl Store {
    /// Opens (creating if needed) and migrates the database at `path`.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Self::from_connection(Connection::open(path)?)
    }

    /// Opens a migrated in-memory database (tests, simulations).
    pub fn open_in_memory() -> Result<Self> {
        Self::from_connection(Connection::open_in_memory()?)
    }

    fn from_connection(mut conn: Connection) -> Result<Self> {
        schema::migrate(&mut conn)?;
        Ok(Self { conn })
    }

    /// Switches a file database to WAL journaling (`PRAGMA journal_mode =
    /// WAL`, persistent) with `synchronous = NORMAL`, the usual pairing for
    /// an application database written in small bursts. Returns the journal
    /// mode in effect (`memory` for in-memory databases).
    pub fn enable_wal(&self) -> Result<String> {
        let mode: String = self
            .conn
            .query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))?;
        self.conn.execute_batch("PRAGMA synchronous = NORMAL;")?;
        Ok(mode)
    }

    /// Refuses (`true`) or allows writes (`PRAGMA query_only`): writes then
    /// fail as on a read-only file (tests of write failures).
    pub fn set_query_only(&self, on: bool) -> Result<()> {
        self.conn.execute_batch(if on { "PRAGMA query_only = 1;" } else { "PRAGMA query_only = 0;" })?;
        Ok(())
    }

    /// Gives SQLite's page cache back (after reading the whole database:
    /// integrity check, loading the settings in memory).
    pub fn shrink_memory(&self) -> Result<()> {
        self.conn.execute_batch("PRAGMA shrink_memory;")?;
        Ok(())
    }

    /// `PRAGMA quick_check` finds no damage.
    pub fn quick_check(&self) -> Result<bool> {
        let r: String = self.conn.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
        Ok(r == "ok")
    }

    /// `PRAGMA integrity_check` (thorough, unlike [`Self::quick_check`])
    /// finds no damage.
    pub fn integrity_check(&self) -> Result<bool> {
        let r: String = self.conn.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
        Ok(r == "ok")
    }

    /// Path of the database file (`None` for an in-memory database).
    pub fn path(&self) -> Option<std::path::PathBuf> {
        self.conn.path().filter(|p| !p.is_empty()).map(std::path::PathBuf::from)
    }

    /// Writes a copy of the database to `path` (through a temporary file
    /// renamed over it) with `VACUUM INTO`: a consistent copy, WAL content
    /// included, without the checkpoint a plain file copy needs (that
    /// checkpoint failed with "database table is locked" right after the
    /// switch to WAL at the first start). Call it at open, once
    /// [`Self::quick_check`] passed.
    pub fn backup_to(&self, path: &Path) -> Result<()> {
        if self.conn.path().filter(|p| !p.is_empty()).is_none() {
            return Ok(()); // in-memory database
        }
        let tmp = path.with_extension("bak-tmp");
        let _ = std::fs::remove_file(&tmp);
        self.conn.execute("VACUUM INTO ?1", [tmp.to_string_lossy()])?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    /// Schema version of the open database.
    pub fn schema_version(&self) -> Result<i64> {
        schema::version(&self.conn)
    }

    /// Runs `f` inside a transaction (committed if `f` succeeds).
    fn in_tx<T>(&mut self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let tx = self.conn.transaction()?;
        let out = f(&tx)?;
        tx.commit()?;
        Ok(out)
    }

    // ---------------------------------------------------------------- applications

    /// All applications, in insertion order.
    pub fn list_applications(&self) -> Result<Vec<Application>> {
        query_json(
            &self.conn,
            "SELECT json FROM applications ORDER BY rowid",
            [],
        )
    }

    /// One application.
    pub fn get_application(&self, id: &str) -> Result<Option<Application>> {
        query_one_json(
            &self.conn,
            "SELECT json FROM applications WHERE id = ?1",
            [id],
        )
    }

    /// Inserts or replaces an application (keyed by [`Application::id`]).
    pub fn upsert_application(&self, app: &Application) -> Result<()> {
        upsert_application(&self.conn, app)
    }

    /// Deletes an application and its profiles; returns `false` if absent.
    ///
    /// HYPOTHESIS: removing an application in G HUB removes its profiles
    /// (they are unreachable otherwise).
    pub fn delete_application(&mut self, id: &str) -> Result<bool> {
        self.in_tx(|c| {
            c.execute("DELETE FROM profiles WHERE application_id = ?1", [id])?;
            Ok(c.execute("DELETE FROM applications WHERE id = ?1", [id])? > 0)
        })
    }

    // ---------------------------------------------------------------- profiles

    /// All profiles with their assignments, in insertion order.
    pub fn list_profiles(&self) -> Result<Vec<Profile>> {
        let mut profiles: Vec<Profile> =
            query_json(&self.conn, "SELECT json FROM profiles ORDER BY rowid", [])?;
        for p in &mut profiles {
            p.assignments = load_assignments(&self.conn, &p.id)?;
        }
        Ok(profiles)
    }

    /// Profiles of one application.
    pub fn profiles_for_application(&self, application_id: &str) -> Result<Vec<Profile>> {
        let mut profiles: Vec<Profile> = query_json(
            &self.conn,
            "SELECT json FROM profiles WHERE application_id = ?1 ORDER BY rowid",
            [application_id],
        )?;
        for p in &mut profiles {
            p.assignments = load_assignments(&self.conn, &p.id)?;
        }
        Ok(profiles)
    }

    /// One profile with its assignments.
    pub fn get_profile(&self, id: &str) -> Result<Option<Profile>> {
        let Some(mut p): Option<Profile> =
            query_one_json(&self.conn, "SELECT json FROM profiles WHERE id = ?1", [id])?
        else {
            return Ok(None);
        };
        p.assignments = load_assignments(&self.conn, id)?;
        Ok(Some(p))
    }

    /// Inserts or replaces a profile, replacing all its assignments.
    pub fn upsert_profile(&mut self, profile: &Profile) -> Result<()> {
        self.in_tx(|c| upsert_profile(c, profile))
    }

    /// Deletes a profile (and its assignments); returns `false` if absent.
    pub fn delete_profile(&self, id: &str) -> Result<bool> {
        Ok(self
            .conn
            .execute("DELETE FROM profiles WHERE id = ?1", [id])?
            > 0)
    }

    /// Makes `profile_id` the active profile of its application (and
    /// clears the flag on the application's other profiles).
    pub fn set_active_profile(&mut self, profile_id: &str) -> Result<()> {
        self.in_tx(|c| {
            let Some(mut profile): Option<Profile> =
                query_one_json(c, "SELECT json FROM profiles WHERE id = ?1", [profile_id])?
            else {
                return Err(StoreError::NotFound {
                    kind: "profile",
                    id: profile_id.into(),
                });
            };
            let siblings: Vec<Profile> = query_json(
                c,
                "SELECT json FROM profiles WHERE application_id = ?1 AND id <> ?2",
                [profile.application_id.as_str(), profile_id],
            )?;
            for mut s in siblings {
                if s.active_for_application {
                    s.active_for_application = false;
                    write_profile_row(c, &s)?;
                }
            }
            profile.active_for_application = true;
            write_profile_row(c, &profile)
        })
    }

    /// Assigns `card_id` to `slot_id` in a profile; returns the previous card.
    pub fn set_assignment(
        &mut self,
        profile_id: &str,
        slot_id: &str,
        card_id: &str,
    ) -> Result<Option<String>> {
        self.in_tx(|c| {
            let exists: Option<i64> = c
                .query_row("SELECT 1 FROM profiles WHERE id = ?1", [profile_id], |r| r.get(0))
                .optional()?;
            if exists.is_none() {
                return Err(StoreError::NotFound {
                    kind: "profile",
                    id: profile_id.into(),
                });
            }
            let previous: Option<String> = c
                .query_row(
                    "SELECT card_id FROM assignments WHERE profile_id = ?1 AND slot_id = ?2",
                    [profile_id, slot_id],
                    |r| r.get(0),
                )
                .optional()?;
            if previous.is_some() {
                c.execute(
                    "UPDATE assignments SET card_id = ?3 WHERE profile_id = ?1 AND slot_id = ?2",
                    [profile_id, slot_id, card_id],
                )?;
            } else {
                c.execute(
                    "INSERT INTO assignments (profile_id, slot_id, card_id, position)
                     VALUES (?1, ?2, ?3,
                       (SELECT COALESCE(MAX(position) + 1, 0) FROM assignments WHERE profile_id = ?1))",
                    [profile_id, slot_id, card_id],
                )?;
            }
            Ok(previous)
        })
    }

    /// Removes an assignment; returns the removed card.
    pub fn remove_assignment(&mut self, profile_id: &str, slot_id: &str) -> Result<Option<String>> {
        self.in_tx(|c| {
            let previous: Option<String> = c
                .query_row(
                    "SELECT card_id FROM assignments WHERE profile_id = ?1 AND slot_id = ?2",
                    [profile_id, slot_id],
                    |r| r.get(0),
                )
                .optional()?;
            c.execute(
                "DELETE FROM assignments WHERE profile_id = ?1 AND slot_id = ?2",
                [profile_id, slot_id],
            )?;
            Ok(previous)
        })
    }

    /// Profiles (ids) whose assignments reference `card_id`.
    pub fn profiles_using_card(&self, card_id: &str) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT DISTINCT profile_id FROM assignments WHERE card_id = ?1 ORDER BY profile_id",
        )?;
        let rows = stmt.query_map([card_id], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // ---------------------------------------------------------------- cards

    /// Cards matching `filter` (use `CardFilter::default()` for all), in
    /// insertion order.
    pub fn list_cards(&self, filter: &CardFilter) -> Result<Vec<Card>> {
        let mut cards: Vec<Card> =
            query_json(&self.conn, "SELECT json FROM cards ORDER BY rowid", [])?;
        cards.retain(|c| filter.matches(c));
        Ok(cards)
    }

    /// One card.
    pub fn get_card(&self, id: &str) -> Result<Option<Card>> {
        query_one_json(&self.conn, "SELECT json FROM cards WHERE id = ?1", [id])
    }

    /// Inserts or replaces a card.
    pub fn upsert_card(&self, card: &Card) -> Result<()> {
        upsert_card(&self.conn, card)
    }

    /// Deletes a card; returns `false` if absent. Assignments pointing to it
    /// are left untouched (the agent decides how to repair them).
    pub fn delete_card(&self, id: &str) -> Result<bool> {
        Ok(self.conn.execute("DELETE FROM cards WHERE id = ?1", [id])? > 0)
    }

    // ---------------------------------------------------------------- settings

    /// Raw JSON value of a setting.
    pub fn get_setting(&self, key: &str) -> Result<Option<Value>> {
        let text: Option<String> = self
            .conn
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()?;
        Ok(text.map(|t| serde_json::from_str(&t)).transpose()?)
    }

    /// Typed setting.
    pub fn get_setting_as<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        Ok(self
            .get_setting(key)?
            .map(serde_json::from_value)
            .transpose()?)
    }

    /// Stores a setting.
    pub fn set_setting<T: Serialize + ?Sized>(&self, key: &str, value: &T) -> Result<()> {
        set_setting(&self.conn, key, &serde_json::to_value(value)?)
    }

    /// Deletes a setting; returns `false` if absent.
    pub fn delete_setting(&self, key: &str) -> Result<bool> {
        Ok(self
            .conn
            .execute("DELETE FROM settings WHERE key = ?1", [key])?
            > 0)
    }

    /// All settings, sorted by key.
    pub fn list_settings(&self) -> Result<Vec<(String, Value)>> {
        let mut stmt = self
            .conn
            .prepare("SELECT key, value FROM settings ORDER BY key")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut out = Vec::new();
        for row in rows {
            let (k, v) = row?;
            out.push((k, serde_json::from_str(&v)?));
        }
        Ok(out)
    }

    /// Persistent features (empty if never set).
    pub fn persistent_features(&self) -> Result<PersistentFeatures> {
        Ok(self
            .get_setting_as(SETTING_PERSISTENT_FEATURES)?
            .unwrap_or_default())
    }

    /// Replaces the persistent features.
    pub fn set_persistent_features(&self, pf: &PersistentFeatures) -> Result<()> {
        self.set_setting(SETTING_PERSISTENT_FEATURES, pf)
    }
}

// -------------------------------------------------------------------- helpers

fn query_json<T: DeserializeOwned, P: rusqlite::Params>(
    conn: &Connection,
    sql: &str,
    params: P,
) -> Result<Vec<T>> {
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map(params, |r| r.get::<_, String>(0))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(serde_json::from_str(&row?)?);
    }
    Ok(out)
}

fn query_one_json<T: DeserializeOwned, P: rusqlite::Params>(
    conn: &Connection,
    sql: &str,
    params: P,
) -> Result<Option<T>> {
    let text: Option<String> = conn.query_row(sql, params, |r| r.get(0)).optional()?;
    Ok(text.map(|t| serde_json::from_str(&t)).transpose()?)
}

fn load_assignments(conn: &Connection, profile_id: &str) -> Result<Vec<Assignment>> {
    let mut stmt = conn.prepare(
        "SELECT slot_id, card_id FROM assignments WHERE profile_id = ?1 ORDER BY position",
    )?;
    let rows = stmt.query_map([profile_id], |r| {
        Ok(Assignment::new(
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
        ))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub(crate) fn upsert_application(conn: &Connection, app: &Application) -> Result<()> {
    conn.execute(
        "INSERT INTO applications (id, name, is_desktop, json) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(id) DO UPDATE SET name = ?2, is_desktop = ?3, json = ?4",
        params![
            app.id(),
            app.name,
            app.is_desktop(),
            serde_json::to_string(app)?
        ],
    )?;
    Ok(())
}

/// Writes the profile row (assignments excluded from its JSON).
fn write_profile_row(conn: &Connection, profile: &Profile) -> Result<()> {
    let mut stored = profile.clone();
    stored.assignments.clear();
    conn.execute(
        "INSERT INTO profiles (id, application_id, name, active_for_application, json)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(id) DO UPDATE SET application_id = ?2, name = ?3,
             active_for_application = ?4, json = ?5",
        params![
            profile.id,
            profile.application_id,
            profile.name,
            profile.active_for_application,
            serde_json::to_string(&stored)?
        ],
    )?;
    Ok(())
}

pub(crate) fn upsert_profile(conn: &Connection, profile: &Profile) -> Result<()> {
    write_profile_row(conn, profile)?;
    conn.execute(
        "DELETE FROM assignments WHERE profile_id = ?1",
        [&profile.id],
    )?;
    let mut stmt = conn.prepare(
        "INSERT INTO assignments (profile_id, slot_id, card_id, position) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(profile_id, slot_id) DO UPDATE SET card_id = ?3",
    )?;
    for (i, a) in profile.assignments.iter().enumerate() {
        stmt.execute(params![profile.id, a.slot_id, a.card_id, i as i64])?;
    }
    Ok(())
}

pub(crate) fn upsert_card(conn: &Connection, card: &Card) -> Result<()> {
    conn.execute(
        "INSERT INTO cards (id, attribute, application_id, profile_id, device_signature, json)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(id) DO UPDATE SET attribute = ?2, application_id = ?3, profile_id = ?4,
             device_signature = ?5, json = ?6",
        params![
            card.id,
            card.attribute.as_str(),
            card.application_id,
            card.profile_id,
            card.device_signature,
            serde_json::to_string(card)?
        ],
    )?;
    Ok(())
}

pub(crate) fn set_setting(conn: &Connection, key: &str, value: &Value) -> Result<()> {
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = ?2",
        params![key, serde_json::to_string(value)?],
    )?;
    Ok(())
}
