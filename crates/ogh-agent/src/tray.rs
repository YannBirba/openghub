//! The agent's notification-area icon (feature `tray`): what the menu
//! shows and does. The OS side is `ogh_input::tray`.
//!
//! Menu: *Open Open G HUB* (also the primary click), the profiles of the
//! active profile's application (check mark on the active one; choosing one
//! activates it), *All profiles* (one submenu per application, the desktop
//! first), *Enable profile switching* (unchecked = paused), *Quit*. Labels
//! follow the language shared with the UI (see [`crate::locale`]). Everything is
//! read synchronously from the agent's in-memory cache when the menu opens;
//! a task refreshes the tooltip / menu when the active profile or the
//! profile list changes (bus broadcasts, no polling).

use std::sync::{Arc, Mutex, OnceLock, Weak};

use ogh_input::tray::{self, TrayHandle, TrayItem, TrayModel};
use ogh_model::profile::DEFAULT_PROFILE_NAME;
use ogh_model::DESKTOP_APPLICATION_NAME;

use crate::agent::Inner;
use crate::db::lock;
use crate::keys;
use crate::locale::{tr, Table};

const ID_OPEN: u32 = 1;
const ID_PAUSE: u32 = 2;
const ID_QUIT: u32 = 3;
/// "More settings…" of a device (opens the UI).
const ID_MORE: u32 = 4;
/// Information lines (not clickable).
const ID_INFO: u32 = 5;
/// Profile entries are `ID_PROFILE_BASE + index`.
const ID_PROFILE_BASE: u32 = 100;

/// Title of the UI window (`ogh-ui`).
const UI_WINDOW_TITLE: &str = "Open G HUB";

/// Display text of a name that may be a G HUB localisation key: its
/// translation in `table`, else a readable form of the key.
fn label(table: &Table, name: &str) -> String {
    if let Some(text) = table.get(name).filter(|t| !t.is_empty()) {
        return text.clone();
    }
    match name {
        DEFAULT_PROFILE_NAME => "Default".into(),
        DESKTOP_APPLICATION_NAME => "Desktop".into(),
        n if ogh_model::l10n::is_localization_key(n) => {
            let mut out = String::new();
            for (i, w) in n.split('_').filter(|w| !w.is_empty()).enumerate() {
                if i > 0 {
                    out.push(' ');
                }
                let lower = w.to_lowercase();
                let mut c = lower.chars();
                if let Some(f) = c.next() {
                    out.extend(f.to_uppercase());
                    out.push_str(c.as_str());
                }
            }
            out
        }
        n => n.to_owned(),
    }
}

/// Starts `ogh-ui` (next to the agent executable, else from `PATH`), or
/// brings its window to the front when it already runs (Windows).
pub fn open_ui() {
    if tray::focus_window(UI_WINDOW_TITLE) {
        return;
    }
    let exe = if cfg!(windows) {
        "ogh-ui.exe"
    } else {
        "ogh-ui"
    };
    let beside = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(exe)))
        .filter(|p| p.exists());
    let program = beside.unwrap_or_else(|| exe.into());
    match std::process::Command::new(&program).spawn() {
        // The child outlives the menu click; a thread reaps it when it
        // quits (no zombie `ogh-ui` left on Linux / macOS).
        Ok(mut child) => {
            tracing::info!(pid = child.id(), "started {}", program.display());
            let _ = std::thread::Builder::new().name("ogh-ui-reaper".into()).stack_size(64 * 1024).spawn(move || {
                let _ = child.wait();
            });
        }
        Err(e) => tracing::warn!("cannot start {}: {e}", program.display()),
    }
}

struct Model {
    inner: Arc<Inner>,
    rt: tokio::runtime::Handle,
    /// Profile ids of the menu last shown, by entry.
    shown: Mutex<Vec<String>>,
    /// The icon, to refresh it after an action (set once shown).
    handle: OnceLock<Weak<TrayHandle>>,
}

impl Model {
    /// Runs `action` on the agent, then refreshes the icon (check marks).
    fn run<F>(&self, action: F)
    where
        F: std::future::Future<Output = ()> + Send + 'static,
    {
        let handle = self.handle.get().cloned();
        self.rt.spawn(async move {
            action.await;
            if let Some(h) = handle.and_then(|w| w.upgrade()) {
                h.refresh();
            }
        });
    }
}

