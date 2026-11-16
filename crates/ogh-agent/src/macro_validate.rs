//! Consistency check of a macro's keystrokes (F-MAC-13), per lane: a key must
//! be pressed before it is released, and must be released before the sequence
//! ends. Same rules and codes as the macro editor.
//!
//! A mouse click is a single `MOUSE` component in a card, so there is no
//! down/up pair to check at this level.

use ogh_model::macros::{Sequence, SequenceBlock};
use serde::Serialize;

/// One problem: the code, the lane and the step index inside that lane.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MacroIssue {
    pub code: &'static str,
    pub lane: &'static str,
    pub step: usize,
}

fn block_issues(block: &SequenceBlock, lane: &'static str, out: &mut Vec<MacroIssue>) {
    let mut down: Vec<(u32, usize)> = Vec::new();
    for (step, component) in block.components.iter().enumerate() {
        let Some(key) = &component.keyboard else {
            continue;
        };
        let Ok(code) = key.hid_usage.parse::<u32>() else {
            continue;
        };
        if key.is_down {
            down.push((code, step));
            continue;
        }
        match down.iter().rposition(|(d, _)| *d == code) {
            Some(pos) => {
                down.remove(pos);
            }
            None => out.push(MacroIssue { code: "KEY_UP_BEFORE_DOWN", lane, step }),
        }
    }
    out.extend(down.into_iter().map(|(_, step)| MacroIssue { code: "KEY_DOWN_NO_UP", lane, step }));
}

/// Every issue of a sequence, in lane order (simple, press, held, release,
/// toggle).
pub fn validate(sequence: &Sequence) -> Vec<MacroIssue> {
    let mut out = Vec::new();
    block_issues(&sequence.simple_sequence, "SIMPLE", &mut out);
    block_issues(&sequence.press_sequence, "PRESS", &mut out);
    block_issues(&sequence.held_sequence, "HOLD", &mut out);
    block_issues(&sequence.release_sequence, "RELEASE", &mut out);
    block_issues(&sequence.toggle_sequence, "TOGGLE", &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use ogh_model::macros::{KeyboardEvent, MacroType, SequenceComponent};

    fn key(code: u32, down: bool) -> SequenceComponent {
        SequenceComponent {
            keyboard: Some(KeyboardEvent {
                hid_usage: code.to_string(),
                is_down: down,
                display_name: String::new(),
            }),
            component_type: MacroType::Invalid,
            ..Default::default()
        }
    }

    fn block(components: Vec<SequenceComponent>) -> SequenceBlock {
        SequenceBlock { components, interruptible: false }
    }

    #[test]
    fn a_press_and_release_pair_is_valid() {
        let seq = Sequence {
            simple_sequence: block(vec![key(224, true), key(6, true), key(6, false), key(224, false)]),
            ..Default::default()
        };
        assert!(validate(&seq).is_empty());
    }

    #[test]
    fn release_before_press_and_press_without_release_are_reported() {
        let seq = Sequence {
            simple_sequence: block(vec![key(6, false), key(4, true)]),
            ..Default::default()
        };
        assert_eq!(
            validate(&seq),
            vec![
                MacroIssue { code: "KEY_UP_BEFORE_DOWN", lane: "SIMPLE", step: 0 },
                MacroIssue { code: "KEY_DOWN_NO_UP", lane: "SIMPLE", step: 1 },
            ]
        );
    }

    #[test]
    fn each_lane_is_checked_on_its_own() {
        // Down in the press lane, up in the release lane: each lane is wrong.
        let seq = Sequence {
            press_sequence: block(vec![key(4, true)]),
            release_sequence: block(vec![key(4, false)]),
            ..Default::default()
        };
        let issues = validate(&seq);
        assert!(issues.contains(&MacroIssue { code: "KEY_DOWN_NO_UP", lane: "PRESS", step: 0 }));
        assert!(issues.contains(&MacroIssue { code: "KEY_UP_BEFORE_DOWN", lane: "RELEASE", step: 0 }));
        assert_eq!(issues.len(), 2);
    }
}
