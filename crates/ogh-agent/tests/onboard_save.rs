//! F-ONB-03: a software profile (DPI, report rate, buttons) saved into an
//! onboard slot is stored on the simulated G502 and read back unchanged.

use ogh_agent::{Agent, AgentConfig, AgentHandle, InputBackend};
use ogh_input::RecordingSynth;
use ogh_protocol::{ResultCode, Verb};
use serde_json::{json, Value};

const DEV: &str = "dev00000000";
/// Built-in keystroke card: A.
const KEY_A: &str = "0f82f693-5b78-4cf5-867e-010400000000";

async fn agent() -> AgentHandle {
    let cfg = AgentConfig {
        input: InputBackend::Recording(RecordingSynth::new()),
        ..AgentConfig::simulated()
    };
    Agent::start(cfg).await.unwrap()
}

async fn set(a: &AgentHandle, path: &str, payload: Value) -> Value {
    let r = a.send(Verb::Set, path, &payload).await;
    assert_eq!(r.code(), ResultCode::Success, "{path}: {:?}", r.result);
    r.payload.map(|p| p.to_value()).unwrap_or(Value::Null)
}

async fn get(a: &AgentHandle, path: &str) -> Value {
    let r = a.send(Verb::Get, path, &json!({})).await;
    assert_eq!(r.code(), ResultCode::Success, "{path}: {:?}", r.result);
    r.payload.map(|p| p.to_value()).unwrap_or(Value::Null)
}

