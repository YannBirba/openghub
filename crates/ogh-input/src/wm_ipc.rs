//! Foreground application from the compositor's own IPC (Linux Wayland,
//! where no portable protocol reports the focused window's process):
//!
//! * Sway / i3 (`$SWAYSOCK`, `$I3SOCK`): the i3 IPC protocol — a message is
//!   `"i3-ipc"`, payload length (u32 LE), type (u32 LE), JSON payload. The
//!   watcher sends `SUBSCRIBE ["window"]` (type 2) and reads `window`
//!   events (type `0x8000_0003`) whose `change` is `focus`; `container.pid`
//!   is the process.
//! * Hyprland (`$XDG_RUNTIME_DIR/hypr/$HYPRLAND_INSTANCE_SIGNATURE/`):
//!   `.socket2.sock` streams `event>>data` lines; on `activewindowv2` the
//!   watcher asks `.socket.sock` for `j/activewindow` and reads its `pid`.
//!
//! Both run on one thread that blocks on the socket (no polling) and stops
//! when the monitor is dropped (the socket is shut down).

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};

use crate::foreground::{ForegroundCallback, ForegroundMonitor, ForegroundProcess};

/// i3 IPC magic.
const MAGIC: &[u8; 6] = b"i3-ipc";
/// i3 IPC `SUBSCRIBE`.
const SUBSCRIBE: u32 = 2;
/// i3 IPC `window` event.
const EVENT_WINDOW: u32 = 0x8000_0003;

fn process_of(pid: u64) -> Option<ForegroundProcess> {
    let pid = u32::try_from(pid).ok().filter(|p| *p != 0)?;
    let exe = std::fs::read_link(format!("/proc/{pid}/exe")).ok()?;
    Some(ForegroundProcess { pid, exe_path: exe })
}

/// One i3 IPC message.
pub(crate) fn i3_message(kind: u32, payload: &[u8]) -> Vec<u8> {
    let mut m = Vec::with_capacity(14 + payload.len());
    m.extend_from_slice(MAGIC);
    m.extend_from_slice(&u32::try_from(payload.len()).unwrap_or(u32::MAX).to_le_bytes());
    m.extend_from_slice(&kind.to_le_bytes());
    m.extend_from_slice(payload);
    m
}

/// Reads one i3 IPC message: `(type, payload)`.
pub(crate) fn read_i3(r: &mut impl Read) -> std::io::Result<(u32, Vec<u8>)> {
    let mut head = [0u8; 14];
    r.read_exact(&mut head)?;
    if &head[..6] != MAGIC {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "not an i3 IPC message"));
    }
    let len = u32::from_le_bytes([head[6], head[7], head[8], head[9]]) as usize;
    let kind = u32::from_le_bytes([head[10], head[11], head[12], head[13]]);
    let mut payload = vec![0; len];
    r.read_exact(&mut payload)?;
    Ok((kind, payload))
}

/// Pid of a Sway / i3 `window` event, when it is a focus change.
pub(crate) fn i3_focus_pid(payload: &[u8]) -> Option<u64> {
    let v: serde_json::Value = serde_json::from_slice(payload).ok()?;
    (v["change"] == "focus").then(|| v["container"]["pid"].as_u64()).flatten()
}

/// Whether a Hyprland event line announces a new active window.
pub(crate) fn hypr_active_changed(line: &str) -> bool {
    line.starts_with("activewindowv2>>")
}

/// Pid of Hyprland's `j/activewindow` answer.
pub(crate) fn hypr_pid(answer: &[u8]) -> Option<u64> {
    let v: serde_json::Value = serde_json::from_slice(answer).ok()?;
    v["pid"].as_u64().filter(|p| *p > 0)
}

/// Sway / i3 socket from the environment.
fn i3_socket() -> Option<PathBuf> {
    ["SWAYSOCK", "I3SOCK"].iter().find_map(std::env::var_os).map(PathBuf::from)
}

