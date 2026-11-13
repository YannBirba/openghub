//! USB HID usage → Windows virtual-key / scan-code mapping.
//!
//! Sources (public documents only):
//! * *USB HID Usage Tables* 1.4, §10 "Keyboard/Keypad Page (0x07)" and §15
//!   "Consumer Page (0x0C)" for the usage numbers;
//! * Microsoft *Keyboard Scan Code Specification* (set 1 "make" codes,
//!   `E0`-prefixed codes flagged as extended) and the `VK_*` constants of
//!   `WinUser.h` for the Windows side.
//!
//! The table is plain data so it is available (and tested) on every
//! platform; only the injector using it is Windows specific.

/// Windows key description of a HID usage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WinKey {
    /// Virtual-key code (`VK_*`).
    pub vk: u16,
    /// Set-1 make scan code (0 = none, the injector then relies on `vk`).
    pub scan: u16,
    /// The scan code is `E0`-prefixed (`KEYEVENTF_EXTENDEDKEY`).
    pub extended: bool,
}

const fn k(vk: u16, scan: u16) -> WinKey {
    WinKey {
        vk,
        scan,
        extended: false,
    }
}

const fn e(vk: u16, scan: u16) -> WinKey {
    WinKey {
        vk,
        scan,
        extended: true,
    }
}

