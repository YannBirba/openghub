//! The agent service and its in-process handle.

use std::net::SocketAddr;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ogh_hid::sim::SimHandle;
use ogh_input::{ForegroundMonitor, ForegroundProcess};
use ogh_model::profile::DEFAULT_PROFILE_NAME;
use ogh_model::resolution::application_for_executable;
use ogh_model::{Application, DeviceInfo, DESKTOP_APPLICATION_NAME};
use ogh_protocol::{AnyPayload, Broadcast, Request, Response, TypeUrl, Verb};
use ogh_store::Store;
use serde_json::Value;
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot, watch};

use crate::bus::{Bus, Subscription};
use crate::buttons::Buttons;
use crate::config::{AgentConfig, ForegroundConfig, StoreLocation, WRITE_DEBOUNCE};
use crate::db::{lock, Db};
use crate::devices::{DeviceManager, Opened};
use crate::engine::{Applied, EngineState};
use crate::error::{AgentError, ApiError, ApiResult};
use crate::types::{urls, KnownList};
use crate::{api, hotplug, keys, ws};

/// Polling period used only when hotplug notifications are unavailable.
const FALLBACK_SCAN_PERIOD: Duration = Duration::from_secs(5);
/// Delay between a hotplug notification and the re-enumeration (lets the
/// OS finish creating every interface of the device).
const HOTPLUG_SETTLE: Duration = Duration::from_millis(300);

/// State shared by every task of the agent.
pub(crate) struct Inner {
    pub db: Arc<Db>,
    pub devices: DeviceManager,
    pub bus: Bus,
    pub engine: Mutex<EngineState>,
    pub buttons: Buttons,
    /// Signalled by [`AgentHandle::request_quit`] (tray "Quit").
    pub quit: tokio::sync::Notify,
    shutdown: watch::Sender<bool>,
    foreground_monitor: Mutex<Option<ForegroundMonitor>>,
    /// Logitech webcams (UVC, not HID++), by session id.
    pub cameras: Mutex<Vec<Camera>>,
    /// The active profile's Lua script (F-PRO-16).
    pub scripts_host: crate::script_runtime::ScriptHost,
    /// Where game scans look (F-PRO-04); `None`: the platform's places.
    pub scan_roots: Option<crate::app_scan::ScanRoots>,
    /// F-SET-07: log archive folder (`None`: the desktop).
    pub logs_dir: Option<std::path::PathBuf>,
    /// Logitech devices seen but not usable (F-HOM-14), listed `BLOCKED`.
    pub blocked: Mutex<Vec<Blocked>>,
    /// The first device scan finished (`GET /devices/list` is complete).
    pub scan_done: std::sync::atomic::AtomicBool,
    /// F-CRA-01: the crash this agent restarted after, until the UI has
    /// shown it (`/agent/crash`).
    pub(crate) last_crash: Mutex<Option<crate::crash::CrashReport>>,
    /// F-UPD-01: update in progress.
    pub(crate) updates: Mutex<crate::updates::Updates>,
    /// F-UPD-01: release feed (GitHub API, or `file://` in tests).
    pub(crate) update_feed: String,
    /// Real HID devices are scanned (not only simulated ones).
    pub(crate) scan_hardware: bool,
    /// Wireless receivers seen (F-PAI-02).
    pub(crate) receivers: Mutex<Vec<crate::receivers::Receiver>>,
    /// Wakes the battery poller (a device was attached).
    pub(crate) battery_poke: tokio::sync::Notify,
    /// Last battery reading per device id: `(percent, charging)` (F-TRY-02).
    pub(crate) battery_levels: Mutex<std::collections::HashMap<String, (Option<u8>, bool)>>,
    /// This agent, for background tasks started from `&self` methods.
    me: std::sync::OnceLock<std::sync::Weak<Inner>>,
    /// Onboard slot list per device (read once: ~1.5 s of HID reads).
    pub onboard_cache: Mutex<std::collections::HashMap<String, crate::api::OnboardSlotsView>>,
    /// Devices whose slot list is being read in the background.
    pub onboard_reading: Mutex<std::collections::HashSet<String>>,
    /// Test hook: user idle time used instead of the system's (F-LGT-17).
    pub(crate) idle_override: Mutex<Option<Duration>>,
    /// Draws the on-screen display (F-NOT-09); `None`: no OSD.
    pub(crate) osd: Mutex<Option<Arc<dyn crate::osd::OsdBackend>>>,
    /// Software lighting effects running (F-LGT-06).
    pub(crate) soft_fx: crate::lighting_fx::SoftFx,
    /// The session is ending and the shutdown effects were shown
    /// (F-LGT-16): the lighting is no longer changed by background tasks.
    pub(crate) pc_shutting_down: std::sync::atomic::AtomicBool,
    /// Devices darkened while the PC sleeps (F-BAT-07), with what their
    /// zones showed; empty while the PC is awake.
    pub(crate) pc_asleep: Mutex<std::collections::HashMap<String, Vec<ogh_hid::device::SavedZone>>>,
    /// Low battery lighting alerts (F-LGT-18).
    pub(crate) low_battery: crate::low_battery::LowBattery,
    /// Local integrations: OBS, Counter-Strike (F-INT-01/02/05).
    pub(crate) integrations: crate::integrations::Integrations,
}

/// A device the agent sees but cannot use, and why (G HUB's blocker types).
pub(crate) struct Blocked {
    pub path: String,
    pub info: DeviceInfo,
    /// `MISSING_DRIVER` (no access to the device: on Linux, the udev rule
    /// is not installed).
    pub blocker: &'static str,
}

/// Blocker of a device that failed to open: access denied means the
/// system does not let the agent reach it (Linux without the udev rule);
/// other errors (device busy, gone) are not reported.
pub(crate) fn blocker_of_open_error(e: &ogh_hid::Error) -> Option<&'static str> {
    match e {
        ogh_hid::Error::Io(io) if io.kind() == std::io::ErrorKind::PermissionDenied => Some("MISSING_DRIVER"),
        _ => None,
    }
}

/// Time given to USB devices to come back after the system resumes.
const RESUME_SETTLE: Duration = Duration::from_secs(2);

/// Opens a new handle on a receiver.
pub(crate) type OpenReceiver = dyn Fn() -> ogh_hid::Result<Box<dyn ogh_hid::transport::Transport + Send>> + Send + Sync;

/// Watches receiver `rx` for device connections (HID++ 1.0 `0x41`, after
/// turning its wireless notifications on): a device switched on or woken
/// up later is attached, one that disconnects is detached. The thread ends
/// with the receiver (read error) or the agent.
fn watch_receiver(inner: Arc<Inner>, rx: ogh_hid::transport::DeviceInfo, open: Arc<OpenReceiver>) {
    let (tx, mut events) = tokio::sync::mpsc::unbounded_channel::<ogh_hid::receiver::Event>();
    let stop = inner.shutdown.subscribe();
    let (reader_open, path) = (open.clone(), rx.path.clone());
    let started = std::thread::Builder::new().name("ogh-receiver".into()).stack_size(128 * 1024).spawn(move || {
        let Ok(mut reader) = reader_open() else { return };
        match reader_open().map(|t| ogh_hid::hidpp::Channel::new(t, ogh_hid::receiver::RECEIVER_INDEX)) {
            Ok(mut ch) => {
                if let Err(e) = ogh_hid::receiver::enable_connection_notifications(&mut ch) {
                    tracing::warn!(%path, "receiver notifications not enabled: {e}");
                }
            }
            Err(e) => tracing::warn!(%path, "receiver not opened: {e}"),
        }
        let mut buf = [0u8; 64];
        while !*stop.borrow() {
            match reader.read_timeout(&mut buf, Duration::from_millis(500)) {
                Ok(0) => {}
                Ok(n) => {
                    if let Some(e) = ogh_hid::receiver::event(&buf[..n]) {
                        if tx.send(e).is_err() {
                            break;
                        }
                    }
                }
                Err(_) => break,
            }
        }
    });
    if let Err(e) = started {
        tracing::warn!("receiver watcher not started: {e}");
        return;
    }
    tokio::spawn(async move {
        while let Some(e) = events.recv().await {
            use ogh_hid::receiver::Event;
            let c = match e {
                Event::Connection(c) => c,
                Event::Lock(l) => {
                    inner.pairing_lock(&rx.path, l);
                    continue;
                }
                Event::Unpaired(index) => {
                    let path = crate::devices::paired_path(&rx.path, index);
                    tracing::info!(%path, "unpaired");
                    if let Some(id) = inner.devices.id_of_path(&path) {
                        inner.detach(&id);
                    }
                    inner.receiver_changed(&rx.path);
                    continue;
                }
            };
            let path = crate::devices::paired_path(&rx.path, c.index);
            tracing::info!(%path, connected = c.connected, wpid = format!("{:04X}", c.wpid), "receiver connection");
            if c.connected {
                inner.pairing_connected(&rx.path);
                inner.paired_connected(&rx, &open, c.index).await;
            } else if let Some(id) = inner.devices.id_of_path(&path) {
                inner.detach(&id);
                inner.receiver_changed(&rx.path);
            }
        }
    });
}

