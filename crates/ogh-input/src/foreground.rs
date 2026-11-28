//! Foreground-process watching (drives automatic profile switching).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

/// Polling period of the foreground window.
///
/// HYPOTHESIS: G HUB's internal period is unknown; 500 ms keeps switching
/// responsive at negligible cost.
pub const DEFAULT_POLL_INTERVAL: Duration = Duration::from_millis(500);

/// The process owning the foreground window.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ForegroundProcess {
    /// Process id (0 when unknown).
    pub pid: u32,
    /// Full image path of the executable.
    pub exe_path: PathBuf,
}

impl ForegroundProcess {
    /// Builds a foreground process description.
    pub fn new(pid: u32, exe_path: impl Into<PathBuf>) -> Self {
        Self {
            pid,
            exe_path: exe_path.into(),
        }
    }
}

/// Linux: the executable a process stands for: `/proc/<pid>/exe`, except
/// for Wine / Proton, whose processes all run `wine64-preloader` (or
/// `wine`…): there the Windows program on its command line is translated
/// to a Linux path, so a game under Proton matches its folder like a
/// native one. `None` for 0 or a vanished or foreign process.
#[cfg(target_os = "linux")]
pub(crate) fn linux_executable(pid: u32) -> Option<PathBuf> {
    if pid == 0 {
        return None;
    }
    let exe = std::fs::read_link(format!("/proc/{pid}/exe")).ok()?;
    if !is_wine_loader(&exe) {
        return Some(exe);
    }
    let split = |b: Vec<u8>| -> Vec<String> {
        b.split(|c| *c == 0).filter(|a| !a.is_empty()).map(|a| String::from_utf8_lossy(a).into_owned()).collect()
    };
    let args = std::fs::read(format!("/proc/{pid}/cmdline")).map(split).unwrap_or_default();
    let env: Vec<(String, String)> = std::fs::read(format!("/proc/{pid}/environ"))
        .map(split)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|kv| kv.split_once('=').map(|(k, v)| (k.to_owned(), v.to_owned())))
        .collect();
    // `dosdevices/c:` is a link to `drive_c`: the real path is the one
    // the game scan records (an application folder under `pfx/drive_c`).
    let program = wine_program(&args, &env, |p| p.exists()).map(|p| std::fs::canonicalize(&p).unwrap_or(p));
    Some(program.unwrap_or(exe))
}

/// `wine`, `wine64`, `wine-preloader`, `wine64-preloader` (Proton's too).
#[cfg(target_os = "linux")]
fn is_wine_loader(exe: &std::path::Path) -> bool {
    exe.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| matches!(n, "wine" | "wine64" | "wine-preloader" | "wine64-preloader"))
}

/// The Linux path of the Windows program in a Wine command line: the first
/// `.exe` argument; `Z:\…` is the Linux root, other drives are looked up
/// in the prefix (`WINEPREFIX`, or Proton's `STEAM_COMPAT_DATA_PATH/pfx`)
/// `dosdevices`. Failing that, the program's name under Steam's
/// `STEAM_COMPAT_INSTALL_PATH` (the game folder).
#[cfg(target_os = "linux")]
pub(crate) fn wine_program(args: &[String], env: &[(String, String)], exists: impl Fn(&std::path::Path) -> bool) -> Option<PathBuf> {
    let var = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str()).filter(|v| !v.is_empty());
    let program = args.iter().find(|a| a.to_ascii_lowercase().ends_with(".exe"))?;
    let unix = program.replace('\\', "/");
    let name = unix.rsplit('/').next().unwrap_or(&unix).to_owned();
    let mut candidates = Vec::new();
    let bytes = unix.as_bytes();
    if bytes.len() > 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        let drive = bytes[0].to_ascii_lowercase() as char;
        let rest = &unix[2..];
        if drive == 'z' {
            candidates.push(PathBuf::from(rest));
        }
        let prefix = var("WINEPREFIX")
            .map(PathBuf::from)
            .or_else(|| var("STEAM_COMPAT_DATA_PATH").map(|d| PathBuf::from(d).join("pfx")));
        if let Some(prefix) = prefix {
            candidates.push(prefix.join("dosdevices").join(format!("{drive}:")).join(rest.trim_start_matches('/')));
        }
    } else if unix.starts_with('/') {
        candidates.push(PathBuf::from(&unix));
    }
    if let Some(dir) = var("STEAM_COMPAT_INSTALL_PATH") {
        candidates.push(PathBuf::from(dir).join(&name));
    }
    candidates.into_iter().find(|p| exists(p))
}

