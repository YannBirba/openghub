//! Software lighting effects (F-LGT-06): their parameters read from a
//! zone's effect, and the colour each zone shows over time.
//!
//! Shared by the agent, which writes these colours to the device frame by
//! frame, and the UI, which previews them on the device picture (F-LGT-13):
//! both call [`color_at`], so the preview is what the device shows.
//!
//! Parameter blocks from G HUB (`firmware_lighting.*.Params` in
//! `lghub_agent.exe`, defaults and slider ranges in the renderer):
//! * `cycleParams {periodInMs, intensity, saturation}` (`CYCLE`,
//!   `COLOR_CYCLE_S`), `breathingParams {color, periodInMs, intensity}`,
//!   `colorwaveParams {periodInMs, direction, intensity, saturation}`;
//! * `rippleParams {color, periodInMs, saturation}` (`RIPPLE`, `RIPPLE_S`;
//!   rate 2–200, default 20);
//! * `kittParams {color, bgColor, periodInMs, overlap, intensity}`
//!   (period default 5000, overlap 1–100 %, default 100);
//! * `decompositionParams {periodInMs, intensity}` (period default 5000);
//! * `KEYFRAME`'s `keyframeInfo` (F-LGT-08): see [`crate::lighting_keyframe`].
//!
//! `intensity` is a 0–1 ratio (G HUB) or a percent above 1 (older cards of
//! Open G HUB);
//! `saturation` is 0–255. Proto3 zeros mean "absent".
//!
//! Wave shapes follow the renderer's previews (`resources/app.asar`):
//! * KITT: `kitt-animation-<led> linear alternate infinite (3 × period)`:
//!   the colour sweeps over the LEDs and back (`6 × period` a round trip),
//!   each LED lit at its place and back to `bgColor` half an LED away, the
//!   slope widened by `overlap` (`0.083 × overlap` % on 3 LEDs);
//! * DECOMPOSITION: `color-decomp-animation-<led> linear infinite
//!   (9 × period)`: six segments; in each, every LED flashes one pure hue
//!   (aqua, blue, magenta, red, yellow, lime, 60° apart from one LED to the
//!   next), the middle LED early and held, the outer ones late.
//!
//! HYPOTHESIS: the renderer only draws 3 LEDs; the shapes are spread over
//! any number of zones (KITT peaks evenly placed, DECOMPOSITION's "middle"
//! envelope on odd ranks). RIPPLE has no renderer preview (it reacts to
//! keys on keyboards): here a ring of `color` leaves the middle of the
//! device every `100 × periodInMs`.

use serde_json::Value;

use crate::lighting_adv::{
    self, audio_color, echo_color, starlight_color, AudioVisualizer, EchoPress, ScreenSampler, Starlight,
};
use crate::lighting_keyframe::{self, Keyframes};
use crate::{EffectId, LightingEffect};

/// A colour, 0–255 per channel.
pub type Rgb8 = [u8; 3];

/// Period range of every effect but RIPPLE, milliseconds.
const PERIOD_RANGE: (u32, u32) = (100, 60_000);
/// RIPPLE's rate range (G HUB's slider: 2–200), milliseconds.
const RIPPLE_RANGE: (u32, u32) = (2, 200);
/// A RIPPLE ring lasts this many periods (HYPOTHESIS).
const RIPPLE_CYCLE: u64 = 100;
/// Half width of a RIPPLE ring, in device widths (HYPOTHESIS).
const RIPPLE_WIDTH: f32 = 0.5;

