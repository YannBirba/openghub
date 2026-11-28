//! Foreground application on GNOME (Wayland and X11): GNOME Shell offers no
//! API for it, so a small Shell extension reports the focused window's
//! process id to the agent over D-Bus (the `org.openghub.Focus` service of
//! [`crate::kwin`]).
//!
//! The agent installs the extension in
//! `~/.local/share/gnome-shell/extensions/` and adds it to
//! `org.gnome.shell enabled-extensions` (`gsettings`). GNOME loads a newly
//! installed extension at the next login on Wayland; it then reports the
//! focus at once, on every change, and whenever the agent (re)starts.

use std::path::{Path, PathBuf};

use crate::foreground::{ForegroundCallback, ForegroundMonitor};
use crate::kwin::{watch_with, Reporter};

/// Extension uuid.
pub(crate) const UUID: &str = "openghub-focus@openghub";

/// GNOME versions the extension is known to run on (GNOME 45+: ES
/// modules). GNOME refuses an extension whose `shell-version` does not list
/// its own major version (state OUT_OF_DATE, seen with GNOME 51 on Fedora
/// 45), so the running version is added too: the extension only uses
/// `global.display` and `Gio.DBus`, stable since GNOME 45.
const SHELL_VERSIONS: std::ops::RangeInclusive<u32> = 45..=51;

/// `metadata.json` for GNOME Shell `running` (major version), if known.
pub(crate) fn metadata(running: Option<u32>) -> String {
    let newest = running.map_or(*SHELL_VERSIONS.end(), |r| r.max(*SHELL_VERSIONS.end()));
    let versions: Vec<String> = (*SHELL_VERSIONS.start()..=newest).map(|v| format!("\"{v}\"")).collect();
    format!(
        r#"{{
  "uuid": "{UUID}",
  "name": "Open G HUB focus",
  "description": "Tells Open G HUB which application is in front, for its automatic profiles.",
  "shell-version": [{}],
  "url": "https://github.com/YannBirba/openghub"
}}
"#,
        versions.join(", ")
    )
}

/// Major version in `gnome-shell --version` output (`GNOME Shell 51.1`).
fn parse_shell_version(text: &str) -> Option<u32> {
    text.split_whitespace().last()?.split('.').next()?.parse().ok()
}

/// Major version of the installed GNOME Shell.
fn shell_version() -> Option<u32> {
    let out = std::process::Command::new("gnome-shell").arg("--version").output().ok()?;
    parse_shell_version(&String::from_utf8_lossy(&out.stdout))
}

/// `extension.js`.
pub(crate) const EXTENSION: &str = r#"import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

const NAME = 'org.openghub.Focus';

export default class OpenGHubFocus extends Extension {
    enable() {
        this._focus = global.display.connect('notify::focus-window', () => this._report());
        // The agent may start after the Shell: report when it appears.
        this._watch = Gio.bus_watch_name(Gio.BusType.SESSION, NAME, Gio.BusNameWatcherFlags.NONE,
            () => this._report(), null);
        this._report();
    }

    disable() {
        if (this._focus)
            global.display.disconnect(this._focus);
        if (this._watch)
            Gio.bus_unwatch_name(this._watch);
        this._focus = null;
        this._watch = null;
    }

    _report() {
        const w = global.display.focus_window;
        const pid = w ? w.get_pid() : 0;
        Gio.DBus.session.call(NAME, '/Focus', NAME, 'Activated', new GLib.Variant('(i)', [pid]),
            null, Gio.DBusCallFlags.NO_AUTO_START, -1, null, null);
    }
}
"#;

/// Writes the extension under `extensions_dir` (unchanged files are left
/// alone); `true` when something was written.
pub(crate) fn install(extensions_dir: &Path) -> std::io::Result<bool> {
    let dir = extensions_dir.join(UUID);
    std::fs::create_dir_all(&dir)?;
    let mut wrote = false;
    let metadata = metadata(shell_version());
    for (name, text) in [("metadata.json", metadata.as_str()), ("extension.js", EXTENSION)] {
        let path = dir.join(name);
        if std::fs::read_to_string(&path).ok().as_deref() != Some(text) {
            std::fs::write(&path, text)?;
            wrote = true;
        }
    }
    Ok(wrote)
}

