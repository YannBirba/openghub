//! G HUB's advanced lighting effects on the simulated G502 HERO, with a
//! simulated screen and sound: screen sampler (F-LGT-09), audio
//! visualizer (F-LGT-10), starlight and echo press (F-LGT-11), and the
//! lighting state routes (F-LGT-25).

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ogh_agent::capture::{AudioSource, CaptureSources, Run, ScreenSource};
use ogh_agent::{Agent, AgentConfig, AgentHandle, InputBackend};
use ogh_hid::features::color_led::{LedEffect, Rgb};
use ogh_input::RecordingSynth;
use ogh_protocol::{ResultCode, Verb};
use serde_json::{json, Value};

const DEV: &str = "dev00000000";
const WAIT: Duration = Duration::from_secs(15);

/// A screen whose left half is red and right half blue.
struct Halves;

impl ScreenSource for Halves {
    fn size(&self) -> (u32, u32) {
        (640, 360)
    }
    fn read(&mut self, runs: &[Run], each: &mut dyn FnMut(usize, &[u8])) -> Result<bool, String> {
        let mut row = [0u8; 640 * 4];
        for (i, r) in runs.iter().enumerate() {
            for (k, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                *px = if k < 320 { [0, 0, 255, 0] } else { [255, 0, 0, 0] };
            }
            each(i, &row[r.x0 as usize * 4..r.x1 as usize * 4]);
        }
        Ok(true)
    }
}

/// A 100 Hz tone at half scale.
struct Tone(u64);

impl AudioSource for Tone {
    fn sample_rate(&self) -> u32 {
        48_000
    }
    fn read(&mut self, out: &mut [f32]) -> Result<usize, String> {
        std::thread::sleep(Duration::from_millis(10));
        let n = out.len().min(480);
        for o in &mut out[..n] {
            *o = 0.5 * (std::f32::consts::TAU * 100.0 * self.0 as f32 / 48_000.0).sin();
            self.0 += 1;
        }
        Ok(n)
    }
}

async fn agent(capture: CaptureSources) -> AgentHandle {
    let cfg = AgentConfig { input: InputBackend::Recording(RecordingSynth::new()), capture, ..AgentConfig::simulated() };
    Agent::start(cfg).await.unwrap()
}

fn simulated() -> CaptureSources {
    CaptureSources {
        screen: Some(Arc::new(|| Ok(Box::new(Halves) as Box<dyn ScreenSource>))),
        audio: Some(Arc::new(|| Ok(Box::new(Tone(0)) as Box<dyn AudioSource>))),
    }
}

async fn send(a: &AgentHandle, verb: Verb, path: &str, payload: Value) -> (ResultCode, Value) {
    let r = a.send(verb, path, &payload).await;
    (r.code(), r.payload.map(|p| p.to_value()).unwrap_or(Value::Null))
}

async fn apply_effects(a: &AgentHandle, effects: Value) {
    let (code, card) = send(
        a,
        Verb::Set,
        "/card",
        json!({"attribute": "FIRMWARE_LIGHTING_SETTINGS", "firmwareLightingSettings": {"effects": effects}}),
    )
    .await;
    assert_eq!(code, ResultCode::Success);
    let (code, _) = send(
        a,
        Verb::Set,
        "/assignment",
        json!({"slotId": "g502hero_lighting_setting_firmware", "cardId": card["id"]}),
    )
    .await;
    assert_eq!(code, ResultCode::Success);
    a.reapply(DEV).await.unwrap();
}

/// FIXED colours written to the simulated zones.
fn colors(a: &AgentHandle) -> Vec<Option<Rgb>> {
    let sim = a.sim_handle(DEV).unwrap();
    let sim = sim.lock();
    sim.zones
        .iter()
        .map(|z| match LedEffect::decode(z.effects[usize::from(z.effect_index)] as u8, &z.params) {
            LedEffect::Fixed { color } => Some(color),
            _ => None,
        })
        .collect()
}

