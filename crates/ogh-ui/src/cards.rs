//! Built-in assignment cards, generated from the agent's table
//! (`ogh_model::card_id`) so that the UI names exactly what the agent runs.
//! Ids are G HUB's `0f82f693-5b78-4cf5-867e-TTVVMM000000` (category, value,
//! modifier mask for keystrokes).

use ogh_model::card_id::{builtin_actions, BuiltinCardId, BuiltinCategory};
use ogh_model::INVALID_CARD_ID;

use crate::keys;
use crate::mock::{Card, CardCategory};

/// Modifier usages: left Ctrl and Win (GUI).
pub const CTRL: u32 = 0xE0;
pub const WIN: u32 = 0xE3;

/// Id of the keystroke card `usage` + `modifiers`.
pub fn keystroke_id(usage: u32, modifiers: &[u32]) -> Option<String> {
    BuiltinCardId::keystroke(usage, modifiers).map(|id| id.encode())
}

/// Localisation key of a built-in action name (`PRIMARY_CLICK` →
/// `ASSIGNMENT_NAME_PRIMARY_CLICK`, G HUB actions under `…_GHUB_…`).
fn name_key(name: &str) -> String {
    // G HUB's macOS presets call the side buttons "Mouse button 4 / 5".
    let name = match name {
        "BACK" if cfg!(target_os = "macos") => "MOUSE_BUTTON_4",
        "FORWARD" if cfg!(target_os = "macos") => "MOUSE_BUTTON_5",
        n => n,
    };
    [format!("ASSIGNMENT_NAME_{name}"), format!("ASSIGNMENT_NAME_GHUB_{name}"), format!("ASSIGNMENT_NAME_LIGHTING_{name}")]
        .into_iter()
        .find(|k| crate::i18n::has(k))
        .unwrap_or_else(|| name.to_owned())
}

/// Tab of a non-keystroke built-in; `None` for cards not offered (audio and
/// lighting actions of other device kinds, layer placeholders).
fn tab(category: BuiltinCategory, name: &str) -> Option<CardCategory> {
    match category {
        // Layer placeholder, and actions offered another way (Disabled is
        // the INVALID card, Default is "restore default").
        _ if matches!(name, "G_SHIFT_DEFAULT" | "DEFAULT_GHUB_SLOT" | "DISABLE_GHUB_SLOT") => None,
        BuiltinCategory::MouseButton | BuiltinCategory::MouseAction => Some(CardCategory::System),
        BuiltinCategory::Device | BuiltinCategory::Ghub => Some(CardCategory::System),
        BuiltinCategory::Media => Some(CardCategory::Commands),
        // F-ASG-07: system mute and default device cycle of the output /
        // microphone; the other audio actions drive a headset (not handled).
        BuiltinCategory::Audio
            if matches!(name, "MUTE_SPEAKERS" | "MUTE_MICROPHONE" | "AUDIO_OUTPUT_CYCLE" | "AUDIO_INPUT_CYCLE") =>
        {
            Some(CardCategory::Commands)
        }
        // F-ASG-08: brightness cycle (firmware and software do the same here:
        // one card offered; both run when imported from G HUB).
        BuiltinCategory::Lighting if name == "CYCLE_FIRMWARE_BRIGHTNESS" => Some(CardCategory::System),
        _ => None,
    }
}

/// Left Shift (HID usage).
const SHIFT: u32 = 0xE1;

/// Shortcut presets (F-ASG-10): `(name key, key usage, modifiers)`.
pub type Shortcut = (&'static str, u32, &'static [u32]);

/// G HUB's Editing and OS presets for Windows (also used on Linux:
/// Ctrl shortcuts, Super+L locks GNOME and KDE).
const ACTIONS_PC: &[Shortcut] = &[
    ("ASSIGNMENT_NAME_SYSTEM_WINDOWS_COPY", 0x06, &[CTRL]),
    ("ASSIGNMENT_NAME_SYSTEM_WINDOWS_CUT", 0x1B, &[CTRL]),
    ("ASSIGNMENT_NAME_SYSTEM_WINDOWS_PASTE", 0x19, &[CTRL]),
    ("ASSIGNMENT_NAME_SYSTEM_WINDOWS_UNDO", 0x1D, &[CTRL]),
    ("ASSIGNMENT_NAME_SYSTEM_WINDOWS_REDO", 0x1C, &[CTRL]),
    ("ASSIGNMENT_NAME_SYSTEM_LOCK_SCREEN", 0x0F, &[WIN]),
];