/// The card `id` of a webcam slot: stored, or one of G HUB's built-in
/// filters (F-CAM-13), which exist without being stored.
fn slot_card(c: &crate::db::Cache, id: &str) -> Option<ogh_model::Card> {
    c.card(id).cloned().or_else(|| crate::camera_settings::builtin_filter(id))
}

/// A connected webcam.
#[derive(Debug, Clone)]
pub(crate) struct Camera {
    pub id: String,
    pub info: crate::webcam::CameraInfo,
    /// Last read controls (DirectShow reads take ~100 ms: served from here).
    pub controls: Option<Vec<crate::webcam::Control>>,
    /// Extended model (colour variant) the camera reports, read once at
    /// attach ([`crate::webcam::read_extended_model`]).
    pub extended_model: Option<u32>,
}

impl Camera {
    /// Device entry of `/devices/list`. The model extension (colour
    /// variant: `streamcam_ext1` is the graphite StreamCam, `streamcam` the
    /// white one) is the one the camera reports, else the one of the
    /// known-devices list (filled by G HUB for this serial number).
    pub fn device_info(&self, known: &KnownList) -> DeviceInfo {
        let (model, name) = crate::webcam::model(self.info.pid)
            .map(|(m, n)| (m.to_owned(), n.to_owned()))
            .unwrap_or_else(|| (format!("webcam_{:04x}", self.info.pid), self.info.name.clone()));
        let ext = self.extended_model.unwrap_or_else(|| known
            .known_list
            .iter()
            .find(|k| {
                k.device_type == "CAMERA"
                    && !self.info.serial.is_empty()
                    && k.serial_number.eq_ignore_ascii_case(&self.info.serial)
                    && (k.model_id == model || k.model_id.starts_with(&format!("{model}_ext")))
            })
            .map_or(0, |k| k.device_ext));
        DeviceInfo {
            id: self.id.clone(),
            pid: u32::from(self.info.pid),
            device_ext: ext,
            device_unit_id: self.info.serial.clone(),
            state: "ACTIVE".into(),
            connection_type: "USB".into(),
            display_connection_type: "USB".into(),
            device_type: "CAMERA".into(),
            device_model: model.clone(),
            device_base_model: model.clone(),
            display_name: name.clone(),
            extended_display_name: name,
            slot_prefix: model.replace('_', ""),
            // F-DEV-10: webcam settings are per instance
            // (`<signature>:<ATTRIBUTE>` slots), as in G HUB.
            individual_mode: true,
            // G HUB's form: CAMERA.<model>.<ext>.<serial>.
            device_signature: format!(
                "CAMERA.{model}.{ext}.{}",
                if self.info.serial.is_empty() { format!("{:04X}", self.info.pid) } else { self.info.serial.clone() }
            ),
            ..Default::default()
        }
    }
}

/// Entry point of the agent.
#[derive(Debug, Clone, Copy)]
pub struct Agent;

impl Agent {
    /// Starts the agent on the current tokio runtime (a `current_thread`
    /// runtime is enough and recommended) and returns its handle.
    pub async fn start(config: AgentConfig) -> Result<AgentHandle, AgentError> {
        let store = open_store(&config)?;
        let (db, dirty_rx) = Db::load(store)?;
        // The check and the load read every page: the settings now live in
        // memory, the page cache is not needed.
        if let Err(e) = db.with_store(ogh_store::Store::shrink_memory) {
            tracing::debug!("page cache not released: {e}");
        }
        let db = Arc::new(db);
        // Installs that imported G HUB silently on their first run (before
        // the import became a question) are not asked again.
        db.write(|c| {
            if c.settings.contains_key(keys::FIRST_RUN_VERSION)
                && !c.settings.contains_key(crate::config_io::GHUB_IMPORT_OFFERED)
            {
                c.set_setting_value(crate::config_io::GHUB_IMPORT_OFFERED, Value::Bool(true));
            }
        });
        first_run(&db);
        // Installed agent: the startup entry follows the saved setting.
        if matches!(config.store, StoreLocation::File(_)) {
            if let Some(on) = db.read(|c| c.setting::<bool>("autostart")) {
                if let Err(e) = crate::autostart::set(on) {
                    tracing::warn!("start with the session not applied: {e}");
                }
            }
        }
        let (shutdown, _) = watch::channel(false);
        let (buttons, spy_rx) = Buttons::new(config.remap_buttons, config.input.clone());
        let bus = Bus::new();
        let (script_tx, mut script_rx) = tokio::sync::mpsc::unbounded_channel();
        let scripts_host = crate::script_runtime::ScriptHost::new(config.input.clone(), bus.sender(), script_tx);
        let inner = Arc::new(Inner {
            db: db.clone(),
            devices: DeviceManager::default(),
            bus,
            scripts_host,
            engine: Mutex::new(EngineState::default()),
            buttons,
            quit: tokio::sync::Notify::new(),
            shutdown,
            foreground_monitor: Mutex::new(None),
            cameras: Mutex::new(Vec::new()),
            blocked: Mutex::new(Vec::new()),
            scan_roots: config.scan_roots.clone(),
            logs_dir: config.logs_dir.clone(),
            onboard_cache: Mutex::new(std::collections::HashMap::new()),
            onboard_reading: Mutex::new(std::collections::HashSet::new()),
            me: std::sync::OnceLock::new(),
            scan_done: std::sync::atomic::AtomicBool::new(false),
            last_crash: Mutex::new(crate::crash::CrashReport::latest(&config.crash_times)),
            updates: Mutex::new(crate::updates::Updates::default()),
            update_feed: config.update_feed.clone().unwrap_or_else(|| crate::updates::DEFAULT_FEED.into()),
            battery_poke: tokio::sync::Notify::new(),
            battery_levels: Mutex::new(std::collections::HashMap::new()),
            idle_override: Mutex::new(None),
            osd: Mutex::new(None),
            soft_fx: crate::lighting_fx::SoftFx::new(config.capture.clone()),
            pc_shutting_down: std::sync::atomic::AtomicBool::new(false),
            pc_asleep: Mutex::new(std::collections::HashMap::new()),
            low_battery: crate::low_battery::LowBattery::default(),
            integrations: crate::integrations::Integrations::new(matches!(config.input, crate::config::InputBackend::Platform)),
            receivers: Mutex::new(Vec::new()),
            scan_hardware: config.scan_hardware,
        });
        let _ = inner.me.set(Arc::downgrade(&inner));
        tokio::spawn(flusher(db, inner.bus.clone(), dirty_rx, inner.shutdown.subscribe()));
        tokio::spawn(crate::battery::poll_task(inner.clone(), inner.shutdown.subscribe()));
        tokio::spawn(crate::lighting_sleep::task(inner.clone(), inner.shutdown.subscribe()));
        // F-LUA-04: requests of the profile script.
        {
            let weak = Arc::downgrade(&inner);
            tokio::spawn(async move {
                while let Some(req) = script_rx.recv().await {
                    let Some(inner) = weak.upgrade() else { break };
                    match req {
                        crate::script_runtime::ScriptRequest::Dpi { levels, index } => inner.script_dpi(levels, index).await,
                    }
                }
            });
        }
        tokio::spawn(crate::buttons::event_task(
            inner.clone(),
            spy_rx,
            inner.shutdown.subscribe(),
        ));
        inner.refresh_active().await;
        // F-INT-02/05: what the integrations' settings ask at startup.
        inner.sync_integrations().await;

        if config.simulate_receiver {
            use ogh_hid::sim::{SimDevice, SimReceiver};
            let rx = SimReceiver::new(vec![SimDevice::g502_hero().paired(1, 0x407F).with_unified_battery(80, 0)]);
            rx.offer(SimDevice::g502_hero().paired(0, 0x4079));
            inner
                .attach_paired(SimReceiver::info(), move || {
                    Ok(Box::new(rx.open()) as Box<dyn ogh_hid::transport::Transport + Send>)
                })
                .await;
        }
        if let Some(blocker) = config.simulate_blocked {
            let hid = ogh_hid::transport::DeviceInfo {
                vid: 0x046D,
                pid: 0xC08B,
                interface: 1,
                usage_page: 0xFF00,
                usage: 2,
                path: "sim:blocked".into(),
                product: Some("G502 HERO".into()),
                serial: None,
                bluetooth: false,
            };
            let b = inner.blocked_entry(&hid, blocker);
            lock(&inner.blocked).push(b);
        }
        if config.simulate_g502 {
            if let Err(e) = inner.attach_simulated().await {
                tracing::error!("cannot attach the simulated G502: {e}");
            }
        }
        // The API opens first (the UI answers in milliseconds); devices are
        // scanned in the background and announced as they attach.
        let ws_addr = match config.listen {
            Some(addr) => {
                let listener = TcpListener::bind(addr).await?;
                let local = listener.local_addr()?;
                tracing::info!("WebSocket API on ws://{local}");
                tokio::spawn(ws::serve(
                    listener,
                    inner.clone(),
                    inner.shutdown.subscribe(),
                ));
                Some(local)
            }
            None => None,
        };
        if config.update_checks {
            crate::updates::spawn_periodic(inner.clone());
        }
        if config.scan_games_at_start {
            // F-PRO-04: like G HUB, installed games are found at start (after
            // the devices, which come first); a failure only goes to the log.
            let games = inner.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_secs(3)).await;
                if let Err(e) = games.scan_applications().await {
                    tracing::warn!("games scan at start failed: {e:?}");
                }
            });
        }
        if config.scan_hardware {
            let scan = inner.clone();
            tokio::spawn(async move {
                let started = std::time::Instant::now();
                scan.rescan().await;
                scan.scan_done.store(true, std::sync::atomic::Ordering::Release);
                tracing::info!(ms = started.elapsed().as_millis() as u64, "initial device scan done");
                // Start-up work (scan, DirectShow, onboard read) is over a few
                // seconds later: give its pages back so the idle agent stays
                // small; they come back on demand.
                let idle = scan.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    idle.trim_and_warm();
                });
                hotplug_task(scan).await;
            });
        } else {
            inner.scan_done.store(true, std::sync::atomic::Ordering::Release);
        }
        if let ForegroundConfig::Platform = config.foreground {
            inner.start_foreground();
        }
        Ok(AgentHandle {
            inner,
            rt: tokio::runtime::Handle::current(),
            ws_addr,
        })
    }

    /// Starts the agent on its own thread with a private `current_thread`
    /// runtime: the way for a non-tokio host (the GPUI app) to embed it.
    /// Every [`AgentHandle`] method then works from any thread / executor.
    pub fn start_in_background(config: AgentConfig) -> Result<AgentHandle, AgentError> {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("ogh-agent".into())
            .spawn(move || {
                let rt = match tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .thread_keep_alive(Duration::from_secs(1))
                    .max_blocking_threads(4)
                    .build()
                {
                    Ok(rt) => rt,
                    Err(e) => {
                        let _ = tx.send(Err(AgentError::Io(e)));
                        return;
                    }
                };
                rt.block_on(async move {
                    match Agent::start(config).await {
                        Ok(h) => {
                            let mut stop = h.inner.shutdown.subscribe();
                            let _ = tx.send(Ok(h));
                            while !*stop.borrow_and_update() {
                                if stop.changed().await.is_err() {
                                    break;
                                }
                            }
                        }
                        Err(e) => {
                            let _ = tx.send(Err(e));
                        }
                    }
                });
            })?;
        rx.recv()
            .map_err(|_| AgentError::Config("agent thread died during start-up".into()))?
    }
}

