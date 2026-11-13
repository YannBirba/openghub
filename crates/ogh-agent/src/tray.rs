//! The agent's notification-area icon (feature `tray`): what the menu
//! shows and does. The OS side is `ogh_input::tray`.
//!
//! Menu: *Open Open G HUB* (also the primary click), the profiles of the
//! active profile's application (check mark on the active one; choosing one
//! activates it), *Pause automatic switching*, *Quit agent*. Everything is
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

const ID_OPEN: u32 = 1;
const ID_PAUSE: u32 = 2;
const ID_QUIT: u32 = 3;
/// Profile entries are `ID_PROFILE_BASE + index`.
const ID_PROFILE_BASE: u32 = 100;

/// Title of the UI window (`ogh-ui`).
const UI_WINDOW_TITLE: &str = "Open G HUB";

/// Display text of a name that may be a G HUB localisation key.
fn label(name: &str) -> String {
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
        // The child is detached: it outlives the menu click.
        Ok(child) => tracing::info!(pid = child.id(), "started {}", program.display()),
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

impl Model {
    /// `(application label, [(profile id, label)], active id)`.
    fn profiles(&self) -> (String, Vec<(String, String)>, String) {
        let active = self.inner.active_profile();
        self.inner.db.read(|c| {
            let Some(app_id) = c.profile(&active).map(|p| p.application_id.clone()) else {
                return (String::new(), Vec::new(), active.clone());
            };
            let app = c.app(&app_id).map(|a| label(&a.name)).unwrap_or_default();
            let list = c
                .profiles
                .iter()
                .filter(|p| p.application_id == app_id && !p.disabled)
                .map(|p| (p.id.clone(), label(&p.name)))
                .collect();
            (app, list, active.clone())
        })
    }
}

impl TrayModel for Model {
    fn tooltip(&self) -> String {
        let (app, list, active) = self.profiles();
        match list.iter().find(|(id, _)| *id == active) {
            Some((_, name)) => format!("Open G HUB — {app}: {name}"),
            None => "Open G HUB".into(),
        }
    }

    fn menu(&self) -> Vec<TrayItem> {
        let (app, list, active) = self.profiles();
        let mut ids = Vec::with_capacity(list.len());
        let profiles = list
            .into_iter()
            .enumerate()
            .map(|(i, (id, name))| {
                let checked = id == active;
                ids.push(id);
                TrayItem::Check {
                    id: ID_PROFILE_BASE + u32::try_from(i).unwrap_or(0),
                    label: name,
                    checked,
                }
            })
            .collect();
        *lock(&self.shown) = ids;
        vec![
            TrayItem::Action {
                id: ID_OPEN,
                label: "Open Open G HUB".into(),
                enabled: true,
            },
            TrayItem::Separator,
            TrayItem::Submenu {
                label: if app.is_empty() {
                    "Active profile".into()
                } else {
                    format!("Active profile ({app})")
                },
                items: profiles,
            },
            TrayItem::Check {
                id: ID_PAUSE,
                label: "Pause automatic switching".into(),
                checked: self.inner.auto_switch_paused(),
            },
            TrayItem::Separator,
            TrayItem::Action {
                id: ID_QUIT,
                label: "Quit agent".into(),
                enabled: true,
            },
        ]
    }

    fn activate(&self, id: u32) {
        let inner = self.inner.clone();
        match id {
            ID_OPEN => open_ui(),
            ID_PAUSE => {
                let paused = !inner.auto_switch_paused();
                self.run(async move { inner.set_auto_switch_paused(paused).await });
            }
            ID_QUIT => inner.quit.notify_one(),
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
        Ok(h) => Arc::new(h),
        Err(e) => {
            tracing::info!("no tray icon: {e}");
            return Tray { handle: None };
        }
    };
    let weak = Arc::downgrade(&handle);
    let _ = m.handle.set(weak.clone());
    let mut bus = inner.bus.receiver();
    let mut stop = inner.shutdown_signal();
    tokio::spawn(async move {
        loop {
            tokio::select! {
                b = bus.recv() => {
                    let refresh = match &b {
                        Ok(b) => b.path == keys::PATH_PROFILE_ACTIVE
                            || b.path == keys::PATH_PROFILES_UPDATE,
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => true,
                        Err(_) => break,
                    };
                    if refresh {
                        match weak.upgrade() {
                            Some(h) => h.refresh(),
                            None => break,
                        }
                    }
                }
                _ = stop.changed() => break,
            }
        }
    });
    Tray {
        handle: Some(handle),
    }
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
    use super::label;

    #[test]
    fn labels() {
        assert_eq!(label("PROFILE_NAME_DEFAULT"), "Default");
        assert_eq!(label("APPLICATION_NAME_DESKTOP"), "Desktop");
        assert_eq!(label("EQUALIZER_FPS"), "Equalizer Fps");
        assert_eq!(label("Counter-Strike 2"), "Counter-Strike 2");
    }
}
