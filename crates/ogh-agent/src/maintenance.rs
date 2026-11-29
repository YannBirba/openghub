//! F-UPD-07: G HUB's `GET /updates/repair_configuration` and
//! `SET /updates/reset` (sent without payload by its renderer, the answer
//! is not read). Open G HUB has no update pipeline to repair, so both act
//! on its own settings database (never on G HUB's files):
//!
//! * repair: `PRAGMA integrity_check`, then the configuration is made
//!   consistent again: profiles of missing applications removed,
//!   assignments and lighting cards pointing to missing cards cleared,
//!   every application given a (single) active profile, the desktop
//!   application recreated. Built-in cards are synthesized on demand, never
//!   stored, so they cannot go missing;
//! * reset: the database is copied aside (`settings.db.reset-<unix time>`),
//!   then everything goes back to the first-run defaults (the known devices
//!   and the G HUB import offer are kept).
//!
//! Also `GET /agent/diagnostics` (Open G HUB extension, F-UPD-08): the
//! paths the hidden debug block of the About tab shows.

use serde::Serialize;
use serde_json::Value;

use crate::agent::Inner;
use crate::db::Cache;
use crate::error::{ApiError, ApiResult};
use crate::keys;

/// What a repair found and fixed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RepairReport {
    /// `PRAGMA integrity_check` passed. When it did not, nothing is
    /// changed: the next start restores the backup (F-SET-10).
    pub integrity: bool,
    pub removed_profiles: usize,
    pub removed_assignments: usize,
    pub cleared_lighting_cards: usize,
    /// Profiles created or made active (applications without one).
    pub restored_profiles: usize,
}

impl RepairReport {
    fn changed(&self) -> bool {
        self.removed_profiles + self.removed_assignments + self.cleared_lighting_cards + self.restored_profiles > 0
    }
}

/// Makes the cached configuration consistent; `known` says whether a card
/// id that is not stored still exists (built-in or bundled default card).
pub(crate) fn repair_cache(c: &mut Cache, known: impl Fn(&str) -> bool, report: &mut RepairReport) {
    let exists = |c: &Cache, id: &str| id.is_empty() || c.card(id).is_some() || known(id);
    // Profiles whose application is gone.
    let stray: Vec<String> = c
        .profiles
        .iter()
        .filter(|p| c.app(&p.application_id).is_none())
        .map(|p| p.id.clone())
        .collect();
    for id in stray {
        c.remove_profile(&id);
        report.removed_profiles += 1;
    }
    // Assignments and lighting cards pointing to missing cards.
    let ids: Vec<String> = c.profiles.iter().map(|p| p.id.clone()).collect();
    for id in ids {
        let Some(p) = c.profile(&id) else { continue };
        let orphans: Vec<String> = p
            .assignments
            .iter()
            .filter(|a| !exists(c, &a.card_id))
            .map(|a| a.slot_id.clone())
            .collect();
        let lighting = !exists(c, &p.lighting_card);
        let sync = !exists(c, &p.sync_lighting_card);
        if orphans.is_empty() && !lighting && !sync {
            continue;
        }
        let Some(p) = c.profile_mut(&id) else { continue };
        for slot in &orphans {
            p.unassign(slot);
        }
        report.removed_assignments += orphans.len();
        if lighting {
            p.lighting_card.clear();
            report.cleared_lighting_cards += 1;
        }
        if sync {
            p.sync_lighting_card.clear();
            report.cleared_lighting_cards += 1;
        }
    }
    // Every application has a profile, exactly one of them active.
    let apps: Vec<String> = c.apps.iter().map(|a| a.id().to_owned()).collect();
    for app in apps {
        let mine: Vec<(String, bool)> = c
            .profiles
            .iter()
            .filter(|p| p.application_id == app)
            .map(|p| (p.id.clone(), p.active_for_application))
            .collect();
        let active = match mine.as_slice() {
            [] => {
                let mut p = crate::api::default_profile(&app);
                p.active_for_application = true;
                let id = p.id.clone();
                c.upsert_profile(p);
                report.restored_profiles += 1;
                id
            }
            [..] if mine.iter().filter(|(_, a)| *a).count() == 1 => continue,
            [..] => {
                report.restored_profiles += 1;
                mine.iter().find(|(_, a)| *a).unwrap_or(&mine[0]).0.clone()
            }
        };
        let _ = c.set_active_for_application(&active);
    }
}

/// Copy of the settings database made by a reset, next to it.
pub(crate) fn reset_backup_path(db: &std::path::Path, unix: u64) -> std::path::PathBuf {
    db.with_extension(format!("db.reset-{unix}"))
}

