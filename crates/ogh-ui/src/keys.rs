//! Keyboard keys a macro can press: name, USB HID usage (Keyboard page
//! 0x07, *HID Usage Tables* 1.4 §10) and the names GPUI reports for them.
//! Shared by the recorder, the key pickers and the conversion of macro steps
//! to G HUB cards.
//!
//! A HID usage is a **physical key position** (as in G HUB): names are those
//! of the US layout, and [`label`] shows what the key types on the user's
//! layout (`3` is labelled `"` on a French AZERTY keyboard). Recording maps
//! a typed character back to its physical key ([`from_gpui`]).

/// One key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    /// Name shown in the editor and stored in macro steps.
    pub name: &'static str,
    /// HID keyboard usage.
    pub usage: u32,
    /// Other accepted spellings (lower case), GPUI key names included.
    pub aliases: &'static [&'static str],
}

const fn key(name: &'static str, usage: u32, aliases: &'static [&'static str]) -> Key {
    Key { name, usage, aliases }
}

/// Every key, in picker order.
pub const KEYS: &[Key] = &[
    key("A", 0x04, &[]),
    key("B", 0x05, &[]),
    key("C", 0x06, &[]),
    key("D", 0x07, &[]),
    key("E", 0x08, &[]),
    key("F", 0x09, &[]),
    key("G", 0x0A, &[]),
    key("H", 0x0B, &[]),
    key("I", 0x0C, &[]),
    key("J", 0x0D, &[]),
    key("K", 0x0E, &[]),
    key("L", 0x0F, &[]),
    key("M", 0x10, &[]),
    key("N", 0x11, &[]),
    key("O", 0x12, &[]),
    key("P", 0x13, &[]),
    key("Q", 0x14, &[]),
    key("R", 0x15, &[]),
    key("S", 0x16, &[]),
    key("T", 0x17, &[]),
    key("U", 0x18, &[]),
    key("V", 0x19, &[]),
    key("W", 0x1A, &[]),
    key("X", 0x1B, &[]),
    key("Y", 0x1C, &[]),
    key("Z", 0x1D, &[]),
    key("1", 0x1E, &["!"]),
    key("2", 0x1F, &["@"]),
    key("3", 0x20, &["#"]),
    key("4", 0x21, &["$"]),
    key("5", 0x22, &["%"]),
    key("6", 0x23, &["^"]),
    key("7", 0x24, &["&"]),
    key("8", 0x25, &["*"]),
    key("9", 0x26, &["("]),
    key("0", 0x27, &[")"]),
    key("Enter", 0x28, &["return", "entrée", "entree"]),
    key("Escape", 0x29, &["esc", "échap", "echap"]),
    key("Backspace", 0x2A, &["retour arrière", "back"]),
    key("Tab", 0x2B, &["tabulation"]),
    key("Space", 0x2C, &["espace", "spacebar", " "]),
    key("-", 0x2D, &["minus", "_"]),
    key("=", 0x2E, &["equal", "+"]),
    key("[", 0x2F, &["{"]),
    key("]", 0x30, &["}"]),
    key("\\", 0x31, &["backslash", "|"]),
    key(";", 0x33, &["semicolon", ":"]),
    key("'", 0x34, &["quote", "\""]),
    key("`", 0x35, &["grave", "~"]),
    key(",", 0x36, &["comma", "<"]),
    key(".", 0x37, &["period", ">"]),
    key("/", 0x38, &["slash", "?"]),
    key("Non-US \\", 0x64, &["iso", "<", ">"]),
    key("Non-US #", 0x32, &["iso #"]),
    key("Caps Lock", 0x39, &["capslock", "verr maj"]),
    key("F1", 0x3A, &[]),
    key("F2", 0x3B, &[]),
    key("F3", 0x3C, &[]),
    key("F4", 0x3D, &[]),
    key("F5", 0x3E, &[]),
    key("F6", 0x3F, &[]),
    key("F7", 0x40, &[]),
    key("F8", 0x41, &[]),
    key("F9", 0x42, &[]),
    key("F10", 0x43, &[]),
    key("F11", 0x44, &[]),
    key("F12", 0x45, &[]),
    key("F13", 0x68, &[]),
    key("F14", 0x69, &[]),
    key("F15", 0x6A, &[]),
    key("F16", 0x6B, &[]),
    key("F17", 0x6C, &[]),
    key("F18", 0x6D, &[]),
    key("F19", 0x6E, &[]),
    key("F20", 0x6F, &[]),
    key("F21", 0x70, &[]),
    key("F22", 0x71, &[]),
    key("F23", 0x72, &[]),
    key("F24", 0x73, &[]),
    key("Print Screen", 0x46, &["printscreen", "prtsc", "impr écran"]),
    key("Scroll Lock", 0x47, &["scrolllock", "arrêt défil"]),
    key("Pause", 0x48, &["break"]),
    key("Insert", 0x49, &["ins", "inser"]),
    key("Home", 0x4A, &["début", "debut"]),
    key("Page Up", 0x4B, &["pageup", "pgup"]),
    key("Delete", 0x4C, &["del", "suppr"]),
    key("End", 0x4D, &["fin"]),
    key("Page Down", 0x4E, &["pagedown", "pgdn"]),
    key("Right", 0x4F, &["right arrow", "droite"]),
    key("Left", 0x50, &["left arrow", "gauche"]),
    key("Down", 0x51, &["down arrow", "bas"]),
    key("Up", 0x52, &["up arrow", "haut"]),
    key("Num Lock", 0x53, &["numlock", "verr num"]),
    key("Num /", 0x54, &["numpad /"]),
    key("Num *", 0x55, &["numpad *"]),
    key("Num -", 0x56, &["numpad -"]),
    key("Num +", 0x57, &["numpad +"]),
    key("Num Enter", 0x58, &["numpad enter"]),
    key("Num 1", 0x59, &["numpad1", "numpad 1"]),
    key("Num 2", 0x5A, &["numpad2", "numpad 2"]),
    key("Num 3", 0x5B, &["numpad3", "numpad 3"]),
    key("Num 4", 0x5C, &["numpad4", "numpad 4"]),
    key("Num 5", 0x5D, &["numpad5", "numpad 5"]),
    key("Num 6", 0x5E, &["numpad6", "numpad 6"]),
    key("Num 7", 0x5F, &["numpad7", "numpad 7"]),
    key("Num 8", 0x60, &["numpad8", "numpad 8"]),
    key("Num 9", 0x61, &["numpad9", "numpad 9"]),
    key("Num 0", 0x62, &["numpad0", "numpad 0"]),
    key("Num .", 0x63, &["numpad ."]),
    key("Menu", 0x65, &["application", "context menu"]),
    key("Left Ctrl", 0xE0, &["ctrl", "control", "lctrl"]),
    key("Left Shift", 0xE1, &["shift", "lshift", "maj"]),
    key("Left Alt", 0xE2, &["alt", "lalt"]),
    key("Left Win", 0xE3, &["win", "windows", "super", "lwin", "platform", "cmd"]),
    key("Right Ctrl", 0xE4, &["rctrl"]),
    key("Right Shift", 0xE5, &["rshift"]),
    key("Right Alt", 0xE6, &["ralt", "alt gr", "altgr"]),
    key("Right Win", 0xE7, &["rwin"]),
];

/// The key named `name` (display name or alias, any case).
pub fn find(name: &str) -> Option<&'static Key> {
    let n = name.trim().to_lowercase();
    if n.is_empty() {
        return None;
    }
    KEYS.iter()
        .find(|k| k.name.to_lowercase() == n)
        .or_else(|| KEYS.iter().find(|k| k.aliases.iter().any(|a| *a == n)))
}

