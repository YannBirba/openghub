//! Linux backends: uinput injection and X11 foreground watching.

use std::fs::OpenOptions;
use std::io;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::fs::OpenOptionsExt;

use crate::keymap::{linux_key, ConsumerKey};
use crate::synth::{InputEvent, InputSynth, MouseButton, WheelAxis};
use crate::{InputError, Result};

const EV_SYN: u16 = 0x00;
const EV_KEY: u16 = 0x01;
const EV_REL: u16 = 0x02;
const SYN_REPORT: u16 = 0;
const REL_X: u16 = 0x00;
const REL_Y: u16 = 0x01;
const REL_HWHEEL: u16 = 0x06;
const REL_WHEEL: u16 = 0x08;
const BTN_LEFT: u16 = 0x110;
const BTN_RIGHT: u16 = 0x111;
const BTN_MIDDLE: u16 = 0x112;
const BTN_SIDE: u16 = 0x113;
const BTN_EXTRA: u16 = 0x114;
const BUS_VIRTUAL: u16 = 0x06;

// ioctl numbers from <linux/uinput.h>: _IOW('U', n, int) / _IO('U', n).
const UI_SET_EVBIT: u64 = 0x4004_5564;
const UI_SET_KEYBIT: u64 = 0x4004_5565;
const UI_SET_RELBIT: u64 = 0x4004_5566;
const UI_DEV_SETUP: u64 = 0x405C_5503;
const UI_DEV_CREATE: u64 = 0x5501;
const UI_DEV_DESTROY: u64 = 0x5502;

#[repr(C)]
struct InputId {
    bustype: u16,
    vendor: u16,
    product: u16,
    version: u16,
}

#[repr(C)]
struct UinputSetup {
    id: InputId,
    name: [u8; 80],
    ff_effects_max: u32,
}

#[repr(C)]
struct RawInputEvent {
    time: libc::timeval,
    kind: u16,
    code: u16,
    value: i32,
}

