//! Keyboard and pointer state read by Lua scripts (F-LUA-04, G HUB's
//! `IsModifierPressed`, `IsKeyLockOn`, `GetMousePosition`).
//!
//! * Windows: `GetAsyncKeyState` / `GetKeyState` / `GetCursorPos`.
//! * Linux: lock keys from the keyboard LEDs (`/sys/class/leds/*::capslock`,
//!   readable without privileges); modifiers and the pointer position are
//!   not available to a background process under Wayland (`None`).

/// G HUB modifier names: `lalt`, `ralt`, `alt`, `lshift`, `rshift`,
/// `shift`, `lctrl`, `rctrl`, `ctrl`.
pub fn modifier_pressed(name: &str) -> Option<bool> {
    imp::modifier_pressed(&name.to_ascii_lowercase())
}

/// G HUB lock names: `scrolllock`, `capslock`, `numlock`.
pub fn lock_on(name: &str) -> Option<bool> {
    imp::lock_on(&name.to_ascii_lowercase())
}

/// Pointer position on the primary screen, G HUB's 0–65535 range on
/// both axes.
pub fn cursor_position() -> Option<(i32, i32)> {
    imp::cursor_position()
}

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, GetKeyState, VK_CAPITAL, VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_MENU, VK_NUMLOCK,
        VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_SCROLL, VK_SHIFT,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};

    pub fn modifier_pressed(name: &str) -> Option<bool> {
        let vk = match name {
            "lalt" => VK_LMENU,
            "ralt" => VK_RMENU,
            "alt" => VK_MENU,
            "lshift" => VK_LSHIFT,
            "rshift" => VK_RSHIFT,
            "shift" => VK_SHIFT,
            "lctrl" => VK_LCONTROL,
            "rctrl" => VK_RCONTROL,
            "ctrl" => VK_CONTROL,
            _ => return None,
        };
        // SAFETY: plain query of the key state.
        Some(unsafe { GetAsyncKeyState(i32::from(vk)) } as u16 & 0x8000 != 0)
    }

    pub fn lock_on(name: &str) -> Option<bool> {
        let vk = match name {
            "capslock" => VK_CAPITAL,
            "numlock" => VK_NUMLOCK,
            "scrolllock" => VK_SCROLL,
            _ => return None,
        };
        // SAFETY: plain query of the toggle state.
        Some(unsafe { GetKeyState(i32::from(vk)) } & 1 != 0)
    }

    pub fn cursor_position() -> Option<(i32, i32)> {
        let mut p = POINT { x: 0, y: 0 };
        // SAFETY: `p` is a valid POINT.
        if unsafe { GetCursorPos(&mut p) } == 0 {
            return None;
        }
        // SAFETY: plain metric queries.
        let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
        let scale = |v: i32, size: i32| (i64::from(v.clamp(0, size.max(1) - 1)) * 65535 / i64::from((size - 1).max(1))) as i32;
        Some((scale(p.x, w), scale(p.y, h)))
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn modifier_pressed(_name: &str) -> Option<bool> {
        None
    }

    /// Lock state from the keyboard LEDs (`input*::capslock` …).
    pub fn lock_on(name: &str) -> Option<bool> {
        let suffix = match name {
            "capslock" => "::capslock",
            "numlock" => "::numlock",
            "scrolllock" => "::scrolllock",
            _ => return None,
        };
        let leds = std::fs::read_dir("/sys/class/leds").ok()?;
        let mut seen = false;
        for e in leds.flatten() {
            if !e.file_name().to_string_lossy().ends_with(suffix) {
                continue;
            }
            seen = true;
            let on = std::fs::read_to_string(e.path().join("brightness")).is_ok_and(|b| b.trim() != "0");
            if on {
                return Some(true);
            }
        }
        seen.then_some(false)
    }

    pub fn cursor_position() -> Option<(i32, i32)> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_names() {
        assert_eq!(modifier_pressed("hyper"), None);
        assert_eq!(lock_on("fnlock"), None);
    }
}