/// Settings a reset keeps: they describe the machine, not the user's setup.
const RESET_KEEPS: &[&str] = &[keys::KNOWN_DEVICES, crate::config_io::GHUB_IMPORT_OFFERED];

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl Inner {
    /// `GET /updates/repair_configuration`.
    pub(crate) async fn repair_configuration(&self) -> ApiResult<RepairReport> {
        let db = self.db.clone();
        let integrity = tokio::task::spawn_blocking(move || -> Result<bool, ApiError> {
            db.flush_now().map_err(|e| ApiError::runtime(e.to_string()))?;
            db.with_store(|s| s.integrity_check()).map_err(|e| ApiError::runtime(e.to_string()))
        })
        .await
        .map_err(|e| ApiError::runtime(e.to_string()))??;
        let mut report = RepairReport { integrity, ..Default::default() };
        if !integrity {
            tracing::error!("settings database damaged: restored from the backup at the next start");
            return Ok(report);
        }
        self.db.write(|c| repair_cache(c, |id| crate::api::builtin_or_default(id).is_some(), &mut report));
        let apps = self.db.read(|c| c.apps.len());
        crate::agent::first_run(&self.db);
        report.restored_profiles += self.db.read(|c| c.apps.len()) - apps;
        tracing::info!(?report, "configuration repaired");
        if report.changed() {
            self.db.flush().await;
            self.after_config_change().await;
        }
        Ok(report)
    }

    /// `SET /updates/reset`: returns the backup's path (empty for an
    /// in-memory database).
    pub(crate) async fn reset_configuration(&self) -> ApiResult<String> {
        let db = self.db.clone();
        let backup = tokio::task::spawn_blocking(move || -> Result<String, ApiError> {
            let err = |e: &dyn std::fmt::Display| ApiError::runtime(e.to_string());
            db.flush_now().map_err(|e| err(&e))?;
            let backup = db.with_store(|s| -> Result<Option<std::path::PathBuf>, ogh_store::StoreError> {
                let Some(path) = s.path() else { return Ok(None) };
                let out = reset_backup_path(&path, now_unix());
                s.backup_to(&out)?;
                Ok(Some(out))
            });
            // No copy, no reset.
            let backup = backup.map_err(|e| err(&e))?;
            db.replace_with(RESET_KEEPS, |store| {
                Ok(store.import_ghub_document(&ogh_model::GhubSettingsDocument::default())?)
            })
            .map_err(|e| err(&e))?;
            Ok(backup.map(|p| p.display().to_string()).unwrap_or_default())
        })
        .await
        .map_err(|e| ApiError::runtime(e.to_string()))??;
        tracing::warn!("configuration reset to the defaults (backup: {backup})");
        crate::agent::first_run(&self.db);
        self.db.flush().await;
        self.after_config_change().await;
        Ok(backup)
    }

    /// `GET /agent/diagnostics`.
    pub(crate) fn diagnostics(&self) -> Value {
        let settings = self.db.with_store(|s| s.path()).map(|p| p.display().to_string()).unwrap_or_default();
        serde_json::json!({
            "version": env!("CARGO_PKG_VERSION"),
            "settingsPath": settings,
            "agentLogPath": crate::logs::agent_log_path().map(|p| p.display().to_string()).unwrap_or_default(),
            "uiLogPath": crate::logs::ui_log_path().display().to_string(),
            "deviceCount": self.device_infos().len(),
            "os": format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
            "devices": self
                .device_infos()
                .iter()
                .map(|d| format!("{} ({}, pid {:04X}, {}, firmware {})", d.display_name, d.device_model, d.pid, d.connection_type, d.firmware_name))
                .collect::<Vec<_>>(),
            "recentErrors": crate::error::recent_errors().into_iter().rev().take(15).collect::<Vec<_>>(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{repair_cache, reset_backup_path, RepairReport};
    use crate::db::Cache;
    use ogh_model::{Application, Assignment, Card, Profile};

    fn cache() -> Cache {
        let mut c = Cache::default();
        c.upsert_app(Application { application_id: "a".into(), database_id: "a".into(), ..Default::default() });
        c.upsert_card(Card { id: "kept".into(), ..Default::default() });
        c.upsert_profile(Profile {
            id: "p".into(),
            application_id: "a".into(),
            active_for_application: true,
            assignments: vec![Assignment::new("s1", "kept"), Assignment::new("s2", "gone"), Assignment::new("s3", "builtin")],
            sync_lighting_card: "gone-too".into(),
            ..Default::default()
        });
        c
    }

    #[test]
    fn orphans_are_purged_and_sound_entries_kept() {
        let mut c = cache();
        c.upsert_profile(Profile { id: "stray".into(), application_id: "nope".into(), ..Default::default() });
        let mut r = RepairReport::default();
        repair_cache(&mut c, |id| id == "builtin", &mut r);
        assert_eq!((r.removed_profiles, r.removed_assignments, r.cleared_lighting_cards), (1, 1, 1));
        let p = c.profile("p").unwrap();
        let slots: Vec<_> = p.assignments.iter().map(|a| a.slot_id.as_str()).collect();
        assert_eq!(slots, ["s1", "s3"]);
        assert!(p.sync_lighting_card.is_empty() && p.active_for_application);
        assert!(c.profile("stray").is_none());
    }

    #[test]
    fn a_sound_configuration_is_unchanged() {
        let mut c = cache();
        c.profile_mut("p").unwrap().assignments.retain(|a| a.card_id != "gone");
        c.profile_mut("p").unwrap().sync_lighting_card.clear();
        let before = (c.profiles.clone(), c.cards.clone());
        let mut r = RepairReport::default();
        repair_cache(&mut c, |id| id == "builtin", &mut r);
        assert!(!r.changed());
        assert_eq!((c.profiles.clone(), c.cards.clone()), before);
    }

    #[test]
    fn applications_get_one_active_profile() {
        let mut c = cache();
        c.upsert_app(Application { application_id: "b".into(), database_id: "b".into(), ..Default::default() });
        c.profile_mut("p").unwrap().active_for_application = false;
        let mut r = RepairReport::default();
        repair_cache(&mut c, |_| true, &mut r);
        assert_eq!(r.restored_profiles, 2);
        assert!(c.profile("p").unwrap().active_for_application);
        assert!(c.profile("b").is_some_and(|p| p.active_for_application));
    }

    #[test]
    fn reset_backup_sits_next_to_the_database() {
        let p = reset_backup_path(std::path::Path::new("/x/settings.db"), 42);
        assert_eq!(p, std::path::Path::new("/x/settings.db.reset-42"));
    }
}