/// The same presets for macOS: ⌘ shortcuts, ⇧⌘Z redo, ⌃⌘Q lock.
const ACTIONS_MAC: &[Shortcut] = &[
    ("ASSIGNMENT_NAME_SYSTEM_OSX_COPY", 0x06, &[WIN]),
    ("ASSIGNMENT_NAME_SYSTEM_OSX_CUT", 0x1B, &[WIN]),
    ("ASSIGNMENT_NAME_SYSTEM_OSX_PASTE", 0x19, &[WIN]),
    ("ASSIGNMENT_NAME_SYSTEM_OSX_UNDO", 0x1D, &[WIN]),
    ("ASSIGNMENT_NAME_SYSTEM_OSX_REDO", 0x1D, &[SHIFT, WIN]),
    ("ASSIGNMENT_NAME_SYSTEM_LOCK_SCREEN", 0x14, &[CTRL, WIN]),
];

/// Presets of the platform the UI runs on.
fn actions(mac: bool) -> &'static [Shortcut] {
    if mac { ACTIONS_MAC } else { ACTIONS_PC }
}

/// Editing and OS shortcuts of this platform (macro system steps).
pub fn system_shortcuts() -> &'static [Shortcut] {
    actions(cfg!(target_os = "macos"))
}

/// Every card offered in the assignment panel.
pub fn builtin_cards() -> Vec<Card> {
    let mut out: Vec<Card> = builtin_actions()
        .iter()
        .filter_map(|&(tt, vv, name, _)| {
            let category = BuiltinCategory::from_code(tt);
            Some(Card {
                id: BuiltinCardId::new(category, vv).encode(),
                name: name_key(name),
                category: tab(category, name)?,
                color: None,
                group: String::new(),
                key: None,
            })
        })
        .collect();
    out.push(disabled_card());
    out.extend(actions(cfg!(target_os = "macos")).iter().filter_map(|&(name, usage, mods)| {
        Some(Card {
            id: keystroke_id(usage, mods)?,
            name: name.to_owned(),
            category: CardCategory::Actions,
            color: None,
            group: String::new(),
            key: None,
        })
    }));
    out.extend(keys::KEYS.iter().filter_map(|k| {
        Some(Card {
            id: keystroke_id(k.usage, &[])?,
            name: keys::label(k),
            category: CardCategory::Keys,
            color: None,
            group: String::new(),
            key: None,
        })
    }));
    out
}

/// The card of any built-in id, keystrokes with modifiers included
/// (`Ctrl + F5`), e.g. for an assignment imported from G HUB. G HUB's
/// `INVALID` card is how it stores a disabled button.
pub fn card_for_id(id: &str) -> Option<Card> {
    if id.eq_ignore_ascii_case(INVALID_CARD_ID) {
        return Some(disabled_card());
    }
    let b = BuiltinCardId::decode(id)?;
    if b.category == BuiltinCategory::Keystroke {
        return Some(Card {
            id: b.encode(),
            name: keys::combo_label(u32::from(b.value), &b.modifier_usages()),
            category: CardCategory::Keys,
            color: None,
            group: String::new(),
            key: None,
        });
    }
    let &(_, _, name, _) = builtin_actions()
        .iter()
        .find(|&&(tt, vv, _, _)| tt == b.category.code() && vv == b.value)?;
    Some(Card {
        id: b.encode(),
        name: name_key(name),
        category: tab(b.category, name).unwrap_or(CardCategory::System),
        color: None,
        group: String::new(),
        key: None,
    })
}

/// `category` of G HUB's audio sample cards (F-ASG-25): its panel lists
/// them only under the sampler of a headset or microphone.
pub const SAMPLE_CATEGORY: &str = "Sample";

/// F-ASG-25: whether a card of `category` is listed in the assignment
/// panel (sample cards are not: no sampler device is handled).
pub fn listed(category: &str) -> bool {
    category != SAMPLE_CATEGORY
}

/// F-ASG-09: whether built-in card `id` is offered for a device with
/// `caps`, G HUB's rule for its Device cards (renderer, `case DEVICE`):
/// "Battery Level" needs a battery status, "Onboard Profile Cycle" on-board
/// profiles, and G-Shift is left out of devices marked `excludeGShift`.
/// Every other card is offered.
pub fn offered_on(id: &str, caps: &crate::mock::Capabilities) -> bool {
    let Some(b) = BuiltinCardId::decode(id).filter(|b| b.category == BuiltinCategory::Device) else {
        return true;
    };
    let name = builtin_actions()
        .iter()
        .find(|&&(tt, vv, _, _)| tt == b.category.code() && vv == b.value)
        .map_or("", |&(_, _, _, action)| action);
    match name {
        "BATTERY_LIFE" => caps.battery_status,
        "PROFILE_CYCLE" => caps.onboard_profiles.is_some(),
        "G_SHIFT" => !caps.exclude_g_shift,
        _ => true,
    }
}