/// Hyprland sockets `(events, requests)` from the environment.
fn hypr_sockets() -> Option<(PathBuf, PathBuf)> {
    let sig = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?;
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from)?;
    let dir = [runtime.join("hypr").join(&sig), PathBuf::from("/tmp/hypr").join(&sig)].into_iter().find(|d| d.exists())?;
    Some((dir.join(".socket2.sock"), dir.join(".socket.sock")))
}

/// Asks Hyprland for the active window's pid.
fn hypr_active_pid(requests: &Path) -> Option<u64> {
    let mut s = UnixStream::connect(requests).ok()?;
    s.write_all(b"j/activewindow").ok()?;
    let mut answer = Vec::new();
    s.read_to_end(&mut answer).ok()?;
    hypr_pid(&answer)
}

fn spawn(
    stream: UnixStream,
    mut callback: ForegroundCallback,
    run: impl FnOnce(UnixStream, &mut dyn FnMut(Option<ForegroundProcess>)) + Send + 'static,
) -> Result<ForegroundMonitor, (String, ForegroundCallback)> {
    let stopper = match stream.try_clone() {
        Ok(s) => s,
        Err(e) => return Err((e.to_string(), callback)),
    };
    let thread = std::thread::Builder::new().name("ogh-foreground".into()).stack_size(128 * 1024).spawn(move || {
        let mut last: Option<Option<ForegroundProcess>> = None;
        let mut report = |now: Option<ForegroundProcess>| {
            if last.as_ref() != Some(&now) {
                last = Some(now.clone());
                callback(now);
            }
        };
        run(stream, &mut report);
    });
    match thread {
        Ok(t) => Ok(ForegroundMonitor::thread(
            Box::new(move || {
                let _ = stopper.shutdown(std::net::Shutdown::Both);
            }),
            t,
        )),
        Err(e) => Err((e.to_string(), Box::new(|_| {}))),
    }
}

