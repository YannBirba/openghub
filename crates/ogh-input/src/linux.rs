//! Linux backends: uinput injection and X11 foreground watching.

use std::collections::HashMap;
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
const EV_ABS: u16 = 0x03;
const ABS_X: u16 = 0x00;
const ABS_Y: u16 = 0x01;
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
const UI_SET_ABSBIT: u64 = 0x4004_5567;
const UI_ABS_SETUP: u64 = 0x401C_5504;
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
struct InputAbsinfo {
    value: i32,
    minimum: i32,
    maximum: i32,
    fuzz: i32,
    flat: i32,
    resolution: i32,
}

#[repr(C)]
struct UinputAbsSetup {
    code: u16,
    absinfo: InputAbsinfo,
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
    /// Absolute pointer (`MoveMouseTo`), created on first use: a separate
    /// device, as libinput handles a relative mouse and an absolute one
    /// (like a VM tablet) differently.
    abs: Option<OwnedFd>,
    /// Character → key of the active layout, read on first use.
    layout: Option<HashMap<char, (u16, Level)>>,
    /// When the device was created: the compositor opens a new device a
    /// moment later, and drops the events sent before.
    created: std::time::Instant,
}

/// Time the compositor is given to pick up the new virtual device.
const DEVICE_SETTLE: std::time::Duration = std::time::Duration::from_millis(300);

/// Modifiers giving a character on its key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Level {
    Base,
    Shift,
    AltGr,
    ShiftAltGr,
}

const KEY_LEFTSHIFT: u16 = 42;
const KEY_RIGHTALT: u16 = 100;

impl Level {
    fn modifiers(self) -> &'static [u16] {
        match self {
            Self::Base => &[],
            Self::Shift => &[KEY_LEFTSHIFT],
            Self::AltGr => &[KEY_RIGHTALT],
            Self::ShiftAltGr => &[KEY_LEFTSHIFT, KEY_RIGHTALT],
        }
    }
}

/// `(layout, variant)` of the session, from the desktop's settings
/// (GNOME, KDE), then the system's (systemd-localed, Debian). `None`:
/// libxkbcommon's own defaults (`XKB_DEFAULT_*`, else US).
fn session_layout() -> Option<(String, String)> {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    if let Ok(out) = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.input-sources", "sources"])
        .stderr(std::process::Stdio::null())
        .output()
    {
        if let Some(l) = gnome_layout(&String::from_utf8_lossy(&out.stdout)) {
            return Some(l);
        }
    }
    let read = |p: &std::path::Path| std::fs::read_to_string(p).ok();
    if let Some(l) = home.and_then(|h| read(&h.join(".config/kxkbrc"))).and_then(|t| kde_layout(&t)) {
        return Some(l);
    }
    for p in ["/etc/X11/xorg.conf.d/00-keyboard.conf", "/etc/default/keyboard"] {
        if let Some(l) = read(std::path::Path::new(p)).and_then(|t| system_layout(&t)) {
            return Some(l);
        }
    }
    None
}

/// First xkb source of `gsettings get org.gnome.desktop.input-sources
/// sources`: `[('xkb', 'fr+oss'), ('ibus', 'mozc')]`.
fn gnome_layout(text: &str) -> Option<(String, String)> {
    let rest = &text[text.find("('xkb', '")? + 9..];
    let id = &rest[..rest.find('\'')?];
    let (layout, variant) = id.split_once('+').unwrap_or((id, ""));
    (!layout.is_empty()).then(|| (layout.to_owned(), variant.to_owned()))
}

/// `LayoutList=` / `VariantList=` of KDE's `kxkbrc` (first entry).
fn kde_layout(text: &str) -> Option<(String, String)> {
    let first = |key: &str| {
        text.lines()
            .find_map(|l| l.trim().strip_prefix(key))
            .and_then(|v| v.split(',').next())
            .map(|v| v.trim().to_owned())
            .unwrap_or_default()
    };
    let layout = first("LayoutList=");
    (!layout.is_empty()).then(|| (layout, first("VariantList=")))
}

