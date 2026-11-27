//! F-UPD-07: repair / reset of the configuration from the settings page
//! (the agent's `/updates/repair_configuration` and `/updates/reset`), and
//! F-UPD-08: the debug block of the About tab, opened by Shift+click on the
//! version (G HUB's gesture). It shows diagnostics only: no update channel,
//! password or token (nothing goes to Logitech's cloud).

use gpui_kit::*;
use ogh_protocol::Verb;
use serde_json::{Value, json};

use crate::app::{LoggingState, NoticeKind, OpenGHubApp};
use crate::i18n::t_args;

/// What `GET /agent/diagnostics` answers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diagnostics {
    pub version: String,
    pub settings_path: String,
    pub agent_log_path: String,
    pub ui_log_path: String,
    pub device_count: u64,
}

impl Diagnostics {
    pub fn parse(v: &Value) -> Self {
        let s = |k: &str| v[k].as_str().unwrap_or_default().to_owned();
        Self {
            version: s("version"),
            settings_path: s("settingsPath"),
            agent_log_path: s("agentLogPath"),
            ui_log_path: s("uiLogPath"),
            device_count: v["deviceCount"].as_u64().unwrap_or(0),
        }
    }
}

/// A toast: translation key and its arguments.
pub type Message = (&'static str, Vec<(&'static str, String)>);

/// Toast of a repair answer.
pub fn repair_message(v: &Value) -> Message {
    if v["integrity"] != true {
        return ("OGH_REPAIR_DAMAGED", Vec::new());
    }
    let n = |k: &str| v[k].as_u64().unwrap_or(0);
    let fixed = n("removedProfiles") + n("removedAssignments") + n("clearedLightingCards") + n("restoredProfiles");
    if fixed == 0 {
        ("OGH_REPAIR_NOTHING", Vec::new())
    } else {
        ("OGH_REPAIR_DONE", vec![("COUNT", fixed.to_string())])
    }
}

/// `VmRSS` of a `/proc/<pid>/status` text, in bytes.
#[cfg(any(target_os = "linux", test))]
pub fn rss_from_proc_status(status: &str) -> Option<u64> {
    let line = status.lines().find(|l| l.starts_with("VmRSS:"))?;
    let kib: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kib * 1024)
}

/// Memory of this process (resident set / working set), when known.
pub fn process_memory_bytes() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        rss_from_proc_status(&std::fs::read_to_string("/proc/self/status").ok()?)
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        let mut c: PROCESS_MEMORY_COUNTERS = unsafe { std::mem::zeroed() };
        let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        c.cb = size;
        // SAFETY: valid pseudo handle and a correctly sized out structure.
        let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, size) } != 0;
        ok.then_some(c.WorkingSetSize as u64)
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        None
    }
}

/// `12.3 MiB`.
pub fn format_mib(bytes: u64) -> String {
    format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0))
}

/// Shift+click on the version opens / closes the debug block; a plain
/// click does nothing.
pub fn debug_toggle(open: bool, shift: bool) -> bool {
    if shift { !open } else { open }
}

impl OpenGHubApp {
    /// Runs a maintenance request, then toasts its outcome and reloads.
    fn maintenance_call(
        &mut self,
        verb: Verb,
        path: &'static str,
        done: fn(&Value) -> Message,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.agent.clone() else { return };
        cx.spawn(async move |this, cx| {
            let body = (verb == Verb::Set).then(|| json!({}));
            let resp = cx.background_spawn(async move { client.request(verb, path, body) }).await;
            let _ = this.update(cx, |this, cx| {
                let code = resp.code();
                if code.is_success() {
                    let v = resp.payload.map(|p| p.to_value()).unwrap_or(Value::Null);
                    let (key, args) = done(&v);
                    let args: Vec<(&str, &str)> = args.iter().map(|(k, v)| (*k, v.as_str())).collect();
                    let kind = if key == "OGH_REPAIR_DAMAGED" { NoticeKind::Warning } else { NoticeKind::Success };
                    this.push_toast(t_args(key, &args), kind, cx);
                } else {
                    this.push_toast(t_args("OGH_AGENT_WRITE_FAILED", &[("CODE", code.as_str())]), NoticeKind::Warning, cx);
                }
                this.refresh_from_agent(cx);
            });
        })
        .detach();
    }

    /// F-UPD-07: checks the settings database and fixes the configuration.
    pub fn repair_configuration(&mut self, cx: &mut Context<Self>) {
        self.maintenance_call(Verb::Get, "/updates/repair_configuration", repair_message, cx);
    }

    /// F-UPD-07: copies the settings aside, then back to the defaults.
    pub fn reset_configuration(&mut self, cx: &mut Context<Self>) {
        self.maintenance_call(
            Verb::Set,
            "/updates/reset",
            |v| ("OGH_RESET_DONE", vec![("PATH", v["backupPath"].as_str().unwrap_or_default().to_owned())]),
            cx,
        );
    }

