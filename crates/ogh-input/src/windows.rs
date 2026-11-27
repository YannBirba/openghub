//! Windows backends: `SendInput` injection and foreground-window watching.

use std::path::PathBuf;

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    GetKeyboardLayout, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MapVirtualKeyExW, MAPVK_VSC_TO_VK_EX, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
    MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_MOVE, MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, MOUSEINPUT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowThreadProcessId, WHEEL_DELTA, XBUTTON1, XBUTTON2,
};

use crate::foreground::{ForegroundProcess, ForegroundWatcher};
use crate::keymap::{windows_key, WinKey};
use crate::synth::{InputEvent, InputSynth, MouseButton, WheelAxis};
use crate::{InputError, Result};

/// `dwExtraInfo` tag of events injected by Open G HUB ("OGHU"), so that
/// input hooks can recognise (and ignore) them.
pub const INJECTED_TAG: usize = 0x4F47_4855;

/// Injects input with `SendInput` (virtual key + set-1 scan code, so both
/// message-based applications and raw-input games see the keys).
#[derive(Debug, Default)]
pub struct SendInputSynth {
    _private: (),
}

impl SendInputSynth {
    /// Creates the injector.
    pub fn new() -> Self {
        Self::default()
    }

    /// A HID usage is a physical key position. The event carries both its
    /// scan code and the virtual key that scan code gives on the layout of
    /// the foreground window, exactly like a real keyboard: the AZERTY `"`
    /// key stays that key, and games reading either field (CS2 / SDL) see
    /// it. (Scan-code-only injection, `KEYEVENTF_SCANCODE` with no virtual
    /// key, was missed intermittently by CS2.)
    fn key_input(key: WinKey, down: bool) -> INPUT {
        let mut flags = 0;
        if key.extended {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        if !down {
            flags |= KEYEVENTF_KEYUP;
        }
        let vk = if key.scan != 0 { layout_vk(key).unwrap_or(key.vk) } else { key.vk };
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: key.scan,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: INJECTED_TAG,
                },
            },
        }
    }

    /// One UTF-16 unit typed as itself (`KEYEVENTF_UNICODE`): the
    /// character comes out whatever the layout.
    fn unicode_input(unit: u16, down: bool) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: 0,
                    wScan: unit,
                    dwFlags: KEYEVENTF_UNICODE | if down { 0 } else { KEYEVENTF_KEYUP },
                    time: 0,
                    dwExtraInfo: INJECTED_TAG,
                },
            },
        }
    }

    fn mouse_input(flags: u32, data: u32) -> INPUT {
        INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: 0,
                    dy: 0,
                    mouseData: data,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: INJECTED_TAG,
                },
            },
        }
    }

    fn to_input(event: InputEvent) -> Result<INPUT> {
        Ok(match event {
            InputEvent::Key { usage, down } => {
                let key = windows_key(usage).ok_or(InputError::UnmappedUsage(usage))?;
                Self::key_input(key, down)
            }
            InputEvent::Consumer { key, down } => Self::key_input(key.windows_key(), down),
            InputEvent::MouseButton { button, down } => {
                let (flags, data) = match (button, down) {
                    (MouseButton::Left, true) => (MOUSEEVENTF_LEFTDOWN, 0),
                    (MouseButton::Left, false) => (MOUSEEVENTF_LEFTUP, 0),
                    (MouseButton::Right, true) => (MOUSEEVENTF_RIGHTDOWN, 0),
                    (MouseButton::Right, false) => (MOUSEEVENTF_RIGHTUP, 0),
                    (MouseButton::Middle, true) => (MOUSEEVENTF_MIDDLEDOWN, 0),
                    (MouseButton::Middle, false) => (MOUSEEVENTF_MIDDLEUP, 0),
                    (MouseButton::Back, true) => (MOUSEEVENTF_XDOWN, u32::from(XBUTTON1)),
                    (MouseButton::Back, false) => (MOUSEEVENTF_XUP, u32::from(XBUTTON1)),
                    (MouseButton::Forward, true) => (MOUSEEVENTF_XDOWN, u32::from(XBUTTON2)),
                    (MouseButton::Forward, false) => (MOUSEEVENTF_XUP, u32::from(XBUTTON2)),
                };
                Self::mouse_input(flags, data)
            }
            InputEvent::Wheel { axis, clicks } => {
                let flags = match axis {
                    WheelAxis::Vertical => MOUSEEVENTF_WHEEL,
                    WheelAxis::Horizontal => MOUSEEVENTF_HWHEEL,
                };
                // mouseData is a signed amount carried in a DWORD.
                let amount = clicks.saturating_mul(WHEEL_DELTA as i32);
                Self::mouse_input(flags, amount as u32)
            }
            InputEvent::Char { .. } => {
                return Err(InputError::Unsupported("characters are sent by `send`".into()))
            }
            InputEvent::MouseMove { dx, dy } => {
                let mut input = Self::mouse_input(MOUSEEVENTF_MOVE, 0);
                // Union fields are written in place (no read).
                input.Anonymous.mi.dx = dx;
                input.Anonymous.mi.dy = dy;
                input
            }
            InputEvent::MouseMoveTo { x, y, all_screens } => {
                let desk = if all_screens { MOUSEEVENTF_VIRTUALDESK } else { 0 };
                let mut input = Self::mouse_input(MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | desk, 0);
                // SendInput's absolute range is 0–65535, like G HUB's.
                input.Anonymous.mi.dx = i32::from(x);
                input.Anonymous.mi.dy = i32::from(y);
                input
            }
        })
    }
}

