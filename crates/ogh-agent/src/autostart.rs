//! Start with the session (`autolaunch` setting, G HUB's `autostart`): the
//! agent (with its notification-area icon) is registered to run at login,
//! as G HUB registers its own agent.
//!
//! * Windows: value `Open G HUB` of `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`;
//! * Linux: `~/.config/autostart/open-g-hub.desktop` (XDG autostart);
//! * macOS: not implemented yet (logged).

use std::path::PathBuf;

/// Name of the startup entry (used by the Windows and Linux backends).
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
const ENTRY: &str = "Open G HUB";

/// The agent executable to start.
fn agent_exe() -> Option<PathBuf> {
    std::env::current_exe().ok()
}

/// Registers (`true`) or removes (`false`) the startup entry.
pub fn set(enabled: bool) -> Result<(), String> {
    let exe = agent_exe().ok_or("agent path unknown")?;
    imp::set(enabled, &exe)
}

#[cfg(windows)]
mod imp {
    use std::path::Path;

    use windows_sys::Win32::System::Registry::{RegDeleteKeyValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};

    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const ERROR_FILE_NOT_FOUND: u32 = 2;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn set(enabled: bool, exe: &Path) -> Result<(), String> {
        let (key, name) = (wide(RUN), wide(super::ENTRY));
        // SAFETY: registry calls with NUL-terminated UTF-16 strings.
        let r = unsafe {
            if enabled {
                let data = wide(&format!("\"{}\"", exe.display()));
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    key.as_ptr(),
                    name.as_ptr(),
                    REG_SZ,
                    data.as_ptr().cast(),
                    (data.len() * 2) as u32,
                )
            } else {
                RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr())
            }
        };
        match r {
            0 => Ok(()),
            ERROR_FILE_NOT_FOUND if !enabled => Ok(()),
            e => Err(format!("registry error {e}")),
        }
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use std::path::Path;

    pub fn set(enabled: bool, exe: &Path) -> Result<(), String> {
        let dir = dirs::config_dir().ok_or("no config directory")?.join("autostart");
        let file = dir.join("open-g-hub.desktop");
        if !enabled {
            return match std::fs::remove_file(&file) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
                _ => Ok(()),
            };
        }
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let desktop = format!(
            "[Desktop Entry]\nType=Application\nName={}\nExec=\"{}\"\nX-GNOME-Autostart-enabled=true\n",
            super::ENTRY,
            exe.display()
        );
        std::fs::write(&file, desktop).map_err(|e| e.to_string())
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod imp {
    use std::path::Path;

    pub fn set(_enabled: bool, _exe: &Path) -> Result<(), String> {
        Err("start with the session is not implemented on this system yet".into())
    }
}