/// A software effect with its parameters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SoftEffect {
    /// Hue cycle, every zone the same colour.
    Cycle {
        /// Period, ms.
        period_ms: u32,
        /// Brightness, percent.
        intensity: u8,
        /// Saturation 0–255.
        saturation: u8,
    },
    /// One colour fading in and out.
    Breathing {
        /// Colour.
        color: Rgb8,
        /// Period, ms.
        period_ms: u32,
        /// Brightness, percent.
        intensity: u8,
    },
    /// Hue cycle shifted along the zones.
    Colorwave {
        /// Period, ms.
        period_ms: u32,
        /// Brightness, percent.
        intensity: u8,
        /// Saturation 0–255.
        saturation: u8,
    },
    /// A ring of colour spreading from the middle of the device.
    Ripple {
        /// Colour.
        color: Rgb8,
        /// Rate, ms (2–200).
        period_ms: u32,
        /// Saturation 0–255.
        saturation: u8,
    },
    /// A light sweeping over the zones and back (scanner).
    Kitt {
        /// Colour of the light.
        color: Rgb8,
        /// Colour of the unlit zones.
        bg_color: Rgb8,
        /// Period, ms (a one-way sweep takes three).
        period_ms: u32,
        /// Spread of the light onto the neighbours, percent.
        overlap: u8,
        /// Brightness, percent.
        intensity: u8,
    },
    /// Pure hues flashing zone by zone.
    Decomposition {
        /// Period, ms (the whole sequence takes nine).
        period_ms: u32,
        /// Brightness, percent.
        intensity: u8,
    },
    /// Stars twinkling on a sky (F-LGT-11).
    Starlight(Starlight),
    /// An echo of each key / button press (F-LGT-11): needs the presses,
    /// see [`SoftEffect::input`].
    EchoPress(EchoPress),
    /// The average colour of a screen region (F-LGT-09).
    ScreenSampler(ScreenSampler),
    /// The system sound (F-LGT-10).
    AudioVisualizer(AudioVisualizer),
    /// Frames of colours (F-LGT-08).
    Keyframe(Keyframes),
}

/// What an effect needs besides the clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    /// Nothing: a function of time.
    Clock,
    /// The time since the last press.
    Press,
    /// Screen colours.
    Screen,
    /// Sound levels.
    Audio,
}

/// Member `key` of a parameter block.
fn num<'a>(params: Option<&'a Value>, key: &str) -> Option<&'a Value> {
    params?.get(key)
}

fn period(v: Option<&Value>, default: u32, (min, max): (u32, u32)) -> u32 {
    match v.and_then(Value::as_f64) {
        Some(ms) if ms >= 1.0 => (ms as u32).clamp(min, max),
        _ => default,
    }
}

/// Brightness percent: up to 1 a ratio (G HUB's, its default `1`
/// included: the renderer shows `round(100 × intensity)`), above a percent
/// (Open G HUB's cards, 1–100); 0 or absent is 100 % (protobuf zero).
fn percent(v: Option<&Value>) -> u8 {
    match crate::lighting::intensity_percent(v.and_then(Value::as_f64).unwrap_or(0.0)) {
        0 => 100,
        pct => pct,
    }
}

/// Saturation 0–255; 0 or absent is full (protobuf zero).
fn saturation(v: Option<&Value>) -> u8 {
    match v.and_then(Value::as_u64) {
        Some(s) if s > 0 => s.min(255) as u8,
        _ => 255,
    }
}

/// Colour member `key` (`{hex}` or `{rgba}`), `default` when absent.
fn color(params: Option<&Value>, key: &str, default: Rgb8) -> Rgb8 {
    num(params, key)
        .and_then(|c| <crate::Color as serde::Deserialize>::deserialize(c).ok())
        .and_then(|c| c.to_rgb8())
        .unwrap_or(default)
}

/// Parameter block `key` of an effect (typed blocks are turned back into
/// JSON, unknown ones come from `extra`).
fn block(e: &LightingEffect, key: &str) -> Option<Value> {
    match key {
        "cycleParams" => e
            .cycle_params
            .as_ref()
            .and_then(|p| serde_json::to_value(p).ok()),
        "breathingParams" => e
            .breathing_params
            .as_ref()
            .and_then(|p| serde_json::to_value(p).ok()),
        _ => e.extra.get(key).cloned(),
    }
}

