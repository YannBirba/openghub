//! Converts a draft macro into G HUB's `MACRO_PLAYBACK` card, which the
//! agent stores with `SET /card` and plays when its button is pressed.
//!
//! Mapping (HYPOTHESIS where G HUB's exact rule is not observed):
//! * no repeat → `simpleSequence` from the press lane;
//! * repeat while held → press / held / release lanes, `useRepeatActions`;
//! * toggle → `toggleSequence` from the press lane;
//! * sequence → press / held / release lanes, played once in order.
//!
//! A mouse click is one `MOUSE` component, so a down step is a click and an
//! up step adds nothing. Media, text and launch steps are not sequence
//! components, so they are refused rather than saved wrongly.

use ogh_model::macros::{
    DelayEvent, KeyboardEvent, MacroType, MouseAction, MouseMacro, Sequence, SequenceBlock, SequenceComponent,
};
use ogh_model::{Card, Macro};

use crate::i18n::{t_args};
use crate::macros::{Lane, MacroDef, MediaKey, MouseBtn, RepeatMode, Step};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CardError {
    /// Key name with no HID usage.
    UnknownKey(String),
    /// Step kind a G HUB sequence cannot hold.
    Unsupported(&'static str),
}

/// HID keyboard usage of a key name typed in the macro editor.
pub fn hid_usage(key: &str) -> Option<u32> {
    let k = key.trim().to_ascii_lowercase();
    let mut chars = k.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        match c {
            'a'..='z' => return Some(0x04 + (c as u32 - 'a' as u32)),
            '1'..='9' => return Some(0x1E + (c as u32 - '1' as u32)),
            '0' => return Some(0x27),
            _ => {}
        }
    }
    match k.as_str() {
        "enter" | "return" => Some(0x28),
        "esc" | "escape" => Some(0x29),
        "backspace" => Some(0x2A),
        "tab" => Some(0x2B),
        "space" => Some(0x2C),
        "ctrl" | "control" | "lctrl" => Some(0xE0),
        "shift" | "lshift" => Some(0xE1),
        "alt" | "lalt" => Some(0xE2),
        "win" | "super" | "lwin" => Some(0xE3),
        "rctrl" => Some(0xE4),
        "rshift" => Some(0xE5),
        "ralt" => Some(0xE6),
        f => f
            .strip_prefix('f')
            .and_then(|n| n.parse::<u32>().ok())
            .filter(|n| (1..=12).contains(n))
            .map(|n| 0x3A + n - 1),
    }
}

fn mouse_button(b: MouseBtn) -> u32 {
    match b {
        MouseBtn::Left => 1,
        MouseBtn::Right => 2,
        MouseBtn::Middle => 3,
        MouseBtn::Back => 4,
        MouseBtn::Forward => 5,
    }
}

fn media_usage(m: MediaKey) -> &'static str {
    match m {
        MediaKey::PlayPause => "PLAY_PAUSE",
        MediaKey::Next => "NEXT_TRACK",
        MediaKey::Previous => "PREVIOUS_TRACK",
        MediaKey::Stop => "STOP",
        MediaKey::Mute => "MUTE",
    }
}

fn block(def: &MacroDef, lane: Lane) -> Result<SequenceBlock, CardError> {
    let mut components = Vec::new();
    for (_, step) in def.steps.iter().filter(|(l, _)| *l == lane) {
        match step {
            Step::KeyDown(k) | Step::KeyUp(k) => {
                let code = hid_usage(k).ok_or_else(|| CardError::UnknownKey(k.clone()))?;
                components.push(SequenceComponent {
                    keyboard: Some(KeyboardEvent {
                        hid_usage: code.to_string(),
                        is_down: matches!(step, Step::KeyDown(_)),
                        display_name: k.clone(),
                    }),
                    component_type: MacroType::Invalid,
                    ..Default::default()
                });
            }
            Step::MouseDown(b) => components.push(SequenceComponent {
                mouse_macro: Some(MouseMacro { action: MouseAction::Button, hid_usage: mouse_button(*b) }),
                component_type: MacroType::Mouse,
                ..Default::default()
            }),
            Step::MouseUp(_) => {}
            Step::Delay(ms) => components.push(SequenceComponent {
                delay: Some(DelayEvent { duration_ms: *ms }),
                ..Default::default()
            }),
            Step::Media(_) => return Err(CardError::Unsupported("media")),
            Step::Text(_) => return Err(CardError::Unsupported("text")),
            Step::Launch(_) => return Err(CardError::Unsupported("launch")),
        }
    }
    Ok(SequenceBlock { components, interruptible: false })
}

/// The `MACRO_PLAYBACK` card for `def`. The card id is the macro id.
pub fn card(def: &MacroDef) -> Result<Card, CardError> {
    let mut seq = Sequence {
        use_default_delay: def.use_default_delay,
        default_delay: def.default_delay,
        ..Default::default()
    };
    match def.mode {
        RepeatMode::NoRepeat => {
            seq.simple_sequence = block(def, Lane::Press)?;
            seq.use_simple_actions = true;
        }
        RepeatMode::RepeatWhileHolding => {
            seq.press_sequence = block(def, Lane::Press)?;
            seq.held_sequence = block(def, Lane::Hold)?;
            seq.release_sequence = block(def, Lane::Release)?;
            seq.use_repeat_actions = true;
        }
        RepeatMode::Toggle => {
            seq.toggle_sequence = block(def, Lane::Press)?;
            seq.use_toggle_actions = true;
        }
        RepeatMode::Sequence => {
            seq.press_sequence = block(def, Lane::Press)?;
            seq.held_sequence = block(def, Lane::Hold)?;
            seq.release_sequence = block(def, Lane::Release)?;
        }
    }
    let name = def.name.trim().to_string();
    let m = Macro {
        macro_type: MacroType::Sequence,
        id: def.id.clone(),
        name: name.clone(),
        action_name: name.clone(),
        onboardable: true,
        sequence: Some(seq),
        ..Default::default()
    };
    Ok(Card::new_macro(def.id.clone(), name, m))
}