/// `Option "XkbLayout" "fr"` (localed) or `XKBLAYOUT="fr"` (Debian).
fn system_layout(text: &str) -> Option<(String, String)> {
    let value = |keys: [&str; 2]| {
        text.lines()
            .find_map(|l| {
                let l = l.trim();
                keys.iter().find_map(|k| l.find(k).map(|i| &l[i + k.len()..]))
            })
            .map(|v| v.trim_matches(|c: char| c == '"' || c == '=' || c.is_whitespace()).to_owned())
            .map(|v| v.split(',').next().unwrap_or_default().to_owned())
            .unwrap_or_default()
    };
    let layout = value(["\"XkbLayout\"", "XKBLAYOUT"]);
    (!layout.is_empty()).then(|| (layout, value(["\"XkbVariant\"", "XKBVARIANT"])))
}

/// Character table of the session's layout, compiled by libxkbcommon
/// (loaded at run time: every Wayland desktop has it). Levels 1–4 of the
/// first group are base, Shift, AltGr, Shift+AltGr.
fn xkb_layout() -> Option<HashMap<char, (u16, Level)>> {
    use std::ffi::CString;
    use xkbcommon_dl::{xkb_context_flags, xkb_keymap_compile_flags, xkb_rule_names};
    let xkb = xkbcommon_dl::xkbcommon_option()?;
    let (layout, variant) = session_layout().unwrap_or_default();
    let layout = CString::new(layout).ok()?;
    let variant = CString::new(variant).ok()?;
    let names = xkb_rule_names {
        rules: std::ptr::null(),
        model: std::ptr::null(),
        layout: if layout.as_bytes().is_empty() { std::ptr::null() } else { layout.as_ptr() },
        variant: if variant.as_bytes().is_empty() { std::ptr::null() } else { variant.as_ptr() },
        options: std::ptr::null(),
    };
    let mut out = HashMap::new();
    // SAFETY: libxkbcommon calls on objects created here and released
    // before returning; `names` and its strings outlive the compile call;
    // the keysym array returned by get_syms_by_level is read immediately.
    unsafe {
        let ctx = (xkb.xkb_context_new)(xkb_context_flags::XKB_CONTEXT_NO_FLAGS);
        if ctx.is_null() {
            return None;
        }
        let map = (xkb.xkb_keymap_new_from_names)(ctx, &names, xkb_keymap_compile_flags::XKB_KEYMAP_COMPILE_NO_FLAGS);
        if !map.is_null() {
            let (min, max) = ((xkb.xkb_keymap_min_keycode)(map), (xkb.xkb_keymap_max_keycode)(map));
            for key in min..=max {
                let Some(code) = key.checked_sub(8).and_then(|c| u16::try_from(c).ok()) else { continue };
                let levels = (xkb.xkb_keymap_num_levels_for_key)(map, key, 0).min(4);
                for level in 0..levels {
                    let mut syms: *const u32 = std::ptr::null();
                    let n = (xkb.xkb_keymap_key_get_syms_by_level)(map, key, 0, level, &mut syms);
                    if n != 1 || syms.is_null() {
                        continue;
                    }
                    let Some(ch) = char::from_u32((xkb.xkb_keysym_to_utf32)(*syms)).filter(|c| *c != '\0') else {
                        continue;
                    };
                    let level = [Level::Base, Level::Shift, Level::AltGr, Level::ShiftAltGr][level as usize];
                    out.entry(ch).or_insert((code, level));
                }
            }
            (xkb.xkb_keymap_unref)(map);
        }
        (xkb.xkb_context_unref)(ctx);
    }
    (!out.is_empty()).then_some(out)
}