/// Reports which process owns the foreground window.
pub trait ForegroundWatcher: Send {
    /// The current foreground process, `None` when unknown (no window,
    /// access denied, unsupported platform…).
    fn foreground(&mut self) -> Option<ForegroundProcess>;
}

impl<T: ForegroundWatcher + ?Sized> ForegroundWatcher for Box<T> {
    fn foreground(&mut self) -> Option<ForegroundProcess> {
        (**self).foreground()
    }
}

/// Always reports "unknown" (platforms without a backend: the agent then
/// stays on the desktop profile).
#[derive(Debug, Clone, Copy, Default)]
pub struct NoopForegroundWatcher;

impl ForegroundWatcher for NoopForegroundWatcher {
    fn foreground(&mut self) -> Option<ForegroundProcess> {
        None
    }
}

/// A watcher whose answer is set programmatically (tests, simulations).
/// Clones share the same value.
#[derive(Debug, Clone, Default)]
pub struct ManualForegroundWatcher {
    current: Arc<Mutex<Option<ForegroundProcess>>>,
}

impl ManualForegroundWatcher {
    /// Watcher reporting nothing until [`ManualForegroundWatcher::set`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Changes the reported foreground process.
    pub fn set(&self, process: Option<ForegroundProcess>) {
        *self.current.lock().unwrap_or_else(|e| e.into_inner()) = process;
    }
}

