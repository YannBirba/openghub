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

/// Waits for Ctrl-C or the tray's *Quit agent*.
async fn wait_for_stop(agent: &AgentHandle) {
    tokio::select! {
        r = tokio::signal::ctrl_c() => if let Err(e) = r {
            eprintln!("cannot wait for Ctrl-C: {e}");
        },
        () = agent.quit_requested() => tracing::info!("quit requested from the tray"),
    }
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
    let file = (!std::io::stderr().is_terminal()).then(log_file).flatten();
    match file {
        Some(f) => tracing_subscriber::fmt()
            .with_max_level(level)
            .with_ansi(false)
            .with_writer(std::sync::Mutex::new(f))
            .init(),
        None => tracing_subscriber::fmt().with_max_level(level).init(),
    }
    tracing::info!("--- ogh-agent {} started", env!("CARGO_PKG_VERSION"));
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        tracing::error!("panic: {info}");
        default_hook(info);
    }));
}

fn main() -> ExitCode {
    let level = std::env::var("OGH_LOG")
        .ok()
        .and_then(|l| l.parse::<LevelFilter>().ok())
        .unwrap_or(LevelFilter::INFO);
    init_logging(level);
    let opts = match parse_args() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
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
    rt.block_on(async {
        let agent = match Agent::start(opts.config).await {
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
        wait_for_stop(&agent).await;
        tracing::info!("stopping");
        agent.shutdown().await;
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
                    wait_for_stop(&agent).await;
                    tracing::info!("stopping");
                    agent.shutdown().await;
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
