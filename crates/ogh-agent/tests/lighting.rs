//! LIGHTSYNC firmware effects (F-LGT-02) and their parameters (F-LGT-03) on the
//! simulated G502 HERO.

use ogh_agent::{Agent, AgentConfig, AgentHandle, InputBackend};
use ogh_hid::features::color_led::{LedEffect, Rgb};
use ogh_input::RecordingSynth;
use ogh_protocol::{ResultCode, Verb};
use serde_json::{json, Value};

const DEV: &str = "dev00000000";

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

/// Effects actually written to the simulated zones, decoded with the same
/// code the device driver uses.
fn written_effects(a: &AgentHandle) -> Vec<LedEffect> {
    let sim = a.sim_handle(DEV).unwrap();
    let sim = sim.lock();
    sim.zones
        .iter()
        .map(|z| {
            let id = z.effects[usize::from(z.effect_index)] as u8;
            LedEffect::decode(id, &z.params)
        })
        .collect()
}

#[tokio::test]
async fn firmware_effects_and_their_parameters_reach_the_device() {
    let a = agent().await;
    let card = set(
        &a,
        "/card",
        json!({"attribute": "FIRMWARE_LIGHTING_SETTINGS", "firmwareLightingSettings": {"effects": [
            {"id": "CYCLE", "zoneType": "ZONE_PRIMARY", "cycleParams": {"periodInMs": 4000, "intensity": 80}},
            {"id": "BREATHING", "zoneType": "ZONE_BRANDING",
             "breathingParams": {"color": {"hex": "#FF0000"}, "periodInMs": 2000, "intensity": 100}}]}}),
    )
    .await;
    set(&a, "/assignment", json!({"slotId": "g502hero_lighting_setting_firmware", "cardId": card["id"]})).await;
    a.reapply(DEV).await.unwrap();
    let effects = written_effects(&a);
    assert!(effects.contains(&LedEffect::Cycle { period_ms: 4000, intensity: 80 }), "{effects:?}");
    assert!(
        effects.contains(&LedEffect::Breathing {
            color: Rgb::new(0xFF, 0, 0),
            period_ms: 2000,
            waveform: 0,
            intensity: 100,
        }),
        "{effects:?}"
    );

    let card = set(
        &a,
        "/card",
        json!({"attribute": "FIRMWARE_LIGHTING_SETTINGS", "firmwareLightingSettings": {"effects": [
            {"id": "FIXED", "zoneType": "ZONE_PRIMARY", "fixedParams": {"color": {"hex": "#2D7D99"}}},
            {"id": "OFF", "zoneType": "ZONE_BRANDING"}]}}),
    )
    .await;
    set(&a, "/assignment", json!({"slotId": "g502hero_lighting_setting_firmware", "cardId": card["id"]})).await;
    a.reapply(DEV).await.unwrap();
    let effects = written_effects(&a);
    assert!(effects.contains(&LedEffect::Fixed { color: Rgb::new(0x2D, 0x7D, 0x99) }), "{effects:?}");
    assert!(effects.contains(&LedEffect::Off), "{effects:?}");
    a.shutdown().await;
}

