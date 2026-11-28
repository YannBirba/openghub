//! Agent configuration.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::time::Duration;

/// Default WebSocket port.
///
/// G HUB listens on 9010; Open G HUB uses 9110 so both can run side by side.
pub const DEFAULT_PORT: u16 = 9110;

/// Environment variable overriding the WebSocket port.
pub const PORT_ENV: &str = "OGH_AGENT_PORT";

/// Debounce of database writes: changes are flushed this long after the
/// last modification (one transaction per burst).
pub const WRITE_DEBOUNCE: Duration = Duration::from_millis(500);

/// Where the settings live.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreLocation {
    /// In-memory database (tests, demos): nothing persists.
    Memory,
    /// SQLite file.
    File(PathBuf),
}

impl StoreLocation {
    /// `<data_local_dir>/OpenGHUB/settings.db` (e.g.
    /// `%LOCALAPPDATA%\OpenGHUB\settings.db`, `~/.local/share/OpenGHUB/…`,
    /// `~/Library/Application Support/OpenGHUB/…`).
    pub fn default_file() -> Option<Self> {
        dirs::data_local_dir().map(|d| Self::File(d.join("OpenGHUB").join("settings.db")))
    }
}

/// How the agent learns about the foreground application.
#[derive(Debug, Clone, Default)]
pub enum ForegroundConfig {
    /// The platform watcher of `ogh-input` (event driven where possible).
    #[default]
    Platform,
    /// No automatic switching (the desktop profile stays active unless the
    /// host calls [`crate::AgentHandle::set_foreground_executable`]).
    Disabled,
}

/// Where synthetic input (assignments and macros run by the agent) goes.
#[derive(Debug, Clone, Default)]
pub enum InputBackend {
    /// The OS injector of `ogh-input` (`SendInput`, uinput, `CGEventPost`),
    /// opened on first use.
    #[default]
    Platform,
    /// Recorded instead of injected (tests).
    Recording(ogh_input::RecordingSynth),
    /// Dropped.
    Disabled,
}

/// Agent start-up options.
#[derive(Debug, Clone)]
pub struct AgentConfig {
    /// Settings database.
    pub store: StoreLocation,
    /// G HUB `settings.db` imported when the store is empty.
    pub import_ghub: Option<PathBuf>,
    /// When the settings file is new (empty store), import G HUB's own
    /// `settings.db` if one is found (see [`crate::ghub_import`]). Ignored
    /// for in-memory stores and when `import_ghub` is set. Off by default:
    /// the UI asks the user first (`GET/SET /ghub/import`).
    pub auto_import_ghub: bool,
    /// Attach a simulated G502 HERO (`sim:g502-hero`) at start-up.
    pub simulate_g502: bool,
    /// List a simulated device the agent cannot use, with this blocker type
    /// (`MISSING_DRIVER`…): previews and tests of F-HOM-14.
    pub simulate_blocked: Option<&'static str>,
    /// Attach a simulated LIGHTSPEED receiver with one paired mouse and
    /// one waiting in pairing mode (previews of F-PAI-01/04).
    pub simulate_receiver: bool,
    /// Discover real HID++ devices (and watch hotplug).
    pub scan_hardware: bool,
    /// WebSocket listen address; `None` disables the server (embedded use).
    pub listen: Option<SocketAddr>,
    /// Foreground watching.
    pub foreground: ForegroundConfig,
    /// Host-mode button handling: divert the buttons whose assignment is
    /// not their native click through 0x8110 and run the assignment in the
    /// agent (see `docs/hidpp-buttons.md`). `false` leaves every button to
    /// the firmware.
    pub remap_buttons: bool,
    /// Destination of synthetic input.
    pub input: InputBackend,
    /// Where `SET /applications/scan` looks for games (F-PRO-04); `None`:
    /// the launchers' usual places on this system.
    pub scan_roots: Option<crate::app_scan::ScanRoots>,
    /// Looks for installed games once the devices are attached, as G HUB
    /// does at start (new games added with a default profile).
    pub scan_games_at_start: bool,
    /// F-UPD-01: release feed (`None`: the project's GitHub releases).
    pub update_feed: Option<String>,
    /// F-UPD-02: periodic update checks (off for tests and previews).
    pub update_checks: bool,
    /// Where `SAVE` of `/logging/ghub_backend/trigger` writes the log
    /// archive (F-SET-07); `None`: the desktop.
    pub logs_dir: Option<std::path::PathBuf>,
    /// Screen and sound of the lighting effects (F-LGT-09/10): the
    /// platform's capture unless replaced (tests, previews).
    pub capture: crate::capture::CaptureSources,
    /// F-CRA-01: times (unix seconds) of the crashes this agent restarted
    /// after (`OGH_CRASH_TIMES` of the binary); empty after a normal start.
    pub crash_times: Vec<u64>,
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            store: StoreLocation::default_file().unwrap_or(StoreLocation::Memory),
            import_ghub: None,
            auto_import_ghub: false,
            simulate_g502: false,
            simulate_blocked: None,
            simulate_receiver: false,
            scan_hardware: true,
            listen: Some(SocketAddr::new(
                IpAddr::V4(Ipv4Addr::LOCALHOST),
                port_from_env().unwrap_or(DEFAULT_PORT),
            )),
            foreground: ForegroundConfig::Platform,
            remap_buttons: true,
            input: InputBackend::Platform,
            scan_roots: None,
            scan_games_at_start: true,
            // `OGH_UPDATE_FEED`: another release feed (tests, staging).
            update_feed: std::env::var("OGH_UPDATE_FEED").ok().filter(|f| !f.is_empty()),
            update_checks: true,
            logs_dir: None,
            capture: crate::capture::CaptureSources::default(),
            crash_times: Vec::new(),
        }
    }
}

impl AgentConfig {
    /// Configuration for tests and UI previews: in-memory store, simulated
    /// G502, no hardware scan, no WebSocket, no foreground watching.
    pub fn simulated() -> Self {
        Self {
            store: StoreLocation::Memory,
            import_ghub: None,
            auto_import_ghub: false,
            simulate_g502: true,
            simulate_blocked: None,
            simulate_receiver: false,
            scan_hardware: false,
            listen: None,
            foreground: ForegroundConfig::Disabled,
            remap_buttons: true,
            input: InputBackend::Disabled,
            // Tests and previews do not read the machine's game libraries.
            scan_roots: Some(crate::app_scan::ScanRoots::default()),
            scan_games_at_start: false,
            update_feed: None,
            update_checks: false,
            logs_dir: None,
            capture: crate::capture::CaptureSources::default(),
            crash_times: Vec::new(),
        }
    }

    /// Sets the WebSocket port on 127.0.0.1 (`0` = ephemeral).
    pub fn with_port(mut self, port: u16) -> Self {
        self.listen = Some(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port));
        self
    }
}

/// Port from [`PORT_ENV`], if set and valid.
pub fn port_from_env() -> Option<u16> {
    std::env::var(PORT_ENV).ok()?.trim().parse().ok()
}
