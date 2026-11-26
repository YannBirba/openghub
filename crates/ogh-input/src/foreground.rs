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
