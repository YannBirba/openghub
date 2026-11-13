//! Windows backends: `SendInput` injection and foreground-window watching.

use std::path::PathBuf;

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
    MOUSEEVENTF_WHEEL, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, MOUSEINPUT,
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

    fn key_input(key: WinKey, down: bool) -> INPUT {
        let mut flags = 0;
        if key.extended {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        if !down {
            flags |= KEYEVENTF_KEYUP;
        }
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: key.vk,
                    wScan: key.scan,
                    dwFlags: flags,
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
        })
    }
}

impl InputSynth for SendInputSynth {
    fn send(&mut self, event: InputEvent) -> Result<()> {
        let input = Self::to_input(event)?;
        let size = i32::try_from(std::mem::size_of::<INPUT>())
            .map_err(|_| InputError::Os("INPUT size overflow".into()))?;
        // SAFETY: `input` is a fully initialised INPUT living for the call.
        let sent = unsafe { SendInput(1, &input, size) };
        if sent == 1 {
            Ok(())
        } else {
            Err(InputError::Os(format!(
                "SendInput rejected the event: {}",
                std::io::Error::last_os_error()
            )))
        }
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