/// `(HID usage, Windows key)` for the keyboard page 0x07.
const KEYBOARD: &[(u16, WinKey)] = &[
    // Letters A–Z: VK = ASCII upper case.
    (0x04, k(0x41, 0x1E)), // A
    (0x05, k(0x42, 0x30)), // B
    (0x06, k(0x43, 0x2E)), // C
    (0x07, k(0x44, 0x20)), // D
    (0x08, k(0x45, 0x12)), // E
    (0x09, k(0x46, 0x21)), // F
    (0x0A, k(0x47, 0x22)), // G
    (0x0B, k(0x48, 0x23)), // H
    (0x0C, k(0x49, 0x17)), // I
    (0x0D, k(0x4A, 0x24)), // J
    (0x0E, k(0x4B, 0x25)), // K
    (0x0F, k(0x4C, 0x26)), // L
    (0x10, k(0x4D, 0x32)), // M
    (0x11, k(0x4E, 0x31)), // N
    (0x12, k(0x4F, 0x18)), // O
    (0x13, k(0x50, 0x19)), // P
    (0x14, k(0x51, 0x10)), // Q
    (0x15, k(0x52, 0x13)), // R
    (0x16, k(0x53, 0x1F)), // S
    (0x17, k(0x54, 0x14)), // T
    (0x18, k(0x55, 0x16)), // U
    (0x19, k(0x56, 0x2F)), // V
    (0x1A, k(0x57, 0x11)), // W
    (0x1B, k(0x58, 0x2D)), // X
    (0x1C, k(0x59, 0x15)), // Y
    (0x1D, k(0x5A, 0x2C)), // Z
    // Digit row 1–9, 0.
    (0x1E, k(0x31, 0x02)),
    (0x1F, k(0x32, 0x03)),
    (0x20, k(0x33, 0x04)),
    (0x21, k(0x34, 0x05)),
    (0x22, k(0x35, 0x06)),
    (0x23, k(0x36, 0x07)),
    (0x24, k(0x37, 0x08)),
    (0x25, k(0x38, 0x09)),
    (0x26, k(0x39, 0x0A)),
    (0x27, k(0x30, 0x0B)),
    (0x28, k(0x0D, 0x1C)), // Enter (VK_RETURN)
    (0x29, k(0x1B, 0x01)), // Escape
    (0x2A, k(0x08, 0x0E)), // Backspace (VK_BACK)
    (0x2B, k(0x09, 0x0F)), // Tab
    (0x2C, k(0x20, 0x39)), // Space
    (0x2D, k(0xBD, 0x0C)), // - _ (VK_OEM_MINUS)
    (0x2E, k(0xBB, 0x0D)), // = + (VK_OEM_PLUS)
    (0x2F, k(0xDB, 0x1A)), // [ { (VK_OEM_4)
    (0x30, k(0xDD, 0x1B)), // ] } (VK_OEM_6)
    (0x31, k(0xDC, 0x2B)), // \ | (VK_OEM_5)
    (0x32, k(0xDC, 0x2B)), // Non-US # ~ (same position as \ on ISO boards)
    (0x33, k(0xBA, 0x27)), // ; : (VK_OEM_1)
    (0x34, k(0xDE, 0x28)), // ' " (VK_OEM_7)
    (0x35, k(0xC0, 0x29)), // ` ~ (VK_OEM_3)
    (0x36, k(0xBC, 0x33)), // , < (VK_OEM_COMMA)
    (0x37, k(0xBE, 0x34)), // . > (VK_OEM_PERIOD)
    (0x38, k(0xBF, 0x35)), // / ? (VK_OEM_2)
    (0x39, k(0x14, 0x3A)), // Caps Lock (VK_CAPITAL)
    // F1–F12.
    (0x3A, k(0x70, 0x3B)),
    (0x3B, k(0x71, 0x3C)),
    (0x3C, k(0x72, 0x3D)),
    (0x3D, k(0x73, 0x3E)),
    (0x3E, k(0x74, 0x3F)),
    (0x3F, k(0x75, 0x40)),
    (0x40, k(0x76, 0x41)),
    (0x41, k(0x77, 0x42)),
    (0x42, k(0x78, 0x43)),
    (0x43, k(0x79, 0x44)),
    (0x44, k(0x7A, 0x57)),
    (0x45, k(0x7B, 0x58)),
    (0x46, e(0x2C, 0x37)), // Print Screen (VK_SNAPSHOT)
    (0x47, k(0x91, 0x46)), // Scroll Lock
    (0x48, k(0x13, 0x00)), // Pause (E1-prefixed sequence: VK only)
    (0x49, e(0x2D, 0x52)), // Insert
    (0x4A, e(0x24, 0x47)), // Home
    (0x4B, e(0x21, 0x49)), // Page Up (VK_PRIOR)
    (0x4C, e(0x2E, 0x53)), // Delete
    (0x4D, e(0x23, 0x4F)), // End
    (0x4E, e(0x22, 0x51)), // Page Down (VK_NEXT)
    (0x4F, e(0x27, 0x4D)), // Right
    (0x50, e(0x25, 0x4B)), // Left
    (0x51, e(0x28, 0x50)), // Down
    (0x52, e(0x26, 0x48)), // Up
    (0x53, e(0x90, 0x45)), // Num Lock (Windows reports it as extended)
    (0x54, e(0x6F, 0x35)), // Keypad / (VK_DIVIDE)
    (0x55, k(0x6A, 0x37)), // Keypad * (VK_MULTIPLY)
    (0x56, k(0x6D, 0x4A)), // Keypad - (VK_SUBTRACT)
    (0x57, k(0x6B, 0x4E)), // Keypad + (VK_ADD)
    (0x58, e(0x0D, 0x1C)), // Keypad Enter
    (0x59, k(0x61, 0x4F)), // Keypad 1
    (0x5A, k(0x62, 0x50)), // Keypad 2
    (0x5B, k(0x63, 0x51)), // Keypad 3
    (0x5C, k(0x64, 0x4B)), // Keypad 4
    (0x5D, k(0x65, 0x4C)), // Keypad 5
    (0x5E, k(0x66, 0x4D)), // Keypad 6
    (0x5F, k(0x67, 0x47)), // Keypad 7
    (0x60, k(0x68, 0x48)), // Keypad 8
    (0x61, k(0x69, 0x49)), // Keypad 9
    (0x62, k(0x60, 0x52)), // Keypad 0
    (0x63, k(0x6E, 0x53)), // Keypad . (VK_DECIMAL)
    (0x64, k(0xE2, 0x56)), // Non-US \ | (VK_OEM_102)
    (0x65, e(0x5D, 0x5D)), // Application / context menu (VK_APPS)
    (0x67, k(0x92, 0x59)), // Keypad = (VK_OEM_NEC_EQUAL)
    // F13–F24.
    (0x68, k(0x7C, 0x64)),
    (0x69, k(0x7D, 0x65)),
    (0x6A, k(0x7E, 0x66)),
    (0x6B, k(0x7F, 0x67)),
    (0x6C, k(0x80, 0x68)),
    (0x6D, k(0x81, 0x69)),
    (0x6E, k(0x82, 0x6A)),
    (0x6F, k(0x83, 0x6B)),
    (0x70, k(0x84, 0x6C)),
    (0x71, k(0x85, 0x6D)),
    (0x72, k(0x86, 0x6E)),
    (0x73, k(0x87, 0x76)),
    (0x74, k(0x2B, 0x00)), // Execute (VK_EXECUTE)
    (0x75, k(0x2F, 0x00)), // Help (VK_HELP)
    (0x77, k(0x29, 0x00)), // Select (VK_SELECT)
    (0x7F, e(0xAD, 0x20)), // Mute (VK_VOLUME_MUTE)
    (0x80, e(0xAF, 0x30)), // Volume Up
    (0x81, e(0xAE, 0x2E)), // Volume Down
    (0x85, k(0x6C, 0x7E)), // Keypad , (VK_SEPARATOR)
    (0x87, k(0xC1, 0x73)), // International1 / Ro (VK_ABNT_C1)
    (0x88, k(0x15, 0x70)), // International2 / Katakana-Hiragana (VK_KANA)
    (0x8A, k(0x1C, 0x79)), // International4 / Henkan (VK_CONVERT)
    (0x8B, k(0x1D, 0x7B)), // International5 / Muhenkan (VK_NONCONVERT)
    (0x90, k(0x15, 0x00)), // LANG1 / Hangul (VK_HANGUL)
    (0x91, k(0x19, 0x00)), // LANG2 / Hanja (VK_HANJA)
    (0x9C, k(0x0C, 0x00)), // Clear (VK_CLEAR)
    // Modifiers (usages 224–231).
    (0xE0, k(0xA2, 0x1D)), // Left Control
    (0xE1, k(0xA0, 0x2A)), // Left Shift
    (0xE2, k(0xA4, 0x38)), // Left Alt (VK_LMENU)
    (0xE3, e(0x5B, 0x5B)), // Left GUI (VK_LWIN)
    (0xE4, e(0xA3, 0x1D)), // Right Control
    (0xE5, k(0xA1, 0x36)), // Right Shift
    (0xE6, e(0xA5, 0x38)), // Right Alt (VK_RMENU)
    (0xE7, e(0x5C, 0x5C)), // Right GUI (VK_RWIN)
];

