//! Open G HUB agent: the background service behind the UI.
//!
//! It owns the settings (SQLite through `ogh-store`, cached in memory and
//! written back with a 500 ms debounce), the connected devices (one I/O
//! thread each, event-driven hotplug), the profile engine (automatic
//! switching from the foreground application, application of DPI / report
//! rate / lighting) and an event bus. Clients talk to it with G HUB's own
//! protocol (`ogh-protocol`), either in-process through [`AgentHandle`] or
//! over a WebSocket on `127.0.0.1` ([`config::DEFAULT_PORT`]).
//!
//! The agent runs on a single-threaded tokio runtime and has no periodic
//! timer while idle: device I/O threads sleep on their queues, hotplug and
//! foreground changes are OS notifications, database writes are only
//! scheduled after a change.
//!
//! ```no_run
//! use ogh_agent::{Agent, AgentConfig};
//! use ogh_protocol::{Request, Verb};
//!
//! // From a non-tokio host (e.g. the GPUI app):
//! let agent = Agent::start_in_background(AgentConfig::simulated())?;
//! let resp = agent.request_blocking(Request::new("1", Verb::Get, "/devices/list"));
//! assert!(resp.code().is_success());
//! # Ok::<(), ogh_agent::AgentError>(())
//! ```
//!
//! Behaviour that could not be observed on G HUB (every `SET`/`REMOVE`
//! payload, the engine's precedence rules…) is documented with
//! `HYPOTHESIS:` notes.

#![warn(missing_docs)]

pub mod app_scan;
pub(crate) mod audio;
pub(crate) mod launch;
pub(crate) mod scripts;
#[cfg(feature = "lua")]
pub(crate) mod script_runtime;
#[cfg(not(feature = "lua"))]
#[path = "script_runtime_off.rs"]
pub(crate) mod script_runtime;
mod agent;
mod api;
mod autostart;
mod battery;
mod receivers;
mod camera_settings;
mod bus;
pub mod buttons;
pub mod capture;
mod compat;
pub mod config;
pub mod crash;
mod config_io;
mod config_profiles;
mod db;
pub mod devices;
mod engine;
mod error;
pub mod ghub_import;
mod game_binds;
mod game_commands;
mod updates;
mod hotplug;
mod integrations;
mod macro_validate;
mod maintenance;
mod onboard_save;
pub mod keys;
mod locale;
/// Default `language` (the OS display language), for tests on any locale.
#[doc(hidden)]
pub use locale::system_language;
pub mod logs;
mod pairing;
mod notify;
pub mod osd;
mod device_effects;
mod lighting_effects;
mod lighting_fx;
mod lighting_live;
mod lighting_sleep;
mod power_effects;
mod low_battery;
mod release_notes;
#[cfg(feature = "tray")]
pub mod tray;
pub mod types;
#[doc(hidden)]
pub mod webcam;
mod webcam_routes;
mod keyboard_routes;
mod hosts_routes;
mod audio_routes;
mod battery_routes;
mod light_routes;
mod wheel_routes;
mod ws;

pub use agent::{Agent, AgentHandle};
pub use api::{is_subscribable, routes, UNIFIED_PROFILES_PATHS};
pub use bus::Subscription;
pub use config::{AgentConfig, ForegroundConfig, InputBackend, StoreLocation, DEFAULT_PORT};
pub use engine::Applied;
pub use error::{AgentError, ApiError};
pub use ws::SUBPROTOCOL;