impl SoftEffect {
    /// The animation of `e`, `None` for an effect that does not move
    /// (`OFF`, `FIXED`) or is not known.
    pub fn of(e: &LightingEffect) -> Option<Self> {
        let hue = |key: &str| {
            let p = block(e, key);
            let p = p.as_ref();
            (
                period(num(p, "periodInMs"), 10_000, PERIOD_RANGE),
                percent(num(p, "intensity")),
                saturation(num(p, "saturation")),
            )
        };
        let id = match &e.id {
            EffectId::Cycle => "CYCLE",
            EffectId::Breathing => "BREATHING",
            EffectId::Unknown(id) => id.as_str(),
            EffectId::Off | EffectId::Fixed => return None,
        };
        Some(match id {
            "CYCLE" | "COLOR_CYCLE_S" => {
                let (period_ms, intensity, saturation) = hue("cycleParams");
                Self::Cycle {
                    period_ms,
                    intensity,
                    saturation,
                }
            }
            "COLORWAVE" | "COLORWAVE_S" => {
                let (period_ms, intensity, saturation) = hue("colorwaveParams");
                Self::Colorwave {
                    period_ms,
                    intensity,
                    saturation,
                }
            }
            "BREATHING" => {
                let p = block(e, "breathingParams");
                let p = p.as_ref();
                Self::Breathing {
                    color: color(p, "color", [255; 3]),
                    period_ms: period(num(p, "periodInMs"), 4_000, PERIOD_RANGE),
                    intensity: percent(num(p, "intensity")),
                }
            }
            "RIPPLE" | "RIPPLE_S" => {
                let p = block(e, "rippleParams");
                let p = p.as_ref();
                Self::Ripple {
                    color: color(p, "color", [255; 3]),
                    period_ms: period(num(p, "periodInMs"), 20, RIPPLE_RANGE),
                    saturation: saturation(num(p, "saturation")),
                }
            }
            "KITT" => {
                let p = block(e, "kittParams");
                let p = p.as_ref();
                let overlap = num(p, "overlap").and_then(Value::as_f64).unwrap_or(0.0);
                Self::Kitt {
                    color: color(p, "color", [255; 3]),
                    bg_color: color(p, "bgColor", [0; 3]),
                    period_ms: period(num(p, "periodInMs"), 5_000, PERIOD_RANGE),
                    // G HUB's slider is 1–100; 0 is the proto3 "absent".
                    overlap: if overlap >= 1.0 {
                        overlap.min(100.0) as u8
                    } else {
                        100
                    },
                    intensity: percent(num(p, "intensity")),
                }
            }
            lighting_adv::STARLIGHT => {
                Self::Starlight(Starlight::of(block(e, lighting_adv::STARLIGHT_METADATA).as_ref()))
            }
            lighting_adv::ECHO_PRESS => {
                Self::EchoPress(EchoPress::of(block(e, lighting_adv::ECHO_PRESS_METADATA).as_ref()))
            }
            lighting_adv::SCREEN_SAMPLER => Self::ScreenSampler(ScreenSampler::of(
                block(e, lighting_adv::SCREEN_SAMPLER_METADATA).as_ref(),
                block(e, lighting_adv::SCREEN_SAMPLER_REGION).as_ref(),
            )),
            lighting_adv::AUDIO_VISUALIZER => Self::AudioVisualizer(AudioVisualizer::of(
                block(e, lighting_adv::AUDIO_VISUALIZER_METADATA).as_ref(),
            )),
            lighting_keyframe::KEYFRAME => Self::Keyframe(Keyframes::of(
                block(e, lighting_keyframe::KEYFRAME_INFO).as_ref(),
                block(e, lighting_keyframe::KEYFRAME_METADATA).as_ref(),
                e.zone_type.as_str(),
            )),
            "DECOMPOSITION" => {
                // The renderer's summary reads the rate from `cycleParams`.
                let p = block(e, "decompositionParams").or_else(|| block(e, "cycleParams"));
                let p = p.as_ref();
                Self::Decomposition {
                    period_ms: period(num(p, "periodInMs"), 5_000, PERIOD_RANGE),
                    intensity: percent(num(p, "intensity")),
                }
            }
            _ => return None,
        })
    }

    /// Time after which the animation repeats, ms.
    pub fn cycle_ms(&self) -> u64 {
        match *self {
            Self::Cycle { period_ms, .. }
            | Self::Colorwave { period_ms, .. }
            | Self::Breathing { period_ms, .. } => u64::from(period_ms),
            Self::Ripple { period_ms, .. } => u64::from(period_ms) * RIPPLE_CYCLE,
            Self::Kitt { period_ms, .. } => u64::from(period_ms) * 6,
            Self::Decomposition { period_ms, .. } => u64::from(period_ms) * 9,
            // Stars never repeat; a preview loops over sixteen lives.
            Self::Starlight(s) => u64::from(s.speed_ms) * 16,
            Self::EchoPress(e) => u64::from(e.speed_ms),
            Self::ScreenSampler(_) | Self::AudioVisualizer(_) => 1_000,
            Self::Keyframe(k) => k.cycle_ms(),
        }
    }