/// One application of the *All profiles* submenu.
struct AppProfiles {
    label: String,
    is_desktop: bool,
    /// `(profile id, label)`.
    profiles: Vec<(String, String)>,
}

impl Model {
    /// Catalogue of the language shared with the UI (`language` setting),
    /// else of the OS display language.
    fn table(&self) -> std::sync::Arc<Table> {
        self.inner.ui_table()
    }

    /// The "notifications" setting (on unless switched off).
    fn notifications_enabled(&self) -> bool {
        self.inner.notifications_enabled()
    }

    /// `(application label, [(profile id, label)], active id)`.
    fn profiles(&self, t: &Table) -> (String, Vec<(String, String)>, String) {
        let active = self.inner.active_profile();
        self.inner.db.read(|c| {
            let Some(app_id) = c.profile(&active).map(|p| p.application_id.clone()) else {
                return (String::new(), Vec::new(), active.clone());
            };
            let app = c.app(&app_id).map(|a| label(t, &a.name)).unwrap_or_default();
            let list = c
                .profiles
                .iter()
                .filter(|p| p.application_id == app_id && !p.disabled)
                .map(|p| (p.id.clone(), label(t, &p.name)))
                .collect();
            (app, list, active.clone())
        })
    }

    /// Every application with enabled profiles: the desktop first, then by
    /// name.
    fn all_profiles(&self, t: &Table) -> Vec<AppProfiles> {
        let mut apps: Vec<AppProfiles> = self.inner.db.read(|c| {
            c.apps
                .iter()
                .map(|a| AppProfiles {
                    label: label(t, &a.name),
                    is_desktop: a.name == DESKTOP_APPLICATION_NAME,
                    profiles: c
                        .profiles
                        .iter()
                        .filter(|p| p.application_id == a.application_id && !p.disabled)
                        .map(|p| (p.id.clone(), label(t, &p.name)))
                        .collect(),
                })
                .filter(|a| !a.profiles.is_empty())
                .collect()
        });
        apps.sort_by(|a, b| {
            b.is_desktop
                .cmp(&a.is_desktop)
                .then_with(|| a.label.to_lowercase().cmp(&b.label.to_lowercase()))
        });
        apps
    }
}

/// Check items for `profiles`, recording each id in `ids` (its index is the
/// item id minus [`ID_PROFILE_BASE`]).
fn profile_items(profiles: Vec<(String, String)>, active: &str, ids: &mut Vec<String>) -> Vec<TrayItem> {
    profiles
        .into_iter()
        .map(|(id, name)| {
            let item = TrayItem::Check {
                id: ID_PROFILE_BASE + u32::try_from(ids.len()).unwrap_or(0),
                label: name,
                checked: id == active,
            };
            ids.push(id);
            item
        })
        .collect()
}

impl TrayModel for Model {
    fn tooltip(&self) -> String {
        let t = self.table();
        let (app, list, active) = self.profiles(&t);
        match list.iter().find(|(id, _)| *id == active) {
            Some((_, name)) => format!("Open G HUB — {app}: {name}"),
            None => "Open G HUB".into(),
        }
    }

