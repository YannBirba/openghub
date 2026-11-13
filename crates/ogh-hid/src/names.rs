//! Human-readable names for HID usages, used to describe button bindings and
//! macros the way a user sees them ("Ctrl+F5", "Back", "Volume Up").
//!
//! Source: USB-IF "HID Usage Tables 1.4" — Keyboard/Keypad page 0x07,
//! Consumer page 0x0C, and the boot-keyboard modifier byte layout
//! (bit 0 LeftCtrl … bit 7 RightGUI) from "Device Class Definition for HID
//! 1.11", appendix B.1.

/// Modifier byte → `["Ctrl", "Shift", …]` (left/right collapsed; right-side
/// keys are prefixed with `R`).
pub fn modifier_names(m: u8) -> Vec<&'static str> {
    const NAMES: [&str; 8] = [
        "Ctrl", "Shift", "Alt", "Win", "RCtrl", "RShift", "AltGr", "RWin",
    ];
    (0..8)
        .filter(|b| m & (1 << b) != 0)
        .map(|b| NAMES[b])
        .collect()
}

/// Name of a keyboard usage (page 0x07).
pub fn key_name(usage: u8) -> String {
    let s: &str = match usage {
        0x00 => "None",
        0x04..=0x1D => return char::from(b'A' + (usage - 0x04)).to_string(),
        0x1E..=0x26 => return char::from(b'1' + (usage - 0x1E)).to_string(),
        0x27 => "0",
        0x28 => "Enter",
        0x29 => "Esc",
        0x2A => "Backspace",
        0x2B => "Tab",
        0x2C => "Space",
        0x2D => "-",
        0x2E => "=",
        0x2F => "[",
        0x30 => "]",
        0x31 => "\\",
        0x32 => "#",
        0x33 => ";",
        0x34 => "'",
        0x35 => "`",
        0x36 => ",",
        0x37 => ".",
        0x38 => "/",
        0x39 => "CapsLock",
        0x3A..=0x45 => return format!("F{}", usage - 0x39),
        0x46 => "PrintScreen",
        0x47 => "ScrollLock",
        0x48 => "Pause",
        0x49 => "Insert",
        0x4A => "Home",
        0x4B => "PageUp",
        0x4C => "Delete",
        0x4D => "End",
        0x4E => "PageDown",
        0x4F => "Right",
        0x50 => "Left",
        0x51 => "Down",
        0x52 => "Up",
        0x53 => "NumLock",
        0x54 => "Num/",
        0x55 => "Num*",
        0x56 => "Num-",
        0x57 => "Num+",
        0x58 => "NumEnter",
        0x59..=0x61 => return format!("Num{}", usage - 0x58),
        0x62 => "Num0",
        0x63 => "Num.",
        0x64 => "\\|",
        0x65 => "Menu",
        0x68..=0x73 => return format!("F{}", usage - 0x68 + 13),
        0xE0 => "LCtrl",
        0xE1 => "LShift",
        0xE2 => "LAlt",
        0xE3 => "LWin",
        0xE4 => "RCtrl",
        0xE5 => "RShift",
        0xE6 => "AltGr",
        0xE7 => "RWin",
        _ => return format!("Key 0x{usage:02X}"),
    };
    s.to_string()
}

/// `Ctrl+Shift+A` style name of a key with modifiers. When the key itself is
/// a modifier (usages 0xE0..=0xE7), its own bit is not repeated: G HUB
/// records a Ctrl press in a macro as key 0xE0 *with* modifier bit 0x01
/// (observed on the real G502 HERO), which reads as just `LCtrl`.
pub fn key_combo(modifiers: u8, usage: u8) -> String {
    let own = if (0xE0..=0xE7).contains(&usage) {
        1u8 << (usage - 0xE0)
    } else {
        0
    };
    let mut parts: Vec<String> = modifier_names(modifiers & !own)
        .into_iter()
        .map(String::from)
        .collect();
    if usage != 0 || parts.is_empty() {
        parts.push(key_name(usage));
    }
    parts.join("+")
}

/// Name of a consumer-control usage (page 0x0C).
pub fn consumer_name(usage: u16) -> String {
    let s = match usage {
        0x00B5 => "Next Track",
        0x00B6 => "Previous Track",
        0x00B7 => "Stop",
        0x00CD => "Play/Pause",
        0x00E2 => "Mute",
        0x00E9 => "Volume Up",
        0x00EA => "Volume Down",
        0x0183 => "Media Player",
        0x018A => "Mail",
        0x0192 => "Calculator",
        0x0194 => "My Computer",
        0x0221 => "Search",
        0x0223 => "Browser Home",
        0x0224 => "Browser Back",
        0x0225 => "Browser Forward",
        0x0227 => "Browser Refresh",
        0x022A => "Bookmarks",
        _ => return format!("Consumer 0x{usage:04X}"),
    };
    s.to_string()
}

/// Name of a mouse button bitmask (bit 0 = button 1).
pub fn mouse_buttons_name(mask: u16) -> String {
    if mask == 0 {
        return "No button".into();
    }
    (0..16)
        .filter(|b| mask & (1 << b) != 0)
        .map(|b| match b {
            0 => "Left Click".to_string(),
            1 => "Right Click".to_string(),
            2 => "Middle Click".to_string(),
            3 => "Back".to_string(),
            4 => "Forward".to_string(),
            n => format!("Button {}", n + 1),
        })
        .collect::<Vec<_>>()
        .join("+")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(key_combo(0x01, 0x3E), "Ctrl+F5");
        assert_eq!(key_combo(0x00, 0x20), "3");
        assert_eq!(key_combo(0x00, 0x0F), "L");
        assert_eq!(key_combo(0x00, 0x27), "0");
        assert_eq!(key_combo(0x06, 0x00), "Shift+Alt");
        assert_eq!(key_combo(0x01, 0xE0), "LCtrl");
        assert_eq!(key_combo(0x03, 0xE0), "Shift+LCtrl");
        assert_eq!(key_name(0x69), "F14");
        assert_eq!(key_name(0x59), "Num1");
        assert_eq!(consumer_name(0xE9), "Volume Up");
        assert_eq!(mouse_buttons_name(0x0008), "Back");
        assert_eq!(mouse_buttons_name(0x0003), "Left Click+Right Click");
    }
}