/// `gsettings get org.gnome.shell enabled-extensions` value with [`UUID`]
/// added (`None`: already there or unreadable).
pub(crate) fn with_extension(list: &str) -> Option<String> {
    let list = list.trim();
    let inner = list.strip_prefix("@as ").unwrap_or(list).strip_prefix('[')?.strip_suffix(']')?.trim();
    let mut items: Vec<String> = inner
        .split(',')
        .map(|s| s.trim().trim_matches(|c| c == '\'' || c == '"').to_owned())
        .filter(|s| !s.is_empty())
        .collect();
    if items.iter().any(|s| s == UUID) {
        return None;
    }
    items.push(UUID.to_owned());
    Some(format!("[{}]", items.iter().map(|s| format!("'{s}'")).collect::<Vec<_>>().join(", ")))
}

/// Adds the extension to GNOME's enabled extensions (`gsettings`).
fn enable() -> Result<(), String> {
    let out = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.shell", "enabled-extensions"])
        .output()
        .map_err(|e| format!("gsettings: {e}"))?;
    let Some(list) = with_extension(&String::from_utf8_lossy(&out.stdout)) else { return Ok(()) };
    let ok = std::process::Command::new("gsettings")
        .args(["set", "org.gnome.shell", "enabled-extensions", &list])
        .status()
        .map_err(|e| format!("gsettings: {e}"))?
        .success();
    if ok { Ok(()) } else { Err("gsettings refused the extension list".into()) }
}

fn extensions_dir() -> Option<PathBuf> {
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
    Some(data.join("gnome-shell/extensions"))
}

/// Installs and enables the extension, then serves its reports.
pub(crate) fn watch(callback: ForegroundCallback) -> Result<ForegroundMonitor, (String, ForegroundCallback)> {
    let Some(dir) = extensions_dir() else { return Err(("no home directory".into(), callback)) };
    let fresh = match install(&dir) {
        Ok(fresh) => fresh,
        Err(e) => return Err((format!("cannot install the GNOME Shell extension: {e}"), callback)),
    };
    if let Err(e) = enable() {
        tracing::warn!("GNOME Shell extension not enabled: {e}");
    }
    if fresh {
        // GNOME loads it at the next login: this session keeps the
        // fallback (X11 windows).
        return Err((
            format!("GNOME Shell extension {UUID} installed: native Wayland windows are followed after the next login"),
            callback,
        ));
    }
    watch_with(Reporter::GnomeExtension, callback)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enabled_extensions_list() {
        assert_eq!(with_extension("@as []").as_deref(), Some("['openghub-focus@openghub']"));
        assert_eq!(
            with_extension("['dash-to-dock@micxgx.gmail.com', 'appindicatorsupport@rgcjonas.gmail.com']\n").as_deref(),
            Some("['dash-to-dock@micxgx.gmail.com', 'appindicatorsupport@rgcjonas.gmail.com', 'openghub-focus@openghub']")
        );
        assert_eq!(with_extension("['openghub-focus@openghub']"), None, "already enabled");
        assert_eq!(with_extension("garbage"), None);
    }

    /// GNOME 51 (Fedora 45) refused the extension listing 45–50; a newer
    /// GNOME gets its own version listed.
    #[test]
    fn shell_versions() {
        assert_eq!(parse_shell_version("GNOME Shell 51.1\n"), Some(51));
        assert_eq!(parse_shell_version("GNOME Shell 47.beta"), Some(47));
        assert_eq!(parse_shell_version(""), None);
        let versions = |m: &str| -> Vec<String> {
            let v: serde_json::Value = serde_json::from_str(m).unwrap();
            v["shell-version"].as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_owned()).collect()
        };
        assert_eq!(versions(&metadata(None)).first().map(String::as_str), Some("45"));
        assert_eq!(versions(&metadata(None)).last().map(String::as_str), Some("51"));
        assert_eq!(versions(&metadata(Some(53))).last().map(String::as_str), Some("53"));
        assert_eq!(versions(&metadata(Some(46))).last().map(String::as_str), Some("51"));
    }

    #[test]
    fn extension_files() {
        let dir = std::env::temp_dir().join(format!("ogh-gnome-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(install(&dir).unwrap(), "first install writes");
        assert!(!install(&dir).unwrap(), "unchanged files are left alone");
        let meta: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join(UUID).join("metadata.json")).unwrap()).unwrap();
        assert_eq!(meta["uuid"], UUID);
        assert!(meta["shell-version"].as_array().unwrap().iter().any(|v| v == "51"));
        let js = std::fs::read_to_string(dir.join(UUID).join("extension.js")).unwrap();
        assert!(js.contains("'Activated'") && js.contains("org.openghub.Focus") && js.contains("get_pid()"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
