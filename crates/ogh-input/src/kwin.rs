//! Foreground application on KDE Plasma (Wayland and X11): a KWin script
//! reports each activated window's process id over D-Bus.
//!
//! Wayland has no portable protocol to read the focused window, and KWin
//! offers none of the wlroots ones, but KWin runs scripts with access to
//! `workspace.windowActivated` (Plasma 6; `clientActivated` on Plasma 5)
//! and `callDBus`. The watcher:
//!
//! 1. serves `org.openghub.Focus.Activated(i pid)` at [`PATH`] under the
//!    bus name [`BUS_NAME`] on the session bus;
//! 2. writes [`SCRIPT`] to `$XDG_RUNTIME_DIR` and loads it through
//!    `org.kde.KWin /Scripting` (`loadScript`, then `start`);
//! 3. maps each pid to its executable (`/proc/<pid>/exe`) and reports
//!    changes; on stop the script is unloaded.
//!
//! Native Wayland and XWayland windows are both covered (KWin knows the
//! pid of each). Without KWin the setup fails and the caller falls back.

use std::path::PathBuf;
use std::sync::mpsc;

use crate::foreground::{ForegroundCallback, ForegroundMonitor, ForegroundProcess};

/// Bus name owned by the watcher.
pub(crate) const BUS_NAME: &str = "org.openghub.Focus";
/// Object path of the interface.
pub(crate) const PATH: &str = "/Focus";
/// KWin plugin name of the script.
const PLUGIN: &str = "openghub-focus";

/// The KWin script (Plasma 6 and 5 APIs).
pub(crate) const SCRIPT: &str = r#"function ogh_report(w) {
    callDBus("org.openghub.Focus", "/Focus", "org.openghub.Focus", "Activated", w ? w.pid : 0);
}
if (workspace.windowActivated) {
    workspace.windowActivated.connect(ogh_report);
    ogh_report(workspace.activeWindow);
} else {
    workspace.clientActivated.connect(ogh_report);
    ogh_report(workspace.activeClient);
}
"#;

/// The executable of `pid` (`None` for 0, a vanished or foreign process).
pub(crate) fn process_of(pid: i32) -> Option<ForegroundProcess> {
    let pid = u32::try_from(pid).ok().filter(|p| *p != 0)?;
    let exe = crate::foreground::linux_executable(pid)?;
    Some(ForegroundProcess { pid, exe_path: exe })
}

/// D-Bus side: forwards each reported pid.
pub(crate) struct Focus {
    pub(crate) tx: tokio::sync::mpsc::UnboundedSender<i32>,
}

#[zbus::interface(name = "org.openghub.Focus")]
impl Focus {
    /// Called by the KWin script on every window activation (0: none).
    fn activated(&self, pid: i32) {
        let _ = self.tx.send(pid);
    }
}

/// Owns [`BUS_NAME`] and serves [`Focus`]; the pids arrive on the returned
/// receiver.
pub(crate) async fn serve() -> zbus::Result<(zbus::Connection, tokio::sync::mpsc::UnboundedReceiver<i32>)> {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let conn = zbus::connection::Builder::session()?.name(BUS_NAME)?.serve_at(PATH, Focus { tx })?.build().await?;
    Ok((conn, rx))
}

async fn kwin_call<B>(conn: &zbus::Connection, method: &str, body: &B) -> zbus::Result<zbus::Message>
where
    B: serde::Serialize + zbus::zvariant::DynamicType,
{
    conn.call_method(Some("org.kde.KWin"), "/Scripting", Some("org.kde.kwin.Scripting"), method, body).await
}

/// Loads and starts the script (replacing a copy left by a previous run).
async fn load_script(conn: &zbus::Connection) -> Result<PathBuf, String> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let path = dir.join(format!("{PLUGIN}.js"));
    std::fs::write(&path, SCRIPT).map_err(|e| format!("cannot write the KWin script: {e}"))?;
    let _ = kwin_call(conn, "unloadScript", &(PLUGIN,)).await;
    let file = path.to_string_lossy().into_owned();
    let id: i32 = kwin_call(conn, "loadScript", &(file.as_str(), PLUGIN))
        .await
        .map_err(|e| format!("KWin scripting unavailable: {e}"))?
        .body()
        .deserialize()
        .map_err(|e| e.to_string())?;
    if id < 0 {
        return Err("KWin refused the script".into());
    }
    kwin_call(conn, "start", &()).await.map_err(|e| format!("KWin did not start the script: {e}"))?;
    Ok(path)
}

/// KWin plugin name of the one-shot raise script.
const RAISE_PLUGIN: &str = "openghub-raise";