/// Id of the "Disabled" card: G HUB's `INVALID` card (seen on disabled
/// buttons in G HUB's settings); the agent does nothing for it.
pub fn disabled_id() -> String {
    INVALID_CARD_ID.to_owned()
}

fn disabled_card() -> Card {
    Card {
        id: disabled_id(),
        name: "ASSIGNMENT_NAME_GHUB_DISABLE_GHUB_SLOT".into(),
        category: CardCategory::System,
        color: None,
        group: String::new(),
        key: None,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        BuiltinCardId, BuiltinCategory, CTRL, CardCategory, WIN, builtin_cards, card_for_id, disabled_id, keystroke_id,
        listed, offered_on,
    };

    #[test]
    fn ids_follow_the_agent_table() {
        let cards = builtin_cards();
        let name_of = |tt: u8, vv: u8| {
            let id = BuiltinCardId::new(BuiltinCategory::from_code(tt), vv).encode();
            cards.iter().find(|c| c.id == id).map(|c| c.name.clone())
        };
        // G HUB's own ids (seen in a G HUB settings.db): 0403 is DPI shift.
        assert_eq!(name_of(0x04, 0x03).as_deref(), Some("ASSIGNMENT_NAME_DPI_SHIFT"));
        assert_eq!(name_of(0x04, 0x04).as_deref(), Some("ASSIGNMENT_NAME_DPI_CYCLE"));
        assert_eq!(name_of(0x02, 0x01).as_deref(), Some("ASSIGNMENT_NAME_PRIMARY_CLICK"));
        assert!(cards.iter().any(|c| c.id == disabled_id()));
        // Every key is offered, the ISO `<>` key included.
        assert!(cards.iter().any(|c| c.id == keystroke_id(0x64, &[]).unwrap()));
    }

    #[test]
    fn combos_are_named_from_their_id() {
        let id = keystroke_id(0x3E, &[CTRL]).unwrap();
        assert_eq!(id, "0f82f693-5b78-4cf5-867e-013e01000000");
        assert_eq!(card_for_id(&id).unwrap().name, "Ctrl + F5");
        assert_eq!(card_for_id(&disabled_id()).unwrap().name, "ASSIGNMENT_NAME_GHUB_DISABLE_GHUB_SLOT");
        assert!(card_for_id("not-builtin").is_none());
    }

    /// F-PRO-15: both profile cycle cards are offered under System.
    #[test]
    fn profile_cycle_cards_are_offered() {
        let cards = builtin_cards();
        for name in ["ASSIGNMENT_NAME_GHUB_CYCLE_GHUB_PROFILE", "ASSIGNMENT_NAME_PROFILE_CYCLE"] {
            let c = cards.iter().find(|c| c.name == name).unwrap_or_else(|| panic!("{name}"));
            assert_eq!(c.category, CardCategory::System);
            assert!(crate::i18n::has(name));
        }
    }


    /// F-ASG-09: the Device cards follow the device (G HUB's filter).
    #[test]
    fn device_cards_follow_the_device() {
        use crate::mock::Capabilities;
        let id = |vv: u8| BuiltinCardId::new(BuiltinCategory::Device, vv).encode();
        let (cycle, gshift, battery) = (id(0x01), id(0x05), id(0x06));
        let wired = Capabilities { onboard_profiles: Some(5), ..Capabilities::default() };
        assert!(offered_on(&gshift, &wired));
        assert!(offered_on(&cycle, &wired));
        assert!(!offered_on(&battery, &wired), "no battery");
        let wireless = Capabilities { battery_status: true, exclude_g_shift: true, ..Capabilities::default() };
        assert!(offered_on(&battery, &wireless));
        assert!(!offered_on(&cycle, &wireless), "no on-board profiles");
        assert!(!offered_on(&gshift, &wireless), "excludeGShift");
        // Other cards are not filtered here.
        assert!(offered_on(&BuiltinCardId::new(BuiltinCategory::MouseAction, 0x04).encode(), &wireless));
        assert!(offered_on("custom-macro", &wireless));
        // F-ASG-25: sample cards are never listed.
        assert!(!listed(super::SAMPLE_CATEGORY));
        assert!(listed("Controls") && listed(""));
        // The three are offered under System with G HUB's names.
        let cards = builtin_cards();
        for name in ["ASSIGNMENT_NAME_G_SHIFT", "ASSIGNMENT_NAME_BATTERY_LIFE", "ASSIGNMENT_NAME_PROFILE_CYCLE"] {
            let c = cards.iter().find(|c| c.name == name).unwrap_or_else(|| panic!("{name}"));
            assert_eq!(c.category, CardCategory::System);
        }
    }

    /// F-ASG-07: the two mute and two device cycle cards are offered under
    /// Commands, the headset actions are not.
    #[test]
    fn audio_mute_cards_are_offered() {
        let cards = builtin_cards();
        for name in [
            "ASSIGNMENT_NAME_MUTE_SPEAKERS",
            "ASSIGNMENT_NAME_MUTE_MICROPHONE",
            "ASSIGNMENT_NAME_AUDIO_OUTPUT_CYCLE",
            "ASSIGNMENT_NAME_AUDIO_INPUT_CYCLE",
        ] {
            let c = cards.iter().find(|c| c.name == name).unwrap_or_else(|| panic!("{name}"));
            assert_eq!(c.category, CardCategory::Commands);
            assert!(crate::i18n::has(name), "{name}");
        }
        assert!(!cards.iter().any(|c| c.name.contains("BASS_INCREASE")));
        assert!(!cards.iter().any(|c| c.name.contains("MAKE_DEFAULT_AUDIO_DEVICE")));
    }


    /// F-ASG-08: one brightness card under System.
    #[test]
    fn brightness_card_is_offered_once() {
        let cards = builtin_cards();
        let n = cards.iter().filter(|c| c.name == "ASSIGNMENT_NAME_LIGHTING_CYCLE_FIRMWARE_BRIGHTNESS").count();
        assert_eq!(n, 1);
        assert!(!cards.iter().any(|c| c.name == "ASSIGNMENT_NAME_LIGHTING_CYCLE_SOFTWARE_BRIGHTNESS"));
    }


    /// F-ASG-10: G HUB's Editing (5 per platform) and OS (lock) presets,
    /// Ctrl on Windows / Linux, ⌘ on macOS, all named and encodable.
    #[test]
    fn platform_shortcut_presets() {
        for mac in [false, true] {
            let set = super::actions(mac);
            assert_eq!(set.len(), 6);
            for &(name, usage, mods) in set {
                assert!(crate::i18n::has(name), "{name}");
                assert!(keystroke_id(usage, mods).is_some(), "{name}");
            }
        }
        let pc = super::actions(false);
        assert_eq!(pc[0], ("ASSIGNMENT_NAME_SYSTEM_WINDOWS_COPY", 0x06, &[CTRL][..]));
        let mac = super::actions(true);
        assert_eq!(mac[0], ("ASSIGNMENT_NAME_SYSTEM_OSX_COPY", 0x06, &[WIN][..]));
        assert_eq!(mac[4].2, &[super::SHIFT, WIN][..], "⇧⌘Z redo");
        // The platform's set is what the Actions tab offers.
        let offered: Vec<_> = builtin_cards().into_iter().filter(|c| c.category == CardCategory::Actions).collect();
        assert_eq!(offered.len(), 6);
    }


    /// F-ASG-16: every preset of G HUB's `card_presets.json` (60, eight
    /// categories) is offered on this platform, or left out on purpose.
    #[test]
    fn ghub_assignment_presets() {
        let pc = !cfg!(target_os = "macos");
        // (preset name, platform: "ANY" / "WIN" / "OSX")
        const PRESETS: &[(&str, &str)] = &[
            ("PRIMARY_CLICK", "ANY"), ("SECONDARY_CLICK", "ANY"), ("MIDDLE_CLICK", "ANY"),
            ("BACK", "WIN"), ("MOUSE_BUTTON_4", "OSX"), ("FORWARD", "WIN"), ("MOUSE_BUTTON_5", "OSX"),
            ("BUTTON_DOUBLE_CLICK", "ANY"), ("WHEEL_UP", "ANY"), ("WHEEL_DOWN", "ANY"), ("WHEEL_LEFT", "ANY"),
            ("WHEEL_RIGHT", "ANY"), ("DPI_UP", "ANY"), ("DPI_DOWN", "ANY"), ("DPI_SHIFT", "ANY"),
            ("DPI_GO_TO_SHIFT", "ANY"), ("DPI_DEFAULT", "ANY"), ("DPI_CYCLE", "ANY"),
            ("G_SHIFT", "ANY"), ("G_SHIFT_DEFAULT", "ANY"), ("PROFILE_CYCLE", "ANY"), ("BATTERY_LIFE", "ANY"),
            ("MEDIA_PLAY_PAUSE", "ANY"), ("MEDIA_STOP", "ANY"), ("PREVIOUS_TRACK", "ANY"), ("NEXT_TRACK", "ANY"),
            ("VOLUME_UP", "ANY"), ("VOLUME_DOWN", "ANY"), ("VOLUME_MUTE", "ANY"),
            ("MUTE_SPEAKERS", "ANY"), ("MUTE_MICROPHONE", "ANY"), ("MICROPHONE_GAIN_INCREASE", "ANY"),
            ("MICROPHONE_GAIN_DECREASE", "ANY"), ("SIDETONE_INCREASE", "ANY"), ("SIDETONE_DECREASE", "ANY"),
            ("BASS_INCREASE", "ANY"), ("BASS_DECREASE", "ANY"), ("TREBLE_INCREASE", "ANY"), ("TREBLE_DECREASE", "ANY"),
            ("ADVANCED_EQUALIZER_TOGGLE", "WIN"), ("SURROUND_TOGGLE", "WIN"), ("EQUALIZER_CYCLE", "WIN"),
            ("AUDIO_OUTPUT_CYCLE", "ANY"), ("AUDIO_INPUT_CYCLE", "ANY"), ("MAKE_DEFAULT_AUDIO_DEVICE", "ANY"),
            ("SYSTEM_OSX_COPY", "OSX"), ("SYSTEM_WINDOWS_COPY", "WIN"), ("SYSTEM_OSX_CUT", "OSX"),
            ("SYSTEM_WINDOWS_CUT", "WIN"), ("SYSTEM_OSX_PASTE", "OSX"), ("SYSTEM_WINDOWS_PASTE", "WIN"),
            ("SYSTEM_OSX_UNDO", "OSX"), ("SYSTEM_WINDOWS_UNDO", "WIN"), ("SYSTEM_OSX_REDO", "OSX"),
            ("SYSTEM_WINDOWS_REDO", "WIN"),
            ("CYCLE_FIRMWARE_BRIGHTNESS", "ANY"), ("CYCLE_SOFTWARE_BRIGHTNESS", "ANY"),
            ("LOCK_SCREEN_OSX", "OSX"), ("LOCK_SCREEN_WIN", "WIN"),
            ("CYCLE_GHUB_PROFILE", "ANY"),
        ];
        // Left out on purpose, with why.
        let hidden = |name: &str| -> Option<&'static str> {
            Some(match name {
                "G_SHIFT_DEFAULT" => "layer placeholder, not an action",
                "CYCLE_SOFTWARE_BRIGHTNESS" => "same effect as the firmware card here",
                "MICROPHONE_GAIN_INCREASE" | "MICROPHONE_GAIN_DECREASE" | "SIDETONE_INCREASE" | "SIDETONE_DECREASE"
                | "BASS_INCREASE" | "BASS_DECREASE" | "TREBLE_INCREASE" | "TREBLE_DECREASE"
                | "ADVANCED_EQUALIZER_TOGGLE" | "SURROUND_TOGGLE" | "EQUALIZER_CYCLE"
                | "MAKE_DEFAULT_AUDIO_DEVICE" => "drives a Logitech headset",
                _ => return None,
            })
        };
        assert_eq!(PRESETS.len(), 60);
        // Preset names → the name keys the panel shows.
        let key_of = |name: &str| -> String {
            match name {
                "MEDIA_PLAY_PAUSE" | "MEDIA_STOP" | "VOLUME_MUTE" | "PREVIOUS_TRACK" | "NEXT_TRACK" | "VOLUME_UP"
                | "VOLUME_DOWN" => format!("ASSIGNMENT_NAME_{}", name.trim_start_matches("MEDIA_")),
                "LOCK_SCREEN_OSX" | "LOCK_SCREEN_WIN" => "ASSIGNMENT_NAME_SYSTEM_LOCK_SCREEN".into(),
                n => format!("ASSIGNMENT_NAME_{n}"),
            }
        };
        let names: Vec<String> = builtin_cards().into_iter().map(|c| c.name).collect();
        for &(name, platform) in PRESETS {
            let here = platform == "ANY" || (platform == "WIN") == pc;
            if !here || hidden(name).is_some() {
                continue;
            }
            let key = key_of(name);
            let found = names.iter().any(|n| *n == key || n.ends_with(&format!("_{name}")));
            assert!(found, "preset {name} ({key}) not offered");
        }
    }

}
