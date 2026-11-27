//! F-CRA-01, local version: the crash an agent restarted after.
//!
//! G HUB's crash dialog (`#crash-handler-dialog`) shows a Sentry event id
//! as its "reference id". Open G HUB sends nothing anywhere: the reference
//! is derived from the crash time and written to the restarted agent's log,
//! so the dialog's id finds the panic in `ogh-agent.log`. The UI reads it
//! with `GET /agent/crash` (`{}` when there is none) and acknowledges it
//! with `SET /agent/crash`.

use serde::{Deserialize, Serialize};

/// The crash shown by the UI.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CrashReport {
    /// `A-` + crash time in hexadecimal (Open G HUB's own format).
    pub reference_id: String,
    /// Crash time, unix seconds.
    pub time: u64,
    /// Crashes within the restart window, this one included.
    pub count: u32,
}

impl CrashReport {
    /// Report of the most recent of `times` (`None`: no crash).
    pub fn latest(times: &[u64]) -> Option<Self> {
        let time = *times.iter().max()?;
        Some(Self {
            reference_id: reference_id(time),
            time,
            count: u32::try_from(times.len()).unwrap_or(u32::MAX),
        })
    }
}

/// Reference id of an agent crash at `time`.
pub fn reference_id(time: u64) -> String {
    format!("A-{time:X}")
}

/// Crash times of `OGH_CRASH_TIMES` (`1764000000,1764000100`); bad entries
/// are skipped.
pub fn parse_times(list: &str) -> Vec<u64> {
    list.split(',').filter_map(|t| t.trim().parse().ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::{parse_times, CrashReport};

    #[test]
    fn latest_crash_and_reference() {
        assert_eq!(CrashReport::latest(&[]), None);
        let times = parse_times("1764000000, x,1764000100");
        assert_eq!(times, [1_764_000_000, 1_764_000_100]);
        let r = CrashReport::latest(&times).unwrap();
        assert_eq!(r.reference_id, "A-69248164");
        assert_eq!((r.time, r.count), (1_764_000_100, 2));
    }
}