/// One-shot KWin script activating (and un-minimising) the normal windows
/// of `pids` (Plasma 6 and 5 APIs). A script may activate a window
/// without the user input xdg_activation requires: the tray click reaches
/// the agent, not the running UI, so the UI's own request is refused.
pub(crate) fn raise_script(pids: &[i32]) -> String {
    let list = pids.iter().map(i32::to_string).collect::<Vec<_>>().join(",");
    format!(
        r#"(function () {{
    var pids = [{list}];
    var all = workspace.windowList ? workspace.windowList() : workspace.clientList();
    for (var i = 0; i < all.length; i++) {{
        var w = all[i];
        if (pids.indexOf(w.pid) < 0 || !w.normalWindow) continue;
        w.minimized = false;
        if (workspace.windowList) workspace.activeWindow = w; else workspace.activeClient = w;
    }}
}})();
"#
    )
}

/// Raises the windows of `pids` through [`raise_script`]. Blocking (own
/// thread and runtime: the caller is the tray's click handler, inside the
/// tray's runtime). Fails without a session bus or KWin.
pub(crate) fn raise(pids: &[i32]) -> Result<(), String> {
    let script = raise_script(pids);
    let run = move || -> Result<(), String> {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
        rt.block_on(async move {
            let conn = zbus::Connection::session().await.map_err(|e| e.to_string())?;
            let dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
            let path = dir.join(format!("{RAISE_PLUGIN}.js"));
            std::fs::write(&path, script).map_err(|e| e.to_string())?;
            let _ = kwin_call(&conn, "unloadScript", &(RAISE_PLUGIN,)).await;
            let file = path.to_string_lossy().into_owned();
            let id: i32 = kwin_call(&conn, "loadScript", &(file.as_str(), RAISE_PLUGIN))
                .await
                .map_err(|e| format!("KWin scripting unavailable: {e}"))?
                .body()
                .deserialize()
                .map_err(|e| e.to_string())?;
            if id < 0 {
                return Err("KWin refused the script".into());
            }
            let started = kwin_call(&conn, "start", &()).await.map_err(|e| e.to_string());
            // `start` returns once the script ran; unloaded so the next click loads it again.
            let _ = kwin_call(&conn, "unloadScript", &(RAISE_PLUGIN,)).await;
            let _ = std::fs::remove_file(&path);
            started.map(|_| ())
        })
    };
    std::thread::spawn(run).join().map_err(|_| "raise thread panicked".to_string())?
}

/// How often the watcher checks it still owns [`BUS_NAME`] and that KWin
/// still runs its script.
const KEEP_ALIVE: std::time::Duration = std::time::Duration::from_secs(5);

/// Takes [`BUS_NAME`] back when another client took it, and reloads the
/// script when KWin dropped it (another client unloaded it, KWin restarted):
/// otherwise per-game profiles stop until the agent restarts (seen on Linux).
async fn keep_alive(conn: &zbus::Connection, reporter: Reporter) {
    let owner: Option<String> = conn
        .call_method(Some("org.freedesktop.DBus"), "/org/freedesktop/DBus", Some("org.freedesktop.DBus"), "GetNameOwner", &(BUS_NAME,))
        .await
        .ok()
        .and_then(|m| m.body().deserialize().ok());
    let mine = conn.unique_name().map(|n| n.as_str().to_owned());
    if owner.is_none() || owner != mine {
        match conn.request_name(BUS_NAME).await {
            Ok(()) => tracing::info!("{BUS_NAME} taken back"),
            Err(e) => tracing::debug!("{BUS_NAME} still taken: {e}"),
        }
    }
    if reporter == Reporter::Kwin {
        let loaded: Option<bool> =
            kwin_call(conn, "isScriptLoaded", &(PLUGIN,)).await.ok().and_then(|m| m.body().deserialize().ok());
        if loaded == Some(false) {
            match load_script(conn).await {
                Ok(_) => tracing::info!("KWin focus script reloaded"),
                Err(e) => tracing::debug!("KWin focus script not reloaded: {e}"),
            }
        }
    }
}

type Ready = Result<(), (String, ForegroundCallback)>;

/// Who reports the activated windows to [`BUS_NAME`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reporter {
    /// The KWin script, loaded and unloaded by the watcher.
    Kwin,
    /// The GNOME Shell extension, installed beforehand (see `gnome.rs`).
    GnomeExtension,
}

/// Starts the watcher. Without a session bus or KWin the callback is
/// handed back so the caller can fall back.
pub(crate) fn watch(callback: ForegroundCallback) -> Result<ForegroundMonitor, (String, ForegroundCallback)> {
    watch_with(Reporter::Kwin, callback)
}

