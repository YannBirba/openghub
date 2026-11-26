//! Log collection (F-SET-07), G HUB's `/logging/ghub_backend/*` routes
//! (observed in its renderer):
//!
//! * `GET /logging/ghub_backend/status` → `{enabledByUser, enabledByCfg}`;
//! * `SET /logging/ghub_backend/trigger` `{action, agentLogsArchivePath,
//!   agentLogsPaths}` with `action` `ENABLE` (detailed logging on),
//!   `DISABLE` (back to normal) or `SAVE` (logs archived on the desktop).
//!
//! The agent always logs to `ogh-agent.log`; `ENABLE` raises the level to
//! debug through the hook the binary installs ([`set_level_control`]).
//! The archive is a plain zip (stored entries, no compression library):
//! the agent and UI logs plus a short system summary. Files are streamed
//! one at a time: the peak memory is the largest log (4 MiB at most).

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

static VERBOSE: AtomicBool = AtomicBool::new(false);
static CONTROL: OnceLock<Box<dyn Fn(bool) + Send + Sync>> = OnceLock::new();

/// Installs the function that switches the log level (`true` = debug).
/// Set once by the binary that owns the subscriber.
pub fn set_level_control(f: impl Fn(bool) + Send + Sync + 'static) {
    let _ = CONTROL.set(Box::new(f));
}

/// Detailed logging on or off.
pub(crate) fn set_verbose(on: bool) {
    VERBOSE.store(on, Ordering::Relaxed);
    if let Some(f) = CONTROL.get() {
        f(on);
    }
}

pub(crate) fn verbose() -> bool {
    VERBOSE.load(Ordering::Relaxed)
}

/// The agent's log file (`ogh-agent.log`, see the binary).
pub fn agent_log_path() -> Option<PathBuf> {
    dirs::data_local_dir().map(|d| d.join("OpenGHUB").join("ogh-agent.log"))
}

/// The UI's log file, as `ogh-ui` places it (`OGH_LOG_FILE` aside):
/// `%LOCALAPPDATA%\OpenGHUB` on Windows, the XDG state folder elsewhere.
pub fn ui_log_path() -> PathBuf {
    let home = || std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state"));
    std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("XDG_STATE_HOME"))
        .map(PathBuf::from)
        .or_else(home)
        .unwrap_or_else(std::env::temp_dir)
        .join("OpenGHUB")
        .join("ogh-ui.log")
}

/// Where archives go: the desktop, else the home folder.
pub(crate) fn default_archive_dir() -> PathBuf {
    dirs::desktop_dir().or_else(dirs::home_dir).unwrap_or_else(std::env::temp_dir)
}

/// One archive entry: a file read when written, or bytes.
pub(crate) enum Entry {
    File(PathBuf),
    Bytes(Vec<u8>),
}

/// Writes `OpenGHUB-logs-<date>.zip` in `dir` with `entries` (missing
/// files are skipped). Returns its path.
pub(crate) fn archive(dir: &Path, entries: Vec<(String, Entry)>, now_unix: u64) -> io::Result<PathBuf> {
    let (y, mo, d, h, mi, s) = civil(now_unix);
    std::fs::create_dir_all(dir)?;
    let path = dir.join(format!("OpenGHUB-logs-{y:04}{mo:02}{d:02}-{h:02}{mi:02}{s:02}.zip"));
    let dos_time = ((h << 11) | (mi << 5) | (s / 2)) as u16;
    let dos_date = ((y.saturating_sub(1980) << 9) | (mo << 5) | d) as u16;
    let mut out = io::BufWriter::new(std::fs::File::create(&path)?);
    let mut central = Vec::new();
    let mut offset: u32 = 0;
    let mut count: u16 = 0;
    for (name, entry) in entries {
        let data = match entry {
            Entry::Bytes(b) => b,
            Entry::File(p) => match std::fs::read(&p) {
                Ok(b) => b,
                Err(_) => continue,
            },
        };
        let size = u32::try_from(data.len()).map_err(|_| io::Error::other("log too large"))?;
        let crc = crc32(&data);
        let n = u16::try_from(name.len()).map_err(|_| io::Error::other("name too long"))?;
        // Local file header (stored, UTF-8 names).
        let mut h = Vec::with_capacity(30 + name.len());
        h.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        h.extend_from_slice(&20u16.to_le_bytes());
        h.extend_from_slice(&0x0800u16.to_le_bytes());
        h.extend_from_slice(&0u16.to_le_bytes());
        h.extend_from_slice(&dos_time.to_le_bytes());
        h.extend_from_slice(&dos_date.to_le_bytes());
        h.extend_from_slice(&crc.to_le_bytes());
        h.extend_from_slice(&size.to_le_bytes());
        h.extend_from_slice(&size.to_le_bytes());
        h.extend_from_slice(&n.to_le_bytes());
        h.extend_from_slice(&0u16.to_le_bytes());
        h.extend_from_slice(name.as_bytes());
        out.write_all(&h)?;
        out.write_all(&data)?;
        // Central directory record.
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&h[4..30]);
        // Comment length, disk number, internal and external attributes.
        central.extend_from_slice(&[0; 6]);
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
        let written = u32::try_from(h.len()).unwrap_or(u32::MAX).saturating_add(size);
        offset = offset.checked_add(written).ok_or_else(|| io::Error::other("archive too large"))?;
        count += 1;
    }
    let central_len = u32::try_from(central.len()).unwrap_or(u32::MAX);
    out.write_all(&central)?;
    let mut end = Vec::with_capacity(22);
    end.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    end.extend_from_slice(&[0; 4]);
    end.extend_from_slice(&count.to_le_bytes());
    end.extend_from_slice(&count.to_le_bytes());
    end.extend_from_slice(&central_len.to_le_bytes());
    end.extend_from_slice(&offset.to_le_bytes());
    end.extend_from_slice(&0u16.to_le_bytes());
    out.write_all(&end)?;
    out.flush()?;
    Ok(path)
}