impl ForegroundWatcher for ManualForegroundWatcher {
    fn foreground(&mut self) -> Option<ForegroundProcess> {
        self.current
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

/// The pollable watcher of the current platform: Win32 on Windows,
/// NSWorkspace on macOS, no-op elsewhere (Linux uses X11 events through
/// [`watch_foreground`]).
pub fn platform_watcher() -> Box<dyn ForegroundWatcher> {
    #[cfg(windows)]
    {
        Box::new(crate::windows::WindowsForegroundWatcher::new())
    }
    #[cfg(target_os = "macos")]
    {
        Box::new(crate::macos::MacForegroundWatcher::new())
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        Box::new(NoopForegroundWatcher)
    }
}

#[derive(Default)]
struct StopFlag {
    stopped: Mutex<bool>,
    cv: Condvar,
}

/// Polls a [`ForegroundWatcher`] on a background thread and calls a
/// callback whenever the foreground process changes (and once at start).
///
/// The thread stops when the poller is dropped or [`ForegroundPoller::stop`]
/// is called.
pub struct ForegroundPoller {
    stop: Arc<StopFlag>,
    running: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl ForegroundPoller {
    /// Starts polling `watcher` every `interval`.
    pub fn spawn<W, F>(
        mut watcher: W,
        interval: Duration,
        mut on_change: F,
    ) -> std::io::Result<Self>
    where
        W: ForegroundWatcher + 'static,
        F: FnMut(Option<ForegroundProcess>) + Send + 'static,
    {
        let stop = Arc::new(StopFlag::default());
        let running = Arc::new(AtomicBool::new(true));
        let (stop2, running2) = (stop.clone(), running.clone());
        let thread = std::thread::Builder::new()
            .name("ogh-foreground".into())
            .spawn(move || {
                let mut last: Option<Option<ForegroundProcess>> = None;
                loop {
                    let now = watcher.foreground();
                    if last.as_ref() != Some(&now) {
                        on_change(now.clone());
                        last = Some(now);
                    }
                    let guard = stop2.stopped.lock().unwrap_or_else(|e| e.into_inner());
                    let (guard, _) = stop2
                        .cv
                        .wait_timeout_while(guard, interval, |stopped| !*stopped)
                        .unwrap_or_else(|e| e.into_inner());
                    if *guard {
                        break;
                    }
                }
                running2.store(false, Ordering::SeqCst);
            })?;
        Ok(Self {
            stop,
            running,
            thread: Some(thread),
        })
    }

    /// `true` while the polling thread runs.
    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    /// Stops the thread and waits for it.
    pub fn stop(&mut self) {
        *self.stop.stopped.lock().unwrap_or_else(|e| e.into_inner()) = true;
        self.stop.cv.notify_all();
        if let Some(t) = self.thread.take() {
            if t.join().is_err() {
                tracing::warn!("foreground poller thread panicked");
            }
        }
    }
}

impl Drop for ForegroundPoller {
    fn drop(&mut self) {
        self.stop();
    }
}

impl std::fmt::Debug for ForegroundPoller {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ForegroundPoller")
            .field("running", &self.is_running())
            .finish()
    }
}

/// Polling period of the fallback used where no foreground notification
/// exists (macOS without a run loop on the agent's main thread).
pub const FALLBACK_POLL_INTERVAL: Duration = Duration::from_secs(1);

/// Callback receiving foreground changes.
pub type ForegroundCallback = Box<dyn FnMut(Option<ForegroundProcess>) + Send>;

enum MonitorKind {
    /// Platform notification thread; `stop` wakes it up.
    #[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
    Thread {
        stop: Box<dyn FnMut() + Send>,
        thread: Option<JoinHandle<()>>,
    },
    /// Polling fallback.
    Poller(#[allow(dead_code)] ForegroundPoller),
    /// Nothing to watch on this system.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    Idle,
}

/// A running foreground watch started by [`watch_foreground`]. Dropping it
/// stops the watch.
pub struct ForegroundMonitor {
    kind: MonitorKind,
}

impl ForegroundMonitor {
    #[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
    pub(crate) fn thread(stop: Box<dyn FnMut() + Send>, thread: JoinHandle<()>) -> Self {
        Self {
            kind: MonitorKind::Thread {
                stop,
                thread: Some(thread),
            },
        }
    }

    /// Short description of the mechanism in use (`event`, `polling`,
    /// `none`).
    pub fn mechanism(&self) -> &'static str {
        match self.kind {
            MonitorKind::Thread { .. } => "event",
            MonitorKind::Poller(_) => "polling",
            MonitorKind::Idle => "none",
        }
    }
}

impl Drop for ForegroundMonitor {
    fn drop(&mut self) {
        if let MonitorKind::Thread { stop, thread } = &mut self.kind {
            stop();
            if let Some(t) = thread.take() {
                if t.join().is_err() {
                    tracing::warn!("foreground thread panicked");
                }
            }
        }
    }
}

impl std::fmt::Debug for ForegroundMonitor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ForegroundMonitor")
            .field("mechanism", &self.mechanism())
            .finish()
    }
}

