//! Keyboard (and BHOP) routes of G HUB, paths and messages from its
//! renderer, its agent (`logi.protocol.keyboard`, `bunny_hopping`) and the
//! conformance corpus (G502 and G213: `NO_SUCH_PATH` for all of them).
//!
//! * F-ASG-20 `/input/<id>/fn_inversion` (+ `/changed`):
//!   `keyboard.FnInverted {inversionState, defaultState, hostIndex,
//!   capabilityMask}`; the renderer sends `SET {inversionState}`
//!   (`SET_FN_INVERSION`) and listens on `/changed`. HID++ 0x40A0, 0x40A2
//!   or 0x40A3 ([`ogh_hid::features::fn_inversion`]).
//! * F-ASG-19 `/disable_key/<id>/{disabled,info,disable,enable,enable_all}`:
//!   `keyboard.DisableKeys {hidUsages, maxDisabledKeys, staticUsages}`, and
//!   `/keyboard/<id>/game_mode`: `keyboard.GameMode {enabled, locked}`.
//!   G HUB drives them with 0x4522 / 0x4523, whose functions are not public;
//!   Open G HUB drives a keyboard with 0x4521 (public, Solaar): `hidUsages`
//!   is the set of keys disabled in game mode (kept per device), game mode
//!   on writes that set to the keyboard, off enables every key. A keyboard
//!   with only 0x4522 / 0x4523 answers NOT_SUPPORTED, any other device
//!   NO_SUCH_PATH. HYPOTHESIS: `staticUsages` lists the keys that can be
//!   disabled, `maxDisabledKeys` their count; the verbs of `disable`,
//!   `enable`, `enable_all` and `info` (only named in G HUB's agent).
//! * F-ASG-18 `/input/<id>/fkc/{enabled,maximum_trigger_count,toggle_keys}`
//!   (renderer: `{value}`, `{value}`, `{enableToggleOptions}`): the HID++
//!   function behind full keyboard customisation is not known, no device
//!   has the capability: NO_SUCH_PATH, like G HUB for the G502 and G213.
//! * F-ASG-21 `/analog/<id>/{rapid_trigger_state,key_travel_events_state}`
//!   (`SET {value}`) and `key_travel_events` (subscription): 0x1B08
//!   AnalogKeys is not public; NOT_SUPPORTED with it, NO_SUCH_PATH without.
//! * F-ASG-23 `/mouse/<id>/bunny_hopping` (`bunny_hopping.BunnyHopping
//!   {timeout, enabled}`; the renderer keeps it in a configuration card,
//!   timeout 100 – 1000 ms): 0x80E0 is not public; NOT_SUPPORTED with it,
//!   NO_SUCH_PATH without.
//! * F-ASG-22 dynamic switches: no agent route besides the stored
//!   `dynamic_switches_onboarding_shown` flag; nothing to answer.

use ogh_hid::features::{disable_keys, ids};
use ogh_protocol::{AnyPayload, PathParams, Request, TypeUrl, Verb};
use serde_json::{json, Map, Value};

use crate::agent::Inner;
use crate::api::device_id;
use crate::devices::Connected;
use crate::error::{ApiError, ApiResult};

/// `(template, verbs)` of these routes (letters of the main route table).
pub(crate) const ROUTES: &[(&str, &str)] = &[
    ("/input/%(id)s/fn_inversion", "GS"),
    ("/input/%(id)s/fn_inversion/changed", "U"),
    ("/keyboard/%(id)s/game_mode", "GSU"),
    ("/disable_key/%(id)s/disabled", "G"),
    ("/disable_key/%(id)s/info", "G"),
    ("/disable_key/%(id)s/disable", "S"),
    ("/disable_key/%(id)s/enable", "S"),
    ("/disable_key/%(id)s/enable_all", "S"),
    ("/input/%(id)s/fkc/enabled", "GSU"),
    ("/input/%(id)s/fkc/maximum_trigger_count", "G"),
    ("/input/%(id)s/fkc/toggle_keys", "GS"),
    ("/analog/%(id)s/rapid_trigger_state", "S"),
    ("/analog/%(id)s/key_travel_events", "U"),
    ("/analog/%(id)s/key_travel_events_state", "S"),
    ("/mouse/%(id)s/bunny_hopping", "GS"),
];

/// Capability member of a keyboard with Fn inversion (G HUB's renderer
/// `hasFnInversion()`).
pub const CAP_FN_INVERSION: &str = "fnInversion";
/// Capability member of a keyboard whose keys can be disabled in game mode
/// (Open G HUB member, HYPOTHESIS: G HUB's own is per feature).
pub const CAP_DISABLE_KEYS: &str = "disableKeys";

fn keyboard(message: &str) -> TypeUrl {
    TypeUrl::logi("keyboard", message)
}

fn has(dev: &Connected, feature: u16) -> bool {
    dev.probe.identity.features.iter().any(|f| f.id == feature)
}

/// Settings key of the keys a keyboard disables in game mode.
fn game_mode_keys_key(signature: &str) -> String {
    format!("devices/{signature}/game_mode_keys")
}