/// The user-facing message for a refused macro.
pub fn message(err: &CardError) -> String {
    match err {
        CardError::UnknownKey(k) => t_args("OGH_MACRO_UNKNOWN_KEY", &[("KEY", k.as_str())]).to_string(),
        CardError::Unsupported(step) => t_args("OGH_MACRO_UNSUPPORTED_STEP", &[("STEP", *step)]).to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn def(mode: RepeatMode, steps: Vec<(Lane, Step)>) -> MacroDef {
        let mut m = MacroDef::new("mac-1".into(), "app".into());
        m.name = "Copier".into();
        m.mode = mode;
        m.steps = steps;
        m
    }

    #[test]
    fn key_names_map_to_hid_usages() {
        assert_eq!(hid_usage("a"), Some(0x04));
        assert_eq!(hid_usage("Z"), Some(0x1D));
        assert_eq!(hid_usage("1"), Some(0x1E));
        assert_eq!(hid_usage("0"), Some(0x27));
        assert_eq!(hid_usage("Ctrl"), Some(0xE0));
        assert_eq!(hid_usage("F5"), Some(0x3E));
        assert_eq!(hid_usage("f12"), Some(0x45));
        assert_eq!(hid_usage("F13"), None);
        assert_eq!(hid_usage("hyperkey"), None);
    }

    #[test]
    fn no_repeat_uses_the_simple_sequence() {
        let d = def(
            RepeatMode::NoRepeat,
            vec![
                (Lane::Press, Step::KeyDown("Ctrl".into())),
                (Lane::Press, Step::KeyDown("c".into())),
                (Lane::Press, Step::Delay(80)),
                (Lane::Press, Step::KeyUp("c".into())),
                (Lane::Press, Step::KeyUp("Ctrl".into())),
            ],
        );
        let c = card(&d).unwrap();
        let m = c.macro_.unwrap();
        let s = m.sequence.unwrap();
        assert!(s.use_simple_actions && !s.use_repeat_actions);
        let comps = &s.simple_sequence.components;
        assert_eq!(comps.len(), 5);
        let k = comps[1].keyboard.as_ref().unwrap();
        assert_eq!((k.hid_usage.as_str(), k.is_down), ("6", true));
        assert_eq!(comps[2].delay.as_ref().unwrap().duration_ms, 80);
        assert!(!comps[3].keyboard.as_ref().unwrap().is_down);
    }

    #[test]
    fn repeat_while_held_fills_three_lanes() {
        let d = def(
            RepeatMode::RepeatWhileHolding,
            vec![
                (Lane::Press, Step::MouseDown(MouseBtn::Left)),
                (Lane::Hold, Step::KeyDown("a".into())),
                (Lane::Release, Step::MouseUp(MouseBtn::Left)),
            ],
        );
        let s = card(&d).unwrap().macro_.unwrap().sequence.unwrap();
        assert!(s.use_repeat_actions);
        assert_eq!(s.press_sequence.components.len(), 1);
        let click = s.press_sequence.components[0].mouse_macro.as_ref().unwrap();
        assert_eq!((&click.action, click.hid_usage), (&MouseAction::Button, 1));
        assert_eq!(s.held_sequence.components.len(), 1);
        assert!(s.release_sequence.components.is_empty(), "a mouse up adds no component");
    }

    #[test]
    fn toggle_uses_the_toggle_sequence() {
        let d = def(RepeatMode::Toggle, vec![(Lane::Press, Step::KeyDown("F5".into()))]);
        let s = card(&d).unwrap().macro_.unwrap().sequence.unwrap();
        assert!(s.use_toggle_actions);
        assert_eq!(s.toggle_sequence.components.len(), 1);
    }

    #[test]
    fn unknown_keys_and_media_steps_are_refused() {
        let bad_key = def(RepeatMode::NoRepeat, vec![(Lane::Press, Step::KeyDown("hyperkey".into()))]);
        assert_eq!(card(&bad_key), Err(CardError::UnknownKey("hyperkey".into())));
        let media = def(RepeatMode::NoRepeat, vec![(Lane::Press, Step::Media(MediaKey::Mute))]);
        assert_eq!(card(&media), Err(CardError::Unsupported("media")));
    }

    #[test]
    fn card_serialises_as_macro_playback() {
        let d = def(RepeatMode::Toggle, vec![(Lane::Press, Step::KeyDown("a".into()))]);
        let v = serde_json::to_value(card(&d).unwrap()).unwrap();
        assert_eq!(v["attribute"], "MACRO_PLAYBACK");
        assert_eq!(v["id"], "mac-1");
        assert_eq!(v["macro"]["type"], "SEQUENCE");
    }
}
