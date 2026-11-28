//! One UI per user (F-DLK-03): a second launch brings the running window
//! to the front, hands it its start route (`--start device/<id>/lighting`,
//! an `openghub://…` link (F-DLK-01), or `OGH_START`) and exits.
//!
//! * Windows: a named mutex in the session namespace (`Local\…`); the
//!   second instance sends its route through a named pipe served by the
//!   first, then finds the window by title and brings it forward (it was
//!   just started by the user, so Windows lets it take the foreground).
//! * Linux / macOS: a Unix socket in the user's runtime directory
//!   (`$XDG_RUNTIME_DIR`, private to the user); the first instance listens,
//!   the second connects and sends its route (the first then activates its
//!   window and opens the route).
//!
//! Test and preview runs (`OGH_DEMO`, `OGH_WINDOW_TITLE`) are exempt.

/// A request from another launch: show the window, then open `route`.
pub type Wake = Option<String>;

/// Outcome of [`acquire`].
pub enum Instance {
    /// This is the only UI. `wake` receives a message each time another
    /// launch asks to be shown instead, with its start route if any.
    First { wake: tokio::sync::mpsc::UnboundedReceiver<Wake> },
    /// Another UI runs and was asked to come forward: exit.
    Other,
}

/// Longest route accepted from another launch.
const MAX_ROUTE: usize = 1024;

/// Whether this run is exempt (tests, previews).
pub fn exempt() -> bool {
    std::env::var_os("OGH_DEMO").is_some() || std::env::var_os("OGH_WINDOW_TITLE").is_some()
}

/// The start route of this launch: `--start <route>` / `--start=<route>`
/// or an `openghub://…` link (F-DLK-01) on the command line, else
/// `OGH_START`.
pub fn start_route() -> Option<String> {
    start_route_from(std::env::args().skip(1), std::env::var("OGH_START").ok())
}

fn start_route_from(mut args: impl Iterator<Item = String>, env: Option<String>) -> Option<String> {
    let mut found = None;
    while let Some(a) = args.next() {
        if a == "--start" {
            found = args.next();
        } else if let Some(r) = a.strip_prefix("--start=") {
            found = Some(r.to_owned());
        } else if let Some(r) = route_from_link(&a) {
            found = Some(r);
        }
    }
    found.or(env).filter(|r| !r.is_empty())
}

/// F-DLK-01: URL scheme of Open G HUB links. G HUB registers `lghubapp`,
/// which belongs to Logitech: Open G HUB uses its own. The installer
/// registers it (Windows: `HKCU\Software\Classes\openghub`; Linux: the
/// launcher's `x-scheme-handler/openghub`), and the system starts the UI
/// with the link as an argument, as G HUB's main process receives
/// `lghubapp://…` in its arguments.
pub const URL_SCHEME: &str = "openghub";

/// F-DLK-01/02: the start route of an `openghub://…` link, `None` when
/// `arg` is not one or names nothing the UI opens:
/// * `openghub://device/<id>[/<menu>…]` → `device/<id>[/<menu>…]` (G HUB's
///   renderer takes `device/<deviceUnitId>` from its links);
/// * `openghub://settings[/gear]`, `openghub://apps[/…]`,
///   `openghub://home`;
/// * `openghub://feature-onboarding/<feature>` (F-ONG-05).
///
/// The query and fragment are ignored, `%XX` escapes decoded; the first
/// segment (a URL host for browsers) is case-insensitive.
pub fn route_from_link(arg: &str) -> Option<String> {
    let (scheme, rest) = arg.trim().split_once(':')?;
    if !scheme.eq_ignore_ascii_case(URL_SCHEME) {
        return None;
    }
    let rest = rest.trim_start_matches('/');
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    let decoded = percent_decode(rest)?;
    let mut segments: Vec<String> = decoded.split('/').filter(|s| !s.is_empty()).map(str::to_owned).collect();
    if segments.iter().any(|s| s == "." || s == ".." || s.chars().any(char::is_control)) {
        return None;
    }
    let count = segments.len();
    let first = segments.first_mut()?;
    *first = first.to_ascii_lowercase();
    match (first.as_str(), count) {
        ("device", 2..) | ("feature-onboarding", 2) | ("settings" | "apps" | "home", _) => {}
        _ => return None,
    }
    let route = segments.join("/");
    (route.len() <= MAX_ROUTE).then_some(route)
}

