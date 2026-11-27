//! Headless Open G HUB agent, with its notification-area icon.
//!
//! ```text
//! ogh-agent [--port N] [--db PATH | --memory] [--sim] [--no-hardware]
//!           [--import-ghub PATH | --no-ghub-import] [--no-foreground] [--no-ws]
//!           [--no-button-remap] [--no-tray]
//! ```
//! The port can also be set with `OGH_AGENT_PORT`; the log level with
//! `OGH_LOG` (`error`, `warn`, `info`, `debug`, `trace`).
//!
//! G HUB's `settings.db` (`OGH_GHUB_SETTINGS` overrides its location) is
//! imported when the user accepts the UI's first-launch offer
//! (`SET /ghub/import`), or at start with `--import-ghub PATH`; it is read
//! through a private copy and never modified.
//!
//! The agent stops on Ctrl-C or with the tray's *Quit agent*. On macOS the
//! tray (`NSStatusItem`) needs the main thread: the AppKit loop runs there
//! and the tokio runtime on a second thread.
// Release builds are a background process on Windows: no console window
// (started at login or by the UI); the log goes to ogh-agent.log.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use ogh_agent::{Agent, AgentConfig, AgentHandle, ForegroundConfig, StoreLocation};
use tracing::level_filters::LevelFilter;

const USAGE: &str = "usage: ogh-agent [--port N] [--db PATH | --memory] [--sim] [--no-hardware]
                 [--import-ghub PATH | --no-ghub-import] [--no-foreground] [--no-ws]
                 [--no-button-remap] [--no-tray]";

/// Command line: agent configuration and process options.
struct Options {
    config: AgentConfig,
    tray: bool,
}

fn parse_args() -> Result<Options, String> {
    let mut cfg = AgentConfig::default();
    let mut tray = true;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut value = |name: &str| args.next().ok_or(format!("{name} needs a value"));
        match a.as_str() {
            "--port" => {
                let p: u16 = value("--port")?
                    .parse()
                    .map_err(|_| "invalid port".to_string())?;
                cfg.listen = Some(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), p));
            }
            "--db" => cfg.store = StoreLocation::File(PathBuf::from(value("--db")?)),
            "--memory" => cfg.store = StoreLocation::Memory,
            "--sim" => cfg.simulate_g502 = true,
            "--no-hardware" => cfg.scan_hardware = false,
            "--import-ghub" => cfg.import_ghub = Some(PathBuf::from(value("--import-ghub")?)),
            "--no-ghub-import" => cfg.auto_import_ghub = false,
            "--no-foreground" => cfg.foreground = ForegroundConfig::Disabled,
            "--no-ws" => cfg.listen = None,
            "--no-button-remap" => cfg.remap_buttons = false,
            "--no-tray" => tray = false,
            "-h" | "--help" => return Err(USAGE.into()),
            other => return Err(format!("unknown argument {other}\n{USAGE}")),
        }
    }
    Ok(Options { config: cfg, tray })
}

fn runtime() -> std::io::Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        // Blocking-pool threads (enumeration, store flush) exit quickly
        // once idle instead of lingering for tokio's default 10 s.
        .thread_keep_alive(Duration::from_secs(1))
        .max_blocking_threads(4)
        .build()
}