/// HID usage of a key name (display name or alias).
pub fn usage(name: &str) -> Option<u32> {
    find(name).map(|k| k.usage)
}

/// Keys matching `query` for the picker: exact matches first, then names
/// starting with it, then names or aliases containing it.
pub fn search(query: &str) -> Vec<&'static Key> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return KEYS.iter().collect();
    }
    let rank = |k: &Key| -> Option<u8> {
        let name = k.name.to_lowercase();
        if name == q || k.aliases.iter().any(|a| *a == q) || label(k).to_lowercase() == q {
            Some(0)
        } else if name.starts_with(&q) {
            Some(1)
        } else if name.contains(&q) || k.aliases.iter().any(|a| a.contains(&q)) {
            Some(2)
        } else {
            None
        }
    };
    let mut hits: Vec<(u8, usize, &'static Key)> = KEYS
        .iter()
        .enumerate()
        .filter_map(|(i, k)| rank(k).map(|r| (r, i, k)))
        .collect();
    hits.sort_by_key(|(r, i, _)| (*r, *i));
    hits.into_iter().map(|(_, _, k)| k).collect()
}

/// Key of a GPUI key-down / key-up (`Keystroke::key`): `"a"`, `"enter"`,
/// `"pageup"`, `"f5"`… `None` for keys without a HID usage here.
pub fn from_gpui(key: &str) -> Option<&'static Key> {
    let k = key.to_lowercase();
    let name = match k.as_str() {
        "escape" => "Escape",
        "backspace" => "Backspace",
        "pageup" => "Page Up",
        "pagedown" => "Page Down",
        "capslock" => "Caps Lock",
        "printscreen" => "Print Screen",
        "scrolllock" => "Scroll Lock",
        "numlock" => "Num Lock",
        "menu" | "contextmenu" | "apps" => "Menu",
        "space" | " " => "Space",
        _ => {
            let mut chars = key.chars();
            if let (Some(c), None) = (chars.next(), chars.next()) {
                if let Some(k) = layout::usage_of_char(c).and_then(by_usage) {
                    return Some(k);
                }
            }
            return find(&k);
        }
    };
    find(name)
}

