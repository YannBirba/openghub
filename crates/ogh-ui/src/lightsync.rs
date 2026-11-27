//! LIGHTSYNC synchronisation (F-LGT-12) and overall brightness (F-LGT-15):
//! the agent requests the lighting panel sends, in the G HUB renderer's
//! shapes, and the state read back from the agent.
//!
//! Synchronisation (renderer `TZ` / `yZ` / `AQ`): the profile's sync card
//! (`profile.syncLightingCard`, attribute `SYNC_LIGHTING_SETTINGS`) lists
//! the synced devices in `syncLightingSettings.devices`, keyed by device
//! signature with the device's lighting category as value, and carries the
//! synced effect in `effects`. Turning the switch on writes the card (a new
//! one through `SET /assignment` on the `lighting_setting_sync` slot, card
//! inline; an existing one through `SET /card`); turning it off deletes the
//! device from `devices` (`SET /card`).
//!
//! Overall brightness (renderer `SET_DEVICE_BRIGHTNESS`):
//! `SET /lighting/<id>/brightness {value: percent / 100}`, shown as
//! `100 * value`; slider 1–100 % in steps of 1, no presets.

use ogh_model::Card;
use ogh_protocol::Verb;
use serde_json::{Value, json};

/// Slot of the sync card (renderer constant `lighting_setting_sync`).
pub const SYNC_SLOT: &str = "lighting_setting_sync";
/// Overall brightness slider range, percent (renderer `UB`..`VB`).
pub const OVERALL_MIN: u8 = 1;
pub const OVERALL_MAX: u8 = 100;

/// A request for the agent: verb, path, payload.
pub type AgentRequest = (Verb, String, Value);

/// Signatures of the devices a sync card synchronises; a card without a
/// `devices` list (as G HUB stores them) syncs every lighting device of
/// `lit`.
pub fn synced_signatures(card: Option<&Card>, lit: &[String]) -> Vec<String> {
    match card.and_then(|c| c.sync_lighting_settings.as_ref()) {
        Some(s) => s.devices.as_ref().map_or_else(|| lit.to_vec(), |d| d.keys().cloned().collect()),
        None => Vec::new(),
    }
}

/// The active profile's sync card among `cards`.
pub fn active_sync_card<'a>(sync_card_id: &str, cards: &'a [Card]) -> Option<&'a Card> {
    if sync_card_id.is_empty() {
        return None;
    }
    cards.iter().find(|c| c.id == sync_card_id && c.sync_lighting_settings.is_some())
}

/// The effect a device's lighting card gives its primary zone (the zone
/// the renderer syncs; the first zone when there is no primary one), from
/// a `firmwareLightingSettings` body.
pub fn sync_effect(firmware: &Value) -> Option<Value> {
    let effects = firmware.get("effects")?.as_array()?;
    effects
        .iter()
        .find(|e| e.get("zoneType").and_then(Value::as_str) == Some("ZONE_PRIMARY"))
        .or_else(|| effects.first())
        .cloned()
}

/// What flipping the LIGHTSYNC switch of device `signature` sends.
///
/// `members`: `(signature, lighting category)` of every lighting device to
/// synchronise when turning on (the device itself included).
/// HYPOTHESIS: the renderer passes every lighting-capable device it lists
/// (only `rQ`, an effect-compatibility test, was seen filtering them).
/// `None`: nothing to write (off while not synced, or no effect to sync).
pub fn sync_request(
    existing: Option<&Card>,
    profile_id: &str,
    signature: &str,
    on: bool,
    members: &[(String, String)],
    effect: Option<Value>,
) -> Option<AgentRequest> {
    let card_body = |devices: serde_json::Map<String, Value>, effects: Vec<Value>| -> Value {
        let mut card = existing.and_then(|c| serde_json::to_value(c).ok()).unwrap_or_else(|| {
            // Renderer `AQ`: a new sync card.
            json!({"name": "LIGHTING_SYNC", "profileId": profile_id, "attribute": "SYNC_LIGHTING_SETTINGS"})
        });
        card["syncLightingSettings"] = json!({"devices": devices, "effects": effects});
        card
    };
    let current = existing.and_then(|c| c.sync_lighting_settings.as_ref());
    if on {
        let effect = effect?;
        let devices = members
            .iter()
            .map(|(sig, category)| (sig.clone(), Value::String(category.clone())))
            .collect();
        let card = card_body(devices, vec![effect]);
        return Some(match existing {
            Some(_) => (Verb::Set, "/card".to_owned(), card),
            None => (
                Verb::Set,
                "/assignment".to_owned(),
                json!({"profile": profile_id, "slotId": SYNC_SLOT, "card": card, "updateCard": true}),
            ),
        });
    }
    let current = current?;
    // No list: every device was synced; the others stay synced.
    let mut devices = match &current.devices {
        Some(d) => d.clone(),
        None => members.iter().map(|(sig, category)| (sig.clone(), Value::String(category.clone()))).collect(),
    };
    if devices.remove(signature).is_none() {
        return None;
    }
    let effects = current.effects.iter().filter_map(|e| serde_json::to_value(e).ok()).collect();
    Some((Verb::Set, "/card".to_owned(), card_body(devices, effects)))
}