/// Waits for Ctrl-C, SIGTERM / SIGHUP (log out, `systemctl`, `kill`) or the
/// tray's *Quit agent*. Windows ends a session without a signal: the
/// settings are then saved and the shutdown effects shown (F-LGT-16)
/// through [`ogh_input::session::watch`], which also reports sleep
/// (settings saved, PC-state LIGHTSYNC devices darkened, F-BAT-07) and
/// resume (their lighting back, devices refreshed).
///
/// Returns `true` when the stop ends the session (SIGTERM / SIGHUP).
/// HYPOTHESIS: on Linux the session's end (systemd-logind stopping the
/// user's processes at log out or shutdown) is told apart from a plain
/// `kill` only by the signal, so both show the shutdown effects.
async fn wait_for_stop(agent: &AgentHandle) -> bool {
    #[cfg(unix)]
    let unix_stop = async {
        use tokio::signal::unix::{signal, SignalKind};
        match (signal(SignalKind::terminate()), signal(SignalKind::hangup())) {
            (Ok(mut term), Ok(mut hup)) => {
                tokio::select! {
                    _ = term.recv() => tracing::info!("SIGTERM"),
                    _ = hup.recv() => tracing::info!("SIGHUP"),
                }
            }
            _ => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let unix_stop = std::future::pending::<()>();
    let session = agent.clone();
    let watched = ogh_input::session::watch(move |e| {
        use ogh_input::session::SessionEvent;
        match e {
            SessionEvent::End => {
                session.session_ending();
            }
            SessionEvent::Suspend => {
                session.save_now();
                session.suspending();
            }
            SessionEvent::Resume => {
                session.waking();
                session.resumed();
            }
        }
    });
    if let Err(e) = watched {
        tracing::warn!("session events not watched: {e}");
    }
    tokio::select! {
        r = tokio::signal::ctrl_c() => {
            if let Err(e) = r {
                eprintln!("cannot wait for Ctrl-C: {e}");
            }
            false
        },
        () = unix_stop => true,
        () = agent.quit_requested() => {
            tracing::info!("quit requested from the tray");
            false
        },
    }
}

/// Stops the agent; at the end of the session the shutdown effects are
/// shown first (they keep the lighting from being restored on the way out).
async fn stop(agent: &AgentHandle, session_end: bool) {
    if session_end {
        agent.show_shutdown_effects().await;
    }
    agent.shutdown().await;
}

/// Log file of a detached agent (no console): `ogh-agent.log` next to the
/// settings (`%LOCALAPPDATA%\\OpenGHUB` on Windows), restarted above 4 MiB.
fn log_file() -> Option<std::fs::File> {
    let dir = dirs::data_local_dir()?.join("OpenGHUB");
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join("ogh-agent.log");
    let too_big = std::fs::metadata(&path).is_ok_and(|m| m.len() > 4 << 20);
    std::fs::OpenOptions::new()
        .create(true)
        .append(!too_big)
        .write(true)
        .truncate(too_big)
        .open(path)
        .ok()
}

/// Logs to the console when there is one, else to [`log_file`]; panics are
/// logged too.
fn init_logging(level: LevelFilter) {
    use std::io::IsTerminal;
    use tracing_subscriber::prelude::*;
    let file = (!std::io::stderr().is_terminal()).then(log_file).flatten();
    // F-SET-07: the level can be raised to debug while the agent runs.
    let (filter, handle) = tracing_subscriber::reload::Layer::new(level);
    let registry = tracing_subscriber::registry().with(filter);
    match file {
        Some(f) => registry
            .with(tracing_subscriber::fmt::layer().with_ansi(false).with_writer(std::sync::Mutex::new(f)))
            .init(),
        None => registry.with(tracing_subscriber::fmt::layer()).init(),
    }
    ogh_agent::logs::set_level_control(move |verbose| {
        let to = if verbose { level.max(LevelFilter::DEBUG) } else { level };
        let _ = handle.modify(|f| *f = to);
    });
    tracing::info!("--- ogh-agent {} started", env!("CARGO_PKG_VERSION"));
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        tracing::error!("panic: {info}");
        // Release builds abort on panic: the agent is gone, and with it the
        // button remapping and macros, until something starts it again
        // (the UI is closed most of the time). Start a new one first.
        #[cfg(panic = "abort")]
        restart_after_crash();
        default_hook(info);
        // Exit now rather than abort: an abort goes through Windows Error
        // Reporting, which keeps the dead process (and its port and HID
        // handles) for ~3 s before the restarted agent can take over.
        #[cfg(panic = "abort")]
        std::process::exit(101);
    }));
}

