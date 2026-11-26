//! Time since the user last touched the keyboard or mouse (F-LGT-14).
//!
//! * Windows: `GetLastInputInfo` (this session).
//! * Linux, with the `tray` feature (zbus): `org.freedesktop.ScreenSaver`
//!   `GetSessionIdleTime` (KDE and most desktops), else GNOME's
//!   `org.gnome.Mutter.IdleMonitor` `GetIdletime`, on the session bus.
//! * Elsewhere: unknown (`None`).

use std::time::Duration;

/// Idle time of the user's session, `None` when the system does not say.
pub async fn idle_time() -> Option<Duration> {
    imp::idle_time().await
}

#[cfg(windows)]
mod imp {
    use std::time::Duration;

    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

    pub async fn idle_time() -> Option<Duration> {
        let mut info = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        // SAFETY: `info` is a properly sized LASTINPUTINFO.
        let ok = unsafe { GetLastInputInfo(&mut info) } != 0;
        // SAFETY: no arguments.
        let now = unsafe { GetTickCount() };
        ok.then(|| Duration::from_millis(u64::from(now.wrapping_sub(info.dwTime))))
    }
}

#[cfg(all(target_os = "linux", feature = "tray"))]
mod imp {
    use std::time::Duration;

    async fn screensaver(conn: &zbus::Connection) -> zbus::Result<u32> {
        let reply = conn
            .call_method(
                Some("org.freedesktop.ScreenSaver"),
                "/org/freedesktop/ScreenSaver",
                Some("org.freedesktop.ScreenSaver"),
                "GetSessionIdleTime",
                &(),
            )
            .await?;
        reply.body().deserialize::<u32>()
    }

    async fn mutter(conn: &zbus::Connection) -> zbus::Result<u64> {
        let reply = conn
            .call_method(
                Some("org.gnome.Mutter.IdleMonitor"),
                "/org/gnome/Mutter/IdleMonitor/Core",
                Some("org.gnome.Mutter.IdleMonitor"),
                "GetIdletime",
                &(),
            )
            .await?;
        reply.body().deserialize::<u64>()
    }

    pub async fn idle_time() -> Option<Duration> {
        let conn = zbus::Connection::session().await.ok()?;
        if let Ok(ms) = screensaver(&conn).await {
            return Some(Duration::from_millis(u64::from(ms)));
        }
        mutter(&conn).await.ok().map(Duration::from_millis)
    }
}

#[cfg(not(any(windows, all(target_os = "linux", feature = "tray"))))]
mod imp {
    pub async fn idle_time() -> Option<std::time::Duration> {
        None
    }
}