/// Backup of the settings database, refreshed at each sound start.
fn backup_path(path: &std::path::Path) -> std::path::PathBuf {
    path.with_extension("db.bak")
}

/// Opens the settings database (F-SET-10). A sound database is backed up
/// (`settings.db.bak`); a damaged one is moved aside
/// (`settings.db.corrupt-<unix time>`) and replaced by the backup (or a
/// new database), and the UI is told (`settingsLoadedFromBackup`). Other
/// failures (permissions, newer schema) stop the start as before: the
/// file is never touched then.
fn open_file_store(path: &std::path::Path) -> Result<Store, AgentError> {
    let sound = Store::open(path).and_then(|s| {
        if s.quick_check()? {
            Ok(s)
        } else {
            Err(ogh_store::StoreError::Sqlite(rusqlite_corrupt()))
        }
    });
    let s = match sound {
        Ok(s) => {
            s.enable_wal()?;
            if let Err(e) = s.backup_to(&backup_path(path)) {
                tracing::warn!("settings backup not written: {e}");
            }
            return Ok(s);
        }
        Err(e) if e.is_corrupt() => e,
        Err(e) => return Err(e.into()),
    };
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let aside = path.with_extension(format!("db.corrupt-{stamp}"));
    tracing::error!("settings database damaged ({s}): moved to {}", aside.display());
    std::fs::rename(path, &aside)?;
    for ext in ["db-wal", "db-shm"] {
        let side = path.with_extension(ext);
        if side.exists() {
            let _ = std::fs::rename(&side, aside.with_extension(format!("{ext}-{stamp}")));
        }
    }
    let backup = backup_path(path);
    let restored = backup.is_file() && std::fs::copy(&backup, path).is_ok();
    let store = match Store::open(path).and_then(|s| s.quick_check().map(|ok| (s, ok))) {
        Ok((s, true)) => s,
        _ => {
            tracing::error!("settings backup unusable: starting with new settings");
            let _ = std::fs::remove_file(path);
            Store::open(path)?
        }
    };
    tracing::warn!(restored, "settings loaded from the backup");
    store.enable_wal()?;
    let mut extra = match store.get_setting(crate::keys::CONFIGURATION_EXTRA)? {
        Some(serde_json::Value::Object(m)) => m,
        _ => serde_json::Map::new(),
    };
    extra.insert("settingsLoadedFromBackup".into(), serde_json::Value::Bool(true));
    store.set_setting(crate::keys::CONFIGURATION_EXTRA, &serde_json::Value::Object(extra))?;
    Ok(store)
}

/// The SQLite error of a damaged database (a failed `quick_check`).
fn rusqlite_corrupt() -> ogh_store::rusqlite::Error {
    ogh_store::rusqlite::Error::SqliteFailure(
        ogh_store::rusqlite::ffi::Error::new(ogh_store::rusqlite::ffi::SQLITE_CORRUPT),
        Some("quick_check failed".into()),
    )
}

fn open_store(config: &AgentConfig) -> Result<Store, AgentError> {
    let mut store = match &config.store {
        StoreLocation::Memory => Store::open_in_memory()?,
        StoreLocation::File(path) => {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            open_file_store(path)?
        }
    };
    let empty = store.list_applications()?.is_empty();
    if let Some(path) = &config.import_ghub {
        if empty {
            import(&mut store, path)?;
        } else {
            tracing::warn!("store not empty: G HUB settings not imported");
        }
    } else if empty && config.auto_import_ghub && matches!(config.store, StoreLocation::File(_)) {
        match crate::ghub_import::default_settings_path().filter(|p| p.is_file()) {
            Some(path) => {
                if let Err(e) = import(&mut store, &path) {
                    tracing::warn!("cannot import G HUB settings from {}: {e}", path.display());
                }
            }
            None => tracing::info!("first run: no G HUB settings found to import"),
        }
    }
    Ok(store)
}

/// Imports G HUB's settings through a private copy (the file is only read).
fn import(store: &mut Store, path: &Path) -> Result<(), AgentError> {
    let report = crate::ghub_import::import_copy(store, path)?;
    tracing::info!(?report, "imported G HUB settings from {}", path.display());
    Ok(())
}

/// First run: the desktop application with its default profile, as G HUB
/// creates them.
pub(crate) fn first_run(db: &Db) {
    db.write(|c| {
        if !c.apps.iter().any(|a| a.is_desktop()) {
            let id = uuid::Uuid::new_v4().to_string();
            c.upsert_app(Application {
                application_id: id.clone(),
                database_id: id.clone(),
                name: DESKTOP_APPLICATION_NAME.into(),
                is_installed: true,
                ..Default::default()
            });
            c.upsert_profile(api::default_profile(&id));
            tracing::info!("first run: desktop application and {DEFAULT_PROFILE_NAME} created");
        }
        if !c.settings.contains_key(keys::FIRST_RUN_VERSION) {
            c.set_setting_value(
                keys::FIRST_RUN_VERSION,
                Value::String(env!("CARGO_PKG_VERSION").into()),
            );
            c.set_setting_value(keys::PERSISTENT_PROFILE, Value::Object(Default::default()));
            for (k, v) in [
                ("language", Value::String(crate::locale::system_language())),
                ("home_layout", Value::String("grid".into())),
                ("notifications_enabled", Value::Bool(true)),
            ] {
                if !c.settings.contains_key(k) {
                    c.set_setting_value(k, v);
                }
            }
        }
    });
}

/// Retry delay of a failed settings write.
const WRITE_RETRY: Duration = Duration::from_secs(15);

/// `/settings/error` broadcast (G HUB: `{code}`, `PERMISSIONS` or other).
pub(crate) const SETTINGS_ERROR: &str = "/settings/error";

