//! Headless Open G HUB agent.
//!
//! ```text
//! ogh-agent [--port N] [--db PATH | --memory] [--sim] [--no-hardware]
//!           [--import-ghub PATH] [--no-foreground] [--no-ws]
//!           [--no-button-remap]
//! ```
//! The port can also be set with `OGH_AGENT_PORT`; the log level with
//! `OGH_LOG` (`error`, `warn`, `info`, `debug`, `trace`).

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::process::ExitCode;

use ogh_agent::{Agent, AgentConfig, ForegroundConfig, StoreLocation};
use tracing::level_filters::LevelFilter;

const USAGE: &str = "usage: ogh-agent [--port N] [--db PATH | --memory] [--sim] [--no-hardware]
                 [--import-ghub PATH] [--no-foreground] [--no-ws]
                 [--no-button-remap]";

fn parse_args() -> Result<AgentConfig, String> {
    let mut cfg = AgentConfig::default();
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
            "--no-foreground" => cfg.foreground = ForegroundConfig::Disabled,
            "--no-ws" => cfg.listen = None,
            "--no-button-remap" => cfg.remap_buttons = false,
            "-h" | "--help" => return Err(USAGE.into()),
            other => return Err(format!("unknown argument {other}\n{USAGE}")),
        }
    }
    Ok(cfg)
}

fn main() -> ExitCode {
    let level = std::env::var("OGH_LOG")
        .ok()
        .and_then(|l| l.parse::<LevelFilter>().ok())
        .unwrap_or(LevelFilter::INFO);
    tracing_subscriber::fmt().with_max_level(level).init();
    let cfg = match parse_args() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        // Blocking-pool threads (enumeration, store flush) exit quickly
        // once idle instead of lingering for tokio's default 10 s.
        .thread_keep_alive(std::time::Duration::from_secs(1))
        .max_blocking_threads(4)
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("cannot start the runtime: {e}");
            return ExitCode::FAILURE;
        }
    };
    rt.block_on(async {
        let agent = match Agent::start(cfg).await {
            Ok(a) => a,
            Err(e) => {
                eprintln!("cannot start the agent: {e}");
                return ExitCode::FAILURE;
            }
        };
        if let Err(e) = tokio::signal::ctrl_c().await {
            eprintln!("cannot wait for Ctrl-C: {e}");
        }
        tracing::info!("stopping");
        agent.shutdown().await;
        ExitCode::SUCCESS
    })
}