/// `keyboard.FnInverted` of a state (default values omitted, proto3).
pub fn fn_inverted_body(s: &ogh_hid::features::fn_inversion::FnInversion) -> Value {
    let mut m = Map::new();
    if s.inverted {
        m.insert("inversionState".into(), json!(true));
    }
    if s.default_inverted == Some(true) {
        m.insert("defaultState".into(), json!(true));
    }
    if let Some(h) = s.host.filter(|h| *h != 0) {
        m.insert("hostIndex".into(), json!(h));
    }
    Value::Object(m)
}

/// `keyboard.DisableKeys` of the game-mode set `keys` on a keyboard able
/// to disable the keys of `caps`.
pub fn disable_keys_body(keys: &[u32], caps: u8) -> Value {
    let statics: Vec<u32> = disable_keys::usages(caps).map(u32::from).collect();
    let mut m = Map::new();
    if !keys.is_empty() {
        m.insert("hidUsages".into(), json!(keys));
    }
    if !statics.is_empty() {
        m.insert("maxDisabledKeys".into(), json!(statics.len()));
        m.insert("staticUsages".into(), json!(statics));
    }
    Value::Object(m)
}

/// `hidUsages` of a payload (absent: none).
fn usages_of(v: &Value) -> ApiResult<Vec<u32>> {
    match v.get("hidUsages") {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(a)) => a
            .iter()
            .map(|u| {
                u.as_u64()
                    .and_then(|n| u32::try_from(n).ok())
                    .ok_or_else(|| ApiError::invalid_arg(format!("bad HID usage: {u}")))
            })
            .collect(),
        Some(x) => Err(ApiError::invalid_arg(format!("'hidUsages' is a list: {x}"))),
    }
}

/// A boolean member of a payload (absent: `false`).
fn bool_of(v: &Value, name: &str) -> ApiResult<bool> {
    match v.get(name) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(ApiError::invalid_arg(format!("'{name}' is a boolean"))),
    }
}

impl Inner {
    /// Answers a route of [`ROUTES`].
    pub(crate) async fn keyboard_route(&self, tpl: &str, req: &Request, p: &PathParams) -> ApiResult<Option<AnyPayload>> {
        let dev = self.devices.get(device_id(p)?)?;
        match tpl {
            "/input/%(id)s/fn_inversion" => self.fn_inversion(&dev, req).await,
            "/keyboard/%(id)s/game_mode" => {
                if !has(&dev, ids::KEYBOARD_DISABLE_KEYS) {
                    return Err(refusal(&dev, ids::KEYBOARD_DISABLE_CONTROLS, "game mode"));
                }
                self.game_mode(&dev, req).await
            }
            t if t.starts_with("/disable_key/") => {
                if !has(&dev, ids::KEYBOARD_DISABLE_KEYS) {
                    return Err(refusal(&dev, ids::KEYBOARD_DISABLE_BY_USAGE, "disabling keys"));
                }
                self.disable_key(t, &dev, req).await
            }
            t if t.starts_with("/analog/") => Err(refusal(&dev, ids::ANALOG_KEYS, "analog keys")),
            "/mouse/%(id)s/bunny_hopping" => Err(refusal(&dev, ids::BUNNY_HOPPING, "bunny hopping")),
            // FKC and broadcast-only paths.
            _ => Err(ApiError::no_such_path()),
        }
    }

    /// F-ASG-20.
    async fn fn_inversion(&self, dev: &Connected, req: &Request) -> ApiResult<Option<AnyPayload>> {
        if ogh_hid::features::fn_inversion::variant_in(|id| has(dev, id)).is_err() {
            return Err(ApiError::no_such_path());
        }
        let url = keyboard("FnInverted");
        if req.verb == Verb::Set {
            let v = req.payload.as_ref().ok_or_else(ApiError::wrong_payload)?.to_value();
            let on = bool_of(&v, "inversionState")?;
            let s = dev.worker.call(move |d| d.set_fn_inversion(on)).await??;
            let body = fn_inverted_body(&s);
            tracing::info!(id = %dev.info.id, inverted = s.inverted, "Fn inversion set");
            self.publish(&format!("/input/{}/fn_inversion/changed", dev.info.id), url.clone(), &body);
            return Ok(Some(AnyPayload::pack(&url, &body)?));
        }
        let s = dev.worker.call(|d| d.fn_inversion()).await??;
        Ok(Some(AnyPayload::pack(&url, &fn_inverted_body(&s))?))
    }

    /// The game-mode key set of a keyboard (default: the Windows key when it
    /// can be disabled; HYPOTHESIS, G HUB's usual game-mode key).
    fn game_mode_keys(&self, dev: &Connected, caps: u8) -> Vec<u32> {
        let key = game_mode_keys_key(&dev.info.device_signature);
        match self.db.read(|c| c.settings.get(&key).cloned()) {
            Some(v) => usages_of(&json!({ "hidUsages": v })).unwrap_or_default(),
            None => disable_keys::usages(caps & 0x10).map(u32::from).collect(),
        }
    }