    fn menu(&self) -> Vec<TrayItem> {
        let t = self.table();
        let (app, list, active) = self.profiles(&t);
        let mut ids = Vec::new();
        let current = profile_items(list, &active, &mut ids);
        let all = self
            .all_profiles(&t)
            .into_iter()
            .map(|a| TrayItem::Submenu {
                label: a.label,
                items: profile_items(a.profiles, &active, &mut ids),
            })
            .collect();
        *lock(&self.shown) = ids;
        let mut items = vec![
            TrayItem::Action {
                id: ID_OPEN,
                label: tr(&t, "TRAY_MENU_LAUNCH", "Launch Open G HUB"),
                enabled: true,
            },
            TrayItem::Separator,
        ];
        // F-TRY-02: one entry per connected device, with its connection and
        // battery (G HUB's tray texts).
        let batteries = lock(&self.inner.battery_levels).clone();
        let devices = device_items(&t, &self.inner.device_infos(), &batteries);
        if !devices.is_empty() {
            items.extend(devices);
            items.push(TrayItem::Separator);
        }
        items.extend([
            TrayItem::Submenu {
                label: {
                    let title = tr(&t, "HOME_TOOLTIP_ACTIVE_PROFILE", "Active Profile");
                    if app.is_empty() { title } else { format!("{title} ({app})") }
                },
                items: current,
            },
            TrayItem::Submenu {
                label: tr(&t, "APPLICATION_OVERLAY_APPLICATIONS_TITLE", "Games & Applications"),
                items: all,
            },
            // Checked while automatic switching runs (G HUB's wording).
            TrayItem::Check {
                id: ID_PAUSE,
                label: tr(
                    &t,
                    "APPLICATION_OVERLAY_SETTINGS_PROFILE_SWITCHING_ENABLE",
                    "Enable profile switching",
                ),
                checked: !self.inner.auto_switch_paused(),
            },
            TrayItem::Separator,
            TrayItem::Action {
                id: ID_QUIT,
                label: tr(&t, "TRAY_MENU_QUIT", "Quit"),
                enabled: true,
            },
        ]);
        items
    }

    fn activate(&self, id: u32) {
        let inner = self.inner.clone();
        match id {
            ID_OPEN | ID_MORE => open_ui(),
            ID_INFO => {}
            ID_PAUSE => {
                let paused = !inner.auto_switch_paused();
                self.run(async move { inner.set_auto_switch_paused(paused).await });
            }
            ID_QUIT => {
                self.rt.spawn(async move { inner.quit_everything().await });
            }
            n if n >= ID_PROFILE_BASE => {
                let profile = usize::try_from(n - ID_PROFILE_BASE)
                    .ok()
                    .and_then(|i| lock(&self.shown).get(i).cloned());
                if let Some(p) = profile {
                    self.run(async move { inner.activate_profile(&p).await });
                }
            }
            _ => {}
        }
    }

    fn primary_click(&self) {
        open_ui();
    }
}

/// A running tray icon (dropping it removes the icon).
pub struct Tray {
    handle: Option<Arc<TrayHandle>>,
}

impl std::fmt::Debug for Tray {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tray")
            .field("shown", &self.handle.is_some())
            .finish()
    }
}

impl Tray {
    /// Whether an icon is shown (`false`: no tray on this desktop).
    pub fn is_shown(&self) -> bool {
        self.handle.is_some()
    }
}

fn model(inner: Arc<Inner>, rt: tokio::runtime::Handle) -> Arc<Model> {
    Arc::new(Model {
        inner,
        rt,
        shown: Mutex::new(Vec::new()),
        handle: OnceLock::new(),
    })
}