/// Windows key for a keyboard-page (0x07) HID usage.
pub fn windows_key(usage: u16) -> Option<WinKey> {
    KEYBOARD
        .binary_search_by_key(&usage, |&(u, _)| u)
        .ok()
        .and_then(|i| KEYBOARD.get(i))
        .map(|&(_, key)| key)
}

/// `true` for the eight modifier usages (224–231).
pub fn is_modifier(usage: u16) -> bool {
    (0xE0..=0xE7).contains(&usage)
}

/// `(HID usage, Linux evdev key code)` — codes from the kernel's public
/// `include/uapi/linux/input-event-codes.h`.
const LINUX: &[(u16, u16)] = &[
    (0x04, 30),
    (0x05, 48),
    (0x06, 46),
    (0x07, 32),
    (0x08, 18),
    (0x09, 33),
    (0x0A, 34),
    (0x0B, 35),
    (0x0C, 23),
    (0x0D, 36),
    (0x0E, 37),
    (0x0F, 38),
    (0x10, 50),
    (0x11, 49),
    (0x12, 24),
    (0x13, 25),
    (0x14, 16),
    (0x15, 19),
    (0x16, 31),
    (0x17, 20),
    (0x18, 22),
    (0x19, 47),
    (0x1A, 17),
    (0x1B, 45),
    (0x1C, 21),
    (0x1D, 44),
    (0x1E, 2),
    (0x1F, 3),
    (0x20, 4),
    (0x21, 5),
    (0x22, 6),
    (0x23, 7),
    (0x24, 8),
    (0x25, 9),
    (0x26, 10),
    (0x27, 11),
    (0x28, 28),
    (0x29, 1),
    (0x2A, 14),
    (0x2B, 15),
    (0x2C, 57),
    (0x2D, 12),
    (0x2E, 13),
    (0x2F, 26),
    (0x30, 27),
    (0x31, 43),
    (0x32, 43),
    (0x33, 39),
    (0x34, 40),
    (0x35, 41),
    (0x36, 51),
    (0x37, 52),
    (0x38, 53),
    (0x39, 58),
    (0x3A, 59),
    (0x3B, 60),
    (0x3C, 61),
    (0x3D, 62),
    (0x3E, 63),
    (0x3F, 64),
    (0x40, 65),
    (0x41, 66),
    (0x42, 67),
    (0x43, 68),
    (0x44, 87),
    (0x45, 88),
    (0x46, 99),
    (0x47, 70),
    (0x48, 119),
    (0x49, 110),
    (0x4A, 102),
    (0x4B, 104),
    (0x4C, 111),
    (0x4D, 107),
    (0x4E, 109),
    (0x4F, 106),
    (0x50, 105),
    (0x51, 108),
    (0x52, 103),
    (0x53, 69),
    (0x54, 98),
    (0x55, 55),
    (0x56, 74),
    (0x57, 78),
    (0x58, 96),
    (0x59, 79),
    (0x5A, 80),
    (0x5B, 81),
    (0x5C, 75),
    (0x5D, 76),
    (0x5E, 77),
    (0x5F, 71),
    (0x60, 72),
    (0x61, 73),
    (0x62, 82),
    (0x63, 83),
    (0x64, 86),
    (0x65, 127),
    (0x66, 116),
    (0x67, 117),
    (0x68, 183),
    (0x69, 184),
    (0x6A, 185),
    (0x6B, 186),
    (0x6C, 187),
    (0x6D, 188),
    (0x6E, 189),
    (0x6F, 190),
    (0x70, 191),
    (0x71, 192),
    (0x72, 193),
    (0x73, 194),
    (0x75, 138),
    (0x7F, 113),
    (0x80, 115),
    (0x81, 114),
    (0x85, 121),
    (0x87, 89),
    (0x88, 93),
    (0x89, 124),
    (0x8A, 92),
    (0x8B, 94),
    (0x90, 122),
    (0x91, 123),
    (0xE0, 29),
    (0xE1, 42),
    (0xE2, 56),
    (0xE3, 125),
    (0xE4, 97),
    (0xE5, 54),
    (0xE6, 100),
    (0xE7, 126),
];