/// Devices whose lighting follows an edit made on `device`: every synced
/// device when `device` is synced, else `device` alone. Items are
/// `(device id, signature)`.
pub fn sync_targets(device: &str, devices: &[(String, String)], synced: &[String]) -> Vec<String> {
    let is_synced = |sig: &str| synced.iter().any(|s| s == sig);
    let mine = devices.iter().find(|(id, _)| id == device).is_some_and(|(_, sig)| is_synced(sig));
    if !mine {
        return vec![device.to_owned()];
    }
    devices.iter().filter(|(_, sig)| is_synced(sig)).map(|(id, _)| id.clone()).collect()
}

/// `SET /lighting/<id>/brightness` body for `percent`.
pub fn overall_brightness_payload(percent: u8) -> Value {
    json!({ "value": f64::from(percent.clamp(OVERALL_MIN, OVERALL_MAX)) / 100.0 })
}

/// Percent shown for a `/lighting/<id>/brightness` message (`100 * value`).
pub fn overall_brightness_of(v: &Value) -> Option<u8> {
    let value = v.get("value")?.as_f64()?;
    Some((value.clamp(0.0, 1.0) * 100.0).round() as u8)
}

/// Slider position (`0..=1`) → percent, 1–100 in steps of 1.
pub fn overall_brightness_of_frac(f: f32) -> u8 {
    let span = f32::from(OVERALL_MAX - OVERALL_MIN);
    OVERALL_MIN + (f.clamp(0.0, 1.0) * span).round() as u8
}

/// Percent → slider position.
pub fn overall_brightness_frac(percent: u8) -> f32 {
    f32::from(percent.clamp(OVERALL_MIN, OVERALL_MAX) - OVERALL_MIN) / f32::from(OVERALL_MAX - OVERALL_MIN)
}

#[cfg(test)]
mod tests {
    use super::{
        SYNC_SLOT, active_sync_card, overall_brightness_frac, overall_brightness_of, overall_brightness_of_frac,
        overall_brightness_payload, sync_effect, sync_request, sync_targets, synced_signatures,
    };
    use ogh_model::Card;
    use ogh_protocol::Verb;
    use serde_json::{Value, json};

    const MOUSE: &str = "MOUSE.g502hero.00.F1A2B3C4";
    const KBD: &str = "KEYBOARD.demokbd.00.5E1D0001";

    fn members() -> Vec<(String, String)> {
        vec![(MOUSE.into(), "MOUSE_RGB_ZONAL".into()), (KBD.into(), "KEYBOARD_RGB_ZONAL".into())]
    }

    fn green() -> Value {
        json!({"id": "FIXED", "zoneType": "ZONE_PRIMARY", "fixedParams": {"color": {"hex": "#00FF00"}}})
    }

    /// A card as G HUB stores it (no `devices`): every lighting device is
    /// synced, and turning one off lists the others.
    #[test]
    fn cards_without_devices_sync_everything() {
        let card: Card = serde_json::from_value(json!({
            "id": "sync-1", "name": "LIGHTING_SYNC", "attribute": "SYNC_LIGHTING_SETTINGS",
            "syncLightingSettings": {"effects": [green()]}
        }))
        .unwrap();
        let lit = [MOUSE.to_owned(), KBD.to_owned()];
        assert_eq!(synced_signatures(Some(&card), &lit), lit);
        let (verb, path, body) = sync_request(Some(&card), "p", MOUSE, false, &members(), None).unwrap();
        assert_eq!((verb, path.as_str()), (Verb::Set, "/card"));
        let devices = body["syncLightingSettings"]["devices"].as_object().unwrap();
        assert_eq!(devices.keys().collect::<Vec<_>>(), [KBD]);
        // Serialised back without `devices` when it had none.
        assert!(serde_json::to_value(&card).unwrap()["syncLightingSettings"].get("devices").is_none());
    }

    fn stored(devices: Value) -> Card {
        serde_json::from_value(json!({
            "id": "sync-1", "name": "LIGHTING_SYNC", "profileId": "p1", "attribute": "SYNC_LIGHTING_SETTINGS",
            "syncLightingSettings": {"devices": devices, "effects": [green()]}
        }))
        .unwrap()
    }

