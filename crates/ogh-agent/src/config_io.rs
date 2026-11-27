//! Configuration import / export (Open G HUB extensions of the API).
//!
//! * `GET /ghub/import`: is G HUB's `settings.db` on this machine, and was
//!   its import already offered (the UI asks once, at first launch)?
//! * `SET /ghub/import {import}`: imports it (`true`) or declines (`false`);
//!   either way the offer is not made again.
//! * `SET /config/export {path}`: writes the whole configuration to a
//!   portable file (JSON, same on every platform).
//! * `SET /config/import {path}`: replaces the configuration with such a
//!   file, a raw G HUB settings document (JSON), or a G HUB `settings.db`.
//!
//! An import **replaces** the configuration, like G HUB's own first-run
//! migration; machine-specific keys (known devices, first-run marker, the
//! import offer) are kept.

use std::path::{Path, PathBuf};

use ogh_model::GhubSettingsDocument;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::agent::Inner;
use crate::error::{ApiError, ApiResult};
use crate::keys;

/// `format` of an exported file.
pub const FORMAT: &str = "open-g-hub-config";
/// Version of the exported file layout.
pub const VERSION: u32 = 1;
/// Setting: the G HUB import was offered (accepted or declined).
pub const GHUB_IMPORT_OFFERED: &str = "ghub_import_offered";

/// Settings that describe this machine, not the user's configuration:
/// never exported, kept across imports.
const MACHINE_KEYS: &[&str] = &[keys::KNOWN_DEVICES, keys::FIRST_RUN_VERSION, GHUB_IMPORT_OFFERED];

/// `GET /ghub/import`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GhubImportStatus {
    /// G HUB's settings were found.
    pub available: bool,
    /// Their path.
    pub path: String,
    /// The import was already offered (or done).
    pub offered: bool,
}

/// `SET /ghub/import`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GhubImportRequest {
    pub import: bool,
}

/// `SET /config/export` and `SET /config/import`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ConfigFileRequest {
    pub path: String,
}

/// Answer of an import: what was imported.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ImportResult {
    pub applications: usize,
    pub profiles: usize,
    pub cards: usize,
}

/// The portable file of `doc` (machine keys removed).
pub fn to_file(doc: &GhubSettingsDocument) -> Result<Vec<u8>, String> {
    let mut doc = doc.clone();
    for k in MACHINE_KEYS {
        doc.other.remove(*k);
    }
    let settings = doc.to_ghub_value().map_err(|e| e.to_string())?;
    let file = json!({
        "format": FORMAT,
        "version": VERSION,
        "generator": format!("Open G HUB {}", env!("CARGO_PKG_VERSION")),
        "settings": settings,
    });
    serde_json::to_vec_pretty(&file).map_err(|e| e.to_string())
}

/// Content of an importable file.
pub enum Source {
    /// A G HUB `settings.db` (SQLite).
    GhubDb,
    /// A settings document (exported file or raw G HUB JSON).
    Document(Box<GhubSettingsDocument>),
}

/// Reads an exported file, a raw G HUB settings JSON or detects a G HUB
/// `settings.db`.
pub fn parse(bytes: &[u8]) -> Result<Source, String> {
    if bytes.starts_with(b"SQLite format 3\0") {
        return Ok(Source::GhubDb);
    }
    let value: Value = serde_json::from_slice(bytes).map_err(|e| format!("not a configuration file: {e}"))?;
    let settings = match value.get("format").and_then(Value::as_str) {
        Some(FORMAT) => {
            let version = value.get("version").and_then(Value::as_u64).unwrap_or(0);
            if version > u64::from(VERSION) {
                return Err(format!("file version {version} is newer than this Open G HUB"));
            }
            value.get("settings").cloned().ok_or("no settings in the file")?
        }
        Some(other) => return Err(format!("unknown file format '{other}'")),
        None => value,
    };
    let doc = GhubSettingsDocument::from_json(&settings.to_string())
        .map_err(|e| format!("invalid settings: {e}"))?;
    if doc.applications.applications.is_empty() && doc.profiles.profiles.is_empty() {
        return Err("the file holds no application or profile".into());
    }
    Ok(Source::Document(Box::new(doc)))
}

impl Inner {
    /// `GET /ghub/import`.
    pub(crate) fn ghub_import_status(&self) -> GhubImportStatus {
        let path = crate::ghub_import::default_settings_path().filter(|p| p.is_file());
        GhubImportStatus {
            available: path.is_some(),
            path: path.map(|p| p.display().to_string()).unwrap_or_default(),
            offered: self
                .db
                .read(|c| c.setting::<bool>(GHUB_IMPORT_OFFERED))
                .unwrap_or(false),
        }
    }

    /// `SET /ghub/import`.
    pub(crate) async fn ghub_import(&self, req: GhubImportRequest) -> ApiResult<ImportResult> {
        let mut result = ImportResult::default();
        if req.import {
            let path = crate::ghub_import::default_settings_path()
                .filter(|p| p.is_file())
                .ok_or_else(|| ApiError::not_found("G HUB settings not found"))?;
            result = self.import_from(&path).await?;
        }
        self.db.write(|c| c.set_setting_value(GHUB_IMPORT_OFFERED, Value::Bool(true)));
        Ok(result)
    }