pub(crate) fn settings_error_payload(code: &str) -> Option<AnyPayload> {
    AnyPayload::pack(&TypeUrl::logi("settings", "Error"), &serde_json::json!({ "code": code })).ok()
}

/// Writes changes [`WRITE_DEBOUNCE`] after the last one (and at shutdown).
/// A failed write is retried every [`WRITE_RETRY`]; the first failure of a
/// series is broadcast on [`SETTINGS_ERROR`] (F-SET-10).
async fn flusher(
    db: Arc<Db>,
    bus: crate::bus::Bus,
    mut dirty: mpsc::UnboundedReceiver<()>,
    mut stop: watch::Receiver<bool>,
) {
    let mut failing = false;
    loop {
        if failing {
            tokio::select! {
                () = tokio::time::sleep(WRITE_RETRY) => {},
                m = dirty.recv() => if m.is_none() { break },
                _ = stop.changed() => break,
            }
        } else {
            tokio::select! {
                m = dirty.recv() => if m.is_none() { break },
                _ = stop.changed() => break,
            }
        }
        // Debounce: wait until no change for WRITE_DEBOUNCE.
        loop {
            tokio::select! {
                _ = tokio::time::sleep(WRITE_DEBOUNCE) => break,
                m = dirty.recv() => if m.is_none() { break },
                _ = stop.changed() => break,
            }
        }
        db.flush().await;
        match (db.write_error(), failing) {
            (Some(code), false) => {
                failing = true;
                bus.publish(Broadcast::new(SETTINGS_ERROR, settings_error_payload(code)));
            }
            (None, true) => {
                failing = false;
                tracing::info!("settings written again");
            }
            _ => {}
        }
        if *stop.borrow() {
            break;
        }
    }
    db.flush().await;
}

/// Releases the resident pages of the process (Windows `EmptyWorkingSet`;
/// no-op elsewhere): what is used again is paged back in.
pub(crate) fn trim_memory() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::ProcessStatus::K32EmptyWorkingSet;
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        // SAFETY: pseudo-handle of the current process.
        let ok = unsafe { K32EmptyWorkingSet(GetCurrentProcess()) } != 0;
        tracing::debug!(ok, "working set trimmed");
    }
}

async fn hotplug_task(inner: Arc<Inner>) {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let monitor = hotplug::start(tx);
    let mut stop = inner.shutdown.subscribe();
    loop {
        if monitor.is_some() {
            tokio::select! {
                m = rx.recv() => if m.is_none() { break },
                _ = stop.changed() => break,
            }
            tokio::time::sleep(HOTPLUG_SETTLE).await;
            while rx.try_recv().is_ok() {}
        } else {
            tokio::select! {
                _ = tokio::time::sleep(FALLBACK_SCAN_PERIOD) => {}
                _ = stop.changed() => break,
            }
        }
        inner.rescan().await;
    }
}

impl Inner {
    /// Receiver of the shutdown signal (`true` once stopping).
    #[cfg(feature = "tray")]
    pub(crate) fn shutdown_signal(&self) -> watch::Receiver<bool> {
        self.shutdown.subscribe()
    }

    /// Re-enumerates webcams; broadcasts each arrival / removal.
    pub(crate) async fn rescan_cameras(&self) {
        let found = tokio::task::spawn_blocking(crate::webcam::enumerate)
            .await
            .unwrap_or_default();
        let (added, removed) = {
            let mut cams = lock(&self.cameras);
            let removed: Vec<Camera> = cams
                .iter()
                .filter(|c| !found.iter().any(|f| f.path == c.info.path))
                .cloned()
                .collect();
            cams.retain(|c| found.iter().any(|f| f.path == c.info.path));
            let mut added = Vec::new();
            for info in found {
                if cams.iter().any(|c| c.info.path == info.path) {
                    continue;
                }
                let n = (0..).find(|n| !cams.iter().any(|c| c.id == format!("cam{n:08}"))).unwrap_or(0);
                // One extension-unit read per attach (about a millisecond).
                let extended_model = crate::webcam::read_extended_model(&info.path);
                let cam = Camera { id: format!("cam{n:08}"), info, controls: None, extended_model };
                cams.push(cam.clone());
                added.push(cam);
            }
            (added, removed)
        };
        for cam in &removed {
            tracing::info!(id = %cam.id, "webcam detached");
            let mut info = cam.device_info(&self.known_list());
            info.state = "NOT_CONNECTED".into();
            self.publish_device(&info);
        }
        for cam in &added {
            let info = cam.device_info(&self.known_list());
            tracing::info!(id = %cam.id, name = %cam.info.name, serial = %cam.info.serial, ext = info.device_ext, "webcam attached");
            self.remember_known(&info);
            self.publish_device(&info);
            self.apply_camera_cards(cam.id.clone(), info.device_signature.clone(), false);
        }
    }

    /// Applies the settings cards of webcam `id` (its per-instance slots,
    /// F-DEV-10 / F-CAM-14) to its UVC controls, in the background. In
    /// broadcast mode (F-CAM-12) the camera is left to other software.
    /// `filter_off`: a filter was just taken off (F-CAM-13), the controls
    /// it set and no card sets go back to the camera's defaults.
    pub(crate) fn apply_camera_cards(&self, id: String, signature: String, filter_off: bool) {
        let Some(inner) = self.self_arc() else { return };
        if self.broadcast_mode(&signature) {
            tracing::info!(%id, "webcam in broadcast mode: settings not applied");
            return;
        }
        tokio::spawn(async move {
            let Some(cam) = inner.camera(&id) else { return };
            let path = cam.info.path.clone();
            let read = path.clone();
            let Ok(Ok(controls)) =
                tokio::task::spawn_blocking(move || crate::webcam::read_controls(&read)).await
            else {
                return;
            };
            let writes: Vec<crate::webcam::SetControl> = inner.db.read(|c| {
                let pf = crate::engine::persistent_features(c);
                let cards: Vec<ogh_model::Card> = crate::camera_settings::ATTRIBUTES
                    .iter()
                    .filter_map(|(attr, _)| {
                        let slot = crate::camera_settings::slot(&signature, attr);
                        let card_id = &pf.assignments.iter().find(|a| a.slot_id == slot)?.card_id;
                        slot_card(c, card_id)
                    })
                    .collect();
                let mut writes = crate::camera_settings::plan_cards(&cards, &controls, filter_off);
                // F-CAM-07: the anti-flicker choice.
                let hz = c.setting::<u32>(&crate::compat::anti_flicker_key(&signature));
                let value = hz.and_then(crate::webcam::power_line_value);
                let current = controls.iter().find(|k| k.name == "powerLineFrequency").map(|k| k.value);
                if let (Some(v), Some(now)) = (value, current) {
                    if v != now {
                        writes.push(crate::webcam::SetControl { name: "powerLineFrequency".into(), value: v, auto: None });
                    }
                }
                writes
            });
            if writes.is_empty() {
                inner.cache_camera_controls(&id, controls);
                return;
            }
            let n = writes.len();
            let applied = tokio::task::spawn_blocking(move || {
                let ok = writes
                    .iter()
                    .filter(|w| match crate::webcam::set_control(&path, w) {
                        Ok(()) => true,
                        Err(e) => {
                            tracing::debug!(control = %w.name, "webcam setting not applied: {e}");
                            false
                        }
                    })
                    .count();
                (ok, crate::webcam::read_controls(&path))
            })
            .await;
            if let Ok((ok, now)) = applied {
                tracing::info!(%id, applied = ok, of = n, "webcam settings cards applied");
                if let Ok(now) = now {
                    inner.cache_camera_controls(&id, now);
                }
            }
        });
    }

    /// Re-applies the settings cards of every connected webcam (a preset
    /// was chosen for one of their slots, F-CAM-02); `filters_off`: the
    /// signatures of the cameras whose filter was taken off (F-CAM-13).
    pub(crate) fn reapply_cameras(&self, filters_off: &[&str]) {
        let known = self.known_list();
        let cams: Vec<(String, String)> = lock(&self.cameras)
            .iter()
            .map(|c| (c.id.clone(), c.device_info(&known).device_signature))
            .collect();
        for (id, signature) in cams {
            let off = filters_off.contains(&signature.as_str());
            self.apply_camera_cards(id, signature, off);
        }
    }