/// Linux evdev key code (`KEY_*`) of a keyboard-page HID usage.
pub fn linux_key(usage: u16) -> Option<u16> {
    lookup(LINUX, usage)
}

/// `(HID usage, macOS virtual key code)` — `kVK_*` constants of Apple's
/// public `HIToolbox/Events.h`.
const MACOS: &[(u16, u16)] = &[
    (0x04, 0x00),
    (0x05, 0x0B),
    (0x06, 0x08),
    (0x07, 0x02),
    (0x08, 0x0E),
    (0x09, 0x03),
    (0x0A, 0x05),
    (0x0B, 0x04),
    (0x0C, 0x22),
    (0x0D, 0x26),
    (0x0E, 0x28),
    (0x0F, 0x25),
    (0x10, 0x2E),
    (0x11, 0x2D),
    (0x12, 0x1F),
    (0x13, 0x23),
    (0x14, 0x0C),
    (0x15, 0x0F),
    (0x16, 0x01),
    (0x17, 0x11),
    (0x18, 0x20),
    (0x19, 0x09),
    (0x1A, 0x0D),
    (0x1B, 0x07),
    (0x1C, 0x10),
    (0x1D, 0x06),
    (0x1E, 0x12),
    (0x1F, 0x13),
    (0x20, 0x14),
    (0x21, 0x15),
    (0x22, 0x17),
    (0x23, 0x16),
    (0x24, 0x1A),
    (0x25, 0x1C),
    (0x26, 0x19),
    (0x27, 0x1D),
    (0x28, 0x24),
    (0x29, 0x35),
    (0x2A, 0x33),
    (0x2B, 0x30),
    (0x2C, 0x31),
    (0x2D, 0x1B),
    (0x2E, 0x18),
    (0x2F, 0x21),
    (0x30, 0x1E),
    (0x31, 0x2A),
    (0x32, 0x2A),
    (0x33, 0x29),
    (0x34, 0x27),
    (0x35, 0x32),
    (0x36, 0x2B),
    (0x37, 0x2F),
    (0x38, 0x2C),
    (0x39, 0x39),
    (0x3A, 0x7A),
    (0x3B, 0x78),
    (0x3C, 0x63),
    (0x3D, 0x76),
    (0x3E, 0x60),
    (0x3F, 0x61),
    (0x40, 0x62),
    (0x41, 0x64),
    (0x42, 0x65),
    (0x43, 0x6D),
    (0x44, 0x67),
    (0x45, 0x6F),
    (0x49, 0x72),
    (0x4A, 0x73),
    (0x4B, 0x74),
    (0x4C, 0x75),
    (0x4D, 0x77),
    (0x4E, 0x79),
    (0x4F, 0x7C),
    (0x50, 0x7B),
    (0x51, 0x7D),
    (0x52, 0x7E),
    (0x53, 0x47),
    (0x54, 0x4B),
    (0x55, 0x43),
    (0x56, 0x4E),
    (0x57, 0x45),
    (0x58, 0x4C),
    (0x59, 0x53),
    (0x5A, 0x54),
    (0x5B, 0x55),
    (0x5C, 0x56),
    (0x5D, 0x57),
    (0x5E, 0x58),
    (0x5F, 0x59),
    (0x60, 0x5B),
    (0x61, 0x5C),
    (0x62, 0x52),
    (0x63, 0x41),
    (0x64, 0x0A),
    (0x65, 0x6E),
    (0x67, 0x51),
    (0x68, 0x69),
    (0x69, 0x6B),
    (0x6A, 0x71),
    (0x6B, 0x6A),
    (0x6C, 0x40),
    (0x6D, 0x4F),
    (0x6E, 0x50),
    (0x6F, 0x5A),
    (0x75, 0x72),
    (0x7F, 0x4A),
    (0x80, 0x48),
    (0x81, 0x49),
    (0x85, 0x5F),
    (0x87, 0x5E),
    (0x89, 0x5D),
    (0x90, 0x68),
    (0x91, 0x66),
    (0xE0, 0x3B),
    (0xE1, 0x38),
    (0xE2, 0x3A),
    (0xE3, 0x37),
    (0xE4, 0x3E),
    (0xE5, 0x3C),
    (0xE6, 0x3D),
    (0xE7, 0x36),
];