/// Shows the tray icon (Windows, Linux) and keeps its tooltip / menu up to
/// date. Must run inside the agent's runtime. On a desktop without tray
/// (no D-Bus session on Linux; macOS: see [`run_macos_main_loop`]) the
/// returned [`Tray`] shows nothing and the reason is logged.
pub(crate) fn start(inner: Arc<Inner>) -> Tray {
    let m = model(inner.clone(), tokio::runtime::Handle::current());
    let handle = match tray::spawn(m.clone()) {
        Ok(h) => Some(Arc::new(h)),
        Err(e) => {
            tracing::info!("no tray icon: {e}");
            None
        }
    };
    let weak = handle.as_ref().map(Arc::downgrade);
    if let Some(w) = &weak {
        let _ = m.handle.set(w.clone());
        // F-NOT-09: the tray thread draws the OSD (Windows).
        #[cfg(windows)]
        inner.set_osd_backend(Some(Arc::new(TrayOsd(w.clone()))));
    }
    // Linux shows OSD notifications over D-Bus, tray icon or not.
    if handle.is_none() && !cfg!(target_os = "linux") {
        return Tray { handle: None };
    }
    let mut bus = inner.bus.receiver();
    let mut stop = inner.shutdown_signal();
    tokio::spawn(async move {
        #[cfg(target_os = "linux")]
        let notifier = match tray::Notifier::connect().await {
            Ok(n) => Some(n),
            Err(e) => {
                tracing::info!("no desktop notifications: {e}");
                None
            }
        };
        loop {
            tokio::select! {
                b = bus.recv() => {
                    let b = match b {
                        Ok(b) => Some(b),
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => None,
                        Err(_) => break,
                    };
                    // F-NOT-07 / F-DPI-10: G HUB's notifications (DPI set to…,
                    // low battery…) as OS notifications.
                    if let Some(b) = b.as_ref().filter(|b| b.path == crate::notify::PATH) {
                        let body = b.payload.as_ref().map(ogh_protocol::AnyPayload::to_value).unwrap_or_default();
                        // Shown by the OSD instead (see `crate::osd`).
                        let osd = body["messageKey"].as_str().is_some_and(crate::osd::is_osd_key);
                        if osd && m.inner.has_osd_backend() {
                            continue;
                        }
                        let text = Some(crate::notify::text(&m.table(), &body))
                            .filter(|t| !t.is_empty() && m.notifications_enabled());
                        if let Some(text) = text {
                            #[cfg(target_os = "linux")]
                            if let Some(n) = &notifier {
                                if let Err(e) = n.show("Open G HUB", &text).await {
                                    tracing::debug!("notification not shown: {e}");
                                }
                            }
                            #[cfg(not(target_os = "linux"))]
                            if let Some(h) = weak.as_ref().and_then(std::sync::Weak::upgrade) {
                                h.notify("Open G HUB", &text);
                            }
                        }
                        continue;
                    }
                    let refresh = b.as_ref().is_none_or(|b| {
                        b.path == keys::PATH_PROFILE_ACTIVE
                            || b.path == keys::PATH_PROFILES_UPDATE
                            || b.path == "/devices/state/changed"
                            || b.path == crate::battery::PATH_CHANGED
                    });
                    if let (true, Some(w)) = (refresh, &weak) {
                        match w.upgrade() {
                            Some(h) => h.refresh(),
                            None => break,
                        }
                    }
                }
                _ = stop.changed() => break,
            }
        }
    });
    Tray { handle }
}

/// OSD drawn by the tray thread (Windows).
#[cfg(windows)]
struct TrayOsd(Weak<TrayHandle>);

#[cfg(windows)]
impl crate::osd::OsdBackend for TrayOsd {
    fn show(&self, req: &crate::osd::OsdRequest) {
        if let Some(h) = self.0.upgrade() {
            h.osd(&req.headline, &req.caption, req.duration);
        }
    }
}

/// Device entries of the menu: `name` submenu with its connection, its
/// battery when known (`percent`, charging) and "More settings…".
fn device_items(
    t: &Table,
    devices: &[ogh_model::DeviceInfo],
    batteries: &std::collections::HashMap<String, (Option<u8>, bool)>,
) -> Vec<TrayItem> {
    devices
        .iter()
        .filter(|d| d.state == "ACTIVE")
        .map(|d| {
            let connection = match d.display_connection_type.as_str() {
                "LIGHTSPEED" => tr(t, "TRAY_MENU_CONNECTION_LIGHTSPEED", "LIGHTSPEED"),
                "BLUETOOTH" => tr(t, "TRAY_MENU_CONNECTION_BLUETOOTH", "BLUETOOTH"),
                "WIRELESS" => tr(t, "TRAY_MENU_CONNECTION_WIRELESS", "WIRELESS"),
                _ => tr(t, "TRAY_MENU_CONNECTION_USB", "USB"),
            };
            let mut items = vec![TrayItem::Action {
                id: ID_INFO,
                label: format!("{} : {connection}", tr(t, "TRAY_MENU_CONNECTION", "Connection")),
                enabled: false,
            }];
            if let Some((Some(p), charging)) = batteries.get(&d.id) {
                let plus = if *charging { " ⚡" } else { "" };
                items.push(TrayItem::Action {
                    id: ID_INFO,
                    label: format!("{} : {p} %{plus}", tr(t, "TRAY_MENU_BATTERY", "Battery")),
                    enabled: false,
                });
            }
            items.push(TrayItem::Action {
                id: ID_MORE,
                label: tr(t, "TRAY_MENU_MORE_SETTINGS", "More settings..."),
                enabled: true,
            });
            TrayItem::Submenu { label: d.display_name.clone(), items }
        })
        .collect()
}