    /// Records a UVC change of webcam `signature` into the card of its
    /// per-instance slot; a read-only card is replaced by an editable copy.
    /// While a filter is on (F-CAM-13), changes of the controls it sets go
    /// to the filter (an edited filter is G HUB's "CUSTOM" one).
    pub(crate) fn record_camera_setting(&self, signature: &str, set: &crate::webcam::SetControl) {
        use crate::camera_settings::{attribute_of, is_filter, slot as slot_of, FILTER_CONTROLS, VIDEO_SETTINGS};
        let Some(image_attr) = attribute_of(&set.name) else { return };
        let video_slot = slot_of(signature, VIDEO_SETTINGS);
        let image_slot = slot_of(signature, image_attr);
        let result = self.db.write(|c| -> crate::error::ApiResult<()> {
            let mut pf = crate::engine::persistent_features(c);
            let card_of = |slot: &str| {
                let id = &pf.assignments.iter().find(|a| a.slot_id == slot)?.card_id;
                slot_card(c, id)
            };
            let filter = FILTER_CONTROLS
                .contains(&set.name.as_str())
                .then(|| card_of(&video_slot))
                .flatten()
                .filter(is_filter);
            let (attr, slot) = if filter.is_some() { (VIDEO_SETTINGS, &video_slot) } else { (image_attr, &image_slot) };
            let current = filter.or_else(|| card_of(slot));
            let mut card = match current {
                Some(card) if !card.read_only => card,
                base => {
                    let card = crate::camera_settings::manual_card(
                        uuid::Uuid::new_v4().to_string(),
                        attr,
                        &crate::camera_settings::model_signature(signature),
                        base.as_ref(),
                    );
                    pf.assignments.retain(|a| &a.slot_id != slot);
                    pf.assignments.push(ogh_model::Assignment {
                        slot_id: slot.clone(),
                        card_id: card.id.clone(),
                    });
                    c.set_setting(keys::PERSISTENT_FEATURES, &pf)?;
                    card
                }
            };
            crate::camera_settings::record(&mut card, set);
            c.upsert_card(card);
            Ok(())
        });
        if let Err(e) = result {
            tracing::warn!(slot = %image_slot, "webcam setting not recorded: {e}");
        }
    }

    /// Reads the onboard slot list in the background so the UI never waits
    /// for it (a full read is ~1.5 s of HID traffic).
    pub(crate) fn self_arc(&self) -> Option<Arc<Inner>> {
        self.me.get().and_then(std::sync::Weak::upgrade)
    }

    fn warm_onboard_cache(&self, id: &str) {
        let Ok(dev) = self.devices.get(id) else { return };
        if dev.info.capabilities.onboard_profiles.is_none() {
            return;
        }
        // A simulated device answers instantly on demand; warming it would
        // only hold its worker while tests drive it.
        if self.devices.sim_handle(id).is_some() {
            return;
        }
        let Some(inner) = self.self_arc() else { return };
        tokio::spawn(async move {
            // Once the device is idle: the read holds its HID channel ~1.5 s.
            tokio::time::sleep(Duration::from_secs(2)).await;
            inner.read_onboard_in_background(dev);
        });
    }

    /// Reads (and caches) the slot list of `dev` in the background, unless
    /// it is cached or a read is already running.
    pub(crate) fn read_onboard_in_background(&self, dev: crate::devices::Connected) {
        let id = dev.info.id.clone();
        if lock(&self.onboard_cache).contains_key(&id) || !lock(&self.onboard_reading).insert(id.clone()) {
            return;
        }
        let Some(inner) = self.self_arc() else {
            lock(&self.onboard_reading).remove(&id);
            return;
        };
        tokio::spawn(async move {
            let started = std::time::Instant::now();
            match inner.onboard_view(&dev).await {
                Ok(_) => tracing::info!(%id, ms = started.elapsed().as_millis() as u64, "onboard slots cached"),
                Err(e) => tracing::debug!(%id, "onboard slots not read: {e}"),
            }
            lock(&inner.onboard_reading).remove(&id);
        });
    }

    /// Tray "Quit": tells the UI to close (`/agent/quit` broadcast), lets
    /// the WebSocket deliver it, then stops the agent.
    pub(crate) async fn quit_everything(&self) {
        self.bus
            .publish(ogh_protocol::Broadcast::new(keys::PATH_AGENT_QUIT, None));
        tokio::time::sleep(Duration::from_millis(300)).await;
        self.quit.notify_one();
    }

    /// Stores the controls read from webcam `id`.
    pub(crate) fn cache_camera_controls(&self, id: &str, controls: Vec<crate::webcam::Control>) {
        if let Some(c) = lock(&self.cameras).iter_mut().find(|c| c.id == id) {
            c.controls = Some(controls);
        }
    }

    /// F-CAM-16: drops the cached controls of webcam `id` (it restarts:
    /// the next read asks the camera again).
    pub(crate) fn forget_camera_controls(&self, id: &str) {
        if let Some(c) = lock(&self.cameras).iter_mut().find(|c| c.id == id) {
            c.controls = None;
        }
    }

    /// The webcam with session id `id`.
    pub(crate) fn camera(&self, id: &str) -> Option<Camera> {
        lock(&self.cameras).iter().find(|c| c.id == id).cloned()
    }

    /// Device entries of the connected webcams.
    pub(crate) fn camera_infos(&self) -> Vec<DeviceInfo> {
        let known = self.known_list();
        lock(&self.cameras).iter().map(|c| c.device_info(&known)).collect()
    }

    /// The known-devices list (`devices/known`).
    pub(crate) fn known_list(&self) -> KnownList {
        self.db.read(|c| c.setting(keys::KNOWN_DEVICES)).unwrap_or_default()
    }

    /// Re-enumerates HID++ devices: attaches new ones, detaches gone ones.
    pub(crate) async fn rescan(&self) {
        self.rescan_cameras().await;
        let found = match tokio::task::spawn_blocking(ogh_hid::transport::enumerate_hidpp).await {
            Ok(Ok(list)) => list,
            Ok(Err(e)) => {
                tracing::warn!("HID enumeration failed: {e}");
                return;
            }
            Err(e) => {
                tracing::warn!("HID enumeration task failed: {e}");
                return;
            }
        };
        let current = self.devices.hardware_paths();
        // Blocked devices unplugged: gone from the list.
        let unplugged: Vec<DeviceInfo> = {
            let mut blocked = lock(&self.blocked);
            let (gone, kept): (Vec<_>, Vec<_>) = blocked.drain(..).partition(|b| !found.iter().any(|f| f.path == b.path));
            *blocked = kept;
            gone.into_iter().map(|b| b.info).collect()
        };
        for mut info in unplugged {
            info.state = "NOT_CONNECTED".into();
            self.publish_device(&info);
        }
        // A device behind a receiver goes with its receiver.
        let present = |p: &String| {
            let base = crate::devices::receiver_of(p).unwrap_or(p);
            found.iter().any(|f| f.path == base)
        };
        for gone in current.iter().filter(|p| !present(p)) {
            if let Some(id) = self.devices.id_of_path(gone) {
                self.detach(&id);
            }
        }
        // Receivers: their paired devices, once per receiver.
        let (receivers, found): (Vec<_>, Vec<_>) = found.into_iter().partition(ogh_hid::transport::DeviceInfo::is_receiver);
        self.receivers_gone(&receivers.iter().map(|r| r.path.as_str()).collect::<Vec<_>>());
        for rx in receivers {
            if current.iter().any(|p| crate::devices::receiver_of(p) == Some(rx.path.as_str())) {
                continue;
            }
            let path = rx.path.clone();
            self.attach_paired(rx, move || ogh_hid::transport::open(&path)).await;
        }
        for info in found.into_iter().filter(|f| !current.contains(&f.path)) {
            let path = info.path.clone();
            match tokio::task::spawn_blocking(move || Opened::open(&path)).await {
                Ok(Ok(opened)) => {
                    lock(&self.blocked).retain(|b| b.path != info.path);
                    if let Err(e) = self.attach(opened).await {
                        tracing::warn!("cannot attach {}: {e}", info.path);
                    }
                }
                Ok(Err(e)) => match blocker_of_open_error(&e) {
                    Some(blocker) if !lock(&self.blocked).iter().any(|b| b.path == info.path) => {
                        tracing::warn!(path = %info.path, blocker, "device seen but not usable: {e}");
                        let b = self.blocked_entry(&info, blocker);
                        self.publish_device(&b.info);
                        lock(&self.blocked).push(b);
                    }
                    Some(_) => {}
                    None => tracing::debug!("cannot open {}: {e}", info.path),
                },
                Err(e) => tracing::warn!("open task failed: {e}"),
            }
        }
    }

    /// Device entry of a blocked device: what the HID listing tells.
    fn blocked_entry(&self, hid: &ogh_hid::transport::DeviceInfo, blocker: &'static str) -> Blocked {
        let n = lock(&self.blocked).len();
        let name = hid.product.clone().unwrap_or_else(|| format!("Logitech {:04X}", hid.pid));
        Blocked {
            path: hid.path.clone(),
            info: DeviceInfo {
                id: format!("blk{n:08x}"),
                pid: u32::from(hid.pid),
                state: "BLOCKED".into(),
                connection_type: "USB".into(),
                display_connection_type: "USB".into(),
                display_name: name.clone(),
                extended_display_name: name,
                ..Default::default()
            },
            blocker,
        }
    }