/// The key of a HID usage.
pub fn by_usage(usage: u32) -> Option<&'static Key> {
    KEYS.iter().find(|k| k.usage == usage)
}

/// What the key types on the user's layout (upper case), for character
/// keys; the key name otherwise.
pub fn label(key: &Key) -> String {
    if (0x04..=0x38).contains(&key.usage) || key.usage == 0x64 || key.usage == 0x32 {
        if let Some(c) = layout::char_of_usage(key.usage) {
            return c;
        }
    }
    key.name.to_owned()
}

/// [`label`] of a key name (unknown names are shown as they are).
pub fn display(name: &str) -> String {
    find(name).map(label).unwrap_or_else(|| name.to_owned())
}

/// `Ctrl + Shift + F5` for a usage and modifier usages (224–231).
pub fn combo_label(usage: u32, modifiers: &[u32]) -> String {
    let mut parts: Vec<String> = modifiers
        .iter()
        .filter_map(|m| by_usage(*m))
        .map(|k| k.name.trim_start_matches("Left ").to_owned())
        .collect();
    if let Some(k) = by_usage(usage) {
        parts.push(label(k));
    }
    parts.join(" + ")
}

/// The user's keyboard layout (Windows); other systems use the US names.
#[cfg(windows)]
mod layout {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyboardLayout, MapVirtualKeyExW, ToUnicodeEx, VkKeyScanExW, MAPVK_VK_TO_VSC,
        MAPVK_VSC_TO_VK_EX,
    };

    /// Character typed by the key at `usage` without modifiers.
    pub fn char_of_usage(usage: u32) -> Option<String> {
        let wk = ogh_input::keymap::windows_key(u16::try_from(usage).ok()?)?;
        if wk.scan == 0 || wk.extended {
            return None;
        }
        // SAFETY: plain layout queries with stack buffers; flag 4 keeps the
        // keyboard state untouched (dead keys included).
        unsafe {
            let hkl = GetKeyboardLayout(0);
            let vk = MapVirtualKeyExW(u32::from(wk.scan), MAPVK_VSC_TO_VK_EX, hkl);
            if vk == 0 {
                return None;
            }
            let state = [0u8; 256];
            let mut buf = [0u16; 8];
            let n = ToUnicodeEx(vk, u32::from(wk.scan), state.as_ptr(), buf.as_mut_ptr(), 8, 4, hkl);
            let len = match n {
                n if n > 0 => n as usize,
                -1 => 1, // dead key (^ on AZERTY): its own character
                _ => return None,
            };
            let s = String::from_utf16_lossy(&buf[..len]);
            let s = s.trim();
            (!s.is_empty() && !s.chars().any(char::is_control)).then(|| s.to_uppercase())
        }
    }

    /// Physical key (HID usage) typing `c` on the user's layout.
    pub fn usage_of_char(c: char) -> Option<u32> {
        let mut units = [0u16; 2];
        let encoded = c.encode_utf16(&mut units);
        if encoded.len() != 1 {
            return None;
        }
        // SAFETY: plain layout queries.
        unsafe {
            let hkl = GetKeyboardLayout(0);
            let r = VkKeyScanExW(encoded[0], hkl);
            if r == -1 {
                return None;
            }
            let vk = (r as u16 & 0xFF) as u32;
            let scan = MapVirtualKeyExW(vk, MAPVK_VK_TO_VSC, hkl);
            if scan == 0 {
                return None;
            }
            super::KEYS
                .iter()
                .map(|k| k.usage)
                .find(|u| {
                    u16::try_from(*u)
                        .ok()
                        .and_then(ogh_input::keymap::windows_key)
                        .is_some_and(|w| u32::from(w.scan) == scan && !w.extended)
                })
        }
    }
}

