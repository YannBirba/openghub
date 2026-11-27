//! Linux tray: a StatusNotifierItem (KDE / freedesktop specification) over
//! the D-Bus session bus, implemented by `ksni` on pure-Rust `zbus` and
//! served by the caller's tokio runtime (no extra thread, no GTK).

use std::sync::{Arc, Mutex};

use ksni::TrayMethods;

use super::{icon, TrayItem, TrayModel};
use crate::{InputError, Result};

/// `true` when a D-Bus session bus can be reached.
fn session_bus_available() -> bool {
    if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some_and(|v| !v.is_empty()) {
        return true;
    }
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(|d| std::path::Path::new(&d).join("bus").exists())
        .unwrap_or(false)
}

struct Sni {
    model: Arc<dyn TrayModel>,
    pixmap: Vec<ksni::Icon>,
}

fn convert(items: &[TrayItem]) -> Vec<ksni::MenuItem<Sni>> {
    use ksni::menu::{CheckmarkItem, StandardItem, SubMenu};
    items
        .iter()
        .map(|item| match item {
            TrayItem::Action { id, label, enabled } => {
                let id = *id;
                StandardItem {
                    label: label.clone(),
                    enabled: *enabled,
                    activate: Box::new(move |t: &mut Sni| t.model.activate(id)),
                    ..Default::default()
                }
                .into()
            }
            TrayItem::Check { id, label, checked } => {
                let id = *id;
                CheckmarkItem {
                    label: label.clone(),
                    checked: *checked,
                    activate: Box::new(move |t: &mut Sni| t.model.activate(id)),
                    ..Default::default()
                }
                .into()
            }
            TrayItem::Submenu { label, items } => SubMenu {
                label: label.clone(),
                enabled: !items.is_empty(),
                submenu: convert(items),
                ..Default::default()
            }
            .into(),
            TrayItem::Separator => ksni::MenuItem::Separator,
        })
        .collect()
}

impl ksni::Tray for Sni {
    fn id(&self) -> String {
        "open-g-hub".into()
    }

    fn title(&self) -> String {
        "Open G HUB".into()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        self.pixmap.clone()
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip {
            title: self.model.tooltip(),
            ..Default::default()
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.model.primary_click();
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        convert(&self.model.menu())
    }

    fn watcher_offline(&self, reason: ksni::OfflineReason) -> bool {
        tracing::info!("StatusNotifierWatcher offline ({reason:?}): tray hidden until it returns");
        true
    }
}

/// A StatusNotifierItem registered on the session bus.
pub(super) struct LinuxTray {
    handle: Arc<Mutex<Option<ksni::Handle<Sni>>>>,
    rt: tokio::runtime::Handle,
}

impl LinuxTray {
    pub(super) fn spawn(model: Arc<dyn TrayModel>) -> Result<Self> {
        if !session_bus_available() {
            return Err(InputError::Unsupported("no D-Bus session bus".into()));
        }
        let rt = tokio::runtime::Handle::try_current()
            .map_err(|_| InputError::Unsupported("the Linux tray needs a tokio runtime".into()))?;
        let pixmap = [22u32, 32, 48]
            .into_iter()
            .map(|s| ksni::Icon {
                width: s as i32,
                height: s as i32,
                data: icon::to_argb_be(&icon::hexagon_rgba(s)),
            })
            .collect();
        let handle = Arc::new(Mutex::new(None));
        let slot = handle.clone();
        rt.spawn(async move {
            match (Sni { model, pixmap }).spawn().await {
                Ok(h) => {
                    *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(h);
                    tracing::info!("tray icon registered (StatusNotifierItem)");
                }
                Err(e) => tracing::info!("no tray icon: {e}"),
            }
        });
        Ok(Self { handle, rt })
    }

    pub(super) fn refresh(&self) {
        let h = self
            .handle
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let Some(h) = h {
            self.rt.spawn(async move {
                h.update(|_| {}).await;
            });
        }
    }
}

impl Drop for LinuxTray {
    fn drop(&mut self) {
        if let Some(h) = self.handle.lock().unwrap_or_else(|e| e.into_inner()).take() {
            // The signal is sent now; awaiting completion is optional.
            drop(h.shutdown());
        }
    }
}


/// Desktop notifications (`org.freedesktop.Notifications`, shown by KDE,
/// GNOME and the other desktops), used for the agent's OSD messages. A
/// new message replaces the previous one instead of piling up.
pub struct Notifier {
    conn: zbus::Connection,
    last: std::sync::atomic::AtomicU32,
}

impl std::fmt::Debug for Notifier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Notifier")
    }
}

impl Notifier {
    /// Connects to the session bus.
    pub async fn connect() -> Result<Self> {
        if !session_bus_available() {
            return Err(InputError::Unsupported("no D-Bus session bus".into()));
        }
        let conn = zbus::Connection::session().await.map_err(|e| InputError::Os(e.to_string()))?;
        Ok(Self { conn, last: std::sync::atomic::AtomicU32::new(0) })
    }

    /// Shows `body` under `summary` for about two seconds, transient (kept
    /// out of the notification history).
    pub async fn show(&self, summary: &str, body: &str) -> Result<()> {
        use std::sync::atomic::Ordering;
        use zbus::zvariant::Value;
        // `x-canonical-private-synchronous`: OSD-style bubble that replaces
        // the previous one at once (Ubuntu / notify-osd, also honoured by
        // dunst, mako and others); servers that do not know it ignore it.
        let hints: std::collections::HashMap<&str, Value<'_>> = [
            ("transient", Value::Bool(true)),
            ("urgency", Value::U8(0)),
            ("x-canonical-private-synchronous", Value::from("open-g-hub-osd")),
        ]
        .into_iter()
        .collect();
        let replaces = self.last.load(Ordering::Relaxed);
        let actions: Vec<&str> = Vec::new();
        let reply = self
            .conn
            .call_method(
                Some("org.freedesktop.Notifications"),
                "/org/freedesktop/Notifications",
                Some("org.freedesktop.Notifications"),
                "Notify",
                &("Open G HUB", replaces, "open-g-hub", summary, body, actions, hints, 2000i32),
            )
            .await
            .map_err(|e| InputError::Os(e.to_string()))?;
        let id: u32 = reply.body().deserialize().map_err(|e| InputError::Os(e.to_string()))?;
        self.last.store(id, Ordering::Relaxed);
        Ok(())
    }
}