/// macOS virtual key code (`kVK_*`) of a keyboard-page HID usage.
pub fn macos_key(usage: u16) -> Option<u16> {
    lookup(MACOS, usage)
}

fn lookup(table: &[(u16, u16)], usage: u16) -> Option<u16> {
    table
        .binary_search_by_key(&usage, |&(u, _)| u)
        .ok()
        .and_then(|i| table.get(i))
        .map(|&(_, k)| k)
}

/// Media / consumer-control keys used by `MEDIA` macros.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConsumerKey {
    /// Play / pause.
    PlayPause,
    /// Stop.
    Stop,
    /// Next track.
    NextTrack,
    /// Previous track.
    PreviousTrack,
    /// Volume up.
    VolumeUp,
    /// Volume down.
    VolumeDown,
    /// Mute.
    Mute,
}

impl ConsumerKey {
    /// Every key.
    pub const ALL: [ConsumerKey; 7] = [
        ConsumerKey::PlayPause,
        ConsumerKey::Stop,
        ConsumerKey::NextTrack,
        ConsumerKey::PreviousTrack,
        ConsumerKey::VolumeUp,
        ConsumerKey::VolumeDown,
        ConsumerKey::Mute,
    ];

    /// Parses the `media.usage` string of a `MEDIA` macro (as observed:
    /// `PLAY_PAUSE`, `STOP`, `NEXT_TRACK`, `PREVIOUS_TRACK`, `VOLUME_UP`,
    /// `VOLUME_DOWN`, `MUTE`).
    pub fn from_media_usage(s: &str) -> Option<Self> {
        Some(match s {
            "PLAY_PAUSE" => Self::PlayPause,
            "STOP" => Self::Stop,
            "NEXT_TRACK" => Self::NextTrack,
            "PREVIOUS_TRACK" => Self::PreviousTrack,
            "VOLUME_UP" => Self::VolumeUp,
            "VOLUME_DOWN" => Self::VolumeDown,
            "MUTE" => Self::Mute,
            _ => return None,
        })
    }

    /// Usage on the consumer page (0x0C).
    pub fn hid_usage(self) -> u16 {
        match self {
            Self::PlayPause => 0xCD,
            Self::Stop => 0xB7,
            Self::NextTrack => 0xB5,
            Self::PreviousTrack => 0xB6,
            Self::VolumeUp => 0xE9,
            Self::VolumeDown => 0xEA,
            Self::Mute => 0xE2,
        }
    }