fn ioctl_int(fd: &OwnedFd, req: u64, arg: libc::c_int) -> io::Result<()> {
    // SAFETY: integer-argument uinput ioctl on an open uinput fd.
    let r = unsafe { libc::ioctl(fd.as_raw_fd(), req as _, arg) };
    if r < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// Injects input through a virtual uinput device (`/dev/uinput`).
///
/// Needs write access to `/dev/uinput` (usually the `input` group or a udev
/// rule); [`crate::platform_synth`] falls back to [`crate::NullSynth`] when
/// it is not granted.
#[derive(Debug)]
pub struct UinputSynth {
    fd: OwnedFd,
}

impl UinputSynth {
    /// Creates the virtual keyboard + mouse.
    pub fn open() -> io::Result<Self> {
        let file = OpenOptions::new()
            .write(true)
            .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
            .open("/dev/uinput")?;
        let fd = OwnedFd::from(file);
        for ev in [EV_SYN, EV_KEY, EV_REL] {
            ioctl_int(&fd, UI_SET_EVBIT, libc::c_int::from(ev))?;
        }
        let mut keys: Vec<u16> = (0u16..=0xE7).filter_map(linux_key).collect();
        keys.extend(
            [
                ConsumerKey::PlayPause,
                ConsumerKey::Stop,
                ConsumerKey::NextTrack,
                ConsumerKey::PreviousTrack,
            ]
            .map(ConsumerKey::linux_key),
        );
        keys.extend([BTN_LEFT, BTN_RIGHT, BTN_MIDDLE, BTN_SIDE, BTN_EXTRA]);
        keys.sort_unstable();
        keys.dedup();
        for k in keys {
            ioctl_int(&fd, UI_SET_KEYBIT, libc::c_int::from(k))?;
        }
        for rel in [REL_X, REL_Y, REL_WHEEL, REL_HWHEEL] {
            ioctl_int(&fd, UI_SET_RELBIT, libc::c_int::from(rel))?;
        }
        let mut setup = UinputSetup {
            id: InputId {
                bustype: BUS_VIRTUAL,
                vendor: 0x1209,
                product: 0x0001,
                version: 1,
            },
            name: [0; 80],
            ff_effects_max: 0,
        };
        let name = b"Open G HUB virtual input";
        setup.name[..name.len()].copy_from_slice(name);
        // SAFETY: UI_DEV_SETUP takes a pointer to a `struct uinput_setup`.
        if unsafe { libc::ioctl(fd.as_raw_fd(), UI_DEV_SETUP as _, &setup) } < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: argument-less ioctl.
        if unsafe { libc::ioctl(fd.as_raw_fd(), UI_DEV_CREATE as _) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self { fd })
    }

    fn emit(&self, kind: u16, code: u16, value: i32) -> Result<()> {
        let ev = RawInputEvent {
            time: libc::timeval {
                tv_sec: 0,
                tv_usec: 0,
            },
            kind,
            code,
            value,
        };
        let size = std::mem::size_of::<RawInputEvent>();
        // SAFETY: writes one fully initialised input_event.
        let n = unsafe {
            libc::write(
                self.fd.as_raw_fd(),
                (&ev as *const RawInputEvent).cast(),
                size,
            )
        };
        if usize::try_from(n).ok() == Some(size) {
            Ok(())
        } else {
            Err(InputError::Os(format!(
                "uinput write failed: {}",
                io::Error::last_os_error()
            )))
        }
    }
}

impl Drop for UinputSynth {
    fn drop(&mut self) {
        // SAFETY: argument-less ioctl on our fd.
        unsafe {
            libc::ioctl(self.fd.as_raw_fd(), UI_DEV_DESTROY as _);
        }
    }
}

impl InputSynth for UinputSynth {
    fn send(&mut self, event: InputEvent) -> Result<()> {
        match event {
            InputEvent::Key { usage, down } => {
                let code = linux_key(usage).ok_or(InputError::UnmappedUsage(usage))?;
                self.emit(EV_KEY, code, i32::from(down))?;
            }
            InputEvent::Consumer { key, down } => {
                self.emit(EV_KEY, key.linux_key(), i32::from(down))?;
            }
            InputEvent::MouseButton { button, down } => {
                let code = match button {
                    MouseButton::Left => BTN_LEFT,
                    MouseButton::Right => BTN_RIGHT,
                    MouseButton::Middle => BTN_MIDDLE,
                    MouseButton::Back => BTN_SIDE,
                    MouseButton::Forward => BTN_EXTRA,
                };
                self.emit(EV_KEY, code, i32::from(down))?;
            }
            InputEvent::Wheel { axis, clicks } => {
                let code = match axis {
                    WheelAxis::Vertical => REL_WHEEL,
                    WheelAxis::Horizontal => REL_HWHEEL,
                };
                self.emit(EV_REL, code, clicks)?;
            }
            InputEvent::MouseMove { dx, dy } => {
                self.emit(EV_REL, REL_X, dx)?;
                self.emit(EV_REL, REL_Y, dy)?;
            }
        }
        self.emit(EV_SYN, SYN_REPORT, 0)
    }
}

// --------------------------------------------------------------- X11 focus

mod x11 {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::path::PathBuf;

    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{
        Atom, AtomEnum, ChangeWindowAttributesAux, ConnectionExt, EventMask, Window,
    };
    use x11rb::protocol::Event;
    use x11rb::rust_connection::RustConnection;

    use crate::foreground::{ForegroundCallback, ForegroundMonitor, ForegroundProcess};

    struct Atoms {
        active: Atom,
        pid: Atom,
    }

    fn intern(conn: &RustConnection, name: &[u8]) -> Result<Atom, String> {
        conn.intern_atom(false, name)
            .map_err(|e| e.to_string())?
            .reply()
            .map(|r| r.atom)
            .map_err(|e| e.to_string())
    }

    fn active_process(
        conn: &RustConnection,
        root: Window,
        atoms: &Atoms,
    ) -> Option<ForegroundProcess> {
        let win = conn
            .get_property(false, root, atoms.active, AtomEnum::WINDOW, 0, 1)
            .ok()?
            .reply()
            .ok()?
            .value32()?
            .next()
            .filter(|w| *w != 0)?;
        let pid = conn
            .get_property(false, win, atoms.pid, AtomEnum::CARDINAL, 0, 1)
            .ok()?
            .reply()
            .ok()?
            .value32()?
            .next()?;
        let exe: PathBuf = std::fs::read_link(format!("/proc/{pid}/exe")).ok()?;
        Some(ForegroundProcess { pid, exe_path: exe })
    }

    fn pipe() -> std::io::Result<(OwnedFd, OwnedFd)> {
        let mut fds = [0; 2];
        // SAFETY: `fds` has room for the two descriptors.
        if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } < 0 {
            return Err(std::io::Error::last_os_error());
        }
        // SAFETY: pipe2 returned two fresh descriptors we now own.
        Ok(unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) })
    }

    /// Watches `_NET_ACTIVE_WINDOW` on the root window. On failure the
    /// callback is handed back so the caller can fall back.
    pub fn watch(
        mut callback: ForegroundCallback,
    ) -> Result<ForegroundMonitor, (String, ForegroundCallback)> {
        let setup = (|| -> Result<_, String> {
            let (conn, screen) = x11rb::connect(None).map_err(|e| e.to_string())?;
            let root = conn.setup().roots.get(screen).ok_or("no X11 screen")?.root;
            let atoms = Atoms {
                active: intern(&conn, b"_NET_ACTIVE_WINDOW")?,
                pid: intern(&conn, b"_NET_WM_PID")?,
            };
            conn.change_window_attributes(
                root,
                &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE),
            )
            .map_err(|e| e.to_string())?;
            conn.flush().map_err(|e| e.to_string())?;
            let (rd, wr) = pipe().map_err(|e| e.to_string())?;
            Ok((conn, root, atoms, rd, wr))
        })();
        let (conn, root, atoms, stop_rd, stop_wr) = match setup {
            Ok(s) => s,
            Err(e) => return Err((e, callback)),
        };
        let thread = std::thread::Builder::new()
            .name("ogh-foreground".into())
            .stack_size(128 * 1024)
            .spawn(move || {
                let mut last = active_process(&conn, root, &atoms);
                callback(last.clone());
                let conn_fd = conn.stream().as_raw_fd();
                loop {
                    let mut fds = [
                        libc::pollfd {
                            fd: conn_fd,
                            events: libc::POLLIN,
                            revents: 0,
                        },
                        libc::pollfd {
                            fd: stop_rd.as_raw_fd(),
                            events: libc::POLLIN,
                            revents: 0,
                        },
                    ];
                    // SAFETY: two valid pollfd entries, infinite timeout.
                    let r = unsafe { libc::poll(fds.as_mut_ptr(), 2, -1) };
                    if r < 0 {
                        if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted
                        {
                            continue;
                        }
                        break;
                    }
                    if fds[1].revents != 0 {
                        break;
                    }
                    let mut changed = false;
                    loop {
                        match conn.poll_for_event() {
                            Ok(Some(Event::PropertyNotify(e))) if e.atom == atoms.active => {
                                changed = true
                            }
                            Ok(Some(_)) => {}
                            Ok(None) => break,
                            Err(e) => {
                                tracing::warn!("X11 connection lost: {e}");
                                return;
                            }
                        }
                    }
                    if changed {
                        let now = active_process(&conn, root, &atoms);
                        if now != last {
                            last = now.clone();
                            callback(now);
                        }
                    }
                }
            });
        let thread = match thread {
            Ok(t) => t,
            Err(e) => return Err((e.to_string(), Box::new(|_| {}) as ForegroundCallback)),
        };
        let stop = Box::new(move || {
            // SAFETY: one-byte write to our own pipe.
            unsafe {
                libc::write(stop_wr.as_raw_fd(), [1u8].as_ptr().cast(), 1);
            }
        });
        Ok(ForegroundMonitor::thread(stop, thread))
    }
}

pub(crate) use x11::watch as watch_x11;