/// US QWERTY table, used without libxkbcommon.
fn us_layout() -> HashMap<char, (u16, Level)> {
    const SHIFTED: &str = "!@#$%^&*()";
    let mut out = HashMap::new();
    let mut put = |ch: char, usage: u16, level: Level| {
        if let Some(code) = linux_key(usage) {
            out.insert(ch, (code, level));
        }
    };
    for (i, c) in ('a'..='z').enumerate() {
        let usage = 0x04 + i as u16;
        put(c, usage, Level::Base);
        put(c.to_ascii_uppercase(), usage, Level::Shift);
    }
    for (i, c) in "1234567890".chars().enumerate() {
        put(c, 0x1E + i as u16, Level::Base);
    }
    for (i, c) in SHIFTED.chars().enumerate() {
        put(c, 0x1E + i as u16, Level::Shift);
    }
    for (base, shifted, usage) in [
        ('\n', '\n', 0x28), ('\t', '\t', 0x2B), (' ', ' ', 0x2C), ('-', '_', 0x2D), ('=', '+', 0x2E),
        ('[', '{', 0x2F), (']', '}', 0x30), ('\\', '|', 0x31), (';', ':', 0x33), ('\'', '"', 0x34),
        ('`', '~', 0x35), (',', '<', 0x36), ('.', '>', 0x37), ('/', '?', 0x38),
    ] {
        put(base, usage, Level::Base);
        if shifted != base {
            put(shifted, usage, Level::Shift);
        }
    }
    out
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
        keys.extend(ConsumerKey::ALL.map(ConsumerKey::linux_key));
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
        Ok(Self { fd, abs: None, layout: None, created: std::time::Instant::now() })
    }

    /// Creates the absolute pointer device (0–65535 on both axes, mapped
    /// by the compositor to the whole desktop).
    fn open_absolute() -> io::Result<OwnedFd> {
        let file = OpenOptions::new()
            .write(true)
            .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
            .open("/dev/uinput")?;
        let fd = OwnedFd::from(file);
        for ev in [EV_SYN, EV_KEY, EV_ABS] {
            ioctl_int(&fd, UI_SET_EVBIT, libc::c_int::from(ev))?;
        }
        // A button makes it a pointer (not a touchscreen) for udev.
        ioctl_int(&fd, UI_SET_KEYBIT, libc::c_int::from(BTN_LEFT))?;
        for code in [ABS_X, ABS_Y] {
            ioctl_int(&fd, UI_SET_ABSBIT, libc::c_int::from(code))?;
            let setup = UinputAbsSetup {
                code,
                absinfo: InputAbsinfo { value: 0, minimum: 0, maximum: 65535, fuzz: 0, flat: 0, resolution: 0 },
            };
            // SAFETY: UI_ABS_SETUP takes a pointer to a `struct uinput_abs_setup`.
            if unsafe { libc::ioctl(fd.as_raw_fd(), UI_ABS_SETUP as _, &setup) } < 0 {
                return Err(io::Error::last_os_error());
            }
        }
        let mut setup = UinputSetup {
            id: InputId { bustype: BUS_VIRTUAL, vendor: 0x1209, product: 0x0002, version: 1 },
            name: [0; 80],
            ff_effects_max: 0,
        };
        let name = b"Open G HUB virtual pointer";
        setup.name[..name.len()].copy_from_slice(name);
        // SAFETY: UI_DEV_SETUP takes a pointer to a `struct uinput_setup`.
        if unsafe { libc::ioctl(fd.as_raw_fd(), UI_DEV_SETUP as _, &setup) } < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: argument-less ioctl.
        if unsafe { libc::ioctl(fd.as_raw_fd(), UI_DEV_CREATE as _) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(fd)
    }

    fn emit(&self, kind: u16, code: u16, value: i32) -> Result<()> {
        write_event(&self.fd, kind, code, value)
    }
}

fn write_event(fd: &OwnedFd, kind: u16, code: u16, value: i32) -> Result<()> {
    {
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
                fd.as_raw_fd(),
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
        for fd in std::iter::once(&self.fd).chain(self.abs.as_ref()) {
            // SAFETY: argument-less ioctl on our fd.
            unsafe {
                libc::ioctl(fd.as_raw_fd(), UI_DEV_DESTROY as _);
            }
        }
    }
}