/// Watches the foreground application with the cheapest mechanism of the
/// platform and calls `on_change` on every change (and once at start):
///
/// * Windows: `SetWinEventHook(EVENT_SYSTEM_FOREGROUND)` on a dedicated
///   message-loop thread (no polling);
/// * Linux: on KDE Plasma a KWin script reporting each activated window
///   over D-Bus (native Wayland windows included); otherwise X11
///   `_NET_ACTIVE_WINDOW` property notifications when `DISPLAY` is set
///   (XWayland included); Sway / i3 / Hyprland through their IPC sockets;
///   else nothing is reported;
/// * macOS: `NSWorkspace.frontmostApplication` polled every second
///   ([`FALLBACK_POLL_INTERVAL`]).
pub fn watch_foreground<F>(on_change: F) -> std::io::Result<ForegroundMonitor>
where
    F: FnMut(Option<ForegroundProcess>) + Send + 'static,
{
    #[allow(unused_mut)]
    let mut on_change: ForegroundCallback = Box::new(on_change);
    #[cfg(windows)]
    {
        return crate::windows::watch(on_change);
    }
    #[cfg(target_os = "linux")]
    {
        // KDE Plasma: KWin reports every window (native Wayland too).
        #[cfg(feature = "tray")]
        if std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.split(':').any(|p| p.eq_ignore_ascii_case("KDE"))) {
            match crate::kwin::watch(on_change) {
                Ok(m) => return Ok(m),
                Err((e, cb)) => {
                    tracing::warn!("KWin foreground watching unavailable: {e}");
                    on_change = cb;
                }
            }
        }
        // GNOME: a Shell extension reports to the same D-Bus service.
        #[cfg(feature = "tray")]
        if std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.split(':').any(|p| p.eq_ignore_ascii_case("GNOME"))) {
            match crate::gnome::watch(on_change) {
                Ok(m) => return Ok(m),
                Err((e, cb)) => {
                    tracing::warn!("GNOME foreground watching unavailable: {e}");
                    on_change = cb;
                }
            }
        }
        // Sway / i3 / Hyprland: their own IPC (native Wayland windows).
        if ["SWAYSOCK", "I3SOCK", "HYPRLAND_INSTANCE_SIGNATURE"].iter().any(|k| std::env::var_os(k).is_some()) {
            match crate::wm_ipc::watch(on_change) {
                Ok(m) => return Ok(m),
                Err((e, cb)) => {
                    tracing::warn!("compositor foreground watching unavailable: {e}");
                    on_change = cb;
                }
            }
        }
        if std::env::var_os("DISPLAY").is_some() {
            match crate::linux::watch_x11(on_change) {
                Ok(m) => return Ok(m),
                Err((e, cb)) => {
                    tracing::warn!("X11 foreground watching unavailable: {e}");
                    on_change = cb;
                }
            }
        }
        on_change(None);
        return Ok(ForegroundMonitor {
            kind: MonitorKind::Idle,
        });
    }
    #[allow(unreachable_code)]
    {
        let watcher = platform_watcher();
        Ok(ForegroundMonitor {
            kind: MonitorKind::Poller(ForegroundPoller::spawn(
                watcher,
                FALLBACK_POLL_INTERVAL,
                on_change,
            )?),
        })
    }
}

#[cfg(test)]
mod tests {
    #[cfg(target_os = "linux")]
    #[test]
    fn wine_programs_map_to_linux_paths() {
        use super::wine_program;
        use std::path::{Path, PathBuf};
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let env = |e: &[(&str, &str)]| e.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<Vec<_>>();
        let all = |_: &Path| true;
        // Proton: the game on Z: (the Linux root).
        assert_eq!(
            wine_program(&args(&[r"Z:\home\u\Steam\steamapps\common\Game\Game.exe", "-dx12"]), &[], all),
            Some(PathBuf::from("/home/u/Steam/steamapps/common/Game/Game.exe"))
        );
        // C: inside the prefix.
        assert_eq!(
            wine_program(&args(&[r"C:\Games\X\x.exe"]), &env(&[("STEAM_COMPAT_DATA_PATH", "/s/compatdata/42")]), all),
            Some(PathBuf::from("/s/compatdata/42/pfx/dosdevices/c:/Games/X/x.exe"))
        );
        // Unresolvable path: the program's name in the game folder.
        let only_install = |p: &Path| p.starts_with("/s/common/Game");
        assert_eq!(
            wine_program(&args(&[r"D:\x\Game.exe"]), &env(&[("STEAM_COMPAT_INSTALL_PATH", "/s/common/Game")]), only_install),
            Some(PathBuf::from("/s/common/Game/Game.exe"))
        );
        assert_eq!(wine_program(&args(&["--version"]), &[], all), None);
    }

    use super::*;
    use std::sync::mpsc;
    use std::time::Instant;

    #[test]
    fn noop_reports_nothing() {
        assert_eq!(NoopForegroundWatcher.foreground(), None);
    }

    #[test]
    fn poller_reports_changes_only() {
        let manual = ManualForegroundWatcher::new();
        let (tx, rx) = mpsc::channel();
        let mut poller =
            ForegroundPoller::spawn(manual.clone(), Duration::from_millis(5), move |p| {
                let _ = tx.send(p);
            })
            .unwrap();
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), None);
        let game = ForegroundProcess::new(42, r"C:\Games\game.exe");
        manual.set(Some(game.clone()));
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            Some(game.clone())
        );
        // No change → no callback.
        assert!(rx.recv_timeout(Duration::from_millis(50)).is_err());
        manual.set(None);
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), None);
        assert!(poller.is_running());
        let t = Instant::now();
        poller.stop();
        assert!(!poller.is_running());
        assert!(t.elapsed() < Duration::from_secs(1));
    }
}