    /// F-LGT-12: turning the switch on without a sync card assigns a new
    /// one on the renderer's slot, card inline, every member listed.
    #[test]
    fn switch_on_creates_the_sync_card() {
        let (verb, path, body) = sync_request(None, "p1", MOUSE, true, &members(), Some(green())).unwrap();
        assert_eq!((verb, path.as_str()), (Verb::Set, "/assignment"));
        assert_eq!(body["slotId"], SYNC_SLOT);
        assert_eq!(body["profile"], "p1");
        assert_eq!(body["updateCard"], true);
        let card = &body["card"];
        assert_eq!(card["attribute"], "SYNC_LIGHTING_SETTINGS");
        assert_eq!(card["name"], "LIGHTING_SYNC");
        assert_eq!(card["syncLightingSettings"]["devices"][MOUSE], "MOUSE_RGB_ZONAL");
        assert_eq!(card["syncLightingSettings"]["devices"][KBD], "KEYBOARD_RGB_ZONAL");
        assert_eq!(card["syncLightingSettings"]["effects"], json!([green()]));
        // The agent's card model reads it back as synced.
        let parsed: Card = serde_json::from_value(card.clone()).unwrap();
        let mut sigs = synced_signatures(Some(&parsed), &[]);
        sigs.sort();
        assert_eq!(sigs, [KBD, MOUSE]);
        assert!(sync_request(None, "p1", MOUSE, true, &members(), None).is_none(), "no effect, nothing sent");
    }

    /// An existing sync card is updated in place (`SET /card`, same id).
    #[test]
    fn switch_on_updates_the_existing_card() {
        let card = stored(json!({}));
        let (_, path, body) = sync_request(Some(&card), "p1", MOUSE, true, &members(), Some(green())).unwrap();
        assert_eq!(path, "/card");
        assert_eq!(body["id"], "sync-1");
        assert_eq!(body["syncLightingSettings"]["devices"][MOUSE], "MOUSE_RGB_ZONAL");
    }

    /// Turning it off deletes only this device from `devices`.
    #[test]
    fn switch_off_removes_the_device() {
        let card = stored(json!({MOUSE: "MOUSE_RGB_ZONAL", KBD: "KEYBOARD_RGB_ZONAL"}));
        let (_, path, body) = sync_request(Some(&card), "p1", MOUSE, false, &members(), None).unwrap();
        assert_eq!(path, "/card");
        assert_eq!(body["id"], "sync-1");
        assert_eq!(body["syncLightingSettings"]["devices"], json!({KBD: "KEYBOARD_RGB_ZONAL"}));
        assert_eq!(body["syncLightingSettings"]["effects"][0]["id"], "FIXED");
        assert!(sync_request(Some(&stored(json!({}))), "p1", MOUSE, false, &members(), None).is_none());
        assert!(sync_request(None, "p1", MOUSE, false, &members(), None).is_none());
    }

    /// State read back: only the active profile's sync card counts, and
    /// edits follow the synced devices.
    #[test]
    fn state_read_back_from_the_agent() {
        let cards = vec![stored(json!({MOUSE: "MOUSE_RGB_ZONAL"}))];
        assert!(active_sync_card("", &cards).is_none());
        assert!(active_sync_card("other", &cards).is_none());
        let synced = synced_signatures(active_sync_card("sync-1", &cards), &[]);
        assert_eq!(synced, [MOUSE]);
        let devices = vec![("m".to_owned(), MOUSE.to_owned()), ("k".to_owned(), KBD.to_owned())];
        assert_eq!(sync_targets("m", &devices, &synced), ["m"]);
        assert_eq!(sync_targets("k", &devices, &synced), ["k"], "an unsynced device edits itself");
        let both = vec![MOUSE.to_owned(), KBD.to_owned()];
        assert_eq!(sync_targets("m", &devices, &both), ["m", "k"]);
    }

    #[test]
    fn sync_effect_is_the_primary_zone() {
        let fw = json!({"effects": [
            {"id": "OFF", "zoneType": "ZONE_BRANDING"}, green()]});
        assert_eq!(sync_effect(&fw), Some(green()));
        let single = json!({"effects": [{"id": "OFF", "zoneType": "ZONE_BRANDING"}]});
        assert_eq!(sync_effect(&single).unwrap()["id"], "OFF");
        assert_eq!(sync_effect(&json!({"effects": []})), None);
    }

    /// F-LGT-15: G HUB's `{value: percent / 100}` both ways, slider 1–100.
    #[test]
    fn overall_brightness_round_trip() {
        assert_eq!(overall_brightness_payload(75), json!({"value": 0.75}));
        assert_eq!(overall_brightness_payload(0), json!({"value": 0.01}), "the slider stops at 1 %");
        assert_eq!(overall_brightness_of(&json!({"value": 1})), Some(100));
        assert_eq!(overall_brightness_of(&json!({"value": 0.33})), Some(33));
        assert_eq!(overall_brightness_of(&json!({})), None);
        assert_eq!(overall_brightness_of_frac(0.0), 1);
        assert_eq!(overall_brightness_of_frac(1.0), 100);
        for p in [1, 50, 100] {
            assert_eq!(overall_brightness_of_frac(overall_brightness_frac(p)), p);
        }
    }
}
