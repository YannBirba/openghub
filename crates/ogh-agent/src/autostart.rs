//! Start with the session (`autolaunch` setting, G HUB's `autostart`): the
//! agent (with its notification-area icon) is registered to run at login,
//! as G HUB registers its own agent.
//!
//! * Windows: value `Open G HUB` of `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`;
//! * Linux: `~/.config/autostart/open-g-hub.desktop` (XDG autostart);
//! * macOS: LaunchAgent `~/Library/LaunchAgents/io.github.yannbirba.openghub.plist`
//!   (`RunAtLoad`), read by launchd at login.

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

/// macOS LaunchAgent label (and file name).
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
const LAUNCH_AGENT: &str = "io.github.yannbirba.openghub";

/// The LaunchAgent property list starting `exe` at login.
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
fn launch_agent_plist(exe: &std::path::Path) -> String {
    let escape = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{LAUNCH_AGENT}</string>
    <key>ProgramArguments</key>
    <array>
        <string>{}</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>ProcessType</key>
    <string>Interactive</string>
</dict>
</plist>
"#,
        escape(&exe.display().to_string())
    )
}

#[cfg(target_os = "macos")]
mod imp {
    use std::path::Path;

    pub fn set(enabled: bool, exe: &Path) -> Result<(), String> {
        let home = std::env::var_os("HOME").ok_or("no home directory")?;
        let dir = Path::new(&home).join("Library/LaunchAgents");
        let file = dir.join(format!("{}.plist", super::LAUNCH_AGENT));
        if !enabled {
            return match std::fs::remove_file(&file) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
                _ => Ok(()),
            };
        }
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        std::fs::write(&file, super::launch_agent_plist(exe)).map_err(|e| e.to_string())
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
mod imp {
    use std::path::Path;

    pub fn set(_enabled: bool, _exe: &Path) -> Result<(), String> {
        Err("start with the session is not implemented on this system yet".into())
    }
}

#[cfg(test)]
mod tests {
    /// macOS: a LaunchAgent run at login, the path escaped for XML.
    #[test]
    fn launch_agent() {
        let p = super::launch_agent_plist(std::path::Path::new("/Applications/Open G HUB & co/ogh-agent"));
        assert!(p.contains("<string>io.github.yannbirba.openghub</string>"));
        assert!(p.contains("<string>/Applications/Open G HUB &amp; co/ogh-agent</string>"));
        assert!(p.contains("<key>RunAtLoad</key>\n    <true/>"));
    }
}
