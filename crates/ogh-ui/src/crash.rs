//! F-CRA-01, local version of G HUB's crash dialog (`#crash-handler-dialog`):
//! nothing is sent anywhere (no Sentry), the reference id points into the
//! logs instead.
//!
//! - UI crash: the panic hook leaves a marker next to the UI log
//!   (`ogh-ui.crash`, the crash time); the next start shows the dialog with
//!   reference `U-<time in hex>` (the panic line is in `ogh-ui.log`).
//! - Agent crash: the agent restarts itself (`OGH_CRASH_TIMES`) and keeps
//!   the crash, read with `GET /agent/crash` (reference `A-<time in hex>`,
//!   logged by the restarted agent).
//!
//! RESTART (G HUB reloads its window) acknowledges the crash and reloads
//! everything from the agent; "open logs" opens the logs folder.

use std::path::{Path, PathBuf};

/// Where the crash came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CrashSource {
    Ui,
    Agent,
}

/// The crash the dialog shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrashReport {
    pub source: CrashSource,
    /// Reference id shown and copied (`U-…` / `A-…`).
    pub reference_id: String,
}

/// Reference id of a UI crash at `time` (unix seconds).
pub fn ui_reference_id(time: u64) -> String {
    format!("U-{time:X}")
}

/// Crash marker of the UI whose log is `log`: same folder, `.crash`.
pub fn ui_marker_path(log: &Path) -> PathBuf {
    log.with_extension("crash")
}

/// Panic hook side: records the crash time (failures ignored, the process
/// is going away).
pub fn write_ui_marker(marker: &Path, time: u64) {
    if let Some(dir) = marker.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(marker, time.to_string());
}

/// The UI crash left by the previous run, if any.
pub fn read_ui_marker(marker: &Path) -> Option<CrashReport> {
    let text = std::fs::read_to_string(marker).ok()?;
    // An unreadable time still shows the dialog (with a zero reference).
    let time = text.trim().parse().unwrap_or(0);
    Some(CrashReport { source: CrashSource::Ui, reference_id: ui_reference_id(time) })
}

/// Removes the marker once the dialog was answered.
pub fn clear_ui_marker(marker: &Path) {
    let _ = std::fs::remove_file(marker);
}

/// Folder holding the agent log (`ogh-agent.log`): the agent writes it in
/// the user's data folder (`%LOCALAPPDATA%\OpenGHUB`,
/// `~/.local/share/OpenGHUB`).
pub fn agent_log_dir() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("XDG_DATA_HOME"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
    Some(base.join("OpenGHUB"))
}

/// Opens `dir` in the system's file manager (no wait).
pub fn open_folder(dir: &Path) -> std::io::Result<()> {
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(program).arg(dir).spawn().map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::{CrashSource, clear_ui_marker, read_ui_marker, ui_marker_path, write_ui_marker};

    #[test]
    fn ui_marker_round_trip() {
        let dir = std::env::temp_dir().join(format!("ogh-crash-test-{}", std::process::id()));
        let marker = ui_marker_path(&dir.join("ogh-ui.log"));
        assert_eq!(marker.file_name().and_then(|n| n.to_str()), Some("ogh-ui.crash"));
        assert_eq!(read_ui_marker(&marker), None, "no crash");
        write_ui_marker(&marker, 1_764_000_100);
        let r = read_ui_marker(&marker).unwrap();
        assert_eq!((r.source, r.reference_id.as_str()), (CrashSource::Ui, "U-69248164"));
        clear_ui_marker(&marker);
        assert_eq!(read_ui_marker(&marker), None, "shown once");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
