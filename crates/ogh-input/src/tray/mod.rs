//! Notification-area ("tray") / status icon of the background agent.
//!
//! The OS integration lives here, the menu contents come from a
//! [`TrayModel`] supplied by the caller (the agent):
//!
//! * Windows: `Shell_NotifyIconW` on a message-only window, served by one
//!   thread blocked in `GetMessageW` (no wake-up while idle);
//! * Linux: a StatusNotifierItem over the D-Bus session bus (`ksni`, pure
//!   Rust `zbus`), driven by the caller's tokio runtime; no tray when there
//!   is no session bus or no StatusNotifierWatcher;
//! * macOS: an `NSStatusItem`, which needs the AppKit run loop on the main
//!   thread: [`run_main_loop`] takes the main thread over.
//!
//! The icon is an original hexagon glyph rasterised at run time
//! ([`icon::hexagon_rgba`]); no third-party artwork is used.

pub mod icon;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
pub mod osd;
#[cfg(windows)]
mod win_osd;
#[cfg(windows)]
mod windows;

use std::sync::Arc;

use crate::{InputError, Result};

/// One menu entry. Ids must be non-zero and unique within a menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayItem {
    /// Plain command.
    Action {
        /// Id passed to [`TrayModel::activate`].
        id: u32,
        /// Label.
        label: String,
        /// Clickable.
        enabled: bool,
    },
    /// Command with a check mark (toggles, radio-like choices).
    Check {
        /// Id passed to [`TrayModel::activate`].
        id: u32,
        /// Label.
        label: String,
        /// Shown checked.
        checked: bool,
    },
    /// Nested menu.
    Submenu {
        /// Label.
        label: String,
        /// Entries.
        items: Vec<TrayItem>,
    },
    /// Separator line.
    Separator,
}

/// Contents and behaviour of the tray icon. Methods are called from the
/// tray's own thread (Windows), the tokio runtime (Linux) or the main
/// thread (macOS): they must be quick and must not block on the caller's
/// runtime.
pub trait TrayModel: Send + Sync + 'static {
    /// Tooltip / title.
    fn tooltip(&self) -> String;
    /// Menu, built each time it is shown.
    fn menu(&self) -> Vec<TrayItem>;
    /// A menu entry was chosen.
    fn activate(&self, id: u32);
    /// Primary click on the icon itself (Windows, Linux).
    fn primary_click(&self) {}
}

#[cfg(target_os = "linux")]
pub use linux::Notifier;

/// A shown tray icon; dropping it removes the icon.
pub struct TrayHandle {
    #[cfg(windows)]
    inner: windows::WinTray,
    #[cfg(target_os = "linux")]
    inner: linux::LinuxTray,
}

impl std::fmt::Debug for TrayHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TrayHandle")
    }
}

impl TrayHandle {
    /// Tooltip or menu contents changed.
    pub fn refresh(&self) {
        #[cfg(any(windows, target_os = "linux"))]
        self.inner.refresh();
    }

    /// Short notification attached to the icon (Windows balloon). Linux
    /// uses `Notifier`, which needs no tray icon.
    #[allow(unused_variables)]
    pub fn notify(&self, title: &str, text: &str) {
        #[cfg(windows)]
        self.inner.notify(title, text);
    }

    /// On-screen display (Windows): `headline` in large type over
    /// `caption`, centred at the bottom of the primary screen, click-through,
    /// fading in and out over `duration`; a newer one replaces it. The
    /// window is created on first use by the tray thread. Other OSes: no-op
    /// (Linux uses `Notifier`; macOS has no OSD).
    #[allow(unused_variables)]
    pub fn osd(&self, headline: &str, caption: &str, duration: std::time::Duration) {
        #[cfg(windows)]
        self.inner.osd(headline, caption, duration);
    }
}

/// Shows the tray icon.
///
/// * Windows: starts the tray thread.
/// * Linux: must be called from inside a tokio runtime, which serves the
///   D-Bus connection; fails without a session bus.
/// * macOS: unsupported, use [`run_main_loop`] on the main thread.
#[allow(unused_variables)]
pub fn spawn(model: Arc<dyn TrayModel>) -> Result<TrayHandle> {
    #[cfg(windows)]
    {
        Ok(TrayHandle {
            inner: windows::WinTray::spawn(model)?,
        })
    }
    #[cfg(target_os = "linux")]
    {
        Ok(TrayHandle {
            inner: linux::LinuxTray::spawn(model)?,
        })
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        Err(InputError::Unsupported(
            "no tray thread on this OS (macOS: run_main_loop)".into(),
        ))
    }
}

/// Brings the top-level window titled `title` to the foreground (restoring
/// it when minimised); `false` when no such window exists, or on Linux
/// without KWin, or on macOS.
#[allow(unused_variables)]
pub fn focus_window(title: &str) -> bool {
    #[cfg(windows)]
    {
        windows::focus_window(title)
    }
    #[cfg(target_os = "linux")]
    {
        // KDE Plasma: a KWin script activates the running UI's window
        // (by process, the title being the same for every window).
        let pids = running_ui_pids();
        !pids.is_empty() && crate::kwin::raise(&pids).inspect_err(|e| tracing::debug!("raise: {e}")).is_ok()
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        false
    }
}

/// Live `ogh-ui` processes of this user (zombies have no `exe` link).
#[cfg(target_os = "linux")]
fn running_ui_pids() -> Vec<i32> {
    let me = unsafe { libc::getuid() };
    let Ok(dir) = std::fs::read_dir("/proc") else { return Vec::new() };
    dir.flatten()
        .filter_map(|e| e.file_name().to_str()?.parse::<i32>().ok())
        .filter(|pid| {
            use std::os::unix::fs::MetadataExt;
            std::fs::metadata(format!("/proc/{pid}")).is_ok_and(|m| m.uid() == me)
                && std::fs::read_link(format!("/proc/{pid}/exe"))
                    .is_ok_and(|exe| exe.file_name().is_some_and(|n| n == "ogh-ui"))
        })
        .collect()
}

/// macOS: shows the status item and runs the AppKit application loop on
/// the calling thread, which must be the main thread. Never returns while
/// the application runs (the process ends with `std::process::exit`).
/// Other OSes: unsupported.
#[allow(unused_variables)]
pub fn run_main_loop(model: Arc<dyn TrayModel>) -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        macos::run(model)
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err(InputError::Unsupported(
            "the main-thread tray loop is macOS only".into(),
        ))
    }
}