    /// What the effect follows besides the clock.
    pub fn input(&self) -> Input {
        match self {
            Self::EchoPress(_) => Input::Press,
            Self::ScreenSampler(_) => Input::Screen,
            Self::AudioVisualizer(_) => Input::Audio,
            _ => Input::Clock,
        }
    }

    /// A time showing the effect lit, for a still picture (reduced
    /// motion), ms.
    pub fn still_ms(&self) -> u64 {
        let cycle = self.cycle_ms();
        match self {
            Self::Breathing { .. } => cycle / 2,
            // The light in the middle; every LED at its peak.
            Self::Kitt { .. } => cycle / 4,
            Self::Decomposition { .. } => cycle / 9,
            Self::Ripple { .. } => cycle / 6,
            Self::Starlight(s) => u64::from(s.speed_ms) / 2,
            Self::Cycle { .. }
            | Self::Colorwave { .. }
            | Self::EchoPress(_)
            | Self::ScreenSampler(_)
            | Self::AudioVisualizer(_)
            | Self::Keyframe(_) => 0,
        }
    }
}

/// HSV (all in 0..1) to RGB.
fn hsv(h: f32, s: f32, v: f32) -> [f32; 3] {
    let h = h.rem_euclid(1.0) * 6.0;
    let c = v * s;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [r + m, g + m, b + m]
}

fn unit(c: Rgb8) -> [f32; 3] {
    c.map(|v| f32::from(v) / 255.0)
}

fn quantize(c: [f32; 3], scale: f32) -> Rgb8 {
    c.map(|v| (v * scale * 255.0).round().clamp(0.0, 255.0) as u8)
}

fn mix(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * k,
        a[1] + (b[1] - a[1]) * k,
        a[2] + (b[2] - a[2]) * k,
    ]
}

/// `c` with its saturation scaled by `s` (0..1), value kept.
fn desaturate(c: [f32; 3], s: f32) -> [f32; 3] {
    let v = c[0].max(c[1]).max(c[2]);
    c.map(|x| v + (x - v) * s)
}

/// Position (0..1) of `t_ms` in a cycle of `cycle_ms`.
fn phase(t_ms: u64, cycle_ms: u64) -> f32 {
    let p = cycle_ms.max(1);
    (t_ms % p) as f32 / p as f32
}

/// Middle (0..1) of zone `zone` of `zones` along the device.
fn center(zone: usize, zones: usize) -> f32 {
    (2 * zone + 1) as f32 / (2 * zones) as f32
}

/// Colour of `effect` at `t_ms` on zone `zone` of the `zones` it animates
/// (their order along the device), scaled by the overall `brightness`
/// percent.
pub fn color_at(effect: SoftEffect, t_ms: u64, zone: usize, zones: usize, brightness: u8) -> Rgb8 {
    let zones = zones.max(1);
    let zone = zone.min(zones - 1);
    let overall = f32::from(brightness.min(100)) / 100.0;
    let level = |i: u8| f32::from(i) / 100.0 * overall;
    let cycle = effect.cycle_ms();
    let x = phase(t_ms, cycle);
    match effect {
        SoftEffect::Cycle {
            intensity,
            saturation,
            ..
        } => quantize(hsv(x, f32::from(saturation) / 255.0, 1.0), level(intensity)),
        SoftEffect::Colorwave {
            intensity,
            saturation,
            ..
        } => quantize(
            hsv(
                x + zone as f32 / zones as f32,
                f32::from(saturation) / 255.0,
                1.0,
            ),
            level(intensity),
        ),
        SoftEffect::Breathing {
            color, intensity, ..
        } => {
            let wave = 0.5 - 0.5 * (x * std::f32::consts::TAU).cos();
            quantize(unit(color), wave * level(intensity))
        }
        SoftEffect::Ripple {
            color, saturation, ..
        } => {
            let d = (center(zone, zones) - 0.5).abs() * 2.0;
            let ring = x * (1.0 + RIPPLE_WIDTH);
            let lit = (1.0 - (d - ring).abs() / RIPPLE_WIDTH).clamp(0.0, 1.0);
            quantize(
                desaturate(unit(color), f32::from(saturation) / 255.0),
                lit * overall,
            )
        }
        SoftEffect::Kitt {
            color,
            bg_color,
            overlap,
            intensity,
            ..
        } => {
            // Round trip: 0 → 1 → 0 (CSS `alternate`, linear).
            let head = 1.0 - (2.0 * x - 1.0).abs();
            let reach = (1.0 + f32::from(overlap) / 200.0) / (2 * zones) as f32;
            let lit = (1.0 - (head - center(zone, zones)).abs() / reach).clamp(0.0, 1.0);
            quantize(mix(unit(bg_color), unit(color), lit), level(intensity))
        }
        SoftEffect::Decomposition { intensity, .. } => {
            // 18 steps: six segments of three.
            let step = x * 18.0;
            let segment = (step / 3.0).floor().min(5.0);
            let s = step - segment * 3.0;
            let lit = if zone % 2 == 1 {
                // Middle LED: up on the first step, held, down on the last.
                s.min(1.0).min(3.0 - s)
            } else {
                // Outer LEDs: up on the second step, down on the last.
                (s - 1.0).clamp(0.0, 1.0).min(3.0 - s)
            };
            let hue = (180.0 + 60.0 * (segment + zone as f32)) / 360.0;
            quantize(hsv(hue, 1.0, 1.0), lit.max(0.0) * level(intensity))
        }
        SoftEffect::Starlight(s) => quantize(starlight_color(&s, t_ms, zone), overall),
        // Without inputs (a still preview): the colours at rest.
        SoftEffect::EchoPress(e) => quantize(echo_color(&e, None), overall),
        SoftEffect::ScreenSampler(s) => quantize(unit(s.background), overall),
        SoftEffect::AudioVisualizer(a) => quantize(audio_color(&a, 0.0), overall),
        SoftEffect::Keyframe(k) => quantize(k.color_at(t_ms), overall),
    }
}