impl InputSynth for SendInputSynth {
    fn send(&mut self, event: InputEvent) -> Result<()> {
        // A character outside the BMP is a surrogate pair: two inputs.
        let mut units = [0u16; 2];
        let inputs: Vec<INPUT> = match event {
            InputEvent::Char { ch, down } => {
                ch.encode_utf16(&mut units).iter().map(|&u| Self::unicode_input(u, down)).collect()
            }
            other => vec![Self::to_input(other)?],
        };
        let count = u32::try_from(inputs.len()).unwrap_or(0);
        let size = i32::try_from(std::mem::size_of::<INPUT>())
            .map_err(|_| InputError::Os("INPUT size overflow".into()))?;
        // SAFETY: `inputs` holds `count` fully initialised INPUTs living for the call.
        let sent = unsafe { SendInput(count, inputs.as_ptr(), size) };
        if sent == count {
            Ok(())
        } else {
            Err(InputError::Os(format!(
                "SendInput rejected the event: {}",
                std::io::Error::last_os_error()
            )))
        }
    }
}

/// Virtual key of `key`'s scan code on the foreground window's layout.
fn layout_vk(key: WinKey) -> Option<u16> {
    // SAFETY: plain window / layout queries.
    unsafe {
        let thread = GetWindowThreadProcessId(GetForegroundWindow(), std::ptr::null_mut());
        let hkl = GetKeyboardLayout(thread);
        let code = u32::from(key.scan) | if key.extended { 0xE000 } else { 0 };
        let vk = MapVirtualKeyExW(code, MAPVK_VSC_TO_VK_EX, hkl);
        u16::try_from(vk).ok().filter(|v| *v != 0)
    }
}

/// Foreground watcher based on `GetForegroundWindow` →
/// `GetWindowThreadProcessId` → `QueryFullProcessImageNameW`.
#[derive(Debug, Default)]
pub struct WindowsForegroundWatcher {
    _private: (),
}

impl WindowsForegroundWatcher {
    /// Creates the watcher.
    pub fn new() -> Self {
        Self::default()
    }
}

struct ProcessHandle(HANDLE);

impl Drop for ProcessHandle {
    fn drop(&mut self) {
        // SAFETY: the handle was returned by OpenProcess and is closed once.
        unsafe {
            CloseHandle(self.0);
        }
    }
}

fn image_path(pid: u32) -> Option<PathBuf> {
    // SAFETY: plain Win32 calls; the handle is owned by `ProcessHandle`.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return None;
    }
    let handle = ProcessHandle(handle);
    let mut buf = vec![0u16; 32_768];
    let mut len = u32::try_from(buf.len()).ok()?;
    // SAFETY: `buf` holds `len` UTF-16 units and outlives the call.
    let ok = unsafe {
        QueryFullProcessImageNameW(handle.0, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len)
    };
    if ok == 0 {
        return None;
    }
    buf.truncate(usize::try_from(len).ok()?);
    Some(PathBuf::from(String::from_utf16_lossy(&buf)))
}

