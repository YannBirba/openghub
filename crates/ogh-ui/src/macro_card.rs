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
//! up step adds nothing. Text, media and launch steps take G HUB's forms
//! (renderer: `textBlock: {text}`, the preset macro `{type: MEDIA, name,
//! media}`, `{name, app}`). A lighting-effect step is Open G HUB's own
//! `{type: LIGHTING, name, lighting: {action: APPLY_SAVED_EFFECT, effectId}}`
//! (F-MAC-09). Macros with G HUB's action / preset / effect / sample steps
//! stay read-only, so those steps are never altered.

use ogh_model::macros::{
    AppLaunch, Keystroke, MouseEvent, WheelEvent, DelayEvent, KeyboardEvent, MediaMacro, TextBlock, MacroType, MouseAction, MouseMacro, Sequence, SequenceBlock, SequenceComponent,
};
use ogh_model::{Card, Macro, MacroColor};

use crate::i18n::{t_args};
use crate::macros::{Lane, MacroDef, MediaKey, MouseBtn, RepeatMode, Step, WheelDir};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CardError {
    /// Key name with no HID usage.
    UnknownKey(String),
}

/// HID keyboard usage of a key name of the macro editor
/// (see [`crate::keys`]).
pub fn hid_usage(key: &str) -> Option<u32> {
    crate::keys::usage(key)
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

/// Name of a launch step: the program's file name.
fn launch_name(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_owned()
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
            Step::Media(m) => {
                let (name, usage) = m.preset();
                components.push(SequenceComponent {
                    media: Some(MediaMacro { usage: usage.to_owned() }),
                    component_type: MacroType::Media,
                    name: name.to_owned(),
                    ..Default::default()
                });
            }
            Step::Shortcut(key) => {
                let &(name, code, mods) = crate::cards::system_shortcuts()
                    .iter()
                    .find(|s| s.0 == *key)
                    .ok_or_else(|| CardError::UnknownKey((*key).to_owned()))?;
                components.push(SequenceComponent {
                    keystroke: Some(Keystroke { code, modifiers: mods.to_vec(), ..Default::default() }),
                    component_type: MacroType::Keystroke,
                    name: name.trim_start_matches("ASSIGNMENT_NAME_").to_owned(),
                    ..Default::default()
                });
            }
            Step::Wheel(dir, ticks) => {
                // G HUB's editor writes one `mouse.wheel` component per notch.
                let (is_positive, hid_usage) = dir.wheel();
                let notch = SequenceComponent {
                    mouse: Some(MouseEvent { wheel: Some(WheelEvent { is_positive, hid_usage }), button: None }),
                    ..Default::default()
                };
                components.extend(std::iter::repeat_n(notch, usize::from(*ticks)));
            }
            Step::Text(text) => components.push(SequenceComponent {
                text_block: Some(TextBlock { text: text.clone() }),
                ..Default::default()
            }),
            Step::Effect { id, name } => components.push(SequenceComponent::lighting_effect(id.clone(), name.clone())),
            Step::Launch(path) => components.push(SequenceComponent {
                app: Some(AppLaunch { executable_path: path.clone(), argument_list: Vec::new() }),
                component_type: MacroType::LaunchApplication,
                name: launch_name(path),
                ..Default::default()
            }),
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
    let onboardable = seq.onboardable();
    let m = Macro {
        macro_type: MacroType::Sequence,
        id: def.id.clone(),
        name: name.clone(),
        action_name: name.clone(),
        onboardable,
        sequence: Some(seq),
        color: def.color.map(MacroColor::from_rgb8),
        ..Default::default()
    };
    Ok(Card::new_macro(def.id.clone(), name, m))
}

fn mouse_btn(usage: u32) -> Option<MouseBtn> {
    Some(match usage {
        1 => MouseBtn::Left,
        2 => MouseBtn::Right,
        3 => MouseBtn::Middle,
        4 => MouseBtn::Back,
        5 => MouseBtn::Forward,
        _ => return None,
    })
}

fn steps_of(block: &SequenceBlock, lane: Lane, out: &mut Vec<(Lane, Step)>) -> Option<()> {
    for c in &block.components {
        if let Some(k) = &c.keyboard {
            let name = k
                .hid_usage
                .parse::<u32>()
                .ok()
                .and_then(crate::keys::by_usage)
                .map(|key| key.name.to_string())
                .or_else(|| (!k.display_name.is_empty()).then(|| k.display_name.clone()))?;
            out.push((lane, if k.is_down { Step::KeyDown(name) } else { Step::KeyUp(name) }));
        } else if let Some(m) = &c.mouse_macro {
            // One click component = down + up in the editor.
            if m.action != MouseAction::Button {
                return None;
            }
            let b = mouse_btn(m.hid_usage)?;
            out.push((lane, Step::MouseDown(b)));
            out.push((lane, Step::MouseUp(b)));
        } else if let Some(d) = &c.delay {
            out.push((lane, Step::Delay(d.duration_ms)));
        } else if let Some(k) = &c.keystroke {
            // A shortcut of this platform's list (matched by keys: G HUB
            // names the lock screen differently).
            let s = crate::cards::system_shortcuts().iter().find(|s| s.1 == k.code && s.2 == k.modifiers.as_slice())?;
            out.push((lane, Step::Shortcut(s.0)));
        } else if let Some(w) = c.mouse.as_ref().and_then(|m| m.wheel) {
            let dir = WheelDir::from_wheel(w.is_positive, w.hid_usage)?;
            // Adjacent notches of one direction are one scroll step.
            match out.last_mut() {
                Some((l, Step::Wheel(d, n))) if *l == lane && *d == dir && *n < crate::macros::WHEEL_TICKS_MAX => *n += 1,
                _ => out.push((lane, Step::Wheel(dir, 1))),
            }
        } else if let Some(t) = &c.text_block {
            out.push((lane, Step::Text(t.text.clone())));
        } else if let Some(m) = &c.media {
            out.push((lane, Step::Media(MediaKey::from_usage(&m.usage)?)));
        } else if let Some(l) = &c.lighting {
            // F-MAC-09: only saved-effect steps; G HUB's lighting actions
            // keep the macro read-only.
            let id = l.saved_effect()?.to_owned();
            out.push((lane, Step::Effect { id, name: c.name.clone() }));
        } else {
            let a = c.app.as_ref().filter(|a| a.argument_list.is_empty())?;
            out.push((lane, Step::Launch(a.executable_path.clone())));
        }
    }
    Some(())
}

/// The editable macro of a `SEQUENCE` card (macros imported from G HUB, or
/// saved by another session), the reverse of [`card`]. `None` when the card
/// holds something the editor cannot show (wheel, double click, unknown
/// component): such a macro stays read-only rather than being altered.
pub fn def_from_card(card: &Card) -> Option<MacroDef> {
    let m = card.macro_.as_ref()?;
    if m.macro_type != MacroType::Sequence {
        return None;
    }
    let seq = m.sequence.as_ref()?;
    let mut def = MacroDef::new(card.id.clone(), card.application_id.clone());
    def.name = if card.name.is_empty() { m.name.clone() } else { card.name.clone() };
    def.use_default_delay = seq.use_default_delay;
    def.color = m.color.as_ref().and_then(MacroColor::rgb8);
    if seq.default_delay > 0 {
        def.default_delay = seq.default_delay;
    }
    let mut steps = Vec::new();
    if seq.use_toggle_actions {
        def.mode = RepeatMode::Toggle;
        steps_of(&seq.toggle_sequence, Lane::Press, &mut steps)?;
    } else if seq.use_repeat_actions || !seq.use_simple_actions && seq.simple_sequence.components.is_empty() {
        def.mode = if seq.use_repeat_actions { RepeatMode::RepeatWhileHolding } else { RepeatMode::Sequence };
        steps_of(&seq.press_sequence, Lane::Press, &mut steps)?;
        steps_of(&seq.held_sequence, Lane::Hold, &mut steps)?;
        steps_of(&seq.release_sequence, Lane::Release, &mut steps)?;
    } else {
        def.mode = RepeatMode::NoRepeat;
        steps_of(&seq.simple_sequence, Lane::Press, &mut steps)?;
    }
    def.steps = steps;
    Some(def)
}

/// The user-facing message for a refused macro.
pub fn message(err: &CardError) -> String {
    match err {
        CardError::UnknownKey(k) => t_args("OGH_MACRO_UNKNOWN_KEY", &[("KEY", k.as_str())]).to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::macros::MediaKey;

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
        assert_eq!(hid_usage("F13"), Some(0x68));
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
        assert!(m.onboardable, "keys and delays played once fit the onboard memory");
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
    fn unknown_keys_are_refused() {
        let bad_key = def(RepeatMode::NoRepeat, vec![(Lane::Press, Step::KeyDown("hyperkey".into()))]);
        assert_eq!(card(&bad_key), Err(CardError::UnknownKey("hyperkey".into())));
    }

    /// F-MAC-06/07/08: text, media and launch steps are saved in G HUB's
    /// component forms and come back editable.
    #[test]
    fn text_media_and_launch_steps_are_saved() {
        let d = def(
            RepeatMode::NoRepeat,
            vec![
                (Lane::Press, Step::Text("gg wp 🙂".into())),
                (Lane::Press, Step::Media(MediaKey::Mute)),
                (Lane::Press, Step::Launch("C:\\Games\\obs64.exe".into())),
                (Lane::Press, Step::Shortcut(crate::cards::system_shortcuts()[0].0)),
                (Lane::Press, Step::Wheel(WheelDir::Down, 3)),
                (Lane::Press, Step::Wheel(WheelDir::Right, 1)),
            ],
        );
        let c = card(&d).unwrap();
        let v = serde_json::to_value(&c).unwrap();
        let comps = &v["macro"]["sequence"]["simpleSequence"]["components"];
        assert_eq!(comps[0]["textBlock"]["text"], "gg wp 🙂");
        assert_eq!(v["macro"]["onboardable"], false, "text cannot be played from the onboard memory");
        assert_eq!((&comps[1]["type"], &comps[1]["name"], &comps[1]["media"]["usage"]), (&"MEDIA".into(), &"VOLUME_MUTE".into(), &"MUTE".into()));
        assert_eq!(comps[2]["app"]["executablePath"], "C:\\Games\\obs64.exe");
        assert_eq!(comps[2]["name"], "obs64.exe");
        let copy = &comps[3];
        assert_eq!(copy["type"], "KEYSTROKE");
        assert_eq!(copy["keystroke"]["code"], 0x06);
        assert!(copy["name"].as_str().unwrap().ends_with("_COPY"));
        // Three notches down, one right, in G HUB's editor form.
        for i in 4..7 {
            assert_eq!(comps[i]["mouse"]["wheel"], serde_json::json!({"isPositive": false, "hidUsage": 6}));
        }
        assert_eq!(comps[7]["mouse"]["wheel"], serde_json::json!({"isPositive": true, "hidUsage": 7}));
        assert_eq!(comps.as_array().unwrap().len(), 8);
        let back = def_from_card(&c).expect("editable");
        assert_eq!(back.steps, d.steps);
        for m in MediaKey::ALL {
            assert_eq!(MediaKey::from_usage(m.preset().1), Some(m));
        }
    }

    /// Macros saved here or imported from G HUB come back editable, the
    /// same (four modes, keys, clicks, delays); unshowable content refuses.
    #[test]
    fn cards_come_back_as_editable_macros() {
        let cases = [
            def(RepeatMode::NoRepeat, vec![
                (Lane::Press, Step::KeyDown("Left Ctrl".into())),
                (Lane::Press, Step::KeyDown("C".into())),
                (Lane::Press, Step::Delay(80)),
                (Lane::Press, Step::KeyUp("C".into())),
                (Lane::Press, Step::KeyUp("Left Ctrl".into())),
            ]),
            def(RepeatMode::RepeatWhileHolding, vec![
                (Lane::Press, Step::MouseDown(MouseBtn::Left)),
                (Lane::Press, Step::MouseUp(MouseBtn::Left)),
                (Lane::Hold, Step::KeyDown("A".into())),
                (Lane::Hold, Step::KeyUp("A".into())),
                (Lane::Release, Step::Delay(10)),
            ]),
            def(RepeatMode::Toggle, vec![(Lane::Press, Step::KeyDown("F5".into())), (Lane::Press, Step::KeyUp("F5".into()))]),
            def(RepeatMode::Sequence, vec![(Lane::Hold, Step::KeyDown("B".into())), (Lane::Release, Step::KeyUp("B".into()))]),
        ];
        for d in cases {
            let back = def_from_card(&card(&d).unwrap()).expect("editable");
            assert_eq!((back.mode, &back.steps, &back.name), (d.mode, &d.steps, &d.name), "{:?}", d.mode);
        }
        // A wheel notch has no editor step: the macro stays read-only.
        let mut wheel = card(&def(RepeatMode::NoRepeat, vec![])).unwrap();
        wheel.macro_.as_mut().unwrap().sequence.as_mut().unwrap().simple_sequence.components.push(SequenceComponent {
            mouse_macro: Some(MouseMacro { action: MouseAction::WheelUp, hid_usage: 0 }),
            component_type: MacroType::Mouse,
            ..Default::default()
        });
        assert!(def_from_card(&wheel).is_none());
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

#[cfg(test)]
mod color_tests {
    use super::{card, def_from_card};
    use crate::macros::{Lane, MacroDef, Step};

    /// F-MAC-12: the colour goes to `macro.color {hex}` and comes back;
    /// no colour writes no member.
    #[test]
    fn macro_colour_round_trips_through_the_card() {
        let mut def = MacroDef::new("mac-c".into(), "app".into());
        def.name = "Coloured".into();
        def.steps = vec![(Lane::Press, Step::Delay(10))];
        def.color = Some([0xff, 0x8c, 0x00]);
        let c = card(&def).unwrap();
        let v = serde_json::to_value(&c).unwrap();
        assert_eq!(v["macro"]["color"], serde_json::json!({"hex": "#ff8c00"}));
        assert_eq!(def_from_card(&c).unwrap().color, Some([0xff, 0x8c, 0x00]));

        def.color = None;
        let c = card(&def).unwrap();
        assert!(serde_json::to_value(&c).unwrap()["macro"].get("color").is_none());
        // The application id is set on the card by the caller, not here.
        let back = def_from_card(&c).unwrap();
        assert_eq!((back.color, back.steps, back.name), (None, def.steps, def.name));
    }
}

#[cfg(test)]
mod effect_step_tests {
    use super::{card, def_from_card};
    use crate::macros::{next_effect, Lane, MacroDef, RepeatMode, Step};

    /// F-MAC-09: a lighting-effect step is saved as
    /// `{type: LIGHTING, name, lighting: {action: APPLY_SAVED_EFFECT,
    /// effectId}}` and comes back editable; a macro holding one of G HUB's
    /// preset / voice-effect / sample steps stays read-only (unchanged).
    #[test]
    fn effect_step_round_trips_and_gh_steps_stay_read_only() {
        let mut d = MacroDef::new("mac-fx".into(), "app".into());
        d.name = "Alerte".into();
        d.mode = RepeatMode::NoRepeat;
        d.steps = vec![
            (Lane::Press, Step::KeyDown("A".into())),
            (Lane::Press, Step::KeyUp("A".into())),
            (Lane::Press, Step::Effect { id: "fx-1".into(), name: "Rouge".into() }),
        ];
        let c = card(&d).unwrap();
        let v = serde_json::to_value(&c).unwrap();
        let step = &v["macro"]["sequence"]["simpleSequence"]["components"][2];
        assert_eq!(
            *step,
            serde_json::json!({"type": "LIGHTING", "name": "Rouge",
                               "lighting": {"action": "APPLY_SAVED_EFFECT", "firmwareLightingAction": false,
                                            "effectId": "fx-1"}})
        );
        assert_eq!(v["macro"]["onboardable"], false);
        assert_eq!(def_from_card(&c).expect("editable").steps, d.steps);

        let mut gh = v.clone();
        gh["macro"]["sequence"]["simpleSequence"]["components"][2] = serde_json::json!(
            {"type": "AUDIO_SETTINGS", "name": "Robot", "audioSettings": {"type": "EFFECT", "cardId": "c"}});
        let gh: ogh_model::Card = serde_json::from_value(gh).unwrap();
        assert!(def_from_card(&gh).is_none(), "G HUB voice effect: read-only");
    }

    #[test]
    fn effects_cycle() {
        let fx = vec![("a".to_owned(), "A".to_owned()), ("b".to_owned(), "B".to_owned())];
        assert_eq!(next_effect(&fx, "a").map(|e| e.0.as_str()), Some("b"));
        assert_eq!(next_effect(&fx, "b").map(|e| e.0.as_str()), Some("a"));
        assert_eq!(next_effect(&fx, "gone").map(|e| e.0.as_str()), Some("a"));
        assert_eq!(next_effect(&[], "a"), None);
    }
}