    /// Linux evdev key code (`KEY_PLAYPAUSE`…).
    pub fn linux_key(self) -> u16 {
        match self {
            Self::PlayPause => 164,
            Self::Stop => 166,
            Self::NextTrack => 163,
            Self::PreviousTrack => 165,
            Self::VolumeUp => 115,
            Self::VolumeDown => 114,
            Self::Mute => 113,
        }
    }

    /// macOS virtual key code, for the keys that have one (volume keys);
    /// transport keys are system events without a key code.
    pub fn macos_key(self) -> Option<u16> {
        match self {
            Self::VolumeUp => Some(0x48),
            Self::VolumeDown => Some(0x49),
            Self::Mute => Some(0x4A),
            _ => None,
        }
    }

    /// Windows key (`VK_MEDIA_*` / `VK_VOLUME_*`, all `E0`-prefixed).
    pub fn windows_key(self) -> WinKey {
        match self {
            Self::PlayPause => e(0xB3, 0x22),
            Self::Stop => e(0xB2, 0x24),
            Self::NextTrack => e(0xB0, 0x19),
            Self::PreviousTrack => e(0xB1, 0x10),
            Self::VolumeUp => e(0xAF, 0x30),
            Self::VolumeDown => e(0xAE, 0x2E),
            Self::Mute => e(0xAD, 0x20),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_sorted_and_unique() {
        for w in KEYBOARD.windows(2) {
            assert!(w[0].0 < w[1].0, "0x{:02X} before 0x{:02X}", w[0].0, w[1].0);
        }
    }

    #[test]
    fn well_known_keys() {
        assert_eq!(windows_key(0x04), Some(k(0x41, 0x1E))); // A
        assert_eq!(windows_key(0x27), Some(k(0x30, 0x0B))); // 0
        assert_eq!(windows_key(0x43).map(|k| k.vk), Some(0x79)); // F10
        assert_eq!(windows_key(0x3E).map(|k| k.scan), Some(0x3F)); // F5
        assert!(windows_key(0x52).is_some_and(|k| k.extended)); // Up
        assert!(windows_key(0xE0).is_some_and(|k| !k.extended)); // LCtrl
        assert!(windows_key(0xE4).is_some_and(|k| k.extended)); // RCtrl
        assert_eq!(windows_key(0x00), None);
        assert_eq!(windows_key(0x03), None);
        assert_eq!(windows_key(0xFFFF), None);
        assert!(is_modifier(224) && is_modifier(231) && !is_modifier(232));
    }

    #[test]
    fn every_modifier_and_letter_is_mapped() {
        for u in (0x04..=0x45).chain(0xE0..=0xE7) {
            assert!(windows_key(u).is_some(), "usage 0x{u:02X}");
        }
    }

    #[test]
    fn other_platform_tables() {
        for t in [LINUX, MACOS] {
            for w in t.windows(2) {
                assert!(w[0].0 < w[1].0, "0x{:02X}", w[1].0);
            }
        }
        assert_eq!(linux_key(0x04), Some(30)); // KEY_A
        assert_eq!(linux_key(0xE0), Some(29)); // KEY_LEFTCTRL
        assert_eq!(macos_key(0x04), Some(0x00)); // kVK_ANSI_A
        assert_eq!(macos_key(0x28), Some(0x24)); // kVK_Return
        for u in (0x04..=0x45).chain(0xE0..=0xE7) {
            assert!(linux_key(u).is_some(), "linux 0x{u:02X}");
            assert!(macos_key(u).is_some(), "macos 0x{u:02X}");
        }
        assert_eq!(ConsumerKey::PlayPause.linux_key(), 164);
        assert_eq!(ConsumerKey::Stop.macos_key(), None);
    }

    #[test]
    fn consumer_keys() {
        for key in ConsumerKey::ALL {
            assert!(key.windows_key().extended);
            assert!(key.hid_usage() >= 0xB5);
        }
        assert_eq!(
            ConsumerKey::from_media_usage("NEXT_TRACK"),
            Some(ConsumerKey::NextTrack)
        );
        assert_eq!(ConsumerKey::from_media_usage("EJECT"), None);
    }
}