    /// See [`AgentHandle::resumed`].
    pub(crate) async fn resumed(&self) {
        tokio::time::sleep(RESUME_SETTLE).await;
        tracing::info!("system resumed: devices refreshed and profile applied again");
        if self.scan_hardware {
            self.rescan().await;
        }
        self.apply_all().await;
        self.battery_poke.notify_one();
    }

    /// Probes the slots of receiver `rx` and attaches every device that
    /// answers (F-PAI-08: LIGHTSPEED / Unifying / Bolt).
    pub(crate) async fn attach_paired<F>(&self, rx: ogh_hid::transport::DeviceInfo, open: F)
    where
        F: Fn() -> ogh_hid::Result<Box<dyn ogh_hid::transport::Transport + Send>> + Send + Sync + 'static,
    {
        let open: Arc<OpenReceiver> = Arc::new(open);
        let path = rx.path.clone();
        self.receiver_arrived(&rx, Some(open.clone()));
        let (info, scan) = (rx.clone(), open.clone());
        let found = tokio::task::spawn_blocking(move || {
            ogh_hid::Device::open_all_paired(&info, || scan())
                .into_iter()
                .map(|(i, d)| Opened::paired(d, &info.path, i))
                .collect::<Vec<_>>()
        })
        .await
        .unwrap_or_default();
        tracing::info!(%path, paired = found.len(), "receiver");
        for opened in found {
            if let Err(e) = self.attach(opened).await {
                tracing::warn!("cannot attach a device of {path}: {e}");
            }
        }
        self.receiver_changed(&path);
        if let Some(me) = self.self_arc() {
            watch_receiver(me, rx, open);
        }
    }

    /// A device of receiver `rx` connected (switched on, woke up): opened
    /// and attached unless already there. It may need a moment before it
    /// answers HID++ 2.0 requests.
    async fn paired_connected(&self, rx: &ogh_hid::transport::DeviceInfo, open: &Arc<OpenReceiver>, index: u8) {
        let path = crate::devices::paired_path(&rx.path, index);
        if self.devices.id_of_path(&path).is_some() {
            return;
        }
        for attempt in 0..4 {
            let (info, open) = (rx.clone(), open.clone());
            let opened = tokio::task::spawn_blocking(move || {
                let t = open()?;
                ogh_hid::Device::from_transport_at(t, &info, Some(index)).map(|d| Opened::paired(d, &info.path, index))
            })
            .await;
            match opened {
                Ok(Ok(o)) => {
                    if let Err(e) = self.attach(o).await {
                        tracing::warn!(%path, "cannot attach: {e}");
                    }
                    self.receiver_changed(&rx.path);
                    return;
                }
                Ok(Err(e)) => tracing::debug!(%path, attempt, "not answering yet: {e}"),
                Err(e) => tracing::warn!("open task failed: {e}"),
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
    }

    /// Entries of the blocked devices.
    pub(crate) fn blocked_infos(&self) -> Vec<DeviceInfo> {
        lock(&self.blocked).iter().map(|b| b.info.clone()).collect()
    }

    /// Blocker type of blocked device `id`.
    pub(crate) fn blocker_of(&self, id: &str) -> Option<&'static str> {
        lock(&self.blocked).iter().find(|b| b.info.id == id).map(|b| b.blocker)
    }

    pub(crate) async fn attach_simulated(&self) -> ApiResult<DeviceInfo> {
        let opened = tokio::task::spawn_blocking(Opened::simulated)
            .await
            .map_err(|e| ApiError::runtime(e.to_string()))??;
        self.attach(opened).await
    }

    /// Registers a device, restores its onboard-mode preference, records
    /// it as known, broadcasts the change and applies the active profile.
    async fn attach(&self, opened: Opened) -> ApiResult<DeviceInfo> {
        let mut info = self
            .devices
            .insert(opened)
            .map_err(|e| ApiError::runtime(e.to_string()))?;
        tracing::info!(id = %info.id, name = %info.display_name, "device attached");
        self.battery_poke.notify_one();
        let sig = info.device_signature.clone();
        let want_onboard = self
            .db
            .read(|c| c.setting::<bool>(&keys::onboard_mode(&sig)))
            .unwrap_or(false);
        let dev = self.devices.get(&info.id)?;
        if dev.info.capabilities.onboard_profiles.is_some() && info.onboard_mode != want_onboard {
            // HYPOTHESIS: like G HUB, the agent drives devices in host mode
            // unless the user enabled onboard memory mode for them.
            use ogh_hid::features::onboard::OnboardMode;
            let mode = if want_onboard {
                OnboardMode::Onboard
            } else {
                OnboardMode::Host
            };
            match dev.worker.call(move |d| d.set_onboard_mode(mode)).await? {
                Ok(()) => {
                    if let Some(i) = self.devices.set_onboard_flag(&info.id, want_onboard) {
                        info = i;
                    }
                }
                Err(e) => tracing::warn!("cannot switch onboard mode: {e}"),
            }
        }
        self.remember_known(&info);
        // F-HOM-02: shown as "Initializing…" (not selectable) while the
        // active profile is written to it, then ACTIVE.
        if let Some(i) = self.devices.set_state(&info.id, "INITIALIZING") {
            info = i;
        }
        self.publish_device(&info);
        let dev = self.devices.get(&info.id)?;
        if let Err(e) = self.apply_to(&dev).await {
            tracing::warn!(id = %info.id, "cannot apply profile: {e}");
        }
        // F-AUD-04: headsets do not keep their sidetone.
        self.restore_sidetone(&dev).await;
        if let Some(i) = self.devices.set_state(&info.id, "ACTIVE") {
            info = i;
            self.publish_device(&info);
        }
        // After the device is configured: the slot read is long HID traffic
        // and must not delay the profile (buttons, DPI, lighting).
        self.warm_onboard_cache(&info.id);
        Ok(info)
    }

    pub(crate) fn detach(&self, id: &str) -> Option<DeviceInfo> {
        let info = self.devices.detach(id)?;
        lock(&self.onboard_cache).remove(id);
        self.buttons.forget(id);
        tracing::info!(%id, "device detached");
        self.publish_device(&info);
        Some(info)
    }

    fn publish_device(&self, info: &DeviceInfo) {
        match AnyPayload::pack(&urls::device_info(), info) {
            Ok(p) => self.bus.publish(ogh_protocol::Broadcast::new(
                keys::PATH_DEVICE_STATE,
                Some(p),
            )),
            Err(e) => tracing::error!("cannot pack device info: {e}"),
        }
    }

    fn remember_known(&self, info: &DeviceInfo) {
        self.db.write(|c| {
            let mut known: KnownList = c.setting(keys::KNOWN_DEVICES).unwrap_or_default();
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_millis());
            if known.record(&info.device_model, &info.device_type, info.device_ext, &info.device_unit_id, now) {
                if let Err(e) = c.set_setting(keys::KNOWN_DEVICES, &known) {
                    tracing::warn!("cannot record known device: {e}");
                }
            }
        });
    }

    fn start_foreground(self: &Arc<Self>) {
        let (tx, mut rx) = mpsc::unbounded_channel::<Option<ForegroundProcess>>();
        match ogh_input::watch_foreground(move |p| {
            let _ = tx.send(p);
        }) {
            Ok(m) => *lock(&self.foreground_monitor) = Some(m),
            Err(e) => {
                tracing::warn!("foreground watching unavailable: {e}");
                return;
            }
        }
        let inner = self.clone();
        let mut stop = self.shutdown.subscribe();
        // Direct query of the foreground window, the truth once events
        // settle: Windows reports focus changes out of order (alt-tab into
        // a game: the game, then explorer's closing task switcher 5 ms
        // later), which left the desktop profile active in game.
        let watcher = Arc::new(Mutex::new(ogh_input::platform_watcher()));
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    p = rx.recv() => match p {
                        Some(mut p) => {
                            tokio::time::sleep(FOREGROUND_SETTLE).await;
                            while let Ok(next) = rx.try_recv() {
                                p = next;
                            }
                            let w = watcher.clone();
                            let now = tokio::task::spawn_blocking(move || lock(&w).foreground())
                                .await
                                .ok()
                                .flatten();
                            let p = now.or(p);
                            let exe = p.map(|p| p.exe_path.to_string_lossy().into_owned());
                            match exe.as_deref() {
                                Some(e) if !is_transient_foreground(e) => inner.set_foreground(Some(e)).await,
                                // Unreadable process (elevated, exiting) or a
                                // transient system / own window: keep the
                                // current application.
                                _ => tracing::info!(?exe, "foreground ignored"),
                            }
                        }
                        None => break,
                    },
                    _ = stop.changed() => break,
                }
            }
        });
    }

    /// Foreground executable changed: resolve the application and switch
    /// profile if needed.
    pub(crate) async fn set_foreground(&self, exe: Option<&str>) {
        let app = exe.and_then(|exe| {
            self.db.read(|c| {
                application_for_executable(&c.applications(), exe).map(|a| a.id().to_owned())
            })
        });
        {
            let mut s = lock(&self.engine);
            if s.foreground_app == app {
                return;
            }
            tracing::info!(?exe, ?app, "foreground application changed");
            s.foreground_app = app;
            s.manual = None;
        }
        self.refresh_active().await;
    }
}