/// Decodes `%XX` escapes (UTF-8); `None` on a broken escape.
fn percent_decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = bytes.get(i + 1..i + 3)?;
            if !hex.iter().all(u8::is_ascii_hexdigit) {
                return None;
            }
            out.push(u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Decodes a route sent by another launch (empty: none; bounded, UTF-8).
fn decode_route(bytes: &[u8]) -> Wake {
    if bytes.len() > MAX_ROUTE {
        return None;
    }
    let s = std::str::from_utf8(bytes).ok()?.trim();
    (!s.is_empty() && !s.chars().any(char::is_control)).then(|| s.to_owned())
}

/// Claims the single-instance lock (see the module docs); `route` is
/// handed to the running instance when there is one.
pub fn acquire(window_title: &str, route: Option<&str>) -> Instance {
    let (tx, wake) = tokio::sync::mpsc::unbounded_channel();
    if exempt() {
        return Instance::First { wake };
    }
    #[cfg(windows)]
    {
        if windows::already_running() {
            windows::send_route(route.unwrap_or(""));
            windows::bring_forward(window_title);
            return Instance::Other;
        }
        windows::listen(tx);
        Instance::First { wake }
    }
    #[cfg(unix)]
    {
        let _ = window_title;
        match unix::claim(&unix::socket_path(), route.unwrap_or(""), tx) {
            unix::Claim::First => Instance::First { wake },
            unix::Claim::Other => Instance::Other,
        }
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = (tx, window_title, route);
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

    /// Per-user pipe carrying the start route of a second launch.
    fn pipe_name() -> String {
        let user: String = std::env::var("USERNAME")
            .unwrap_or_default()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect();
        format!(r"\\.\pipe\OpenGHubUI-{user}")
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

    /// Hands `route` to the running instance (best effort: a busy or
    /// missing pipe only loses the route, the window still comes forward).
    pub(super) fn send_route(route: &str) {
        use std::io::Write;
        if let Ok(mut pipe) = std::fs::OpenOptions::new().write(true).open(pipe_name()) {
            let _ = pipe.write_all(route.as_bytes());
        }
    }

    /// Serves the pipe on a small thread: each connection is one launch.
    pub(super) fn listen(wake: tokio::sync::mpsc::UnboundedSender<super::Wake>) {
        let spawned = std::thread::Builder::new().name("ogh-instance".into()).stack_size(256 * 1024).spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread().enable_io().build() {
                Ok(rt) => rt,
                Err(e) => return tracing::warn!("single instance pipe not started: {e}"),
            };
            rt.block_on(serve(wake));
        });
        if let Err(e) = spawned {
            tracing::warn!("single instance pipe not started: {e}");
        }
    }

    async fn serve(wake: tokio::sync::mpsc::UnboundedSender<super::Wake>) {
        use tokio::net::windows::named_pipe::ServerOptions;
        let name = pipe_name();
        // First instance only: a pipe already owned by someone else is refused.
        let mut server = match ServerOptions::new().first_pipe_instance(true).create(&name) {
            Ok(s) => s,
            Err(e) => return tracing::warn!("single instance pipe not created: {e}"),
        };
        loop {
            if server.connect().await.is_err() {
                continue;
            }
            let conn = server;
            server = match ServerOptions::new().create(&name) {
                Ok(s) => s,
                Err(e) => return tracing::warn!("single instance pipe not recreated: {e}"),
            };
            let mut buf = Vec::new();
            let mut chunk = [0u8; 256];
            while buf.len() <= super::MAX_ROUTE {
                if conn.readable().await.is_err() {
                    break;
                }
                match conn.try_read(&mut chunk) {
                    Ok(0) => break,
                    Ok(n) => buf.extend_from_slice(&chunk[..n]),
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
                    // The client closed the pipe (ERROR_BROKEN_PIPE).
                    Err(_) => break,
                }
            }
            if wake.send(super::decode_route(&buf)).is_err() {
                return;
            }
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

    /// Asks a running instance to come forward and open `route` (`show`,
    /// the route, end of stream); `false` when none answers.
    fn wake_running(path: &Path, route: &str) -> bool {
        let Ok(mut s) = UnixStream::connect(path) else { return false };
        let _ = s.set_read_timeout(Some(std::time::Duration::from_secs(2)));
        let mut ack = [0u8; 1];
        s.write_all(b"show").is_ok()
            && s.write_all(route.as_bytes()).is_ok()
            && s.shutdown(std::net::Shutdown::Write).is_ok()
            && s.read_exact(&mut ack).is_ok()
    }

    /// Reads one request: `show` then the route up to the end of stream.
    fn read_request(c: &mut UnixStream) -> Option<super::Wake> {
        let _ = c.set_read_timeout(Some(std::time::Duration::from_secs(2)));
        let mut msg = Vec::new();
        c.take(4 + super::MAX_ROUTE as u64 + 1).read_to_end(&mut msg).ok()?;
        let route = msg.strip_prefix(b"show")?;
        Some(super::decode_route(route))
    }

    /// Claims `path`: listens there (first instance), or wakes the owner
    /// with `route`.
    pub(crate) fn claim(path: &Path, route: &str, wake: tokio::sync::mpsc::UnboundedSender<super::Wake>) -> Claim {
        if wake_running(path, route) {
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
                if let Some(w) = read_request(&mut c) {
                    // Acknowledged only once the window's loop took the
                    // request: a closing UI (receiver gone) gives no "k",
                    // and the new launch opens its own window.
                    if wake.send(w).is_err() {
                        break;
                    }
                    let _ = c.write_all(b"k");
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
        use super::{claim, Claim, UnixListener};

        /// A second claim wakes the first, which is told the route of the
        /// second launch (none when it has none); a stale socket (no
        /// owner) is taken over.
        #[test]
        fn second_instance_wakes_the_first() {
            let path = std::env::temp_dir().join(format!("ogh-instance-{}.sock", std::process::id()));
            let _ = std::fs::remove_file(&path);
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            assert!(matches!(claim(&path, "", tx), Claim::First));
            let (tx2, _rx2) = tokio::sync::mpsc::unbounded_channel();
            assert!(matches!(claim(&path, "device/dev00000000/lighting", tx2), Claim::Other));
            assert_eq!(rx.blocking_recv(), Some(Some("device/dev00000000/lighting".to_owned())));
            let (tx2, _rx2) = tokio::sync::mpsc::unbounded_channel();
            assert!(matches!(claim(&path, "", tx2), Claim::Other));
            assert_eq!(rx.blocking_recv(), Some(None));
            // Stale: a socket file nobody listens on.
            let stale = std::env::temp_dir().join(format!("ogh-instance-stale-{}.sock", std::process::id()));
            drop(UnixListener::bind(&stale).unwrap());
            let (tx3, _rx3) = tokio::sync::mpsc::unbounded_channel();
            assert!(matches!(claim(&stale, "", tx3), Claim::First));
            let _ = std::fs::remove_file(path);
            let _ = std::fs::remove_file(stale);
        }

        /// A first instance whose window is gone (receiver dropped) does
        /// not acknowledge: the new launch takes over instead of exiting
        /// with no window shown.
        #[test]
        fn a_closing_first_instance_lets_the_new_launch_open() {
            let path = std::env::temp_dir().join(format!("ogh-instance-closing-{}.sock", std::process::id()));
            let _ = std::fs::remove_file(&path);
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            assert!(matches!(claim(&path, "", tx), Claim::First));
            drop(rx);
            let (tx2, _rx2) = tokio::sync::mpsc::unbounded_channel();
            assert!(matches!(claim(&path, "home", tx2), Claim::First));
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{decode_route, route_from_link, start_route_from, MAX_ROUTE};

    fn args(a: &[&str]) -> impl Iterator<Item = String> {
        a.iter().map(|s| s.to_string()).collect::<Vec<_>>().into_iter()
    }

    /// `--start` (both spellings) wins over `OGH_START`; empty is none.
    #[test]
    fn start_route_comes_from_the_command_line_or_the_environment() {
        assert_eq!(start_route_from(args(&["--start", "settings"]), Some("grid".into())), Some("settings".into()));
        assert_eq!(start_route_from(args(&["--start=device/d/dpi"]), None), Some("device/d/dpi".into()));
        assert_eq!(start_route_from(args(&[]), Some("grid".into())), Some("grid".into()));
        assert_eq!(start_route_from(args(&["--start"]), None), None);
        assert_eq!(start_route_from(args(&[]), Some(String::new())), None);
    }

    /// Routes from another launch are trimmed, bounded and free of
    /// control characters.
    #[test]
    fn routes_from_another_launch_are_checked() {
        assert_eq!(decode_route(b" settings\n"), Some("settings".into()));
        assert_eq!(decode_route(b""), None);
        assert_eq!(decode_route(b"a\x1bb"), None);
        assert_eq!(decode_route(&[0xff, 0xfe]), None);
        assert_eq!(decode_route(&vec![b'a'; MAX_ROUTE + 1]), None);
    }

    /// F-DLK-01/02: `openghub://` links become start routes; anything else
    /// (G HUB's own scheme, unknown pages, traversal, broken escapes) is
    /// not a link.
    #[test]
    fn links_become_routes() {
        assert_eq!(route_from_link("openghub://device/dev00000000"), Some("device/dev00000000".into()));
        assert_eq!(route_from_link("OpenGHUB://Device/dev00000000/lighting/"), Some("device/dev00000000/lighting".into()));
        assert_eq!(route_from_link("openghub:device/a%20b?x=1#top"), Some("device/a b".into()));
        assert_eq!(route_from_link("openghub://settings"), Some("settings".into()));
        assert_eq!(route_from_link("openghub://settings/gear"), Some("settings/gear".into()));
        assert_eq!(route_from_link("openghub://home/"), Some("home".into()));
        assert_eq!(route_from_link("openghub://device"), None);
        assert_eq!(route_from_link("openghub://macro/record"), None);
        assert_eq!(route_from_link("openghub://device/../settings"), None);
        assert_eq!(route_from_link("openghub://device/%zz"), None);
        assert_eq!(route_from_link("openghub://device/%0a"), None);
        assert_eq!(route_from_link("lghubapp://device/dev00000000"), None);
        assert_eq!(route_from_link("--start"), None);
        assert_eq!(route_from_link(&format!("openghub://device/{}", "x".repeat(MAX_ROUTE))), None);
        // A link on the command line is the launch's start route.
        assert_eq!(
            start_route_from(args(&["openghub://device/d/dpi"]), Some("grid".into())),
            Some("device/d/dpi".into())
        );
        assert_eq!(start_route_from(args(&["lghubapp://device/d"]), None), None);
    }
}