#[cfg(test)]
mod tests {
    use super::{color_at, SoftEffect};
    use crate::LightingEffect;
    use serde_json::json;

    fn effect(v: serde_json::Value) -> LightingEffect {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn parameters_of_each_effect() {
        let cycle = effect(
            json!({"id": "CYCLE", "zoneType": "ZONE_PRIMARY", "cycleParams": {"periodInMs": 3000}}),
        );
        assert_eq!(
            SoftEffect::of(&cycle),
            Some(SoftEffect::Cycle {
                period_ms: 3000,
                intensity: 100,
                saturation: 255
            })
        );
        let fixed = effect(json!({"id": "FIXED", "zoneType": "ZONE_PRIMARY"}));
        assert_eq!(SoftEffect::of(&fixed), None, "FIXED is never animated");
        let wave = effect(json!({"id": "COLORWAVE", "zoneType": "ZONE_PRIMARY",
            "colorwaveParams": {"periodInMs": 5000, "intensity": 0.5, "saturation": 128}}));
        assert_eq!(
            SoftEffect::of(&wave),
            Some(SoftEffect::Colorwave {
                period_ms: 5000,
                intensity: 50,
                saturation: 128
            })
        );
        assert_eq!(
            SoftEffect::of(&effect(
                json!({"id": "SNIPE_PULSE_CP", "zoneType": "ZONE_PRIMARY"})
            )),
            None
        );
        // F-LGT-08: the zone's frames of G HUB's `keyframeInfo`.
        let frames = effect(json!({"id": "KEYFRAME", "zoneType": "ZONE_PRIMARY", "keyframeInfo": {
            "speed": 100, "keyframeMap": {
                "0": {"length": 5, "lightingSlots": {"infoMap": {"ZONE_PRIMARY": {"zoneColor": {"hex": "#FF0000"}}}}},
                "1": {"length": 5, "lightingSlots": {"infoMap": {"ZONE_PRIMARY": {"zoneColor": {"hex": "#0000FF"}}}}}}}}));
        let Some(k @ SoftEffect::Keyframe(_)) = SoftEffect::of(&frames) else { panic!("keyframe effect") };
        assert_eq!(k.cycle_ms(), 1000);
        assert_eq!(color_at(k, 250, 0, 1, 100), [128, 0, 128]);
        assert_eq!(color_at(k, 500, 0, 1, 50), [0, 0, 128], "overall brightness");

        // G HUB's defaults (renderer): RIPPLE {periodInMs: 20, color}.
        let ripple = effect(json!({"id": "RIPPLE", "zoneType": "ZONE_PRIMARY",
            "rippleParams": {"periodInMs": 20, "color": {"hex": "#00FF00"}}}));
        assert_eq!(
            SoftEffect::of(&ripple),
            Some(SoftEffect::Ripple {
                color: [0, 255, 0],
                period_ms: 20,
                saturation: 255
            })
        );
        let fast = effect(
            json!({"id": "RIPPLE_S", "zoneType": "ZONE_PRIMARY", "rippleParams": {"periodInMs": 1000}}),
        );
        assert!(
            matches!(
                SoftEffect::of(&fast),
                Some(SoftEffect::Ripple { period_ms: 200, .. })
            ),
            "slider range 2–200"
        );
        // KITT {color, bgColor, periodInMs: 5000, overlap: 100, intensity: 1}.
        let kitt = effect(
            json!({"id": "KITT", "zoneType": "ZONE_PRIMARY", "kittParams": {
            "color": {"hex": "#FF0000"}, "bgColor": {"hex": "#000010"}, "periodInMs": 5000,
            "overlap": 40, "intensity": 1}}),
        );
        assert_eq!(
            SoftEffect::of(&kitt),
            Some(SoftEffect::Kitt {
                color: [255, 0, 0],
                bg_color: [0, 0, 16],
                period_ms: 5000,
                overlap: 40,
                intensity: 100
            }),
            "G HUB's `intensity: 1` is a ratio"
        );
        let bare = effect(json!({"id": "KITT", "zoneType": "ZONE_PRIMARY"}));
        assert_eq!(
            SoftEffect::of(&bare),
            Some(SoftEffect::Kitt {
                color: [255; 3],
                bg_color: [0; 3],
                period_ms: 5000,
                overlap: 100,
                intensity: 100
            })
        );
        let decomp = effect(json!({"id": "DECOMPOSITION", "zoneType": "ZONE_PRIMARY",
            "decompositionParams": {"periodInMs": 2000, "intensity": 0.25}}));
        assert_eq!(
            SoftEffect::of(&decomp),
            Some(SoftEffect::Decomposition {
                period_ms: 2000,
                intensity: 25
            })
        );
    }

    #[test]
    fn colours_over_time() {
        let cycle = SoftEffect::Cycle {
            period_ms: 3000,
            intensity: 100,
            saturation: 255,
        };
        assert_eq!(color_at(cycle, 0, 0, 1, 100), [255, 0, 0]);
        assert_eq!(color_at(cycle, 1000, 0, 1, 100), [0, 255, 0]);
        assert_eq!(color_at(cycle, 2000, 0, 1, 100), [0, 0, 255]);
        assert_eq!(color_at(cycle, 3000, 0, 1, 100), [255, 0, 0], "periodic");
        assert_eq!(
            color_at(cycle, 1000, 0, 1, 50),
            [0, 128, 0],
            "overall brightness"
        );
        let grey = SoftEffect::Cycle {
            period_ms: 3000,
            intensity: 100,
            saturation: 0,
        };
        assert_eq!(color_at(grey, 1234, 0, 1, 100), [255, 255, 255]);

        let breathing = SoftEffect::Breathing {
            color: [200, 100, 0],
            period_ms: 2000,
            intensity: 100,
        };
        assert_eq!(color_at(breathing, 0, 0, 1, 100), [0, 0, 0]);
        assert_eq!(color_at(breathing, 1000, 0, 1, 100), [200, 100, 0]);
        assert_eq!(color_at(breathing, 500, 0, 1, 100), [100, 50, 0]);

        // The wave: the second of two zones is half a turn ahead.
        let wave = SoftEffect::Colorwave {
            period_ms: 3000,
            intensity: 100,
            saturation: 255,
        };
        assert_eq!(color_at(wave, 0, 0, 2, 100), [255, 0, 0]);
        assert_eq!(color_at(wave, 0, 1, 2, 100), [0, 255, 255]);
    }

    /// KITT as the renderer's `kitt-animation-<led>` on three LEDs, overlap
    /// 0: LED 1 lit at a sixth of the sweep, LED 2 at half, LED 3 at five
    /// sixths; one LED away it is back to the background colour; the sweep
    /// comes back (`alternate`).
    #[test]
    fn kitt_sweeps_over_the_zones_and_back() {
        let k = SoftEffect::Kitt {
            color: [255, 0, 0],
            bg_color: [0, 0, 40],
            period_ms: 1000,
            overlap: 0,
            intensity: 100,
        };
        assert_eq!(k.cycle_ms(), 6000);
        // One-way sweep: 3000 ms; head at u = t / 3000.
        let at = |t: u64| [0, 1, 2].map(|z| color_at(k, t, z, 3, 100));
        let (red, bg) = ([255, 0, 0], [0, 0, 40]);
        assert_eq!(at(500), [red, bg, bg]);
        assert_eq!(at(1500), [bg, red, bg]);
        assert_eq!(at(2500), [bg, bg, red]);
        assert_eq!(at(3500), [bg, bg, red], "on its way back");
        assert_eq!(at(4500), [bg, red, bg]);
        assert_eq!(at(6500), at(500), "periodic");
        // A quarter of the way to the next LED: half lit; half way: both
        // dark (the renderer's keyframes, overlap 0).
        assert_eq!(at(750), [[128, 0, 20], bg, bg]);
        assert_eq!(at(1000), [bg; 3]);
        // Overlap widens the light onto the neighbours.
        let wide = SoftEffect::Kitt {
            color: [255, 0, 0],
            bg_color: [0, 0, 40],
            period_ms: 1000,
            overlap: 100,
            intensity: 100,
        };
        assert_ne!(color_at(wide, 1000, 0, 3, 100), bg);
    }

    /// DECOMPOSITION as the renderer's `color-decomp-animation-<led>`
    /// (`9 × period`, 18 steps): first segment aqua / blue / magenta, the
    /// middle LED lit from the first step, the outer ones at the second;
    /// next segment 60° further.
    #[test]
    fn decomposition_flashes_hues_zone_by_zone() {
        let d = SoftEffect::Decomposition {
            period_ms: 1800,
            intensity: 100,
        };
        // 9 × 1800 = 16200 ms, a step every 900 ms.
        assert_eq!(d.cycle_ms(), 16_200);
        let at = |t: u64| [0, 1, 2].map(|z| color_at(d, t, z, 3, 100));
        let black = [0, 0, 0];
        assert_eq!(at(0), [black; 3]);
        assert_eq!(at(900), [black, [0, 0, 255], black], "middle first, blue");
        assert_eq!(
            at(1800),
            [[0, 255, 255], [0, 0, 255], [255, 0, 255]],
            "aqua, blue, magenta"
        );
        assert_eq!(at(2700), [black; 3]);
        assert_eq!(
            at(4500),
            [[0, 0, 255], [255, 0, 255], [255, 0, 0]],
            "60° further"
        );
        assert_eq!(at(16_200 + 1800), at(1800), "periodic");
        assert_eq!(
            color_at(d, d.still_ms(), 1, 3, 100),
            [0, 0, 255],
            "still frame lit"
        );
    }

    #[test]
    fn ripple_leaves_the_middle() {
        let r = SoftEffect::Ripple {
            color: [0, 255, 0],
            period_ms: 20,
            saturation: 255,
        };
        assert_eq!(r.cycle_ms(), 2000);
        // One zone: lit when the ring starts, dark once it has passed.
        assert_eq!(color_at(r, 0, 0, 1, 100), [0, 255, 0]);
        assert_eq!(color_at(r, 1500, 0, 1, 100), [0, 0, 0]);
        // Two zones: dark at first, then reached together.
        assert_eq!(color_at(r, 0, 0, 2, 100), [0, 0, 0]);
        let reached = (0..2000)
            .step_by(10)
            .map(|t| color_at(r, t, 1, 2, 100)[1])
            .max();
        assert!(reached >= Some(250), "{reached:?}");
        assert_eq!(color_at(r, 670, 0, 2, 100), color_at(r, 670, 1, 2, 100));
        let pale = SoftEffect::Ripple {
            color: [0, 255, 0],
            period_ms: 20,
            saturation: 0,
        };
        assert_eq!(color_at(pale, 0, 0, 1, 100), [255, 255, 255], "desaturated");
    }

    #[test]
    fn still_frames_are_lit() {
        let effects = [
            SoftEffect::Breathing {
                color: [255, 0, 0],
                period_ms: 4000,
                intensity: 100,
            },
            SoftEffect::Kitt {
                color: [255, 0, 0],
                bg_color: [0; 3],
                period_ms: 5000,
                overlap: 100,
                intensity: 100,
            },
            SoftEffect::Ripple {
                color: [255, 0, 0],
                period_ms: 20,
                saturation: 255,
            },
        ];
        for e in effects {
            assert_ne!(color_at(e, e.still_ms(), 0, 1, 100), [0, 0, 0], "{e:?}");
        }
    }
}
