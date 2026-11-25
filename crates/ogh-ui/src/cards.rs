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
        // F-ASG-07: system mute of the output / microphone; the other audio
        // actions drive a headset (not handled).
        BuiltinCategory::Audio if matches!(name, "MUTE_SPEAKERS" | "MUTE_MICROPHONE") => Some(CardCategory::Commands),
        // F-ASG-08: brightness cycle (firmware and software do the same here:
        // one card offered; both run when imported from G HUB).
        BuiltinCategory::Lighting if name == "CYCLE_FIRMWARE_BRIGHTNESS" => Some(CardCategory::System),
        _ => None,
    }
}

/// Left Shift (HID usage).
const SHIFT: u32 = 0xE1;

/// Shortcut presets (F-ASG-10): `(name key, key usage, modifiers)`.
type Shortcut = (&'static str, u32, &'static [u32]);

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
            })
        })
        .collect();
    out.push(disabled_card());
    out.extend(actions(cfg!(target_os = "macos")).iter().filter_map(|&(name, usage, mods)| {
        Some(Card {
            id: keystroke_id(usage, mods)?,
            name: name.to_owned(),
            category: CardCategory::Actions,
        })
    }));
    out.extend(keys::KEYS.iter().filter_map(|k| {
        Some(Card {
            id: keystroke_id(k.usage, &[])?,
            name: keys::label(k),
            category: CardCategory::Keys,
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
        });
    }
    let &(_, _, name, _) = builtin_actions()
        .iter()
        .find(|&&(tt, vv, _, _)| tt == b.category.code() && vv == b.value)?;
    Some(Card {
        id: b.encode(),
        name: name_key(name),
        category: tab(b.category, name).unwrap_or(CardCategory::System),
    })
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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


    /// F-ASG-07: the two mute cards are offered under Commands, the headset
    /// actions are not.
    #[test]
    fn audio_mute_cards_are_offered() {
        let cards = builtin_cards();
        for name in ["ASSIGNMENT_NAME_MUTE_SPEAKERS", "ASSIGNMENT_NAME_MUTE_MICROPHONE"] {
            let c = cards.iter().find(|c| c.name == name).unwrap_or_else(|| panic!("{name}"));
            assert_eq!(c.category, CardCategory::Commands);
        }
        assert!(!cards.iter().any(|c| c.name.contains("BASS_INCREASE")));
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

}