#[cfg(not(windows))]
mod layout {
    pub fn char_of_usage(_usage: u32) -> Option<String> {
        None
    }

    pub fn usage_of_char(_c: char) -> Option<u32> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usages_are_unique() {
        let mut seen = std::collections::HashSet::new();
        for k in KEYS {
            assert!(seen.insert(k.usage), "duplicate usage of {}", k.name);
        }
    }

    #[test]
    fn names_and_aliases_resolve() {
        assert_eq!(usage("a"), Some(0x04));
        assert_eq!(usage("Ctrl"), Some(0xE0));
        assert_eq!(usage("esc"), Some(0x29));
        assert_eq!(usage("F24"), Some(0x73));
        assert_eq!(usage("page up"), Some(0x4B));
        assert_eq!(usage("hyperkey"), None);
    }

    #[test]
    fn gpui_names_map_to_keys() {
        assert_eq!(from_gpui("a").map(|k| k.name), Some("A"));
        assert_eq!(from_gpui("enter").map(|k| k.name), Some("Enter"));
        assert_eq!(from_gpui("pagedown").map(|k| k.name), Some("Page Down"));
        assert_eq!(from_gpui("left").map(|k| k.name), Some("Left"));
        assert_eq!(from_gpui("f5").map(|k| k.name), Some("F5"));
        assert_eq!(from_gpui("space").map(|k| k.name), Some("Space"));
    }

    #[test]
    fn combos_and_labels() {
        // Without a layout (tests run on Linux) labels are the US names.
        assert_eq!(combo_label(0x3E, &[0xE0]), "Ctrl + F5");
        assert_eq!(combo_label(0x04, &[0xE0, 0xE1]), "Ctrl + Shift + A");
        assert_eq!(display("Page Up"), "Page Up");
        assert_eq!(by_usage(0x20).map(|k| k.name), Some("3"));
    }

    #[test]
    fn search_ranks_exact_then_prefix() {
        let hits = search("f1");
        assert_eq!(hits[0].name, "F1");
        assert!(hits.iter().any(|k| k.name == "F12"));
        assert_eq!(search("suppr")[0].name, "Delete");
        assert_eq!(search("").len(), KEYS.len());
    }
}
