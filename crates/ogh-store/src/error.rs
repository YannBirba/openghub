//! Store error type.

/// Errors of the store.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// SQLite failure.
    #[error("sqlite: {0}")]
    Sqlite(#[from] rusqlite::Error),
    /// JSON (de)serialisation failure.
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
    /// The G HUB `settings.db` has no row in its `data` table.
    #[error("G HUB settings.db contains no data row")]
    NoGhubData,
    /// The G HUB document is not valid UTF-8.
    #[error("G HUB settings document is not UTF-8: {0}")]
    InvalidUtf8(#[from] std::string::FromUtf8Error),
    /// The database was created by a newer Open G HUB.
    #[error("database schema version {found} is newer than supported {supported}")]
    SchemaTooNew {
        /// Version found.
        found: i64,
        /// Latest version known.
        supported: i64,
    },
    /// Referenced entity does not exist.
    #[error("{kind} `{id}` not found")]
    NotFound {
        /// Entity kind.
        kind: &'static str,
        /// Id.
        id: String,
    },
}

/// Result alias.
pub type Result<T, E = StoreError> = std::result::Result<T, E>;