/// Crash times (unix seconds) handed to the restarted agent.
const CRASH_TIMES: &str = "OGH_CRASH_TIMES";
/// Set in a restarted agent: the crashed one may still hold the port.
const RESTARTED: &str = "OGH_RESTARTED";
/// Test hook: panic after this many seconds (never passed on to a restart).
const TEST_PANIC: &str = "OGH_TEST_PANIC_AFTER_S";

/// Crashes kept within this window count toward the restart limit.
const CRASH_WINDOW_S: u64 = 600;
/// At most this many restarts per window: a crash loop stops instead of
/// spinning.
const MAX_RESTARTS: usize = 3;

/// Which earlier crashes still count, given `CRASH_TIMES` and now; `None`
/// when the limit is reached (no restart).
fn crashes_to_pass_on(previous: Option<&str>, now: u64) -> Option<Vec<u64>> {
    let mut recent: Vec<u64> = previous
        .unwrap_or("")
        .split(',')
        .filter_map(|t| t.trim().parse().ok())
        .filter(|t| now.saturating_sub(*t) < CRASH_WINDOW_S)
        .collect();
    if recent.len() >= MAX_RESTARTS {
        return None;
    }
    recent.push(now);
    Some(recent)
}

#[cfg_attr(not(panic = "abort"), allow(dead_code))]
fn restart_after_crash() {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let previous = std::env::var(CRASH_TIMES).ok();
    let Some(crashes) = crashes_to_pass_on(previous.as_deref(), now) else {
        tracing::error!("{MAX_RESTARTS} crashes within {CRASH_WINDOW_S} s: not restarting");
        return;
    };
    let Ok(exe) = std::env::current_exe() else { return };
    let list = crashes.iter().map(u64::to_string).collect::<Vec<_>>().join(",");
    match std::process::Command::new(exe)
        .args(std::env::args_os().skip(1))
        .env(CRASH_TIMES, list)
        .env(RESTARTED, "1")
        .env_remove(TEST_PANIC)
        .spawn()
    {
        Ok(child) => tracing::error!(pid = child.id(), "agent restarted after the crash"),
        Err(e) => tracing::error!("cannot restart the agent: {e}"),
    }
}

/// Starts the agent; a restarted one retries while the crashed process
/// releases the port and the devices (it is exiting).
async fn start_agent(config: AgentConfig) -> Result<AgentHandle, String> {
    let restarted = std::env::var_os(RESTARTED).is_some();
    if let (true, Some(addr)) = (restarted, config.listen) {
        // The crashed process frees the port once Windows has finished it
        // (~3 s measured): wait for that instead of half-starting repeatedly.
        let started = std::time::Instant::now();
        while std::net::TcpListener::bind(addr).is_err() && started.elapsed() < Duration::from_secs(10) {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        tracing::info!(ms = started.elapsed().as_millis() as u64, "port free after the crash");
    }
    let attempts = if restarted { 10 } else { 1 };
    let mut last = String::new();
    for attempt in 0..attempts {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        match Agent::start(config.clone()).await {
            Ok(a) => return Ok(a),
            Err(e) => last = e.to_string(),
        }
    }
    Err(last)
}

/// `OGH_TEST_PANIC_AFTER_S=N`: a thread panics after N seconds (checks the
/// crash restart on a real install).
fn arm_test_panic() {
    let Some(secs) = std::env::var(TEST_PANIC).ok().and_then(|v| v.parse::<u64>().ok()) else {
        return;
    };
    tracing::warn!(secs, "test panic armed");
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(secs));
        panic!("test panic ({TEST_PANIC})");
    });
}


