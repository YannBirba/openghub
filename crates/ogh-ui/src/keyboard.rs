//! Keyboard switches of the device settings (F-ASG-20 Fn inversion,
//! F-ASG-19 game mode and its disabled keys), in the agent's G HUB
//! formats: `keyboard.FnInverted {inversionState}`, `keyboard.GameMode
//! {enabled}`, `keyboard.DisableKeys {hidUsages, staticUsages}`.

use serde_json::{json, Value};

/// Keyboard state of a device; `None`: the device has no such control.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyboardState {
    /// `/input/<id>/fn_inversion` (capability `fnInversion`).
    pub fn_inverted: Option<bool>,
    /// `/keyboard/<id>/game_mode` and `/disable_key/<id>/disabled`
    /// (capability `disableKeys`).
    pub game_mode: Option<GameMode>,
}

/// Game mode and the keys it disables.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GameMode {
    pub enabled: bool,
    /// HID usages disabled in game mode.
    pub keys: Vec<u32>,
    /// HID usages the keyboard can disable (`staticUsages`).
    pub available: Vec<u32>,
}

impl GameMode {
    /// Whether game mode disables `usage`.
    pub fn disables(&self, usage: u32) -> bool {
        self.keys.contains(&usage)
    }

    /// Adds or removes a key, as the agent answers it (kept sorted).
    pub fn set_key(&mut self, usage: u32, disabled: bool) {
        match (self.keys.binary_search(&usage), disabled) {
            (Err(i), true) => self.keys.insert(i, usage),
            (Ok(i), false) => {
                self.keys.remove(i);
            }
            _ => {}
        }
    }
}

/// `SET /input/<id>/fn_inversion` body (G HUB's `SET_FN_INVERSION`).
pub fn fn_inversion_payload(on: bool) -> Value {
    json!({ "inversionState": on })
}

/// `inversionState` of a `keyboard.FnInverted` (omitted: `false`).
pub fn fn_inverted_of(v: &Value) -> bool {
    v.get("inversionState").and_then(Value::as_bool).unwrap_or(false)
}

/// `SET /keyboard/<id>/game_mode` body.
pub fn game_mode_payload(on: bool) -> Value {
    json!({ "enabled": on })
}

/// `enabled` of a `keyboard.GameMode` (omitted: `false`).
pub fn game_mode_of(v: &Value) -> bool {
    v.get("enabled").and_then(Value::as_bool).unwrap_or(false)
}

/// A list of HID usages of a message, in its order.
fn usages(v: &Value, member: &str) -> Vec<u32> {
    v.get(member)
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|u| u.as_u64().and_then(|n| u32::try_from(n).ok())).collect())
        .unwrap_or_default()
}

/// Game mode from `keyboard.GameMode` and `keyboard.DisableKeys` (the
/// disabled keys sorted, the available ones in the keyboard's order).
pub fn game_mode_from(mode: &Value, keys: &Value) -> GameMode {
    let mut disabled = usages(keys, "hidUsages");
    disabled.sort_unstable();
    disabled.dedup();
    GameMode {
        enabled: game_mode_of(mode),
        keys: disabled,
        available: usages(keys, "staticUsages"),
    }
}

/// `(route, body)` adding (`disable`) or removing (`enable`) one key of the
/// game-mode set: `SET /disable_key/<id>/<route> {hidUsages}`.
pub fn key_change(usage: u32, disabled: bool) -> (&'static str, Value) {
    (if disabled { "disable" } else { "enable" }, json!({ "hidUsages": [usage] }))
}

/// String key of a disableable key's name (G HUB's FKC key names).
pub fn key_label(usage: u32) -> Option<&'static str> {
    Some(match usage {
        0x39 => "FKC_CAPS_LOCK",
        0x53 => "FKC_NUM_LOCK",
        0x47 => "FKC_SCROLL_LOCK",
        0x49 => "FKC_INSERT",
        0xE3 => "FKC_LEFT_GUI",
        0xE7 => "FKC_RIGHT_GUI",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        fn_inversion_payload, fn_inverted_of, game_mode_from, game_mode_of, game_mode_payload, key_change, key_label,
        GameMode,
    };
    use serde_json::json;

    #[test]
    fn fn_inversion_round_trip() {
        assert_eq!(fn_inversion_payload(true), json!({"inversionState": true}));
        assert!(fn_inverted_of(&fn_inversion_payload(true)));
        assert!(!fn_inverted_of(&json!({"@type": "type.googleapis.com/logi.protocol.keyboard.FnInverted"})));
    }

    #[test]
    fn game_mode_reads_the_agent_messages() {
        assert_eq!(game_mode_payload(false), json!({"enabled": false}));
        assert!(game_mode_of(&json!({"enabled": true})));
        let g = game_mode_from(
            &json!({}),
            &json!({"hidUsages": [227, 57, 57], "maxDisabledKeys": 2, "staticUsages": [57, 227]}),
        );
        assert_eq!(g, GameMode { enabled: false, keys: vec![57, 227], available: vec![57, 227] });
        assert_eq!(game_mode_from(&json!({}), &json!({})), GameMode::default());
    }

    #[test]
    fn keys_are_toggled_one_at_a_time() {
        let mut g = GameMode { available: vec![0x39, 0xE3], ..GameMode::default() };
        g.set_key(0xE3, true);
        g.set_key(0x39, true);
        g.set_key(0x39, true);
        assert_eq!(g.keys, vec![0x39, 0xE3]);
        assert!(g.disables(0xE3));
        g.set_key(0xE3, false);
        assert_eq!(g.keys, vec![0x39]);
        assert_eq!(key_change(0xE3, true), ("disable", json!({"hidUsages": [0xE3]})));
        assert_eq!(key_change(0xE3, false).0, "enable");
        assert_eq!(key_label(0x39), Some("FKC_CAPS_LOCK"));
        assert_eq!(key_label(0x04), None);
    }
}