/// CRC-32 (IEEE, reflected), as zip uses.
fn crc32(data: &[u8]) -> u32 {
    static TABLE: OnceLock<[u32; 256]> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let mut t = [0u32; 256];
        for (i, e) in t.iter_mut().enumerate() {
            let mut c = i as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
            *e = c;
        }
        t
    });
    !data.iter().fold(!0u32, |c, b| table[((c ^ u32::from(*b)) & 0xFF) as usize] ^ (c >> 8))
}

/// UTC date and time of a unix time: (year, month, day, hour, minute, second).
fn civil(unix: u64) -> (u32, u32, u32, u32, u32, u32) {
    let days = (unix / 86_400) as i64;
    let rem = (unix % 86_400) as u32;
    // Howard Hinnant's days-to-civil.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = (yoe + era * 400 + i64::from(m <= 2)) as u32;
    (y, m, d, rem / 3600, rem / 60 % 60, rem % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_and_dates() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(civil(0), (1970, 1, 1, 0, 0, 0));
        assert_eq!(civil(1_795_726_247), (2026, 11, 26, 20, 50, 47));
        assert_eq!(civil(951_782_400), (2000, 2, 29, 0, 0, 0));
    }

    #[test]
    fn archive_is_a_readable_zip() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("a.log");
        std::fs::write(&log, b"hello log\n").unwrap();
        let path = archive(
            dir.path(),
            vec![
                ("ogh-agent.log".into(), Entry::File(log)),
                ("missing.log".into(), Entry::File(dir.path().join("nope"))),
                ("system.txt".into(), Entry::Bytes(b"os: test".to_vec())),
            ],
            1_795_726_247,
        )
        .unwrap();
        assert!(path.file_name().unwrap().to_str().unwrap().starts_with("OpenGHUB-logs-20261126-205047"));
        let z = std::fs::read(&path).unwrap();
        // End of central directory: 2 entries, central directory where it says.
        let end = &z[z.len() - 22..];
        assert_eq!(&end[..4], &[0x50, 0x4b, 0x05, 0x06]);
        assert_eq!(u16::from_le_bytes([end[10], end[11]]), 2);
        let cd = u32::from_le_bytes([end[16], end[17], end[18], end[19]]) as usize;
        assert_eq!(&z[cd..cd + 4], &[0x50, 0x4b, 0x01, 0x02]);
        assert_eq!(&z[..4], &[0x50, 0x4b, 0x03, 0x04]);
        assert_eq!(&z[30..30 + 13], b"ogh-agent.log");
        assert_eq!(&z[43..53], b"hello log\n");
        // Python's zipfile is the reference reader when available.
        let ok = std::process::Command::new("python3")
            .args(["-I", "-c", "import sys,zipfile; z=zipfile.ZipFile(sys.argv[1]); assert z.testzip() is None; assert z.read('system.txt')==b'os: test'", path.to_str().unwrap()])
            .status();
        if let Ok(s) = ok {
            assert!(s.success(), "zipfile rejects the archive");
        }
    }
}
