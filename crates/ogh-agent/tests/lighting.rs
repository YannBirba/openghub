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