/// Reads the profile `id` as `GET /profiles` lists it.
async fn profile_entry(a: &AgentHandle, id: &str) -> Value {
    get(a, "/profiles").await["profiles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == id)
        .cloned()
        .unwrap()
}

/// F-LGT-12: a profile's LIGHTSYNC card replaces the device's lighting
/// effects; clearing it brings the firmware card back.
#[tokio::test]
async fn lightsync_card_replaces_the_firmware_effects_of_the_profile() {
    let a = agent().await;
    let firmware = set(
        &a,
        "/card",
        json!({"attribute": "FIRMWARE_LIGHTING_SETTINGS", "firmwareLightingSettings": {"effects": [
            {"id": "FIXED", "zoneType": "ZONE_PRIMARY", "fixedParams": {"color": {"hex": "#FF0000"}}}]}}),
    )
    .await;
    set(&a, "/assignment", json!({"slotId": "g502hero_lighting_setting_firmware", "cardId": firmware["id"]})).await;
    a.reapply(DEV).await.unwrap();
    assert!(written_effects(&a).contains(&LedEffect::Fixed { color: Rgb::new(255, 0, 0) }));

    let sync = set(
        &a,
        "/card",
        json!({"attribute": "SYNC_LIGHTING_SETTINGS", "syncLightingSettings": {"effects": [
            {"id": "CYCLE", "zoneType": "ZONE_PRIMARY", "cycleParams": {"periodInMs": 3000, "intensity": 50}},
            {"id": "FIXED", "zoneType": "ZONE_BRANDING", "fixedParams": {"color": {"hex": "#2D7D99"}}}]}}),
    )
    .await;
    let desktop = get(&a, "/profile/active").await["id"].as_str().unwrap().to_string();
    let mut entry = profile_entry(&a, &desktop).await;
    entry["syncLightingCard"] = sync["id"].clone();
    set(&a, "/profile", entry).await;
    a.reapply(DEV).await.unwrap();
    let effects = written_effects(&a);
    assert!(effects.contains(&LedEffect::Cycle { period_ms: 3000, intensity: 50 }), "{effects:?}");
    assert!(effects.contains(&LedEffect::Fixed { color: Rgb::new(0x2D, 0x7D, 0x99) }), "{effects:?}");
    assert!(!effects.contains(&LedEffect::Fixed { color: Rgb::new(255, 0, 0) }), "firmware red is replaced: {effects:?}");

    let mut entry = profile_entry(&a, &desktop).await;
    entry["syncLightingCard"] = json!("");
    set(&a, "/profile", entry).await;
    a.reapply(DEV).await.unwrap();
    assert!(written_effects(&a).contains(&LedEffect::Fixed { color: Rgb::new(255, 0, 0) }));
    a.shutdown().await;
}

/// F-LGT-05: the four built-in palettes are listed and read-only; only the
/// custom palette takes a new value, and it is kept.
#[tokio::test]
async fn built_in_palettes_are_read_only_and_custom_is_kept() {
    let a = agent().await;
    let mono_before = get(&a, "/lighting/palette/mono").await;
    assert!(!mono_before["colors"].as_array().unwrap().is_empty());
    let r = a.send(Verb::Set, "/lighting/palette/mono", &json!({"colors": [{"hex": "#000000"}]})).await;
    assert_eq!(r.code(), ResultCode::InvalidArg, "mono refuses a SET: {:?}", r.result);
    assert_eq!(get(&a, "/lighting/palette/mono").await, mono_before, "mono is not changed by a SET");

    set(&a, "/lighting/palette/custom", json!({"colors": [{"hex": "#123456"}]})).await;
    assert_eq!(get(&a, "/lighting/palette/custom").await["colors"][0]["hex"], "#123456");
    a.shutdown().await;
}

/// F-ASG-08: the "cycle brightness" card steps the lighting through
/// 100 → 66 → 33 → 0 (off) → 100 %, on the device.
#[tokio::test]
async fn brightness_card_steps_the_lighting() {
    const CYCLE_BRIGHTNESS: &str = "0f82f693-5b78-4cf5-867e-070100000000";
    let a = agent().await;
    let card = set(
        &a,
        "/card",
        json!({"attribute": "FIRMWARE_LIGHTING_SETTINGS", "firmwareLightingSettings": {"effects": [
            {"id": "FIXED", "zoneType": "ZONE_PRIMARY", "fixedParams": {"color": {"hex": "#FFFFFF"}}},
            {"id": "FIXED", "zoneType": "ZONE_BRANDING", "fixedParams": {"color": {"hex": "#FFFFFF"}}}]}}),
    )
    .await;
    set(&a, "/assignment", json!({"slotId": "g502hero_lighting_setting_firmware", "cardId": card["id"]})).await;
    set(&a, "/assignment", json!({"slotId": "g502hero_g4_m1", "cardId": CYCLE_BRIGHTNESS})).await;
    a.reapply(DEV).await.unwrap();
    let sim = a.sim_handle(DEV).unwrap();
    let grey = |v: u8| LedEffect::Fixed { color: ogh_hid::features::color_led::Rgb::new(v, v, v) };
    for want in [grey(168), grey(84), LedEffect::Off, grey(255)] {
        sim.press_button(3);
        sim.release_button(3);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while written_effects(&a)[0] != want && std::time::Instant::now() < deadline {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        assert_eq!(written_effects(&a), [want, want]);
    }
    a.shutdown().await;
}