/// Serves [`BUS_NAME`] for `reporter`.
pub(crate) fn watch_with(
    reporter: Reporter,
    callback: ForegroundCallback,
) -> Result<ForegroundMonitor, (String, ForegroundCallback)> {
    let (ready_tx, ready_rx) = mpsc::channel::<Ready>();
    let (stop_tx, mut stop_rx) = tokio::sync::oneshot::channel::<()>();
    let thread = std::thread::Builder::new()
        .name("ogh-foreground".into())
        .stack_size(256 * 1024)
        .spawn(move || {
            let mut callback = callback;
            let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(rt) => rt,
                Err(e) => {
                    let _ = ready_tx.send(Err((e.to_string(), callback)));
                    return;
                }
            };
            rt.block_on(async move {
                let setup = async {
                    let (conn, rx) = serve().await.map_err(|e| e.to_string())?;
                    let script = match reporter {
                        Reporter::Kwin => Some(load_script(&conn).await?),
                        Reporter::GnomeExtension => None,
                    };
                    Ok::<_, String>((conn, rx, script))
                };
                let (conn, mut rx, script) = match setup.await {
                    Ok(s) => s,
                    Err(e) => {
                        let _ = ready_tx.send(Err((e, callback)));
                        return;
                    }
                };
                let _ = ready_tx.send(Ok(()));
                let mut last: Option<ForegroundProcess> = None;
                let mut first = true;
                let mut check = tokio::time::interval(KEEP_ALIVE);
                check.tick().await;
                loop {
                    tokio::select! {
                        _ = check.tick() => keep_alive(&conn, reporter).await,
                        pid = rx.recv() => {
                            let Some(pid) = pid else { break };
                            let now = process_of(pid);
                            if first || now != last {
                                first = false;
                                last.clone_from(&now);
                                callback(now);
                            }
                        }
                        _ = &mut stop_rx => break,
                    }
                }
                if let Some(script) = script {
                    let _ = kwin_call(&conn, "unloadScript", &(PLUGIN,)).await;
                    let _ = std::fs::remove_file(script);
                }
            });
        });
    let thread = match thread {
        Ok(t) => t,
        Err(e) => return Err((e.to_string(), Box::new(|_| {}))),
    };
    match ready_rx.recv() {
        Ok(Ok(())) => {
            let mut stop_tx = Some(stop_tx);
            let stop = Box::new(move || {
                if let Some(tx) = stop_tx.take() {
                    let _ = tx.send(());
                }
            });
            Ok(ForegroundMonitor::thread(stop, thread))
        }
        Ok(Err(back)) => {
            let _ = thread.join();
            Err(back)
        }
        Err(_) => Err(("foreground thread died".into(), Box::new(|_| {}))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bus-name tests run one at a time (same well-known name).
    static BUS: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// Points this test process at a private session bus (its own
    /// `dbus-daemon`), never the desktop's: on a real Plasma session the
    /// tests would otherwise take `org.openghub.Focus` from the running
    /// agent and unload its KWin script. `false` (test skipped) without
    /// `dbus-daemon`.
    fn private_bus() -> bool {
        use std::sync::atomic::{AtomicI32, Ordering};
        static ADDRESS: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
        static DAEMON: AtomicI32 = AtomicI32::new(0);
        extern "C" fn stop_daemon() {
            let pid = DAEMON.load(Ordering::SeqCst);
            if pid > 0 {
                // SAFETY: our own child.
                unsafe { libc::kill(pid, libc::SIGKILL) };
            }
        }
        ADDRESS
            .get_or_init(|| {
                use std::io::BufRead;
                let mut child = std::process::Command::new("dbus-daemon")
                    .args(["--session", "--nofork", "--nopidfile", "--print-address=1"])
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::piped())
                    .stderr(std::process::Stdio::null())
                    .spawn()
                    .ok()?;
                DAEMON.store(child.id() as i32, Ordering::SeqCst);
                // The test harness leaves through exit(): the daemon goes with it.
                // SAFETY: registers a plain extern "C" function.
                unsafe { libc::atexit(stop_daemon) };
                let mut line = String::new();
                std::io::BufReader::new(child.stdout.take()?).read_line(&mut line).ok()?;
                let address = line.trim().to_owned();
                if address.is_empty() {
                    return None;
                }
                // SAFETY: set once, under the OnceLock, before any bus use.
                unsafe { std::env::set_var("DBUS_SESSION_BUS_ADDRESS", &address) };
                Some(address)
            })
            .is_some()
    }

    #[test]
    fn script_reports_to_the_watcher() {
        assert!(SCRIPT.contains(r#"callDBus("org.openghub.Focus", "/Focus", "org.openghub.Focus", "Activated""#));
        assert!(SCRIPT.contains("workspace.windowActivated") && SCRIPT.contains("workspace.clientActivated"));
        assert_eq!(BUS_NAME, "org.openghub.Focus");
    }

    #[test]
    fn raise_script_targets_the_pids() {
        let s = raise_script(&[12, 345]);
        assert!(s.contains("var pids = [12,345];"));
        assert!(s.contains("workspace.activeWindow = w") && s.contains("workspace.activeClient = w"));
        assert!(s.contains("w.minimized = false"));
    }

    #[test]
    fn pids_map_to_executables() {
        let me = process_of(i32::try_from(std::process::id()).unwrap()).expect("own process");
        assert_eq!(me.exe_path, std::env::current_exe().unwrap());
        assert_eq!(process_of(0), None);
        assert_eq!(process_of(-1), None);
    }

    /// The D-Bus side answers like the KWin script calls it (needs a
    /// session bus; skipped without one).
    #[test]
    fn activated_calls_reach_the_watcher() {
        if !private_bus() {
            return;
        }
        let _one = BUS.lock().unwrap_or_else(|e| e.into_inner());
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async {
            let (_server, mut rx) = serve().await.expect("bus name");
            let client = zbus::Connection::session().await.unwrap();
            client.call_method(Some(BUS_NAME), PATH, Some("org.openghub.Focus"), "Activated", &(4242i32,)).await.unwrap();
            assert_eq!(rx.recv().await, Some(4242));
        });
    }

    /// Without KWin the watcher hands the callback back (fallback).
    #[test]
    fn without_kwin_the_caller_falls_back() {
        if !private_bus() {
            return;
        }
        let _one = BUS.lock().unwrap_or_else(|e| e.into_inner());
        match watch(Box::new(|_| {})) {
            Err((why, _cb)) => assert!(why.contains("KWin") || why.contains("org.kde"), "{why}"),
            Ok(_) => panic!("no KWin here"),
        }
    }

    /// Stand-in for KWin's `/Scripting`: `start` runs the loaded script,
    /// i.e. calls `Activated` with the test's own pid.
    struct FakeKwin {
        loaded: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    }

    #[zbus::interface(name = "org.kde.kwin.Scripting")]
    impl FakeKwin {
        #[zbus(name = "loadScript")]
        fn load_script(&self, path: String, plugin: String) -> i32 {
            let script = std::fs::read_to_string(&path).unwrap_or_default();
            assert!(script.contains("callDBus"), "the script file is written before loading");
            self.loaded.lock().unwrap().push(plugin);
            0
        }
        #[zbus(name = "unloadScript")]
        fn unload_script(&self, plugin: String) -> bool {
            self.loaded.lock().unwrap().retain(|p| *p != plugin);
            true
        }
        #[zbus(name = "start")]
        async fn start(&self, #[zbus(connection)] conn: &zbus::Connection) {
            let pid = i32::try_from(std::process::id()).unwrap();
            let conn = conn.clone();
            // As KWin does: the script calls back asynchronously.
            tokio::spawn(async move {
                let _ = conn.call_method(Some(BUS_NAME), PATH, Some("org.openghub.Focus"), "Activated", &(pid,)).await;
            });
        }
    }

    /// End to end with a fake KWin: the script is loaded, the activated
    /// window's executable reaches the callback, the script is unloaded on
    /// stop.
    #[test]
    fn kwin_reports_the_active_window() {
        if !private_bus() {
            return;
        }
        let _one = BUS.lock().unwrap_or_else(|e| e.into_inner());
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let loaded = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let _kwin = rt
            .block_on(
                zbus::connection::Builder::session()
                    .unwrap()
                    .name("org.kde.KWin")
                    .unwrap()
                    .serve_at("/Scripting", FakeKwin { loaded: loaded.clone() })
                    .unwrap()
                    .build(),
            )
            .expect("fake KWin");
        let (tx, rx) = mpsc::channel();
        let monitor = watch(Box::new(move |p| {
            let _ = tx.send(p);
        }))
        .map_err(|(e, _)| e)
        .expect("watcher");
        let got = rx.recv_timeout(std::time::Duration::from_secs(5)).expect("a report");
        assert_eq!(got.map(|p| p.exe_path), Some(std::env::current_exe().unwrap()));
        assert_eq!(*loaded.lock().unwrap(), [PLUGIN]);
        drop(monitor);
        assert!(loaded.lock().unwrap().is_empty(), "unloaded on stop");
    }

}