    /// F-UPD-08: click on the version; Shift opens the debug block, whose
    /// diagnostics are read then.
    pub fn version_clicked(&mut self, shift: bool, cx: &mut Context<Self>) {
        let open = debug_toggle(self.debug_open, shift);
        if open == self.debug_open {
            return;
        }
        self.debug_open = open;
        cx.notify();
        if !open {
            return;
        }
        let Some(client) = self.agent.clone() else { return };
        cx.spawn(async move |this, cx| {
            let resp = cx.background_spawn(async move { client.get("/agent/diagnostics") }).await;
            let d = resp.payload.map(|p| Diagnostics::parse(&p.to_value()));
            let _ = this.update(cx, |this, cx| {
                this.diagnostics = d;
                cx.notify();
            });
        })
        .detach();
    }

    /// F-UPD-08: log level (normal / detailed) through F-SET-07's route.
    pub fn set_detailed_logging(&mut self, on: bool, cx: &mut Context<Self>) {
        if matches!(self.logging, LoggingState::Archiving) {
            return;
        }
        self.logging = if on { LoggingState::Enabled } else { LoggingState::Disabled };
        let action = if on { "ENABLE" } else { "DISABLE" };
        self.agent_call(
            Verb::Set,
            "/logging/ghub_backend/trigger",
            json!({ "action": action, "agentLogsArchivePath": "", "agentLogsPaths": [] }),
            cx,
        );
        cx.notify();
    }
}

/// Diagnostic rows shown in the debug block: `(label key, value)`.
pub fn debug_rows(d: Option<&Diagnostics>, ui_devices: usize, memory: Option<u64>) -> Vec<(&'static str, String)> {
    let d = d.cloned().unwrap_or_default();
    let or_dash = |s: String| if s.is_empty() { "—".to_owned() } else { s };
    vec![
        ("OGH_DEBUG_UI_VERSION", env!("CARGO_PKG_VERSION").to_owned()),
        ("OGH_DEBUG_AGENT_VERSION", or_dash(d.version)),
        ("OGH_DEBUG_SETTINGS_PATH", or_dash(d.settings_path)),
        ("OGH_DEBUG_AGENT_LOG", or_dash(d.agent_log_path)),
        ("OGH_DEBUG_UI_LOG", or_dash(d.ui_log_path)),
        ("OGH_DEBUG_DEVICES", format!("{} ({})", ui_devices, d.device_count)),
        ("OGH_DEBUG_UI_MEMORY", memory.map(format_mib).unwrap_or_else(|| "—".to_owned())),
    ]
}

#[cfg(test)]
mod tests {
    use super::{Diagnostics, debug_rows, debug_toggle, format_mib, repair_message, rss_from_proc_status};
    use serde_json::json;

    #[test]
    fn repair_answers_become_messages() {
        assert_eq!(repair_message(&json!({"integrity": false})).0, "OGH_REPAIR_DAMAGED");
        assert_eq!(repair_message(&json!({"integrity": true, "removedAssignments": 0})).0, "OGH_REPAIR_NOTHING");
        let (key, args) = repair_message(&json!({"integrity": true, "removedAssignments": 2, "restoredProfiles": 1}));
        assert_eq!((key, args), ("OGH_REPAIR_DONE", vec![("COUNT", "3".to_owned())]));
    }

    #[test]
    fn only_shift_click_toggles_the_debug_block() {
        assert!(!debug_toggle(false, false));
        assert!(debug_toggle(false, true));
        assert!(!debug_toggle(true, true));
        assert!(debug_toggle(true, false));
    }

    #[test]
    fn memory_is_read_from_proc_status() {
        let status = "Name:\togh-ui\nVmPeak:\t  900 kB\nVmRSS:\t   51200 kB\nThreads: 9\n";
        assert_eq!(rss_from_proc_status(status), Some(51200 * 1024));
        assert_eq!(rss_from_proc_status("Name: x\n"), None);
        assert_eq!(format_mib(51200 * 1024), "50.0 MiB");
    }

    #[test]
    fn diagnostics_rows() {
        let d = Diagnostics::parse(&json!({"version": "1.2.3", "settingsPath": "/s.db", "deviceCount": 2}));
        assert_eq!(d.settings_path, "/s.db");
        let rows = debug_rows(Some(&d), 3, None);
        assert_eq!(rows[1], ("OGH_DEBUG_AGENT_VERSION", "1.2.3".to_owned()));
        assert_eq!(rows[3].1, "—");
        assert_eq!(rows[5].1, "3 (2)");
        assert_eq!(rows.len(), 7);
    }
}
