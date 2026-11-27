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

    let signature = device_signature(&a).await;
    let sync = set(
        &a,
        "/card",
        json!({"attribute": "SYNC_LIGHTING_SETTINGS", "syncLightingSettings": {
            "devices": {signature.clone(): "MOUSE_RGB_ZONAL"},
            "effects": [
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

/// Signature of the simulated device (`syncLightingSettings.devices` key).
async fn device_signature(a: &AgentHandle) -> String {
    get(a, "/devices/list").await["deviceInfos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["id"] == DEV)
        .unwrap()["deviceSignature"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// F-LGT-12: the renderer's own LIGHTSYNC write — `SET /assignment` on
/// `lighting_setting_sync` with the card inline — sets the profile's sync
/// card; a device missing from `devices` keeps its own lighting.
#[tokio::test]
async fn renderer_lightsync_assignment_syncs_the_listed_devices() {
    let a = agent().await;
    let firmware = set(
        &a,
        "/card",
        json!({"attribute": "FIRMWARE_LIGHTING_SETTINGS", "firmwareLightingSettings": {"effects": [
            {"id": "FIXED", "zoneType": "ZONE_PRIMARY", "fixedParams": {"color": {"hex": "#FF0000"}}}]}}),
    )
    .await;
    set(&a, "/assignment", json!({"slotId": "g502hero_lighting_setting_firmware", "cardId": firmware["id"]})).await;
    let desktop = get(&a, "/profile/active").await["id"].as_str().unwrap().to_string();
    let signature = device_signature(&a).await;
    let card = |devices: Value| {
        json!({"name": "LIGHTING_SYNC", "profileId": desktop, "attribute": "SYNC_LIGHTING_SETTINGS",
               "syncLightingSettings": {"devices": devices, "effects": [
                   {"id": "FIXED", "zoneType": "ZONE_PRIMARY", "fixedParams": {"color": {"hex": "#00FF00"}}}]}})
    };
    let profile = set(
        &a,
        "/assignment",
        json!({"profile": desktop, "slotId": "lighting_setting_sync",
               "card": card(json!({signature.clone(): "MOUSE_RGB_ZONAL"})), "updateCard": true}),
    )
    .await;
    let sync_id = profile["syncLightingCard"].as_str().unwrap().to_owned();
    assert!(!sync_id.is_empty(), "{profile}");
    assert!(
        !profile["assignments"].as_array().unwrap().iter().any(|x| x["slotId"] == "lighting_setting_sync"),
        "the sync slot is not a device assignment: {profile}"
    );
    a.reapply(DEV).await.unwrap();
    assert!(written_effects(&a).contains(&LedEffect::Fixed { color: Rgb::new(0, 255, 0) }));

    // Unsynced (the renderer deletes the device from `devices`, SET_CARD).
    let mut c = card(json!({}));
    c["id"] = json!(sync_id);
    set(&a, "/card", c).await;
    a.reapply(DEV).await.unwrap();
    let effects = written_effects(&a);
    assert!(effects.contains(&LedEffect::Fixed { color: Rgb::new(255, 0, 0) }), "{effects:?}");
    assert!(!effects.contains(&LedEffect::Fixed { color: Rgb::new(0, 255, 0) }), "{effects:?}");
    a.shutdown().await;
}

/// F-LGT-15: the overall brightness (`{value: percent / 100}`, G HUB
/// `SET_DEVICE_BRIGHTNESS`) dims the colours written to the device, and
/// is read back.
#[tokio::test]
async fn overall_brightness_dims_the_written_colours() {
    let a = agent().await;
    let card = set(
        &a,
        "/card",
        json!({"attribute": "FIRMWARE_LIGHTING_SETTINGS", "firmwareLightingSettings": {"effects": [
            {"id": "FIXED", "zoneType": "ZONE_PRIMARY", "fixedParams": {"color": {"hex": "#C86432"}}}]}}),
    )
    .await;
    set(&a, "/assignment", json!({"slotId": "g502hero_lighting_setting_firmware", "cardId": card["id"]})).await;
    a.reapply(DEV).await.unwrap();
    assert!(written_effects(&a).contains(&LedEffect::Fixed { color: Rgb::new(200, 100, 50) }));

    let path = format!("/lighting/{DEV}/brightness");
    assert_eq!(get(&a, &path).await["value"], 1, "full brightness by default");
    set(&a, &path, json!({"value": 0.5})).await;
    assert_eq!(get(&a, &path).await["value"], 0.5);
    let effects = written_effects(&a);
    assert!(effects.contains(&LedEffect::Fixed { color: Rgb::new(100, 50, 25) }), "{effects:?}");
    assert!(!effects.contains(&LedEffect::Fixed { color: Rgb::new(200, 100, 50) }), "{effects:?}");

    set(&a, &path, json!({"value": 1})).await;
    assert!(written_effects(&a).contains(&LedEffect::Fixed { color: Rgb::new(200, 100, 50) }));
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

/// F-LGT-17: G HUB's `Power.Saving` document is kept per device, and its
/// `sleep.seconds` turns the lights off after that much idle time (here a
/// simulated one), with the global F-LGT-14 setting off.
#[tokio::test]
async fn power_saving_timer_turns_the_lights_off() {
    let a = agent().await;
    let path = format!("/lighting/{DEV}/power_saving");
    // Nothing set: G HUB's empty message (conformance corpus).
    let doc = get(&a, &path).await;
    assert_eq!(doc["@type"], "type.googleapis.com/logi.protocol.firmware_lighting.Power.Saving");
    assert!(doc.get("sleep").is_none(), "{doc}");
    set(&a, &path, json!({"sleep": {"seconds": 60}, "inactivity": {"seconds": 0}, "brightness": 0})).await;
    // The renderer sends the whole document back: members are merged.
    set(&a, &path, json!({"brightness": 50})).await;
    let doc = get(&a, &path).await;
    assert_eq!(doc["sleep"]["seconds"], 60);
    assert_eq!(doc["brightness"], 50);
    assert_eq!(get(&a, "/lighting/turn_off_for_inactivity").await["enabled"], false);

    let lit = written_effects(&a);
    assert!(lit.iter().any(|e| *e != LedEffect::Off), "lit before: {lit:?}");
    let wait_for = |want_off: bool| {
        let a = &a;
        async move {
            for _ in 0..40 {
                let off = written_effects(a).iter().all(|e| *e == LedEffect::Off);
                if off == want_off {
                    return true;
                }
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            }
            false
        }
    };
    // Below the delay: stays lit.
    a.simulate_idle_time(Some(std::time::Duration::from_secs(30)));
    tokio::time::sleep(std::time::Duration::from_secs(4)).await;
    assert!(written_effects(&a).iter().any(|e| *e != LedEffect::Off), "off too early");
    // Past it: off; input again: back as before.
    a.simulate_idle_time(Some(std::time::Duration::from_secs(120)));
    assert!(wait_for(true).await, "lights not turned off");
    a.simulate_idle_time(Some(std::time::Duration::ZERO));
    assert!(wait_for(false).await, "lights not back");
    assert_eq!(written_effects(&a), lit);

    // "Never": no longer turned off.
    set(&a, &path, json!({"sleep": {"seconds": 0}})).await;
    a.simulate_idle_time(Some(std::time::Duration::from_secs(3600)));
    tokio::time::sleep(std::time::Duration::from_secs(4)).await;
    assert_eq!(written_effects(&a), lit, "never: stays lit");
    a.shutdown().await;
}

/// Colours of the simulated zones, `None` for a zone that is not FIXED.
fn fixed_colors(a: &AgentHandle) -> Vec<Option<Rgb>> {
    written_effects(a)
        .into_iter()
        .map(|e| match e {
            LedEffect::Fixed { color } => Some(color),
            _ => None,
        })
        .collect()
}

/// Distinct primary-zone colours seen over `ms` milliseconds.
async fn colors_seen(a: &AgentHandle, ms: u64) -> Vec<Rgb> {
    let mut seen: Vec<Rgb> = Vec::new();
    let end = std::time::Instant::now() + std::time::Duration::from_millis(ms);
    while std::time::Instant::now() < end {
        if let Some(Some(c)) = fixed_colors(a).first().copied() {
            if !seen.contains(&c) {
                seen.push(c);
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    seen
}

/// F-LGT-06: COLORWAVE, which the G502's firmware does not run, is
/// animated by the agent (FIXED colours written over time, both zones
/// apart on the wave); a firmware effect stops it.
#[tokio::test]
async fn software_colorwave_is_animated_then_stopped() {
    let a = agent().await;
    assert_eq!(a.software_effects_running(), 0, "nothing runs at rest");
    let card = set(
        &a,
        "/card",
        json!({"attribute": "FIRMWARE_LIGHTING_SETTINGS", "firmwareLightingSettings": {"effects": [
            {"id": "COLORWAVE", "zoneType": "ZONE_PRIMARY",
             "colorwaveParams": {"periodInMs": 1000, "intensity": 1.0, "saturation": 255}},
            {"id": "COLORWAVE", "zoneType": "ZONE_BRANDING",
             "colorwaveParams": {"periodInMs": 1000, "intensity": 1.0, "saturation": 255}}]}}),
    )
    .await;
    set(&a, "/assignment", json!({"slotId": "g502hero_lighting_setting_firmware", "cardId": card["id"]})).await;
    a.reapply(DEV).await.unwrap();
    assert_eq!(a.software_effects_running(), 1);
    let seen = colors_seen(&a, 700).await;
    assert!(seen.len() >= 5, "the colour moves: {seen:?}");
    let both = fixed_colors(&a);
    assert!(both.iter().all(Option::is_some), "FIXED frames: {both:?}");
    assert_ne!(both[0], both[1], "zones apart on the wave");
    // Applying again keeps the same animation running.
    a.reapply(DEV).await.unwrap();
    assert_eq!(a.software_effects_running(), 1);

    let fixed = set(
        &a,
        "/card",
        json!({"attribute": "FIRMWARE_LIGHTING_SETTINGS", "firmwareLightingSettings": {"effects": [
            {"id": "FIXED", "zoneType": "ZONE_PRIMARY", "fixedParams": {"color": {"hex": "#123456"}}},
            {"id": "FIXED", "zoneType": "ZONE_BRANDING", "fixedParams": {"color": {"hex": "#123456"}}}]}}),
    )
    .await;
    set(&a, "/assignment", json!({"slotId": "g502hero_lighting_setting_firmware", "cardId": fixed["id"]})).await;
    a.reapply(DEV).await.unwrap();
    assert_eq!(a.software_effects_running(), 0);
    let want = Some(Rgb::new(0x12, 0x34, 0x56));
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert_eq!(fixed_colors(&a), [want, want], "no frame after the stop");
    a.shutdown().await;
}

/// F-LGT-06 with F-LGT-17: lights off after inactivity stay off while a
/// software effect runs, and it plays again at the next input.
#[tokio::test]
async fn software_effect_pauses_while_the_lights_are_off() {
    let a = agent().await;
    let card = set(
        &a,
        "/card",
        json!({"attribute": "FIRMWARE_LIGHTING_SETTINGS", "firmwareLightingSettings": {"effects": [
            {"id": "COLORWAVE", "zoneType": "ZONE_PRIMARY", "colorwaveParams": {"periodInMs": 1000}},
            {"id": "OFF", "zoneType": "ZONE_BRANDING"}]}}),
    )
    .await;
    set(&a, "/assignment", json!({"slotId": "g502hero_lighting_setting_firmware", "cardId": card["id"]})).await;
    a.reapply(DEV).await.unwrap();
    set(&a, &format!("/lighting/{DEV}/power_saving"), json!({"sleep": {"seconds": 60}})).await;
    a.simulate_idle_time(Some(std::time::Duration::from_secs(120)));
    let mut off = false;
    for _ in 0..40 {
        if written_effects(&a).iter().all(|e| *e == LedEffect::Off) {
            off = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
    assert!(off, "lights not turned off: {:?}", written_effects(&a));
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(written_effects(&a).iter().all(|e| *e == LedEffect::Off), "an effect frame lit the zone");
    a.simulate_idle_time(Some(std::time::Duration::ZERO));
    let mut back = Vec::new();
    for _ in 0..40 {
        back = colors_seen(&a, 250).await;
        if back.len() >= 2 {
            break;
        }
    }
    assert!(back.len() >= 2, "animated again: {back:?}");
    a.shutdown().await;
}

/// F-LGT-22: an effect saved with G HUB's `SET /lighting/effect/save
/// {prefab, info}` is listed with the prefabs, read back with `info`,
/// renamed by saving its id again, and deleted.
#[tokio::test]
async fn saved_effects_round_trip() {
    let a = agent().await;
    let info = json!({"effects": [{"id": "COLORWAVE", "zoneType": "ZONE_PRIMARY",
                                   "colorwaveParams": {"periodInMs": 4000}}]});
    let saved = set(
        &a,
        "/lighting/effect/save",
        json!({"prefab": {"name": "Vague", "type": "COLORWAVE", "deviceSupport": ["MOUSE_RGB_ZONAL"]}, "info": info}),
    )
    .await;
    let id = saved["id"].as_str().unwrap().to_owned();
    assert!(!id.is_empty(), "{saved}");
    assert_eq!(saved["readOnly"], false);
    let prefabs = get(&a, "/lighting/effect/prefabs").await;
    let list = prefabs["list"].as_array().unwrap();
    assert!(list.iter().any(|p| p["id"] == id.as_str() && p["name"] == "Vague"), "{prefabs}");
    assert!(list.iter().any(|p| p["readOnly"] == true), "built-ins kept");

    let r = a.send(Verb::Get, "/lighting/effect/info", &json!({"id": id})).await;
    assert_eq!(r.code(), ResultCode::Success);
    let package = r.payload.unwrap().to_value();
    assert_eq!(package["info"], info);
    assert_eq!(package["prefab"]["name"], "Vague");
    let r = a.send(Verb::Get, "/lighting/effect/presets", &json!({"id": id})).await;
    assert_eq!(r.code(), ResultCode::Success);

    // Same id: replaced, not added.
    set(&a, "/lighting/effect/save", json!({"prefab": {"id": id, "name": "Vague 2", "type": "COLORWAVE"}, "info": info})).await;
    let n = |v: &Value| v["list"].as_array().unwrap().iter().filter(|p| p["readOnly"] == false).count();
    assert_eq!(n(&get(&a, "/lighting/effect/prefabs").await), 1);

    let r = a.send(Verb::Remove, "/lighting/effect/delete", &json!({"id": id})).await;
    assert_eq!(r.code(), ResultCode::Success, "{:?}", r.result);
    assert_eq!(n(&get(&a, "/lighting/effect/prefabs").await), 0);
    let r = a.send(Verb::Get, "/lighting/effect/info", &json!({"id": id})).await;
    assert_eq!(r.code(), ResultCode::InvalidArg, "gone");
    let r = a.send(Verb::Remove, "/lighting/effect/delete", &json!({"id": id})).await;
    assert_eq!(r.code(), ResultCode::InvalidArg);
    // Built-ins cannot be deleted.
    let builtin = get(&a, "/lighting/effect/prefabs").await["list"][0]["id"].clone();
    let r = a.send(Verb::Remove, "/lighting/effect/delete", &json!({"id": builtin})).await;
    assert_eq!(r.code(), ResultCode::InvalidArg);
    a.shutdown().await;
}

/// F-LGT-16: startup / shutdown effects (`firmware_lighting.Boot.Effect`)
/// and PC-state LIGHTSYNC (`{value}`) are kept per device, in the shapes
/// G HUB's renderer sends; the shutdown effect is shown on every zone when
/// the session ends, and PC-state LIGHTSYNC turns the lights off instead.
#[tokio::test]
async fn startup_and_shutdown_effects() {
    let a = agent().await;
    let startup = format!("/lighting/{DEV}/firmware/startup");
    let shutdown = format!("/lighting/{DEV}/firmware/shutdown");
    let pc = format!("/lighting/{DEV}/firmware/pc_shutdown");
    // G HUB's answer for the G502 HERO (conformance corpus).
    let doc = get(&a, &startup).await;
    assert_eq!(doc["@type"], "type.googleapis.com/logi.protocol.firmware_lighting.Boot.Effect");
    assert_eq!(doc["enabled"], true);
    assert_eq!(get(&a, &shutdown).await["enabled"], false);
    let doc = get(&a, &pc).await;
    assert_eq!(doc["@type"], "type.googleapis.com/logi.protocol.util.BoolValue");
    assert_eq!(doc["value"], false);

    // SET_STARTUP_EFFECT (`MU`): `{enabled, colorOne, colorTwo, intensity}`.
    set(&a, &startup, json!({"enabled": false, "colorOne": {"rgba": {"red": 1, "green": 0, "blue": 0, "alpha": 1}}, "intensity": 1})).await;
    let doc = get(&a, &startup).await;
    assert_eq!(doc["enabled"], false);
    assert_eq!(doc["colorOne"]["rgba"]["red"], 1);

    // Nothing enabled: the lighting is left as it is.
    let lit = written_effects(&a);
    assert_eq!(a.show_shutdown_effects().await, 0);
    assert_eq!(written_effects(&a), lit);

    // SET_SHUTDOWN_EFFECT (`jU`): its colour on every zone, not persisted.
    set(&a, &shutdown, json!({"enabled": true, "colorOne": {"rgba": {"red": 0, "green": 0.5, "blue": 1, "alpha": 1}}, "intensity": 1})).await;
    assert_eq!(get(&a, &shutdown).await["enabled"], true);
    assert_eq!(a.show_shutdown_effects().await, 1);
    let fixed = LedEffect::Fixed { color: Rgb::new(0, 128, 255) };
    assert!(written_effects(&a).iter().all(|e| *e == fixed), "{:?}", written_effects(&a));

    // SET_PC_STATE_SYNC: `{value}`; the lights go off with the PC.
    set(&a, &pc, json!({"value": true})).await;
    assert_eq!(get(&a, &pc).await["value"], true);
    assert_eq!(a.show_shutdown_effects().await, 1);
    assert!(written_effects(&a).iter().all(|e| *e == LedEffect::Off));

    // The agent stopping after that does not bring the lighting back.
    a.shutdown().await;
    assert!(written_effects(&a).iter().all(|e| *e == LedEffect::Off));
}

/// F-LGT-16: `session_ending` (Windows `WM_ENDSESSION`) saves the settings
/// and shows the effects from a thread outside the agent's runtime.
#[test]
fn session_end_shows_the_shutdown_effect() {
    let cfg = AgentConfig {
        input: InputBackend::Recording(RecordingSynth::new()),
        ..AgentConfig::simulated()
    };
    let a = Agent::start_in_background(cfg).unwrap();
    let pc = format!("/lighting/{DEV}/firmware/pc_shutdown");
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let r = rt.block_on(a.send(Verb::Set, &pc, &json!({"value": true})));
    assert_eq!(r.code(), ResultCode::Success, "{:?}", r.result);
    assert!(written_effects(&a).iter().any(|e| *e != LedEffect::Off));
    assert_eq!(a.session_ending(), 1);
    assert!(written_effects(&a).iter().all(|e| *e == LedEffect::Off));
}

/// F-BAT-07: with PC-state LIGHTSYNC on, the lights go off when the
/// system sleeps and show again what they showed when it wakes; off, the
/// lighting is left alone.
#[test]
fn pc_sleep_follows_pc_state_sync() {
    let cfg = AgentConfig {
        input: InputBackend::Recording(RecordingSynth::new()),
        ..AgentConfig::simulated()
    };
    let a = Agent::start_in_background(cfg).unwrap();
    let pc = format!("/lighting/{DEV}/firmware/pc_shutdown");
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let lit = written_effects(&a);
    assert!(lit.iter().any(|e| *e != LedEffect::Off));

    assert_eq!(a.suspending(), 0, "setting off: nothing changes");
    assert_eq!(written_effects(&a), lit);
    assert_eq!(a.waking(), 0);

    let r = rt.block_on(a.send(Verb::Set, &pc, &json!({"value": true})));
    assert_eq!(r.code(), ResultCode::Success, "{:?}", r.result);
    assert_eq!(a.suspending(), 1);
    assert!(written_effects(&a).iter().all(|e| *e == LedEffect::Off));
    assert_eq!(a.suspending(), 0, "already dark");
    assert_eq!(a.waking(), 1);
    assert_eq!(written_effects(&a), lit, "what the zones showed comes back");
    assert_eq!(a.waking(), 0, "nothing left to restore");
}

/// Applies `effects` (one per zone) as the device's firmware lighting card.
async fn apply_effects(a: &AgentHandle, effects: Value) {
    let card = set(
        a,
        "/card",
        json!({"attribute": "FIRMWARE_LIGHTING_SETTINGS", "firmwareLightingSettings": {"effects": effects}}),
    )
    .await;
    set(a, "/assignment", json!({"slotId": "g502hero_lighting_setting_firmware", "cardId": card["id"]})).await;
    a.reapply(DEV).await.unwrap();
}

/// F-LGT-06: RIPPLE, KITT and DECOMPOSITION (G HUB's `rippleParams`,
/// `kittParams`, `decompositionParams`) are animated by the agent on the
/// G502, whose firmware has none of them.
#[tokio::test]
async fn software_ripple_kitt_and_decomposition() {
    let a = agent().await;
    let kitt = json!({"color": {"hex": "#FF0000"}, "bgColor": {"hex": "#000000"},
                      "periodInMs": 200, "overlap": 100, "intensity": 1});
    for (id, key, params) in [
        ("KITT", "kittParams", kitt),
        ("DECOMPOSITION", "decompositionParams", json!({"periodInMs": 100, "intensity": 1})),
        ("RIPPLE", "rippleParams", json!({"color": {"hex": "#00FF00"}, "periodInMs": 4})),
    ] {
        apply_effects(
            &a,
            json!([{"id": id, "zoneType": "ZONE_PRIMARY", key: params},
                   {"id": id, "zoneType": "ZONE_BRANDING", key: params}]),
        )
        .await;
        assert_eq!(a.software_effects_running(), 1, "{id}");
        let seen = colors_seen(&a, 700).await;
        assert!(seen.len() >= 3, "{id} moves: {seen:?}");
    }
    apply_effects(&a, json!([{"id": "OFF", "zoneType": "ZONE_PRIMARY"}, {"id": "OFF", "zoneType": "ZONE_BRANDING"}])).await;
    assert_eq!(a.software_effects_running(), 0);
    a.shutdown().await;
}

/// F-LGT-08: a KEYFRAME animation (G HUB's `keyframeInfo`, the zone's
/// slot) is played by the agent: the colours of its frames, in turn.
#[tokio::test]
async fn keyframe_animation_is_played() {
    let a = agent().await;
    let frame = |hex: &str, zone: &str| json!({"curveType": "NONE", "length": 1,
        "lightingSlots": {"infoMap": {zone: {"zoneColor": {"hex": hex}}}}});
    let info = |zone: &str| json!({"direction": "CYCLE", "speed": 100, "keyframeMap": {
        "0": frame("#FF0000", zone), "1": frame("#00FF00", zone), "2": frame("#0000FF", zone)}});
    apply_effects(
        &a,
        json!([{"id": "KEYFRAME", "zoneType": "ZONE_PRIMARY", "keyframeInfo": info("ZONE_PRIMARY")},
               {"id": "KEYFRAME", "zoneType": "ZONE_BRANDING", "keyframeInfo": info("ZONE_BRANDING")}]),
    )
    .await;
    assert_eq!(a.software_effects_running(), 1);
    let seen = colors_seen(&a, 700).await;
    for c in [Rgb::new(255, 0, 0), Rgb::new(0, 255, 0), Rgb::new(0, 0, 255)] {
        assert!(seen.contains(&c), "frame colour {c:?} shown: {seen:?}");
    }
    a.shutdown().await;
}

/// F-LGT-13: `GET /lighting/viewer/state {devices}` answers G HUB's
/// `Effect.Viewer` while the agent animates the device (the zones'
/// colours under `state.deviceStates[<category>].infoMap`, the clock in
/// `state.time.milliseconds`), and G HUB's error otherwise.
#[tokio::test]
async fn viewer_state_follows_the_software_effect() {
    let a = agent().await;
    let body = json!({"devices": [DEV]});
    let ask = || a.send(Verb::Get, "/lighting/viewer/state", &body);
    let r = ask().await;
    assert_eq!(r.code(), ResultCode::InvalidArg);
    assert_eq!(r.result.unwrap().what, "Effect Viewer does not exist containing the requested device(s).");

    let wave = json!({"periodInMs": 1000, "intensity": 1.0, "saturation": 255});
    apply_effects(
        &a,
        json!([{"id": "COLORWAVE", "zoneType": "ZONE_PRIMARY", "colorwaveParams": wave},
               {"id": "FIXED", "zoneType": "ZONE_BRANDING", "fixedParams": {"color": {"hex": "#FFFFFF"}}}]),
    )
    .await;
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    let r = ask().await;
    assert_eq!(r.code(), ResultCode::Success, "{:?}", r.result);
    let v = r.payload.unwrap().to_value();
    assert_eq!(v["@type"], "type.googleapis.com/logi.protocol.software_lighting.Effect.Viewer");
    assert_eq!(v["devices"], json!([DEV]));
    assert_eq!(v["actionType"], "START");
    let category = get(&a, "/devices/list").await["deviceInfos"][0]["capabilities"]["lightingSupport"]["deviceCategory"]
        .as_str()
        .unwrap()
        .to_owned();
    let slots = &v["state"]["deviceStates"][&category];
    let info = slots["infoMap"].as_object().unwrap();
    assert_eq!(info.keys().collect::<Vec<_>>(), ["ZONE_PRIMARY"], "only the animated zone: {v}");
    assert!(info["ZONE_PRIMARY"]["zoneColor"]["rgba"].is_object(), "{v}");
    let t0 = v["state"]["time"]["milliseconds"].as_u64().unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    let later = ask().await.payload.unwrap().to_value();
    assert!(later["state"]["time"]["milliseconds"].as_u64().unwrap() > t0, "the clock runs");
    a.shutdown().await;
}

/// F-LGT-22: the G502 has no effect slots: `NO_SUCH_PATH`, as G HUB. A
/// device with 0x8071 has them, but their transfer is not known: the
/// slots are not listed, and a save answers NOT_SUPPORTED with G HUB's
/// `FAILED` event, so nothing is claimed to be on the device.
#[tokio::test]
async fn custom_effect_slots_are_refused_honestly() {
    let a = agent().await;
    let r = a.send(Verb::Get, &format!("/lighting/{DEV}/custom/effects"), &json!({})).await;
    assert_eq!(r.code(), ResultCode::NoSuchPath);
    let r = a.send(Verb::Set, &format!("/lighting/{DEV}/custom/effect/save"), &json!({"effectSlot": 0})).await;
    assert_eq!(r.code(), ResultCode::NoSuchPath);

    let id = a
        .attach_simulated_device(ogh_hid::sim::SimDevice::g502_hero().with_rgb_effects())
        .await
        .unwrap()
        .id;
    let r = a.send(Verb::Get, &format!("/lighting/{id}/custom/effects"), &json!({})).await;
    assert_eq!(r.code(), ResultCode::NotSupported);
    let path = format!("/lighting/{id}/custom/effect/save");
    let mut sub = a.subscribe("/lighting/%(id)s/custom/effect/save").unwrap();
    let r = a
        .send(Verb::Set, &path, &json!({"effectSlot": 1, "metadataInterface": {"id": "abc", "metadata": {}}}))
        .await;
    assert_eq!(r.code(), ResultCode::NotSupported, "{:?}", r.result);
    let b = tokio::time::timeout(std::time::Duration::from_secs(15), sub.recv()).await.unwrap().unwrap();
    assert_eq!(b.path, path);
    let ev = b.payload.unwrap().to_value();
    assert_eq!(ev["@type"], "type.googleapis.com/logi.protocol.software_lighting.DeviceSave.Event");
    assert_eq!((ev["deviceId"].as_str(), ev["effectUid"].as_str()), (Some(id.as_str()), Some("abc")));
    assert_eq!((ev["state"].as_str(), ev["error"].as_str()), (Some("FAILED"), Some("UNKNOWN")));
    a.shutdown().await;
}

/// Waits (≤ 10 s) until the simulated zones satisfy `want`.
async fn wait_for_zones(a: &AgentHandle, want: impl Fn(&[LedEffect]) -> bool) -> bool {
    for _ in 0..40 {
        if want(&written_effects(a)) {
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
    false
}

/// F-LGT-17: with `inactivity`, the lighting is first dimmed to
/// `brightness` (or shows the `firmwareEffects`), then goes off at `sleep`,
/// and is back as it was at the next input.
#[tokio::test]
async fn power_saving_effect_dims_then_turns_off() {
    let a = agent().await;
    let card = set(
        &a,
        "/card",
        json!({"attribute": "FIRMWARE_LIGHTING_SETTINGS", "firmwareLightingSettings": {"effects": [
            {"id": "FIXED", "zoneType": "ZONE_PRIMARY", "fixedParams": {"color": {"hex": "#C86400"}}},
            {"id": "FIXED", "zoneType": "ZONE_BRANDING", "fixedParams": {"color": {"hex": "#C86400"}}}]}}),
    )
    .await;
    set(&a, "/assignment", json!({"slotId": "g502hero_lighting_setting_firmware", "cardId": card["id"]})).await;
    a.reapply(DEV).await.unwrap();
    let lit = written_effects(&a);
    let full = LedEffect::Fixed { color: Rgb::new(0xC8, 0x64, 0x00) };
    assert_eq!(lit, [full, full]);
    let path = format!("/lighting/{DEV}/power_saving");
    set(&a, &path, json!({"inactivity": {"seconds": 60}, "brightness": 0.5, "sleep": {"seconds": 600}})).await;

    let half = LedEffect::Fixed { color: Rgb::new(0x64, 0x32, 0x00) };
    a.simulate_idle_time(Some(std::time::Duration::from_secs(30)));
    tokio::time::sleep(std::time::Duration::from_secs(4)).await;
    assert_eq!(written_effects(&a), lit, "dimmed too early");
    a.simulate_idle_time(Some(std::time::Duration::from_secs(120)));
    assert!(wait_for_zones(&a, |z| z == [half, half]).await, "not dimmed: {:?}", written_effects(&a));
    a.simulate_idle_time(Some(std::time::Duration::from_secs(900)));
    assert!(wait_for_zones(&a, |z| z.iter().all(|e| *e == LedEffect::Off)).await, "not off");
    a.simulate_idle_time(Some(std::time::Duration::ZERO));
    assert!(wait_for_zones(&a, |z| z == lit.as_slice()).await, "not back: {:?}", written_effects(&a));

    // G HUB's effect list instead: the zone it names plays it.
    set(
        &a,
        &path,
        json!({"firmwareEffects": {"effects": [{"id": "BREATHING", "zoneType": "ZONE_BRANDING",
            "breathingParams": {"color": {"hex": "#00FF00"}, "periodInMs": 4000, "intensity": 100}}]}}),
    )
    .await;
    a.simulate_idle_time(Some(std::time::Duration::from_secs(120)));
    let green = |e: &LedEffect| matches!(e, LedEffect::Breathing { color, .. } if *color == Rgb::new(0, 255, 0));
    assert!(
        wait_for_zones(&a, |z| z[0] == half && green(&z[1])).await,
        "power-saving effect not shown: {:?}",
        written_effects(&a)
    );
    a.simulate_idle_time(Some(std::time::Duration::ZERO));
    assert!(wait_for_zones(&a, |z| z == lit.as_slice()).await, "not back: {:?}", written_effects(&a));
    a.shutdown().await;
}