    /// `SET /config/export`.
    pub(crate) async fn export_config(&self, path: &str) -> ApiResult<PathBuf> {
        let path = PathBuf::from(path);
        let db = self.db.clone();
        let bytes = tokio::task::spawn_blocking(move || db.export_document())
            .await
            .map_err(|e| ApiError::runtime(e.to_string()))?
            .map_err(|e| ApiError::runtime(e.to_string()))
            .and_then(|doc| to_file(&doc).map_err(ApiError::runtime))?;
        let out = path.clone();
        tokio::task::spawn_blocking(move || std::fs::write(&out, bytes))
            .await
            .map_err(|e| ApiError::runtime(e.to_string()))?
            .map_err(|e| ApiError::runtime(format!("cannot write {}: {e}", path.display())))?;
        tracing::info!("configuration exported to {}", path.display());
        Ok(path)
    }

    /// `SET /config/import`, and the G HUB import.
    pub(crate) async fn import_from(&self, path: &Path) -> ApiResult<ImportResult> {
        let bytes = std::fs::read(path)
            .map_err(|e| ApiError::invalid_arg(format!("cannot read {}: {e}", path.display())))?;
        let source = parse(&bytes).map_err(ApiError::invalid_arg)?;
        let db = self.db.clone();
        let src = path.to_path_buf();
        let report = tokio::task::spawn_blocking(move || {
            db.replace_with(MACHINE_KEYS, |store| match source {
                Source::GhubDb => crate::ghub_import::import_copy(store, &src),
                Source::Document(doc) => Ok(store.import_ghub_document(&doc)?),
            })
        })
        .await
        .map_err(|e| ApiError::runtime(e.to_string()))?
        .map_err(|e| ApiError::runtime(e.to_string()))?;
        tracing::info!(?report, "configuration imported from {}", path.display());
        // Same defaults as a first run (desktop application, language…).
        crate::agent::first_run(&self.db);
        self.after_config_change().await;
        Ok(ImportResult {
            applications: report.applications,
            profiles: report.profiles,
            cards: report.cards,
        })
    }

    /// Broadcasts the new configuration and applies it to the devices.
    pub(crate) async fn after_config_change(&self) {
        if let Ok(p) = ogh_protocol::AnyPayload::pack(
            &crate::types::urls::applications(),
            &self.db.read(|c| c.applications()),
        ) {
            self.bus
                .publish(ogh_protocol::Broadcast::new(keys::PATH_APPLICATIONS, Some(p)));
        }
        let profiles = self.db.read(|c| ogh_model::Profiles {
            profiles: c.profiles.clone(),
        });
        if let Ok(p) = ogh_protocol::AnyPayload::pack(&crate::types::urls::profiles(), &profiles) {
            self.bus
                .publish(ogh_protocol::Broadcast::new(keys::PATH_PROFILES_UPDATE, Some(p)));
        }
        lock_engine_reset(self);
        self.refresh_active().await;
        self.apply_all().await;
    }
}

/// Forgets manual / paused profile choices that may not exist any more.
fn lock_engine_reset(inner: &Inner) {
    let mut s = crate::db::lock(&inner.engine);
    s.manual = None;
    s.paused = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> GhubSettingsDocument {
        let raw = json!({
            "applications": {"applications": [{"applicationId": "a1", "name": "APPLICATION_NAME_DESKTOP", "isDesktopApplication": true}]},
            "profiles": {"profiles": [{"id": "p1", "applicationId": "a1", "name": "PROFILE_NAME_DEFAULT", "activeForApplication": true, "assignments": []}]},
            "cards": {"cards": []},
            "language": "fr-FR",
            "devices/known": {"devices": []},
            "first_run_version": "0.1.0"
        });
        GhubSettingsDocument::from_json(&raw.to_string()).expect("sample")
    }

    #[test]
    fn export_round_trips_without_machine_keys() {
        let bytes = to_file(&sample()).expect("export");
        let text = String::from_utf8(bytes.clone()).expect("utf-8");
        assert!(text.contains(FORMAT));
        assert!(!text.contains("devices/known"));
        assert!(!text.contains("first_run_version"));
        let Source::Document(doc) = parse(&bytes).expect("parse") else {
            panic!("a document");
        };
        assert_eq!(doc.profiles.profiles.len(), 1);
        assert_eq!(doc.other.get("language"), Some(&json!("fr-FR")));
    }

    #[test]
    fn raw_ghub_json_and_sqlite_are_recognised() {
        let raw = sample().to_ghub_value().expect("value").to_string();
        assert!(matches!(parse(raw.as_bytes()), Ok(Source::Document(_))));
        assert!(matches!(parse(b"SQLite format 3\0rest"), Ok(Source::GhubDb)));
        assert!(parse(b"{\"format\":\"other\"}").is_err());
        assert!(parse(b"not json").is_err());
    }
}