impl ForegroundWatcher for WindowsForegroundWatcher {
    fn foreground(&mut self) -> Option<ForegroundProcess> {
        // SAFETY: no preconditions.
        let hwnd = unsafe { GetForegroundWindow() };
        if hwnd.is_null() {
            return None;
        }
        let mut pid = 0u32;
        // SAFETY: `pid` is a valid out pointer.
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        if pid == 0 {
            return None;
        }
        image_path(pid).map(|exe_path| ForegroundProcess { pid, exe_path })
    }
}

// ------------------------------------------------------------ foreground hook

mod hook {
    use std::cell::RefCell;

    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, PostThreadMessageW,
        EVENT_SYSTEM_FOREGROUND, MSG, WINEVENT_OUTOFCONTEXT, WM_QUIT,
    };

    use crate::foreground::{ForegroundCallback, ForegroundMonitor, ForegroundProcess};

    struct State {
        callback: ForegroundCallback,
        last: Option<Option<ForegroundProcess>>,
    }

    thread_local! {
        static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    }

    fn process_of(hwnd: HWND) -> Option<ForegroundProcess> {
        if hwnd.is_null() {
            return None;
        }
        let mut pid = 0u32;
        // SAFETY: `pid` is a valid out pointer.
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        if pid == 0 {
            return None;
        }
        super::image_path(pid).map(|exe_path| ForegroundProcess { pid, exe_path })
    }

    fn report(hwnd: HWND) {
        let now = process_of(hwnd);
        STATE.with(|s| {
            if let Some(state) = s.borrow_mut().as_mut() {
                if state.last.as_ref() != Some(&now) {
                    state.last = Some(now.clone());
                    (state.callback)(now);
                }
            }
        });
    }

    unsafe extern "system" fn on_event(
        _hook: HWINEVENTHOOK,
        _event: u32,
        hwnd: HWND,
        _id_object: i32,
        _id_child: i32,
        _thread: u32,
        _time: u32,
    ) {
        report(hwnd);
    }

    pub fn watch(callback: ForegroundCallback) -> std::io::Result<ForegroundMonitor> {
        let (tx, rx) = std::sync::mpsc::channel::<u32>();
        let thread = std::thread::Builder::new()
            .name("ogh-foreground".into())
            .stack_size(128 * 1024)
            .spawn(move || {
                STATE.with(|s| {
                    *s.borrow_mut() = Some(State {
                        callback,
                        last: None,
                    })
                });
                // SAFETY: plain Win32 calls; the hook is removed before the
                // thread exits and the callback only runs on this thread
                // (out-of-context hooks are delivered through its message
                // loop).
                unsafe {
                    let hook = SetWinEventHook(
                        EVENT_SYSTEM_FOREGROUND,
                        EVENT_SYSTEM_FOREGROUND,
                        std::ptr::null_mut(),
                        Some(on_event),
                        0,
                        0,
                        WINEVENT_OUTOFCONTEXT,
                    );
                    // The thread now has a message queue: WM_QUIT can be posted.
                    let _ = tx.send(GetCurrentThreadId());
                    report(GetForegroundWindow());
                    if hook.is_null() {
                        tracing::warn!("SetWinEventHook failed: no automatic profile switching");
                    }
                    let mut msg: MSG = std::mem::zeroed();
                    while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {}
                    if !hook.is_null() {
                        UnhookWinEvent(hook);
                    }
                }
            })?;
        let tid = rx
            .recv()
            .map_err(|_| std::io::Error::other("foreground thread died"))?;
        let stop = Box::new(move || {
            // SAFETY: posting WM_QUIT to our own message-loop thread.
            unsafe {
                PostThreadMessageW(tid, WM_QUIT, 0, 0);
            }
        });
        Ok(ForegroundMonitor::thread(stop, thread))
    }
}

pub(crate) use hook::watch;