/// macOS: shows the status item and runs the AppKit loop on the calling
/// thread, which must be the main thread (the agent runs on another
/// thread). Returns only on error.
pub fn run_macos_main_loop(agent: &crate::AgentHandle) -> Result<(), ogh_input::InputError> {
    let (inner, rt) = agent.parts();
    tray::run_main_loop(model(inner, rt))
}

#[cfg(test)]
mod tests {
    use super::{device_items, label, profile_items, Table, TrayItem, ID_PROFILE_BASE};

    /// F-TRY-02: a submenu per connected device with its connection, its
    /// battery when known and "More settings…" (G HUB's French texts).
    #[test]
    fn device_entries() {
        let fr = crate::locale::table("fr-FR");
        let dev = |id: &str, name: &str, conn: &str, state: &str| ogh_model::DeviceInfo {
            id: id.into(),
            display_name: name.into(),
            display_connection_type: conn.into(),
            state: state.into(),
            ..Default::default()
        };
        let devices = [dev("a", "G502 HERO", "USB", "ACTIVE"), dev("b", "G502 LIGHTSPEED", "LIGHTSPEED", "ACTIVE"), dev("c", "Old", "USB", "ABSENT")];
        let batteries = std::collections::HashMap::from([("b".to_string(), (Some(76), true))]);
        let items = device_items(&fr, &devices, &batteries);
        assert_eq!(items.len(), 2, "absent devices are not listed");
        let labels = |i: &TrayItem| match i {
            TrayItem::Submenu { label, items } => (
                label.clone(),
                items.iter().filter_map(|x| match x { TrayItem::Action { label, .. } => Some(label.clone()), _ => None }).collect::<Vec<_>>(),
            ),
            _ => panic!("submenu expected"),
        };
        assert_eq!(labels(&items[0]), ("G502 HERO".into(), vec!["Connexion : USB".into(), "Plus de paramètres...".into()]));
        assert_eq!(labels(&items[1]).1[..2], ["Connexion : LIGHTSPEED".to_string(), "Batterie : 76 % ⚡".to_string()]);
    }

    #[test]
    fn dpi_osd_text() {
        let dpi = |v: u32| crate::notify::payload("OSD_DPI_CHANGED", &[("DPI", v.to_string())]);
        assert_eq!(crate::notify::text(&crate::locale::table("fr-FR"), &dpi(1600)), "PPP du dispositif défini sur 1600");
        assert!(crate::notify::text(&Table::default(), &dpi(800)).contains("800"));
    }

    /// Ids run on across submenus and map back to the recorded profiles.
    #[test]
    fn profile_ids_span_submenus() {
        let mut ids = Vec::new();
        let a = profile_items(vec![("p1".into(), "Default".into())], "p2", &mut ids);
        let b = profile_items(
            vec![("p2".into(), "Default".into()), ("p3".into(), "Aim".into())],
            "p2",
            &mut ids,
        );
        assert_eq!(ids, ["p1", "p2", "p3"]);
        let checks: Vec<(u32, bool)> = a
            .iter()
            .chain(&b)
            .map(|i| match i {
                TrayItem::Check { id, checked, .. } => (*id, *checked),
                _ => panic!("profile entries are check items"),
            })
            .collect();
        assert_eq!(
            checks,
            [(ID_PROFILE_BASE, false), (ID_PROFILE_BASE + 1, true), (ID_PROFILE_BASE + 2, false)]
        );
    }

    #[test]
    fn labels() {
        let none = Table::new();
        assert_eq!(label(&none, "PROFILE_NAME_DEFAULT"), "Default");
        assert_eq!(label(&none, "APPLICATION_NAME_DESKTOP"), "Desktop");
        assert_eq!(label(&none, "EQUALIZER_FPS"), "Equalizer Fps");
        assert_eq!(label(&none, "Counter-Strike 2"), "Counter-Strike 2");
        let fr = crate::locale::table("fr-FR");
        assert_eq!(label(&fr, "PROFILE_NAME_DEFAULT"), "Par défaut");
        assert_eq!(label(&fr, "APPLICATION_NAME_DESKTOP"), "Bureau");
    }
}