fn main() -> ExitCode {
    let level = std::env::var("OGH_LOG")
        .ok()
        .and_then(|l| l.parse::<LevelFilter>().ok())
        .unwrap_or(LevelFilter::INFO);
    init_logging(level);
    let mut opts = match parse_args() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    // F-CRA-01: a restarted agent keeps the crash for the UI's dialog, its
    // reference written next to the panic in the log.
    opts.config.crash_times = std::env::var(CRASH_TIMES).map(|v| ogh_agent::crash::parse_times(&v)).unwrap_or_default();
    if let Some(c) = ogh_agent::crash::CrashReport::latest(&opts.config.crash_times) {
        tracing::warn!(reference = %c.reference_id, crashes = c.count, "started after a crash");
    }
    #[cfg(all(target_os = "macos", feature = "tray"))]
    if opts.tray {
        return macos::main(opts.config);
    }
    let rt = match runtime() {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("cannot start the runtime: {e}");
            return ExitCode::FAILURE;
        }
    };
    arm_test_panic();
    rt.block_on(async {
        let agent = match start_agent(opts.config).await {
            Ok(a) => a,
            Err(e) => {
                eprintln!("cannot start the agent: {e}");
                return ExitCode::FAILURE;
            }
        };
        #[cfg(all(feature = "tray", not(target_os = "macos")))]
        let _tray = opts.tray.then(|| agent.start_tray());
        #[cfg(not(all(feature = "tray", not(target_os = "macos"))))]
        let _ = opts.tray;
        let session_end = wait_for_stop(&agent).await;
        tracing::info!("stopping");
        stop(&agent, session_end).await;
        ExitCode::SUCCESS
    })
}

/// macOS with tray: AppKit on the main thread, tokio on another.
#[cfg(all(target_os = "macos", feature = "tray"))]
mod macos {
    use super::*;

    pub(super) fn main(config: AgentConfig) -> ExitCode {
        let (tx, rx) = std::sync::mpsc::channel::<Option<AgentHandle>>();
        let rt_thread = std::thread::Builder::new()
            .name("ogh-agent-rt".into())
            .spawn(move || {
                let rt = match runtime() {
                    Ok(rt) => rt,
                    Err(e) => {
                        eprintln!("cannot start the runtime: {e}");
                        let _ = tx.send(None);
                        return;
                    }
                };
                rt.block_on(async {
                    let agent = match Agent::start(config).await {
                        Ok(a) => a,
                        Err(e) => {
                            eprintln!("cannot start the agent: {e}");
                            let _ = tx.send(None);
                            return;
                        }
                    };
                    let _ = tx.send(Some(agent.clone()));
                    let session_end = wait_for_stop(&agent).await;
                    tracing::info!("stopping");
                    stop(&agent, session_end).await;
                });
                // The main thread is inside NSApplication::run, which never
                // returns: end the process from here.
                std::process::exit(0);
            });
        let rt_thread = match rt_thread {
            Ok(t) => t,
            Err(e) => {
                eprintln!("cannot start the agent thread: {e}");
                return ExitCode::FAILURE;
            }
        };
        match rx.recv() {
            Ok(Some(agent)) => {
                if let Err(e) = ogh_agent::tray::run_macos_main_loop(&agent) {
                    tracing::warn!("no status item: {e}");
                }
                // Without a status item, keep serving until stopped.
                let _ = rt_thread.join();
                ExitCode::SUCCESS
            }
            _ => ExitCode::FAILURE,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crash_restarts_are_limited_per_window() {
        assert_eq!(crashes_to_pass_on(None, 1000), Some(vec![1000]));
        assert_eq!(crashes_to_pass_on(Some("900,950"), 1000), Some(vec![900, 950, 1000]));
        // Three recent crashes: no fourth restart.
        assert_eq!(crashes_to_pass_on(Some("900,950,990"), 1000), None);
        // Old crashes no longer count.
        assert_eq!(crashes_to_pass_on(Some("1,2,3"), 1000), Some(vec![1000]));
        assert_eq!(crashes_to_pass_on(Some("garbage"), 1000), Some(vec![1000]));
    }
}
