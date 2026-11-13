//! First-run import of G HUB's own `settings.db`.
//!
//! When Open G HUB starts with an empty settings database it looks for G
//! HUB's settings and imports them, so that the user's profiles (DPI,
//! lighting, assignments) are kept instead of being replaced by defaults.
//!
//! G HUB's file is **never written**: it is copied (with its `-wal` /
//! `-shm` companions, so a running G HUB holding the WAL does not get in
//! the way and committed-but-not-checkpointed changes are seen) into a
//! private temporary directory, and the copy is opened read-only.

use std::path::{Path, PathBuf};

use ogh_store::{ImportReport, Store};

use crate::error::AgentError;

/// Environment variable overriding the location of G HUB's `settings.db`.
pub const SETTINGS_ENV: &str = "OGH_GHUB_SETTINGS";

/// Where G HUB keeps its settings on this platform, if anywhere:
/// [`SETTINGS_ENV`] when set, otherwise
/// * Windows: `%LOCALAPPDATA%\LGHUB\settings.db` (observed);
/// * macOS: `~/Library/Application Support/LGHUB/settings.db`
///   (HYPOTHESIS: not verified on a Mac);
/// * other systems: none (G HUB does not exist there).
pub fn default_settings_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os(SETTINGS_ENV).filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(p));
    }
    #[cfg(windows)]
    {
        dirs::data_local_dir().map(|d| d.join("LGHUB").join("settings.db"))
    }
    #[cfg(target_os = "macos")]
    {
        dirs::data_dir().map(|d| d.join("LGHUB").join("settings.db"))
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        None
    }
}

/// Removes the temporary copy on every exit path.
struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_dir_all(&self.0) {
            tracing::debug!("cannot remove {}: {e}", self.0.display());
        }
    }
}

fn sidecar(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

/// Imports G HUB's `settings.db` at `src` into `store` through a private
/// copy; `src` is only ever read.
pub fn import_copy(store: &mut Store, src: &Path) -> Result<ImportReport, AgentError> {
    let dir = std::env::temp_dir().join(format!(
        "ogh-ghub-import-{}-{}",
        std::process::id(),
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::create_dir_all(&dir)?;
    let tmp = TempDir(dir);
    let copy = tmp.0.join("settings.db");
    std::fs::copy(src, &copy)?;
    for suffix in ["-wal", "-shm"] {
        let side = sidecar(src, suffix);
        if side.is_file() {
            std::fs::copy(&side, sidecar(&copy, suffix))?;
        }
    }
    Ok(store.import_ghub_settings_db(&copy)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidecar_names() {
        assert_eq!(
            sidecar(Path::new("/a/settings.db"), "-wal"),
            PathBuf::from("/a/settings.db-wal")
        );
    }
}