impl InputSynth for UinputSynth {
    fn send(&mut self, event: InputEvent) -> Result<()> {
        if let Some(wait) = DEVICE_SETTLE.checked_sub(self.created.elapsed()) {
            std::thread::sleep(wait);
        }
        tracing::debug!(?event, "uinput");
        match self.write(event) {
            Ok(()) => Ok(()),
            // The virtual device went away (or a write failed): a new one
            // is created once and the event sent again, instead of every
            // later macro failing until the agent restarts. The kernel
            // releases the keys the old device held.
            Err(e) => {
                tracing::warn!("uinput write failed ({e}): virtual device re-created");
                let mut fresh = Self::open().map_err(|e| InputError::Os(format!("uinput: {e}")))?;
                std::mem::swap(&mut self.fd, &mut fresh.fd);
                self.created = fresh.created;
                drop(fresh);
                std::thread::sleep(DEVICE_SETTLE);
                self.write(event)
            }
        }
    }
}

impl UinputSynth {
    fn write(&mut self, event: InputEvent) -> Result<()> {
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
            InputEvent::Char { ch, down } => {
                let layout = self.layout.get_or_insert_with(|| xkb_layout().unwrap_or_else(us_layout));
                let Some(&(code, level)) = layout.get(&ch) else {
                    return Err(InputError::Unsupported(format!("no key types {ch:?} on this layout")));
                };
                if down {
                    for &m in level.modifiers() {
                        self.emit(EV_KEY, m, 1)?;
                    }
                    self.emit(EV_KEY, code, 1)?;
                } else {
                    self.emit(EV_KEY, code, 0)?;
                    for &m in level.modifiers().iter().rev() {
                        self.emit(EV_KEY, m, 0)?;
                    }
                }
            }
            InputEvent::MouseMove { dx, dy } => {
                self.emit(EV_REL, REL_X, dx)?;
                self.emit(EV_REL, REL_Y, dy)?;
            }
            InputEvent::MouseMoveTo { x, y, .. } => {
                if self.abs.is_none() {
                    let fd = Self::open_absolute()
                        .map_err(|e| InputError::Os(format!("absolute pointer: {e}")))?;
                    // The compositor needs a moment to pick up a new device.
                    std::thread::sleep(std::time::Duration::from_millis(200));
                    self.abs = Some(fd);
                }
                let fd = self.abs.as_ref().ok_or_else(|| InputError::Os("absolute pointer".into()))?;
                write_event(fd, EV_ABS, ABS_X, i32::from(x))?;
                write_event(fd, EV_ABS, ABS_Y, i32::from(y))?;
                return write_event(fd, EV_SYN, SYN_REPORT, 0);
            }
        }
        self.emit(EV_SYN, SYN_REPORT, 0)
    }
}

// --------------------------------------------------------------- X11 focus

mod x11 {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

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
        let exe = crate::foreground::linux_executable(pid)?;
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

#[cfg(test)]
mod layout_tests {
    use super::{gnome_layout, kde_layout, system_layout, us_layout, Level};

    #[test]
    fn session_layouts_and_us_fallback() {
        let pair = |a: &str, b: &str| Some((a.to_owned(), b.to_owned()));
        assert_eq!(gnome_layout("[('xkb', 'fr+oss'), ('xkb', 'us')]\n"), pair("fr", "oss"));
        assert_eq!(gnome_layout("[('ibus', 'mozc'), ('xkb', 'de')]"), pair("de", ""));
        assert_eq!(gnome_layout("@a(ss) []"), None);
        assert_eq!(kde_layout("[Layout]\nLayoutList=be,us\nVariantList=oss,\n"), pair("be", "oss"));
        assert_eq!(kde_layout("[Layout]\nUse=false\n"), None);
        let localed = "Section \"InputClass\"\n  Option \"XkbLayout\" \"fr\"\n  Option \"XkbVariant\" \"azerty\"\nEndSection\n";
        assert_eq!(system_layout(localed), pair("fr", "azerty"));
        assert_eq!(system_layout("XKBMODEL=\"pc105\"\nXKBLAYOUT=\"ch\"\nXKBVARIANT=\"fr\"\n"), pair("ch", "fr"));
        let us = us_layout();
        assert_eq!(us[&'a'], (30, Level::Base));
        assert_eq!(us[&'A'], (30, Level::Shift));
        assert_eq!(us[&'!'], (2, Level::Shift));
        assert_eq!(us[&' '].1, Level::Base);
    }
}
