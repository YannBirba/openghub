//! Detects Logitech G HUB running next to Open G HUB: its agent
//! (`lghub_agent.exe`) programs the same devices (button mapping, onboard
//! mode, lighting), so Open G HUB's assignments do not stick while it runs.

/// Whether G HUB's agent process is running (Windows; `false` elsewhere).
pub fn ghub_running() -> bool {
    imp::process_running("lghub_agent.exe")
}

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    };

    pub fn process_running(exe: &str) -> bool {
        // SAFETY: process snapshot walked with a correctly sized entry, then
        // closed.
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap == INVALID_HANDLE_VALUE || snap.is_null() {
                return false;
            }
            let mut entry: PROCESSENTRY32W = std::mem::zeroed();
            entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            let mut found = false;
            let mut ok = Process32FirstW(snap, &mut entry) != 0;
            while ok {
                let len = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(entry.szExeFile.len());
                if String::from_utf16_lossy(&entry.szExeFile[..len]).eq_ignore_ascii_case(exe) {
                    found = true;
                    break;
                }
                ok = Process32NextW(snap, &mut entry) != 0;
            }
            CloseHandle(snap);
            found
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn process_running(_exe: &str) -> bool {
        false
    }
}