/// Wait after a focus event before reading the real foreground window.
const FOREGROUND_SETTLE: Duration = Duration::from_millis(80);

/// Windows that briefly take the focus without the user switching
/// application: Open G HUB itself, the shell's task switcher, start menu,
/// search, notification centre, input method, lock screen. Switching to the
/// desktop profile for them made a game's profile flicker off.
pub(crate) fn is_transient_foreground(exe: &str) -> bool {
    const TRANSIENT: &[&str] = &[
        "ogh-ui",
        "ogh-agent",
        "shellexperiencehost",
        "startmenuexperiencehost",
        "searchhost",
        "searchapp",
        "searchui",
        "textinputhost",
        "lockapp",
        "applicationframehost",
        "shellhost",
        "ctfmon",
        "taskmgr",
        "consent",
    ];
    let name = exe
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(exe)
        .to_ascii_lowercase();
    let stem = name.strip_suffix(".exe").unwrap_or(&name);
    TRANSIENT.contains(&stem)
}

/// Handle on a running agent. Cheap to clone, `Send + Sync`; every method
/// works from any thread and any async executor.
#[derive(Clone)]
pub struct AgentHandle {
    inner: Arc<Inner>,
    rt: tokio::runtime::Handle,
    ws_addr: Option<SocketAddr>,
}

impl std::fmt::Debug for AgentHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AgentHandle")
            .field("ws_addr", &self.ws_addr)
            .finish()
    }
}

impl AgentHandle {
    /// Sends a request, exactly as a WebSocket client would, and waits for
    /// the response. `SUBSCRIBE` only validates the path here: use
    /// [`AgentHandle::subscribe`] to receive broadcasts.
    pub async fn request(&self, req: Request) -> Response {
        let (tx, rx) = oneshot::channel();
        let inner = self.inner.clone();
        let req2 = req.clone();
        self.rt.spawn(async move {
            let _ = tx.send(inner.dispatch(&req2).await);
        });
        match rx.await {
            Ok(r) => r,
            Err(_) => ApiError::runtime("agent stopped").into_response(&req),
        }
    }

    /// Blocking variant of [`AgentHandle::request`] for synchronous code.
    /// Must not be called from inside the agent's own runtime.
    pub fn request_blocking(&self, req: Request) -> Response {
        let (tx, rx) = std::sync::mpsc::channel();
        let inner = self.inner.clone();
        let req2 = req.clone();
        self.rt.spawn(async move {
            let _ = tx.send(inner.dispatch(&req2).await);
        });
        rx.recv()
            .unwrap_or_else(|_| ApiError::runtime("agent stopped").into_response(&req))
    }

    /// Convenience: `GET path`.
    pub async fn get(&self, path: &str) -> Response {
        self.request(Request::new("", Verb::Get, path)).await
    }

    /// Convenience: `verb path payload` with any serialisable payload
    /// (no `@type` needed in requests).
    pub async fn send<T: serde::Serialize>(&self, verb: Verb, path: &str, payload: &T) -> Response {
        let req = Request::new("", verb, path);
        let req = match serde_json::to_value(payload) {
            Ok(Value::Object(fields)) => req.with_payload(AnyPayload::new("", fields)),
            _ => req,
        };
        self.request(req).await
    }

    /// Broadcasts of `path` (a concrete path or a template such as
    /// `/onboard_profiles/%(id)s/onboard_mode`). `NO_SUCH_PATH` when the
    /// path does not accept `SUBSCRIBE`.
    pub fn subscribe(&self, path: &str) -> Result<Subscription, ApiError> {
        if api::is_subscribable(path) {
            Ok(Subscription::new(&self.inner.bus, path))
        } else {
            Err(ApiError::no_such_path())
        }
    }

    /// Address of the WebSocket server, when enabled.
    pub fn ws_addr(&self) -> Option<SocketAddr> {
        self.ws_addr
    }

    /// Reports the foreground executable (hosts that watch focus
    /// themselves, tests). Automatic switching is driven by `ogh-input`
    /// otherwise.
    pub async fn set_foreground_executable(&self, exe: Option<&str>) {
        let inner = self.inner.clone();
        let exe = exe.map(str::to_owned);
        let (tx, rx) = oneshot::channel();
        self.rt.spawn(async move {
            inner.set_foreground(exe.as_deref()).await;
            let _ = tx.send(());
        });
        let _ = rx.await;
    }

    /// Attaches an emulated device (tests: wireless variants…).
    pub async fn attach_simulated_device(&self, dev: ogh_hid::sim::SimDevice) -> Result<DeviceInfo, ApiError> {
        let inner = self.inner.clone();
        let (tx, rx) = oneshot::channel();
        self.rt.spawn(async move {
            let opened = tokio::task::spawn_blocking(move || Opened::simulated_device(dev)).await;
            let r = match opened {
                Ok(Ok(o)) => inner.attach(o).await,
                Ok(Err(e)) => Err(ApiError::runtime(e.to_string())),
                Err(e) => Err(ApiError::runtime(e.to_string())),
            };
            let _ = tx.send(r);
        });
        rx.await.map_err(|_| ApiError::runtime("agent stopped"))?
    }

    /// Attaches the devices paired to a simulated receiver (tests).
    pub async fn attach_simulated_receiver(&self, rx: ogh_hid::sim::SimReceiver) {
        let inner = self.inner.clone();
        let (tx, done) = oneshot::channel();
        self.rt.spawn(async move {
            let info = rx.hid_info();
            inner
                .attach_paired(info, move || Ok(Box::new(rx.open()) as Box<dyn ogh_hid::transport::Transport + Send>))
                .await;
            let _ = tx.send(());
        });
        let _ = done.await;
    }

    /// Attaches a new simulated G502 HERO; returns its `Device.Info`.
    pub async fn attach_simulated_g502(&self) -> Result<DeviceInfo, ApiError> {
        let inner = self.inner.clone();
        let (tx, rx) = oneshot::channel();
        self.rt.spawn(async move {
            let _ = tx.send(inner.attach_simulated().await);
        });
        rx.await.map_err(|_| ApiError::runtime("agent stopped"))?
    }

    /// Detaches a device as if it were unplugged (simulation, tests).
    pub fn detach_device(&self, id: &str) -> Option<DeviceInfo> {
        self.inner.detach(id)
    }

    /// Pauses (`true`) or resumes automatic profile switching: while
    /// paused, the profile active at that moment stays active whatever the
    /// foreground application.
    pub async fn set_auto_switch_paused(&self, paused: bool) {
        let inner = self.inner.clone();
        let (tx, rx) = oneshot::channel();
        self.rt.spawn(async move {
            inner.set_auto_switch_paused(paused).await;
            let _ = tx.send(());
        });
        let _ = rx.await;
    }

    /// Whether automatic profile switching is paused.
    pub fn auto_switch_paused(&self) -> bool {
        self.inner.auto_switch_paused()
    }

    /// Records a webcam control change for camera `signature` (what
    /// `SET /webcam/<id>/controls` does after writing the camera; public
    /// for tests, which have no camera).
    #[doc(hidden)]
    pub fn record_camera_setting(&self, signature: &str, name: &str, value: i32, auto: Option<bool>) {
        self.inner.record_camera_setting(
            signature,
            &crate::webcam::SetControl { name: name.into(), value, auto },
        );
    }

    /// Lists a webcam that is not there (product `pid`, serial `serial`)
    /// and returns its session id; its device path leads nowhere, so every
    /// camera read or write fails (public for tests, which have no camera).
    #[doc(hidden)]
    pub fn add_test_camera(&self, pid: u16, serial: &str) -> String {
        let mut cams = lock(&self.inner.cameras);
        let n = (0..).find(|n| !cams.iter().any(|c| c.id == format!("cam{n:08}"))).unwrap_or(0);
        let id = format!("cam{n:08}");
        cams.push(Camera {
            id: id.clone(),
            info: crate::webcam::CameraInfo {
                path: format!("/nonexistent/ogh-test-camera-{serial}"),
                vid: crate::webcam::LOGITECH_VID,
                pid,
                name: "Test camera".into(),
                serial: serial.into(),
            },
            controls: Some(Vec::new()),
            extended_model: None,
        });
        id
    }

    /// Gives memory back and re-warms the button press path (run by the
    /// agent itself when idle; public for tests).
    #[doc(hidden)]
    pub fn trim_and_warm(&self) {
        self.inner.trim_and_warm();
    }