    /// F-ASG-19: `keyboard.GameMode`, on when keys are disabled on the
    /// keyboard. `SET {enabled}` disables the game-mode set or enables
    /// every key; the answer is read back (an empty set stays off).
    async fn game_mode(&self, dev: &Connected, req: &Request) -> ApiResult<Option<AnyPayload>> {
        let url = keyboard("GameMode");
        let body = |on: bool| if on { json!({"enabled": true}) } else { json!({}) };
        let (caps, mut now) = dev.worker.call(|d| d.disabled_keys()).await??;
        if req.verb == Verb::Set {
            let v = req.payload.as_ref().ok_or_else(ApiError::wrong_payload)?.to_value();
            let mask = if bool_of(&v, "enabled")? {
                disable_keys::mask_of(self.game_mode_keys(dev, caps), caps)?
            } else {
                0
            };
            now = dev.worker.call(move |d| d.set_disabled_keys(mask)).await??;
            tracing::info!(id = %dev.info.id, on = now != 0, "game mode set");
            self.publish(&req.path, url.clone(), &body(now != 0));
        }
        Ok(Some(AnyPayload::pack(&url, &body(now != 0))?))
    }

    /// F-ASG-19: the game-mode key set. A change is written to the keyboard
    /// at once when game mode is on.
    async fn disable_key(&self, tpl: &str, dev: &Connected, req: &Request) -> ApiResult<Option<AnyPayload>> {
        let url = keyboard("DisableKeys");
        let (caps, now) = dev.worker.call(|d| d.disabled_keys()).await??;
        let mut keys = self.game_mode_keys(dev, caps);
        if req.verb != Verb::Set {
            return Ok(Some(AnyPayload::pack(&url, &disable_keys_body(&keys, caps))?));
        }
        let given = match tpl {
            "/disable_key/%(id)s/enable_all" => Vec::new(),
            _ => usages_of(&req.payload.as_ref().ok_or_else(ApiError::wrong_payload)?.to_value())?,
        };
        disable_keys::mask_of(given.iter().copied(), caps)?;
        match tpl {
            "/disable_key/%(id)s/disable" => {
                for u in given {
                    if !keys.contains(&u) {
                        keys.push(u);
                    }
                }
            }
            "/disable_key/%(id)s/enable" => keys.retain(|u| !given.contains(u)),
            _ => keys.clear(),
        }
        keys.sort_unstable();
        let key = game_mode_keys_key(&dev.info.device_signature);
        self.db.write(|c| c.set_setting_value(&key, json!(keys)));
        if now != 0 {
            let mask = disable_keys::mask_of(keys.iter().copied(), caps)?;
            let after = dev.worker.call(move |d| d.set_disabled_keys(mask)).await??;
            if after == 0 {
                self.publish(&format!("/keyboard/{}/game_mode", dev.info.id), keyboard("GameMode"), &json!({}));
            }
        }
        let body = disable_keys_body(&keys, caps);
        self.publish(&format!("/disable_key/{}/disabled", dev.info.id), url.clone(), &body);
        Ok(Some(AnyPayload::pack(&url, &body)?))
    }
}

/// Refusal of a feature whose functions are not public: NOT_SUPPORTED
/// when the device announces it, NO_SUCH_PATH (like G HUB for a device
/// without the capability) otherwise. No protocol is guessed.
fn refusal(dev: &Connected, feature: u16, what: &str) -> ApiError {
    if has(dev, feature) {
        ApiError::not_supported(format!(
            "{what} is not supported: the functions of HID++ 0x{feature:04X} are not known"
        ))
    } else {
        ApiError::no_such_path()
    }
}

#[cfg(test)]
mod tests {
    use super::{disable_keys_body, fn_inverted_body, usages_of};
    use ogh_hid::features::fn_inversion::FnInversion;
    use serde_json::json;

    #[test]
    fn bodies_omit_defaults() {
        assert_eq!(fn_inverted_body(&FnInversion::default()), json!({}));
        let s = FnInversion { inverted: true, default_inverted: Some(true), host: Some(2) };
        assert_eq!(fn_inverted_body(&s), json!({"inversionState": true, "defaultState": true, "hostIndex": 2}));
        assert_eq!(disable_keys_body(&[], 0), json!({}));
        assert_eq!(
            disable_keys_body(&[0xE3], 0x11),
            json!({"hidUsages": [0xE3], "maxDisabledKeys": 2, "staticUsages": [0x39, 0xE3]})
        );
    }

    #[test]
    fn usages_are_checked() {
        assert_eq!(usages_of(&json!({})).unwrap(), Vec::<u32>::new());
        assert_eq!(usages_of(&json!({"hidUsages": [57, 227]})).unwrap(), vec![57, 227]);
        assert!(usages_of(&json!({"hidUsages": "57"})).is_err());
        assert!(usages_of(&json!({"hidUsages": [-1]})).is_err());
    }
}
