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
    /// File operation (backups).
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    /// Referenced entity does not exist.
    #[error("{kind} `{id}` not found")]
    NotFound {
        /// Entity kind.
        kind: &'static str,
        /// Id.
        id: String,
    },
}

impl StoreError {
    fn sqlite_code(&self) -> Option<rusqlite::ErrorCode> {
        match self {
            Self::Sqlite(rusqlite::Error::SqliteFailure(e, _)) => Some(e.code),
            _ => None,
        }
    }

    /// The database file is damaged (or not a database).
    pub fn is_corrupt(&self) -> bool {
        matches!(
            self.sqlite_code(),
            Some(rusqlite::ErrorCode::DatabaseCorrupt | rusqlite::ErrorCode::NotADatabase)
        )
    }

    /// The file cannot be written for lack of rights (read-only file or
    /// folder, permission denied).
    pub fn is_permission(&self) -> bool {
        matches!(
            self.sqlite_code(),
            Some(
                rusqlite::ErrorCode::ReadOnly
                    | rusqlite::ErrorCode::PermissionDenied
                    | rusqlite::ErrorCode::CannotOpen
                    | rusqlite::ErrorCode::AuthorizationForStatementDenied
            )
        ) || matches!(self, Self::Io(e) if e.kind() == std::io::ErrorKind::PermissionDenied)
    }

    /// The disk is full.
    pub fn is_disk_full(&self) -> bool {
        matches!(self.sqlite_code(), Some(rusqlite::ErrorCode::DiskFull))
    }
}

/// Result alias.
pub type Result<T, E = StoreError> = std::result::Result<T, E>;