    /// Asks the host process to stop the agent (tray "Quit"): tells the UI
    /// to close, then wakes [`AgentHandle::quit_requested`].
    pub fn request_quit(&self) {
        let inner = self.inner.clone();
        self.rt.spawn(async move { inner.quit_everything().await });
    }

    /// Resolves once [`AgentHandle::request_quit`] was called.
    pub async fn quit_requested(&self) {
        self.inner.quit.notified().await;
    }

    /// Shows the notification-area icon (Windows, Linux StatusNotifierItem)
    /// for as long as the returned [`crate::tray::Tray`] lives. macOS uses
    /// [`crate::tray::run_macos_main_loop`] instead.
    #[cfg(feature = "tray")]
    pub fn start_tray(&self) -> crate::tray::Tray {
        let _guard = self.rt.enter();
        crate::tray::start(self.inner.clone())
    }

    #[cfg(feature = "tray")]
    pub(crate) fn parts(&self) -> (Arc<Inner>, tokio::runtime::Handle) {
        (self.inner.clone(), self.rt.clone())
    }

    /// Installs the on-screen display backend (F-NOT-09; the tray does it
    /// on Windows; tests install a recorder). `None` removes it.
    pub fn set_osd_backend(&self, backend: Option<Arc<dyn crate::osd::OsdBackend>>) {
        self.inner.set_osd_backend(backend);
    }

    /// Recent host-mode button events (`GET /input_tracker/events`).
    pub fn button_events(&self) -> crate::buttons::ButtonEventList {
        self.inner.buttons.recent()
    }

    /// Simulator state of a simulated device (tests, demo UI).
    pub fn sim_handle(&self, id: &str) -> Option<SimHandle> {
        self.inner.devices.sim_handle(id)
    }

    /// Re-applies the active profile to a device; returns what was written.
    pub async fn reapply(&self, id: &str) -> Result<Applied, ApiError> {
        let inner = self.inner.clone();
        let id = id.to_owned();
        let (tx, rx) = oneshot::channel();
        self.rt.spawn(async move {
            let r = match inner.devices.get(&id) {
                Ok(dev) => inner.apply_to(&dev).await,
                Err(e) => Err(e),
            };
            let _ = tx.send(r);
        });
        rx.await.map_err(|_| ApiError::runtime("agent stopped"))?
    }

    /// Test hook (F-SET-10): writes to the settings database fail
    /// (`true`, as on a read-only file) or work again.
    #[doc(hidden)]
    pub fn simulate_read_only_settings(&self, on: bool) {
        if let Err(e) = self.inner.db.with_store(|s| s.set_query_only(on)) {
            tracing::warn!("query_only not set: {e}");
        }
    }

    /// Test hook (F-LGT-14/17): the user idle time seen by the lighting
    /// sleep task (`None`: the system's again).
    #[doc(hidden)]
    pub fn simulate_idle_time(&self, idle: Option<Duration>) {
        *lock(&self.inner.idle_override) = idle;
    }

    /// Port of the game state server while it listens (F-INT-05; tests).
    #[doc(hidden)]
    pub fn game_state_port(&self) -> Option<u16> {
        self.inner.integrations.gsi_port()
    }

    /// Whether a game drives the lighting (F-INT-05; tests).
    #[doc(hidden)]
    pub fn game_lighting_active(&self) -> bool {
        self.inner.integrations.game.active()
    }

    /// Devices with a software lighting effect running (F-LGT-06; tests).
    pub fn software_effects_running(&self) -> usize {
        self.inner.soft_fx.active()
    }

    /// Whether the screen and sound capture threads of the lighting
    /// effects run (F-LGT-09/10: only while an effect needs them).
    pub fn capture_running(&self) -> (bool, bool) {
        self.inner.soft_fx.live().running()
    }

    /// Writes pending settings changes now.
    pub async fn flush(&self) {
        let db = self.inner.db.clone();
        let (tx, rx) = oneshot::channel();
        self.rt.spawn(async move {
            db.flush().await;
            let _ = tx.send(());
        });
        let _ = rx.await;
    }

    /// The system woke up (F-TRY-05): devices may have been reset or
    /// re-enumerated while it slept. After the USB stack settles, the
    /// device list is refreshed, the active profile applied again and the
    /// batteries read. Callable from any thread.
    pub fn resumed(&self) {
        let inner = self.inner.clone();
        self.rt.spawn(async move { inner.resumed().await });
    }

    /// The system is about to sleep (F-BAT-07): the devices with PC-state
    /// LIGHTSYNC go dark, from any thread outside the agent's runtime.
    /// Waits at most 3 s (the system sleeps once the caller returns).
    /// Returns how many devices were darkened.
    pub fn suspending(&self) -> usize {
        let inner = self.inner.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        self.rt.spawn(async move {
            let _ = tx.send(crate::power_effects::on_pc_suspend(&inner).await);
        });
        rx.recv_timeout(Duration::from_secs(3)).unwrap_or(0)
    }

    /// The system woke up (F-BAT-07): the devices darkened by
    /// [`Self::suspending`] show again what they showed, from any thread
    /// outside the agent's runtime (at most 3 s). Returns how many.
    pub fn waking(&self) -> usize {
        let inner = self.inner.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        self.rt.spawn(async move {
            let _ = tx.send(crate::power_effects::on_pc_resume(&inner).await);
        });
        rx.recv_timeout(Duration::from_secs(3)).unwrap_or(0)
    }

    /// Writes every pending setting now, from any thread (the session is
    /// ending: the process may be killed right after).
    pub fn save_now(&self) {
        match self.inner.db.flush_now() {
            Ok(n) => tracing::info!(written = n, "settings saved"),
            Err(e) => tracing::warn!("settings not saved: {e}"),
        }
    }

    /// The user session is ending (log off, shutdown, restart): saves the
    /// settings and shows the shutdown effects (F-LGT-16), from any thread
    /// outside the agent's runtime. Waits at most 3 s (the system goes on
    /// once the caller returns). Returns how many devices were changed.
    pub fn session_ending(&self) -> usize {
        self.save_now();
        let inner = self.inner.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        self.rt.spawn(async move {
            let _ = tx.send(crate::power_effects::on_pc_shutdown(&inner).await);
        });
        rx.recv_timeout(Duration::from_secs(3)).unwrap_or(0)
    }

    /// Shows the shutdown effects (F-LGT-16) from within the runtime, e.g.
    /// after [`Self::shutdown`] when SIGTERM ends the session. Returns how
    /// many devices were changed.
    pub async fn show_shutdown_effects(&self) -> usize {
        let inner = self.inner.clone();
        let (tx, rx) = oneshot::channel();
        self.rt.spawn(async move {
            let _ = tx.send(crate::power_effects::on_pc_shutdown(&inner).await);
        });
        rx.await.unwrap_or(0)
    }

    /// Stops background tasks and the WebSocket server, after flushing the
    /// settings. Idempotent.
    pub async fn shutdown(&self) {
        let inner = self.inner.clone();
        let (tx, rx) = oneshot::channel();
        self.rt.spawn(async move {
            inner.restore_buttons().await;
            let _ = tx.send(());
        });
        let _ = rx.await;
        self.flush().await;
        lock(&self.inner.foreground_monitor).take();
        let _ = self.inner.shutdown.send(true);
    }
}

#[cfg(test)]
mod foreground_tests {
    use super::is_transient_foreground;

    #[test]
    fn transient_windows_are_recognised() {
        assert!(is_transient_foreground(r"C:\Windows\SystemApps\ShellExperienceHost_cw5n1h2txyewy\ShellExperienceHost.exe"));
        assert!(is_transient_foreground(r"C:\Users\me\AppData\Local\Programs\OpenGHUB\ogh-ui.exe"));
        assert!(is_transient_foreground("/usr/bin/ogh-ui"));
        assert!(!is_transient_foreground(r"C:\Program Files (x86)\Steam\steamapps\common\Counter-Strike Global Offensive\game\bin\win64\cs2.exe"));
        assert!(!is_transient_foreground(r"C:\Windows\explorer.exe"));
    }
}

#[cfg(test)]
mod blocker_tests {
    use super::blocker_of_open_error;

    /// F-HOM-14: access denied is G HUB's "missing driver" blocker (on
    /// Linux: the udev rule); other open errors are not blockers.
    #[test]
    fn open_errors_become_blockers() {
        let denied = ogh_hid::Error::Io(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
        assert_eq!(blocker_of_open_error(&denied), Some("MISSING_DRIVER"));
        let gone = ogh_hid::Error::Io(std::io::Error::from(std::io::ErrorKind::NotFound));
        assert_eq!(blocker_of_open_error(&gone), None);
        assert_eq!(blocker_of_open_error(&ogh_hid::Error::Backend("busy".into())), None);
    }
}
