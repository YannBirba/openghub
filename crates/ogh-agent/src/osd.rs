//! Native on-screen display (F-NOT-09, F-DPI-10): G HUB shows a small
//! overlay when the DPI changes by button and when a battery runs low.
//!
//! The agent decides *what* to show ([`request`]) and hands it to an
//! [`OsdBackend`]; the backend draws it. On Windows the tray thread draws a
//! click-through layered window ([`ogh_input::tray::TrayHandle::osd`]); on
//! Linux the desktop notification server plays that role (transient,
//! synchronous notifications, see the tray), so no backend is installed
//! there; macOS has none yet.
//!
//! Nothing runs while no OSD is requested: the request is built on the
//! notification path (a DPI button press, a battery alert).

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use crate::agent::Inner;
use crate::locale::{self, tr, Table};

/// How long the OSD stays on screen, fades included.
/// HYPOTHESIS: G HUB's own duration is not measured; ~1.5 s matches what
/// is seen on screen.
pub const DURATION: Duration = Duration::from_millis(1500);

/// One OSD to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OsdRequest {
    /// Large text (`3200 DPI`, device name…).
    pub headline: String,
    /// Smaller line under it (G HUB's translated message).
    pub caption: String,
    /// Time on screen, fades included.
    pub duration: Duration,
}

/// Draws OSD requests. `show` is called on the agent's runtime: it must
/// return at once (post to a UI thread, spawn…), a newer request replacing
/// the one shown.
pub trait OsdBackend: Send + Sync + 'static {
    /// Shows `req`.
    fn show(&self, req: &OsdRequest);
}

/// Notification keys that get an OSD.
pub(crate) fn is_osd_key(key: &str) -> bool {
    matches!(key, "OSD_DPI_CHANGED" | "OSD_BATTERY_LOW" | "OSD_BATTERY_CRITICAL" | crate::notify::BATTERY_LEVEL)
}

/// OSD of a `/notifications` body (see [`crate::notify::payload`]) in
/// catalogue `t`; `None` for messages without OSD.
pub(crate) fn request(t: &Table, body: &Value) -> Option<OsdRequest> {
    let key = body["messageKey"].as_str().filter(|k| is_osd_key(k))?;
    let caption = crate::notify::text(t, body);
    let headline = match key {
        "OSD_DPI_CHANGED" => format!("{} DPI", body["data"]["DPI"].as_str().filter(|v| !v.is_empty())?),
        crate::notify::BATTERY_LEVEL => body["data"]["LEVEL"].as_str().filter(|v| !v.is_empty())?.to_owned(),
        _ => tr(t, "TRAY_MENU_BATTERY", "Battery"),
    };
    Some(OsdRequest { headline, caption, duration: DURATION })
}

impl Inner {
    /// Installs (or removes) the OSD backend.
    pub(crate) fn set_osd_backend(&self, backend: Option<Arc<dyn OsdBackend>>) {
        *crate::db::lock(&self.osd) = backend;
    }

    /// Whether an OSD backend is installed.
    pub(crate) fn has_osd_backend(&self) -> bool {
        crate::db::lock(&self.osd).is_some()
    }

    /// Catalogue of the language shared with the UI (`language` setting),
    /// else of the OS display language.
    pub(crate) fn ui_table(&self) -> Arc<Table> {
        let code = self
            .db
            .read(|c| c.setting::<String>("language"))
            .filter(|l| !l.is_empty())
            .unwrap_or_else(locale::system_language);
        locale::table(&code)
    }

    /// The global "notifications" setting (on unless switched off).
    pub(crate) fn notifications_enabled(&self) -> bool {
        self.db.read(|c| c.setting::<bool>("notifications_enabled")).unwrap_or(true)
    }

    /// Shows the OSD of notification `body`, if it has one, a backend is
    /// installed and notifications are on (the per-device setting is
    /// checked by [`Inner::notify_device`] before this).
    pub(crate) fn show_osd(&self, body: &Value) {
        let Some(backend) = crate::db::lock(&self.osd).clone() else { return };
        if !body["messageKey"].as_str().is_some_and(is_osd_key) || !self.notifications_enabled() {
            return;
        }
        if let Some(req) = request(&self.ui_table(), body) {
            backend.show(&req);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{is_osd_key, request, OsdRequest, Table, DURATION};
    use crate::notify::payload;

    #[test]
    fn dpi_and_battery_requests() {
        let fr = crate::locale::table("fr-FR");
        let dpi = payload("OSD_DPI_CHANGED", &[("DPI", "3200".into())]);
        assert_eq!(
            request(&fr, &dpi),
            Some(OsdRequest {
                headline: "3200 DPI".into(),
                caption: "PPP du dispositif défini sur 3200".into(),
                duration: DURATION,
            })
        );
        let low = payload("OSD_BATTERY_LOW", &[("DEVICE", "G502 LIGHTSPEED".into())]);
        let r = request(&Table::default(), &low).unwrap();
        assert_eq!((r.headline.as_str(), r.caption.as_str()), ("Battery", "{DEVICE} battery is low!".replace("{DEVICE}", "G502 LIGHTSPEED").as_str()));
        assert_eq!(DURATION.as_millis(), 1500);
        // F-ASG-09: the "Battery Level" card.
        let level = payload(crate::notify::BATTERY_LEVEL, &[("LEVEL", "64%".into())]);
        let r = request(&fr, &level).unwrap();
        assert_eq!((r.headline.as_str(), r.caption.as_str()), ("64%", "Niveau de la batterie: 64%"));
        assert_eq!(request(&fr, &payload(crate::notify::BATTERY_LEVEL, &[])), None);
    }

    #[test]
    fn no_osd_for_other_messages() {
        let t = Table::default();
        assert!(!is_osd_key("OSD_DFU_AVAILABLE"));
        assert_eq!(request(&t, &payload("OSD_DFU_AVAILABLE", &[("DEVICE", "x".into())])), None);
        assert_eq!(request(&t, &serde_json::json!({})), None);
        // A DPI message without a value shows nothing.
        assert_eq!(request(&t, &payload("OSD_DPI_CHANGED", &[])), None);
    }
}