/// Entry of the onboard directory for `slot` (e.g. `PROFILE_3`).
fn slot_entry(directory: &Value, slot: &str) -> Value {
    directory["directoryEntries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["onboardSlotId"] == slot)
        .cloned()
        .unwrap_or_else(|| panic!("no entry {slot}: {directory}"))
}

#[tokio::test]
async fn software_profile_is_saved_into_an_onboard_slot_and_read_back() {
    let a = agent().await;
    // Software profile: 3 DPI levels (default 1600), 500 Hz, G4 = A.
    set(
        &a,
        "/card",
        json!({
            "id": "dpi-card",
            "name": "DPI",
            "attribute": "MOUSE_SETTINGS",
            "mouseSettings": {
                "reportRate": {"value": 500},
                "dpiTable": {
                    "levels": [800, 1600, 3200],
                    "defaultDpi": 1600,
                    "shiftDpi": 400,
                    "activeDpi": 1600
                }
            }
        }),
    )
    .await;
    set(
        &a,
        "/assignment",
        json!({"slotId": "g502hero_mouse_settings", "cardId": "dpi-card"}),
    )
    .await;
    set(
        &a,
        "/assignment",
        json!({"slotId": "g502hero_g4_m1", "cardId": KEY_A}),
    )
    .await;
    let profile = get(&a, "/profile/active").await.get("id").unwrap().as_str().unwrap().to_string();

    set(
        &a,
        &format!("/onboard_profiles/{DEV}/profile"),
        json!({"onboardSlotId": "PROFILE_3", "profileId": profile}),
    )
    .await;

    let directory = get(&a, &format!("/onboard_profiles/{DEV}/profiles")).await;
    let entry = slot_entry(&directory, "PROFILE_3");
    assert_eq!(entry["mouseSettings"]["reportRate"]["value"], 500);
    let levels: Vec<u64> = entry["mouseSettings"]["dpiTable"]["levels"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap())
        .filter(|v| *v != 0)
        .collect();
    assert_eq!(levels, [800, 1600, 3200]);
    // Bindings are listed by button position: G1 is index 0, G4 is index 3.
    let g4 = &entry["buttonMappings"].as_array().unwrap()[3];
    assert_eq!(g4["macro"]["keystroke"]["code"], 4, "G4 holds the A key");
    let g9 = &entry["buttonMappings"].as_array().unwrap()[8];
    assert_eq!(g9["macro"]["device"]["action"], "PROFILE_CYCLE", "G9 keeps its default");
    a.shutdown().await;
}

#[tokio::test]
async fn a_button_action_the_memory_cannot_store_is_refused() {
    let a = agent().await;
    // A macro is not an onboard binding in this implementation.
    set(
        &a,
        "/card",
        json!({
            "id": "macro-copy",
            "name": "Copier",
            "attribute": "MACRO_PLAYBACK",
            "macro": {
                "type": "SEQUENCE",
                "id": "macro-copy",
                "sequence": {"simpleSequence": {"components": []}, "useSimpleActions": true}
            }
        }),
    )
    .await;
    set(
        &a,
        "/assignment",
        json!({"slotId": "g502hero_g4_m1", "cardId": "macro-copy"}),
    )
    .await;
    let profile = get(&a, "/profile/active").await.get("id").unwrap().as_str().unwrap().to_string();
    let r = a
        .send(
            Verb::Set,
            &format!("/onboard_profiles/{DEV}/profile"),
            &json!({"onboardSlotId": "PROFILE_3", "profileId": profile}),
        )
        .await;
    assert_eq!(r.code(), ResultCode::InvalidArg, "{:?}", r.result);
    assert!(r.result.as_ref().unwrap().what.contains("G4"), "{:?}", r.result);
    a.shutdown().await;
}

/// F-ONB-02: the slots overview lists every slot with its name, state and
/// occupancy, and follows a profile saved into a slot.
#[tokio::test]
async fn slots_overview_reports_names_state_and_occupancy() {
    let a = agent().await;
    let before = get(&a, &format!("/onboard_profiles/{DEV}/slots")).await;
    let slots = before["slots"].as_array().unwrap();
    assert_eq!(slots.len(), 5, "G502 HERO has 5 onboard slots: {before}");
    for (i, s) in slots.iter().enumerate() {
        assert_eq!(s["onboardSlotId"], format!("PROFILE_{}", i + 1));
        assert!(s["usedPercent"].as_u64().unwrap() <= 100);
    }
    let memory = before["storageUsedPercent"].as_u64().unwrap();
    assert!((1..=100).contains(&memory), "memory occupancy {memory}%");

    set(
        &a,
        "/card",
        json!({
            "id": "dpi-card-2",
            "name": "DPI",
            "attribute": "MOUSE_SETTINGS",
            "mouseSettings": {
                "reportRate": {"value": 1000},
                "dpiTable": {"levels": [800], "defaultDpi": 800, "shiftDpi": 800, "activeDpi": 800}
            }
        }),
    )
    .await;
    set(
        &a,
        "/assignment",
        json!({"slotId": "g502hero_mouse_settings", "cardId": "dpi-card-2"}),
    )
    .await;
    let profile = get(&a, "/profile/active").await["id"].as_str().unwrap().to_string();
    let profile_name = get(&a, "/profiles").await["profiles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == profile)
        .unwrap()["name"]
        .as_str()
        .unwrap()
        .to_string();
    set(
        &a,
        &format!("/onboard_profiles/{DEV}/profile"),
        json!({"onboardSlotId": "PROFILE_3", "profileId": profile}),
    )
    .await;

    let after = get(&a, &format!("/onboard_profiles/{DEV}/slots")).await;
    let slot3 = &after["slots"].as_array().unwrap()[2];
    assert_eq!(slot3["name"], profile_name, "slot 3 shows the saved profile name");
    assert_eq!(slot3["empty"], false);
    assert!(slot3["usedPercent"].as_u64().unwrap() > 0);
    assert_eq!(after["activeProfile"], "PROFILE_1");
    a.shutdown().await;
}

/// F-DEV-06: the factory reset puts the ROM profiles back into the user
/// slots (a saved profile is gone), enables every slot and makes slot 1
/// current; doing it twice gives the same memory.
#[tokio::test]
async fn factory_reset_restores_the_rom_profiles() {
    let a = agent().await;
    set(&a, "/assignment", json!({"slotId": "g502hero_g4_m1", "cardId": KEY_A})).await;
    let profile = get(&a, "/profile/active").await["id"].as_str().unwrap().to_string();
    set(
        &a,
        &format!("/onboard_profiles/{DEV}/profile"),
        json!({"onboardSlotId": "PROFILE_3", "profileId": profile}),
    )
    .await;
    let saved = slot_entry(&get(&a, &format!("/onboard_profiles/{DEV}/profiles")).await, "PROFILE_3");
    assert_eq!(saved["buttonMappings"][3]["macro"]["keystroke"]["code"], 4);

    let reset = set(&a, &format!("/onboard_profiles/{DEV}/restore_defaults"), json!({})).await;
    let p3 = slot_entry(&reset, "PROFILE_3");
    assert_ne!(p3["buttonMappings"][3]["macro"]["keystroke"]["code"], 4, "saved binding gone: {p3}");
    let entries = reset["directoryEntries"].as_array().unwrap();
    assert_eq!(entries.len(), 5);
    let read = get(&a, &format!("/onboard_profiles/{DEV}/profiles")).await;
    assert_eq!(read["directoryEntries"], reset["directoryEntries"], "answer = what the device now holds");
    assert!(entries.iter().all(|e| e["enabled"] == true), "every slot enabled");

    let again = set(&a, &format!("/onboard_profiles/{DEV}/restore_defaults"), json!({})).await;
    assert_eq!(again["directoryEntries"], reset["directoryEntries"], "idempotent");
    a.shutdown().await;
}

/// F-ONB-05/06/08 through G HUB's routes: a slot leaves and rejoins the
/// cycle, is renamed, then gets its factory profile back alone.
#[tokio::test]
async fn one_slot_routes() {
    let a = agent().await;
    let path = |r: &str| format!("/onboard_profiles/{DEV}/{r}");
    let off = set(&a, &path("disable_profile"), json!({"onboardSlotId": "PROFILE_2"})).await;
    assert_eq!(slot_entry(&off, "PROFILE_2")["enabled"], false);
    assert_eq!(slot_entry(&off, "PROFILE_1")["enabled"], true);
    let on = set(&a, &path("enable_profile"), json!({"onboardSlotId": "PROFILE_2"})).await;
    assert_eq!(slot_entry(&on, "PROFILE_2")["enabled"], true);

    let renamed = set(&a, &path("edit_profile"), json!({"onboardSlotId": "PROFILE_3", "name": "Aim"})).await;
    let read = get(&a, &path("profiles")).await;
    assert_eq!(read["directoryEntries"], renamed["directoryEntries"], "answer = what the device now holds");
    assert_eq!(slot_entry(&read, "PROFILE_3")["name"], "Aim", "{}", slot_entry(&read, "PROFILE_3"));
    let bad = a.send(Verb::Set, &path("edit_profile"), &json!({"onboardSlotId": "PROFILE_3", "name": " "})).await;
    assert_eq!(bad.code(), ResultCode::InvalidArg);

    let restored = set(&a, &path("restore_default_profile"), json!({"onboardSlotId": "PROFILE_3"})).await;
    assert_ne!(slot_entry(&restored, "PROFILE_3")["name"], "Aim");
    let bad = a.send(Verb::Set, &path("enable_profile"), &json!({"onboardSlotId": "PROFILE_9"})).await;
    assert_eq!(bad.code(), ResultCode::InvalidArg);
    a.shutdown().await;
}

/// Assigns a firmware lighting card with `effects` to the active profile
/// and returns `(card id, profile id)`.
async fn lighting_profile(a: &AgentHandle, name: &str, effects: Value) -> (String, String) {
    let card = set(
        a,
        "/card",
        json!({"name": name, "attribute": "FIRMWARE_LIGHTING_SETTINGS", "firmwareLightingSettings": {"effects": effects}}),
    )
    .await;
    let card = card["id"].as_str().unwrap().to_owned();
    set(a, "/assignment", json!({"slotId": "g502hero_lighting_setting_firmware", "cardId": card})).await;
    let profile = get(a, "/profile/active").await["id"].as_str().unwrap().to_owned();
    (card, profile)
}

/// F-LGT-19: the lighting of a profile saved into a slot is read back from
/// the onboard memory, and the mouse plays it in onboard mode.
#[tokio::test]
async fn lighting_saved_into_a_slot_is_read_back_from_the_memory() {
    use ogh_hid::features::color_led::{LedEffect, Rgb};
    let a = agent().await;
    let (_, profile) = lighting_profile(
        &a,
        "Rouge et vert",
        json!([
            {"id": "FIXED", "zoneType": "ZONE_PRIMARY", "fixedParams": {"color": {"hex": "#FF0000"}}},
            {"id": "BREATHING", "zoneType": "ZONE_BRANDING",
             "breathingParams": {"color": {"hex": "#00FF00"}, "periodInMs": 3000, "intensity": 100}}
        ]),
    )
    .await;
    let path = format!("/onboard_profiles/{DEV}/profile");
    set(&a, &path, json!({"onboardSlotId": "PROFILE_3", "profileId": profile})).await;

    let entry = slot_entry(&get(&a, &format!("/onboard_profiles/{DEV}/profiles")).await, "PROFILE_3");
    let effects = entry["lighting"]["effects"].as_array().unwrap();
    let of = |zone: &str| effects.iter().find(|e| e["zoneType"] == zone).cloned().unwrap();
    assert_eq!(of("ZONE_PRIMARY")["id"], "FIXED", "{entry}");
    assert_eq!(of("ZONE_BRANDING")["id"], "BREATHING", "{entry}");
    assert_eq!(of("ZONE_BRANDING")["breathingParams"]["periodInMs"], 3000);

    // Onboard mode on slot 3: the mouse shows what its memory holds.
    set(&a, &format!("/onboard_profiles/{DEV}/onboard_mode"), json!({"onboardMode": true})).await;
    set(&a, &format!("/onboard_profiles/{DEV}/active_profile"), json!({"onboardSlotId": "PROFILE_3"})).await;
    let shown: Vec<LedEffect> = a.sim_handle(DEV).unwrap().with(|d| {
        d.zones
            .iter()
            .map(|z| LedEffect::decode(z.effects[usize::from(z.effect_index)] as u8, &z.params))
            .collect()
    });
    assert_eq!(shown[0], LedEffect::Fixed { color: Rgb::new(255, 0, 0) });
    assert!(
        matches!(shown[1], LedEffect::Breathing { color, period_ms: 3000, .. } if color == Rgb::new(0, 255, 0)),
        "{shown:?}"
    );
    a.shutdown().await;
}

/// F-ONB-11: an effect the onboard memory cannot hold (here the software
/// COLORWAVE) is refused with G HUB's "effect too large" event, before
/// anything is written: the slot keeps what it had.
#[tokio::test]
async fn an_effect_too_large_for_the_memory_is_refused_without_writing() {
    let a = agent().await;
    let mut events = a.subscribe(&format!("/lighting/{DEV}/custom/effect/save")).unwrap();
    let (card, profile) = lighting_profile(
        &a,
        "Vague",
        json!([
            {"id": "FIXED", "zoneType": "ZONE_BRANDING", "fixedParams": {"color": {"hex": "#FF0000"}}},
            {"id": "COLORWAVE", "zoneType": "ZONE_PRIMARY", "colorwaveParams": {"periodInMs": 1000}}
        ]),
    )
    .await;
    let slots = format!("/onboard_profiles/{DEV}/profiles");
    let before = slot_entry(&get(&a, &slots).await, "PROFILE_3");
    let sim = a.sim_handle(DEV).unwrap();
    sim.with(|d| d.write_log.clear());

    let r = a
        .send(
            Verb::Set,
            &format!("/onboard_profiles/{DEV}/profile"),
            &json!({"onboardSlotId": "PROFILE_3", "profileId": profile}),
        )
        .await;
    assert_eq!(r.code(), ResultCode::InvalidArg, "{:?}", r.result);
    assert!(r.result.as_ref().unwrap().what.contains("Vague"), "{:?}", r.result);
    let event = r.payload.unwrap().to_value();
    assert_eq!(event["@type"], "type.googleapis.com/logi.protocol.software_lighting.DeviceSave.Event");
    assert_eq!(
        (&event["deviceId"], &event["effectUid"], &event["state"], &event["error"]),
        (&json!(DEV), &json!(card), &json!("FAILED"), &json!("NOT_ENOUGH_MEMORY"))
    );
    let broadcast = tokio::time::timeout(std::time::Duration::from_secs(5), events.recv()).await.unwrap().unwrap();
    assert_eq!(broadcast.payload.unwrap().to_value(), event);

    assert!(sim.with(|d| d.write_log.is_empty()), "nothing written");
    assert_eq!(slot_entry(&get(&a, &slots).await, "PROFILE_3"), before, "slot unchanged");
    a.shutdown().await;
}