async fn until(what: &str, mut f: impl FnMut() -> bool) {
    let end = Instant::now() + WAIT;
    while !f() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn screen_sampler_follows_the_regions_then_stops_capturing() {
    let a = agent(simulated()).await;
    assert_eq!(a.capture_running(), (false, false), "no capture at rest");
    let meta = json!({"colorBoost": 0, "smoothing": false, "frequency": 30});
    apply_effects(
        &a,
        json!([
            {"id": "SCREEN_SAMPLER", "zoneType": "ZONE_PRIMARY", "screenSamplerMetadata": meta,
             "screenSamplerRegion": {"id": "l", "name": "Left", "left": 0, "top": 0, "right": 0.5, "bottom": 0}},
            {"id": "SCREEN_SAMPLER", "zoneType": "ZONE_BRANDING", "screenSamplerMetadata": meta,
             "screenSamplerRegion": {"id": "r", "name": "Right", "left": 0.5, "top": 0.25, "right": 0, "bottom": 0.25}},
        ]),
    )
    .await;
    assert_eq!(a.capture_running(), (true, false));
    let (red, blue) = (Some(Rgb::new(255, 0, 0)), Some(Rgb::new(0, 0, 255)));
    until("sampled colours", || colors(&a) == [red, blue]).await;
    let (_, mode) = send(&a, Verb::Get, &format!("/lighting/{DEV}/mode"), json!({})).await;
    assert_eq!(mode["control"], "SOFTWARE");

    apply_effects(
        &a,
        json!([{"id": "FIXED", "zoneType": "ZONE_PRIMARY", "fixedParams": {"color": {"hex": "#010203"}}},
               {"id": "FIXED", "zoneType": "ZONE_BRANDING", "fixedParams": {"color": {"hex": "#010203"}}}]),
    )
    .await;
    until("capture stopped", || a.capture_running() == (false, false)).await;
    let (_, mode) = send(&a, Verb::Get, &format!("/lighting/{DEV}/mode"), json!({})).await;
    assert_eq!(mode, json!({"@type": "type.googleapis.com/logi.protocol.lighting_support.Lighting.Mode",
                            "control": "FIRMWARE", "enabled": true, "sources": ["PROFILE"]}));
    a.shutdown().await;
}

/// A screen of one colour (`0x00RRGGBB`), changed by the test.
struct Flat(Arc<AtomicU32>);

impl ScreenSource for Flat {
    fn size(&self) -> (u32, u32) {
        (640, 360)
    }
    fn read(&mut self, runs: &[Run], each: &mut dyn FnMut(usize, &[u8])) -> Result<bool, String> {
        let [_, r, g, b] = self.0.load(Ordering::Relaxed).to_be_bytes();
        let row = [[b, g, r, 0]; 640];
        for (i, run) in runs.iter().enumerate() {
            each(i, row[run.x0 as usize..run.x1 as usize].as_flattened());
        }
        Ok(true)
    }
}

/// F-LGT-09 with F-LGT-17: while the lights are off after inactivity a
/// screen sampler writes no frame and gives its capture back; it samples
/// again when they come back.
#[tokio::test]
async fn screen_sampler_lets_the_capture_go_while_the_lights_are_off() {
    let screen = Arc::new(AtomicU32::new(0xFF0000));
    let shared = screen.clone();
    let a = agent(CaptureSources {
        screen: Some(Arc::new(move || Ok(Box::new(Flat(shared.clone())) as Box<dyn ScreenSource>))),
        audio: None,
    })
    .await;
    let meta = json!({"colorBoost": 0, "smoothing": false, "frequency": 30});
    let region = json!({"id": "all", "name": "All", "left": 0, "top": 0, "right": 0, "bottom": 0});
    apply_effects(
        &a,
        json!([
            {"id": "SCREEN_SAMPLER", "zoneType": "ZONE_PRIMARY", "screenSamplerMetadata": meta, "screenSamplerRegion": region},
            {"id": "SCREEN_SAMPLER", "zoneType": "ZONE_BRANDING", "screenSamplerMetadata": meta, "screenSamplerRegion": region},
        ]),
    )
    .await;
    let red = Some(Rgb::new(255, 0, 0));
    until("sampled colours", || colors(&a) == [red, red]).await;

    let (code, _) = send(&a, Verb::Set, &format!("/lighting/{DEV}/power_saving"), json!({"sleep": {"seconds": 60}})).await;
    assert_eq!(code, ResultCode::Success);
    a.simulate_idle_time(Some(Duration::from_secs(120)));
    until("lights off, capture given back", || colors(&a) == [None, None] && a.capture_running() == (false, false)).await;
    screen.store(0x00FF00, Ordering::Relaxed);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(colors(&a), [None, None], "no frame while the lights are off");
    assert_eq!(a.capture_running(), (false, false), "no capture while the lights are off");
    assert_eq!(a.software_effects_running(), 1, "the effect waits");

    a.simulate_idle_time(Some(Duration::ZERO));
    let green = Some(Rgb::new(0, 255, 0));
    until("sampled again", || colors(&a) == [green, green]).await;
    assert_eq!(a.capture_running(), (true, false));
    a.shutdown().await;
}

#[tokio::test]
async fn audio_visualizer_lights_the_bass_zone() {
    let a = agent(simulated()).await;
    let meta = json!({"colorModeFixed": {"color": {"hex": "#00FF00"}}, "backgroundColor": {"hex": "#000000"}});
    apply_effects(
        &a,
        json!([{"id": "AUDIO_VISUALIZER", "zoneType": "ZONE_PRIMARY", "audioVisualizerMetadata": meta},
               {"id": "AUDIO_VISUALIZER", "zoneType": "ZONE_BRANDING", "audioVisualizerMetadata": meta}]),
    )
    .await;
    assert_eq!(a.capture_running(), (false, true));
    // 100 Hz is in the first zone's half of 16 Hz – 10 kHz (log scale).
    until("bass zone lit", || {
        let c = colors(&a);
        matches!((c[0], c[1]), (Some(bass), Some(high)) if bass.g > 200 && high.g < 60)
    })
    .await;
    apply_effects(&a, json!([{"id": "OFF", "zoneType": "ZONE_PRIMARY"}, {"id": "OFF", "zoneType": "ZONE_BRANDING"}])).await;
    until("capture stopped", || a.capture_running() == (false, false)).await;
    a.shutdown().await;
}

#[tokio::test]
async fn starlight_twinkles_and_echo_press_answers_the_buttons() {
    let a = agent(simulated()).await;
    let stars = json!({"skyColor": {"hex": "#000000"}, "starColor": {"hex": "#FFFFFF"}, "starCount": 100, "speed": 200});
    apply_effects(
        &a,
        json!([{"id": "STARLIGHT", "zoneType": "ZONE_PRIMARY", "starlightMetadata": stars},
               {"id": "STARLIGHT", "zoneType": "ZONE_BRANDING", "starlightMetadata": stars}]),
    )
    .await;
    let mut seen = Vec::new();
    until("stars twinkle", || {
        if let Some(c) = colors(&a)[0] {
            if !seen.contains(&c) {
                seen.push(c);
            }
        }
        seen.len() >= 4
    })
    .await;
    assert_eq!(a.capture_running(), (false, false), "starlight needs no capture");

    let echo = json!({"restColor": {"hex": "#000040"}, "echoColor": {"hex": "#FF0000"}, "speed": 1000});
    apply_effects(
        &a,
        json!([{"id": "ECHO_PRESS", "zoneType": "ZONE_PRIMARY", "echoPressMetadata": echo},
               {"id": "ECHO_PRESS", "zoneType": "ZONE_BRANDING", "echoPressMetadata": echo}]),
    )
    .await;
    let rest = Some(Rgb::new(0, 0, 0x40));
    until("rest colour", || colors(&a) == [rest, rest]).await;
    let sim = a.sim_handle(DEV).unwrap();
    sim.press_button(0);
    sim.release_button(0);
    until("echo", || colors(&a)[0].is_some_and(|c| c.r > 128)).await;
    until("back to rest", || colors(&a) == [rest, rest]).await;
    a.shutdown().await;
}

#[tokio::test]
async fn lighting_state_routes() {
    let a = agent(simulated()).await;
    // The G502 has neither a master switch nor a keep-alive signal.
    let (code, _) = send(&a, Verb::Set, &format!("/lighting/{DEV}/keep_alive"), json!({"value": true})).await;
    assert_eq!(code, ResultCode::NoSuchPath);
    let (code, _) = send(&a, Verb::Subscribe, &format!("/lighting/{DEV}/master_switch_on"), json!({})).await;
    assert_eq!(code, ResultCode::Success, "subscription accepted, as G HUB");
    let (code, _) = send(&a, Verb::Set, &format!("/lighting/{DEV}/mode/wake"), json!({})).await;
    assert_eq!(code, ResultCode::Success);
    let (code, _) = send(&a, Verb::Get, "/lighting/dev99999999/mode", json!({})).await;
    assert_ne!(code, ResultCode::Success);

    // F-LGT-09: the region editor's picture.
    let (code, preview) = send(&a, Verb::Set, "/lighting/screen_sampler/refresh_preview", json!({})).await;
    assert_eq!(code, ResultCode::Success, "{preview}");
    assert_eq!(preview["@type"], "type.googleapis.com/logi.protocol.software_lighting.ScreenSamplerEffect.Preview");
    let url = preview["url"].as_str().unwrap();
    let path = url.strip_prefix("file://").unwrap();
    #[cfg(windows)]
    let path = path.trim_start_matches('/');
    let file = std::fs::read(path).unwrap();
    assert_eq!(&file[..2], b"BM");
    a.shutdown().await;

    let none = CaptureSources { screen: Some(Arc::new(|| Err("no display".into()))), audio: None };
    let a = agent(none).await;
    let (code, _) = send(&a, Verb::Set, "/lighting/screen_sampler/refresh_preview", json!({})).await;
    assert_eq!(code, ResultCode::NotSupported, "refused without a screen");
    a.shutdown().await;
}
