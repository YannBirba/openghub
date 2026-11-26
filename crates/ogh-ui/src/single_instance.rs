//! One UI per user (F-DLK-03): a second launch brings the running window
//! to the front and exits.
//!
//! * Windows: a named mutex in the session namespace (`Local\…`); the
//!   second instance finds the window by title and brings it forward (it
//!   was just started by the user, so Windows lets it take the foreground).
//! * Linux / macOS: a Unix socket in the user's runtime directory
//!   (`$XDG_RUNTIME_DIR`, private to the user); the first instance listens,
//!   the second connects (the first then activates its window).
//!
//! Test and preview runs (`OGH_DEMO`, `OGH_WINDOW_TITLE`) are exempt.

/// Outcome of [`acquire`].
pub enum Instance {
    /// This is the only UI. `wake` receives a message each time another
    /// launch asks to be shown instead (never on Windows, see above).
    First { wake: tokio::sync::mpsc::UnboundedReceiver<()> },
    /// Another UI runs and was asked to come forward: exit.
    Other,
}

/// Whether this run is exempt (tests, previews).
pub fn exempt() -> bool {
    std::env::var_os("OGH_DEMO").is_some() || std::env::var_os("OGH_WINDOW_TITLE").is_some()
}

/// Claims the single-instance lock (see the module docs).
pub fn acquire(window_title: &str) -> Instance {
    let (tx, wake) = tokio::sync::mpsc::unbounded_channel();
    if exempt() {
        return Instance::First { wake };
    }
    #[cfg(windows)]
    {
        let _ = tx;
        if windows::already_running() {
            windows::bring_forward(window_title);
            return Instance::Other;
        }
        Instance::First { wake }
    }
    #[cfg(unix)]
    {
        let _ = window_title;
        match unix::claim(&unix::socket_path(), tx) {
            unix::Claim::First => Instance::First { wake },
            unix::Claim::Other => Instance::Other,
        }
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = (tx, window_title);
        Instance::First { wake }
    }
}

#[cfg(windows)]
mod windows {
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, IsIconic, SetForegroundWindow, ShowWindow, SW_RESTORE};

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Creates the session mutex (kept for the process lifetime); `true`
    /// when it already existed.
    pub(super) fn already_running() -> bool {
        let name = wide(r"Local\OpenGHubUI");
        // SAFETY: NUL-terminated name; the handle is deliberately never
        // closed (the OS releases it with the process).
        unsafe {
            let h = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
            !h.is_null() && GetLastError() == ERROR_ALREADY_EXISTS
        }
    }

    pub(super) fn bring_forward(title: &str) {
        let t = wide(title);
        // SAFETY: plain window queries on a NUL-terminated title.
        unsafe {
            let hwnd = FindWindowW(std::ptr::null(), t.as_ptr());
            if hwnd.is_null() {
                return;
            }
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            }
            SetForegroundWindow(hwnd);
        }
    }
}

#[cfg(unix)]
pub(crate) mod unix {
    use std::io::{Read, Write};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::{Path, PathBuf};

    pub(crate) enum Claim {
        First,
        Other,
    }

    /// The lock socket: `$XDG_RUNTIME_DIR/open-g-hub-ui.sock` (else the
    /// temporary directory, with the user name).
    pub(crate) fn socket_path() -> PathBuf {
        match std::env::var_os("XDG_RUNTIME_DIR") {
            Some(d) => PathBuf::from(d).join("open-g-hub-ui.sock"),
            None => {
                let user = std::env::var("USER").unwrap_or_default();
                std::env::temp_dir().join(format!("open-g-hub-ui-{user}.sock"))
            }
        }
    }

    /// Asks a running instance to come forward; `false` when none answers.
    fn wake_running(path: &Path) -> bool {
        let Ok(mut s) = UnixStream::connect(path) else { return false };
        let _ = s.set_read_timeout(Some(std::time::Duration::from_secs(2)));
        let mut ack = [0u8; 1];
        s.write_all(b"show").is_ok() && s.read_exact(&mut ack).is_ok()
    }

    /// Claims `path`: listens there (first instance), or wakes the owner.
    pub(crate) fn claim(path: &Path, wake: tokio::sync::mpsc::UnboundedSender<()>) -> Claim {
        if wake_running(path) {
            return Claim::Other;
        }
        // Nobody answers: a stale socket from a crashed UI.
        let _ = std::fs::remove_file(path);
        let listener = match UnixListener::bind(path) {
            Ok(l) => l,
            Err(e) => {
                tracing::warn!(path = %path.display(), "single instance not enforced: {e}");
                return Claim::First;
            }
        };
        let spawned = std::thread::Builder::new().name("ogh-instance".into()).stack_size(64 * 1024).spawn(move || {
            for conn in listener.incoming() {
                let Ok(mut c) = conn else { continue };
                let mut msg = [0u8; 4];
                if c.read_exact(&mut msg).is_ok() && &msg == b"show" {
                    let _ = c.write_all(b"k");
                    if wake.send(()).is_err() {
                        break;
                    }
                }
            }
        });
        if let Err(e) = spawned {
            tracing::warn!("single instance listener not started: {e}");
        }
        Claim::First
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// A second claim wakes the first, which is told; a stale socket
        /// (no owner) is taken over.
        #[test]
        fn second_instance_wakes_the_first() {
            let path = std::env::temp_dir().join(format!("ogh-instance-{}.sock", std::process::id()));
            let _ = std::fs::remove_file(&path);
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            assert!(matches!(claim(&path, tx), Claim::First));
            let (tx2, _rx2) = tokio::sync::mpsc::unbounded_channel();
            assert!(matches!(claim(&path, tx2), Claim::Other));
            assert_eq!(rx.blocking_recv(), Some(()));
            // Stale: a socket file nobody listens on.
            let stale = std::env::temp_dir().join(format!("ogh-instance-stale-{}.sock", std::process::id()));
            drop(UnixListener::bind(&stale).unwrap());
            let (tx3, _rx3) = tokio::sync::mpsc::unbounded_channel();
            assert!(matches!(claim(&stale, tx3), Claim::First));
            let _ = std::fs::remove_file(path);
            let _ = std::fs::remove_file(stale);
        }
    }
}