/// Sway / i3: subscribes to window events on `socket`.
pub(crate) fn watch_i3(socket: &Path, callback: ForegroundCallback) -> Result<ForegroundMonitor, (String, ForegroundCallback)> {
    let mut stream = match UnixStream::connect(socket) {
        Ok(s) => s,
        Err(e) => return Err((format!("{}: {e}", socket.display()), callback)),
    };
    if let Err(e) = stream.write_all(&i3_message(SUBSCRIBE, br#"["window"]"#)) {
        return Err((e.to_string(), callback));
    }
    spawn(stream, callback, |mut s, report| {
        while let Ok((kind, payload)) = read_i3(&mut s) {
            if kind == EVENT_WINDOW {
                if let Some(pid) = i3_focus_pid(&payload) {
                    report(process_of(pid));
                }
            }
        }
    })
}

/// Hyprland: active-window events on `events`, pid asked on `requests`.
pub(crate) fn watch_hyprland(
    events: &Path,
    requests: PathBuf,
    callback: ForegroundCallback,
) -> Result<ForegroundMonitor, (String, ForegroundCallback)> {
    let stream = match UnixStream::connect(events) {
        Ok(s) => s,
        Err(e) => return Err((format!("{}: {e}", events.display()), callback)),
    };
    spawn(stream, callback, move |s, report| {
        report(hypr_active_pid(&requests).and_then(process_of));
        for line in BufReader::new(s).lines() {
            let Ok(line) = line else { break };
            if hypr_active_changed(&line) {
                report(hypr_active_pid(&requests).and_then(process_of));
            }
        }
    })
}

/// The watcher of the running compositor, if it has a known IPC.
pub(crate) fn watch(callback: ForegroundCallback) -> Result<ForegroundMonitor, (String, ForegroundCallback)> {
    if let Some(sock) = i3_socket() {
        return watch_i3(&sock, callback);
    }
    if let Some((events, requests)) = hypr_sockets() {
        return watch_hyprland(&events, requests, callback);
    }
    Err(("no Sway / i3 / Hyprland IPC socket".into(), callback))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;
    use std::sync::mpsc;
    use std::time::Duration;

    fn me() -> (u64, PathBuf) {
        (u64::from(std::process::id()), std::env::current_exe().unwrap())
    }

    #[test]
    fn parsing() {
        let msg = i3_message(SUBSCRIBE, br#"["window"]"#);
        assert_eq!(&msg[..6], b"i3-ipc");
        assert_eq!(read_i3(&mut &msg[..]).unwrap(), (SUBSCRIBE, br#"["window"]"#.to_vec()));
        assert_eq!(i3_focus_pid(br#"{"change":"focus","container":{"pid":4242,"app_id":"foot"}}"#), Some(4242));
        assert_eq!(i3_focus_pid(br#"{"change":"title","container":{"pid":4242}}"#), None);
        assert!(hypr_active_changed("activewindowv2>>55d1a8"));
        assert!(!hypr_active_changed("workspace>>2"));
        assert_eq!(hypr_pid(br#"{"address":"0x55d1","pid":1234,"class":"firefox"}"#), Some(1234));
        assert_eq!(hypr_pid(b"{}"), None);
    }

    fn sock_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ogh-wm-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Against a stand-in Sway: subscription received, focus event mapped
    /// to the process, stop on drop.
    #[test]
    fn sway_focus_events() {
        let dir = sock_dir("sway");
        let path = dir.join("sway.sock");
        let listener = UnixListener::bind(&path).unwrap();
        let (pid, exe) = me();
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let (kind, payload) = read_i3(&mut s).unwrap();
            assert_eq!((kind, payload.as_slice()), (SUBSCRIBE, br#"["window"]"#.as_slice()));
            let _ = s.write_all(&i3_message(SUBSCRIBE, br#"{"success":true}"#));
            let ev = format!(r#"{{"change":"focus","container":{{"pid":{pid}}}}}"#);
            let _ = s.write_all(&i3_message(EVENT_WINDOW, ev.as_bytes()));
            std::thread::sleep(Duration::from_millis(300));
        });
        let (tx, rx) = mpsc::channel();
        let monitor = watch_i3(&path, Box::new(move |p| {
            let _ = tx.send(p);
        }))
        .map_err(|(e, _)| e)
        .unwrap();
        let got = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(got.map(|p| p.exe_path), Some(exe));
        drop(monitor);
        server.join().unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Against a stand-in Hyprland: initial window, then a change event.
    #[test]
    fn hyprland_active_window() {
        let dir = sock_dir("hypr");
        let (events, requests) = (dir.join(".socket2.sock"), dir.join(".socket.sock"));
        let ev = UnixListener::bind(&events).unwrap();
        let rq = UnixListener::bind(&requests).unwrap();
        let (pid, exe) = me();
        std::thread::spawn(move || {
            // First answer: no window yet; then the test process.
            for (n, s) in rq.incoming().enumerate() {
                let Ok(mut s) = s else { break };
                let mut q = [0u8; 32];
                let len = s.read(&mut q).unwrap_or(0);
                assert_eq!(&q[..len], b"j/activewindow");
                let answer = if n == 0 { "{}".to_owned() } else { format!(r#"{{"pid":{pid},"class":"test"}}"#) };
                let _ = s.write_all(answer.as_bytes());
            }
        });
        let server = std::thread::spawn(move || {
            let (mut s, _) = ev.accept().unwrap();
            std::thread::sleep(Duration::from_millis(100));
            let _ = s.write_all(b"workspace>>2\nactivewindowv2>>55d1a8\n");
            std::thread::sleep(Duration::from_millis(300));
        });
        let (tx, rx) = mpsc::channel();
        let monitor = watch_hyprland(&events, requests, Box::new(move |p| {
            let _ = tx.send(p);
        }))
        .map_err(|(e, _)| e)
        .unwrap();
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), None, "no window at first");
        let got = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(got.map(|p| p.exe_path), Some(exe), "after the activewindowv2 event");
        drop(monitor);
        server.join().unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }
}
