//! G HUB's advanced software effects: STARLIGHT and ECHO_PRESS (F-LGT-11),
//! SCREEN_SAMPLER (F-LGT-09) and AUDIO_VISUALIZER (F-LGT-10), their
//! parameters and the pure colour functions shared by the agent (which
//! plays them) and the UI (which previews them).
//!
//! G HUB keeps these effects as software lighting layers whose parameters
//! sit in `metadata.<name>Metadata` (`software_lighting.proto` in
//! `lghub_agent.exe`, renderer `updateSoftwareEffectMetadata`):
//! * `starlightMetadata {starColor, skyColor, starCount, inCurve, outCurve,
//!   speed}`: star count 5–100, speed 100–10000 ms (renderer `H1(STARLIGHT,
//!   STAR_COUNT|SPEED)`);
//! * `echoPressMetadata {echoColor, restColor, echoCount, inCurve, outCurve,
//!   speed}`: speed 1000–10000 ms;
//! * `screenSamplerMetadata {colorBoost, smoothing, backgroundColor,
//!   activeSampleRegion}`: colour boost 0–3 (the renderer shows
//!   `colorBoost × 100 / 3` %); regions are `screen_sampler.Region {name,
//!   id, top, right, bottom, left, colorFunction: AVERAGE_COLOR, readOnly,
//!   order}`, margins in screen fractions (a new region is 0.4 on every
//!   side);
//! * `audioVisualizerMetadata {frequencyDefaultRange {start, end},
//!   audioOptions {adaptiveMaxAmplitude, customMaxAmplitude,
//!   bassNoiseThreshold, midHighNoiseThreshold, boostAmount},
//!   backgroundColor, animationModeBar, colorModeFixed {color} |
//!   colorModeGradient {colorGradient} | colorModeReactive {colorLow,
//!   colorHigh}}`; frequencies are names such as `LOW_16HZ` …
//!   `HIGH_10000HZ` ("pulse on bass only": `LOW_16HZ`–`LOW_310HZ`).
//!
//! HYPOTHESIS: Open G HUB keeps them per zone in its lighting card, like
//! its other effects: `{id: "STARLIGHT", zoneType, starlightMetadata}`, and
//! for the screen sampler the zone's own region in `screenSamplerRegion`
//! (G HUB maps zones to regions in `screenSamplerInfo`). G HUB has no
//! sampling frequency; Open G HUB adds `screenSamplerMetadata.frequency`
//! (Hz, 1–30). The shapes of the twinkles and echoes (G HUB's easing
//! curves) are not observed: linear and sine envelopes here.

use serde_json::{json, Value};

use crate::lighting_fx::Rgb8;

/// Effect ids.
pub const STARLIGHT: &str = "STARLIGHT";
/// Echo of a key / button press.
pub const ECHO_PRESS: &str = "ECHO_PRESS";
/// Colours sampled from the screen.
pub const SCREEN_SAMPLER: &str = "SCREEN_SAMPLER";
/// Colours following the system sound.
pub const AUDIO_VISUALIZER: &str = "AUDIO_VISUALIZER";

/// Parameter blocks (G HUB's metadata members).
pub const STARLIGHT_METADATA: &str = "starlightMetadata";
/// `echoPressMetadata`.
pub const ECHO_PRESS_METADATA: &str = "echoPressMetadata";
/// `screenSamplerMetadata`.
pub const SCREEN_SAMPLER_METADATA: &str = "screenSamplerMetadata";
/// `audioVisualizerMetadata`.
pub const AUDIO_VISUALIZER_METADATA: &str = "audioVisualizerMetadata";
/// The zone's region (Open G HUB, see the module documentation).
pub const SCREEN_SAMPLER_REGION: &str = "screenSamplerRegion";

/// Star count range (G HUB's slider).
pub const STAR_COUNT: (u8, u8) = (5, 100);
/// Starlight speed range, ms.
pub const STARLIGHT_SPEED: (u32, u32) = (100, 10_000);
/// Echo press speed range, ms.
pub const ECHO_SPEED: (u32, u32) = (1_000, 10_000);
/// Highest colour boost (G HUB's 100 %).
pub const COLOR_BOOST_MAX: f32 = 3.0;
/// Sampling frequency range, Hz (Open G HUB).
pub const SAMPLE_RATE_HZ: (u8, u8) = (1, 30);
/// Default sampling frequency, Hz (HYPOTHESIS).
pub const DEFAULT_SAMPLE_RATE_HZ: u8 = 20;
/// Smallest region side, in screen fractions (G HUB's editor: 2 %).
pub const MIN_REGION: f32 = 0.02;
/// Colours of a gradient kept, at most.
pub const GRADIENT_STOPS: usize = 8;
/// Audio range of G HUB's defaults, Hz.
pub const FULL_RANGE_HZ: (u16, u16) = (16, 10_000);
/// "Pulse on bass only", Hz.
pub const BASS_RANGE_HZ: (u16, u16) = (16, 310);

const WHITE: Rgb8 = [255; 3];
const BLACK: Rgb8 = [0; 3];
const CYAN: Rgb8 = [0, 255, 255];
const RED: Rgb8 = [255, 0, 0];

fn member<'a>(v: Option<&'a Value>, key: &str) -> Option<&'a Value> {
    v.and_then(|v| v.get(key))
}

fn color(v: Option<&Value>, key: &str, default: Rgb8) -> Rgb8 {
    member(v, key)
        .and_then(|c| <crate::Color as serde::Deserialize>::deserialize(c).ok())
        .and_then(|c| c.to_rgb8())
        .unwrap_or(default)
}

fn ranged(v: Option<&Value>, key: &str, default: u32, (min, max): (u32, u32)) -> u32 {
    match member(v, key).and_then(Value::as_f64) {
        // Proto3 zero: absent.
        Some(x) if x >= 1.0 => (x as u32).clamp(min, max),
        _ => default,
    }
}

fn hex(c: Rgb8) -> Value {
    json!({ "hex": format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]) })
}

fn unit(c: Rgb8) -> [f32; 3] {
    c.map(|v| f32::from(v) / 255.0)
}

/// `a` to `b` by `k` (0..1).
pub fn mix(a: Rgb8, b: Rgb8, k: f32) -> [f32; 3] {
    let (a, b) = (unit(a), unit(b));
    let k = k.clamp(0.0, 1.0);
    [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k]
}

/// A colour 0..1 scaled by `scale` (0..1), to 0–255.
pub fn quantize(c: [f32; 3], scale: f32) -> Rgb8 {
    c.map(|v| (v * scale * 255.0).round().clamp(0.0, 255.0) as u8)
}

// ------------------------------------------------------------- starlight

/// `starlightMetadata`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Starlight {
    /// `skyColor`: the zones between stars.
    pub sky: Rgb8,
    /// `starColor`.
    pub star: Rgb8,
    /// `starCount`, 5–100.
    pub count: u8,
    /// `speed`: how long a star shines, ms.
    pub speed_ms: u32,
}

impl Starlight {
    /// Reads a `starlightMetadata` block (G HUB's defaults when absent:
    /// HYPOTHESIS, white stars on a black sky, 50 stars, 2000 ms).
    pub fn of(v: Option<&Value>) -> Self {
        Self {
            sky: color(v, "skyColor", BLACK),
            star: color(v, "starColor", WHITE),
            count: ranged(v, "starCount", 50, (u32::from(STAR_COUNT.0), u32::from(STAR_COUNT.1))) as u8,
            speed_ms: ranged(v, "speed", 2_000, STARLIGHT_SPEED),
        }
    }

    /// The block written back.
    pub fn to_value(&self) -> Value {
        json!({"skyColor": hex(self.sky), "starColor": hex(self.star),
               "starCount": self.count, "speed": self.speed_ms})
    }
}

/// A well-mixed 64-bit hash (splitmix64).
fn hash(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// Star slots per zone: a zone can twinkle twice per star life.
const STAR_SLOTS: u64 = 2;

/// Colour (0..1) of zone `zone` at `t_ms`: each zone has two star slots
/// whose lives (`speed`) are shifted from one another; a slot shines in a
/// life with probability `count / 100`, as a sine rise and fall.
pub fn starlight_color(s: &Starlight, t_ms: u64, zone: usize) -> [f32; 3] {
    let speed = u64::from(s.speed_ms.max(1));
    let density = f32::from(s.count) / f32::from(STAR_COUNT.1);
    let mut lit = 0.0f32;
    for slot in 0..STAR_SLOTS {
        let key = (zone as u64) * STAR_SLOTS + slot;
        let t = t_ms + hash(key) % speed;
        let life = t / speed;
        let chance = (hash(key ^ life.rotate_left(17)) % 1000) as f32 / 1000.0;
        if chance < density {
            let phase = (t % speed) as f32 / speed as f32;
            lit = lit.max((phase * std::f32::consts::PI).sin());
        }
    }
    mix(s.sky, s.star, lit)
}

// ------------------------------------------------------------ echo press

/// `echoPressMetadata`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EchoPress {
    /// `restColor`.
    pub rest: Rgb8,
    /// `echoColor`, shown at the press.
    pub echo: Rgb8,
    /// `speed`: how long the echo fades, ms.
    pub speed_ms: u32,
}

impl EchoPress {
    /// Reads an `echoPressMetadata` block (HYPOTHESIS for the defaults:
    /// white echo on black, 2000 ms).
    pub fn of(v: Option<&Value>) -> Self {
        Self {
            rest: color(v, "restColor", BLACK),
            echo: color(v, "echoColor", WHITE),
            speed_ms: ranged(v, "speed", 2_000, ECHO_SPEED),
        }
    }

    /// The block written back.
    pub fn to_value(&self) -> Value {
        json!({"restColor": hex(self.rest), "echoColor": hex(self.echo), "speed": self.speed_ms})
    }
}

/// Colour (0..1) `since_press_ms` after the last press (`None`: none yet):
/// the echo colour fading linearly back to the rest colour over `speed`.
pub fn echo_color(e: &EchoPress, since_press_ms: Option<u64>) -> [f32; 3] {
    let k = match since_press_ms {
        Some(ms) if ms < u64::from(e.speed_ms) => 1.0 - ms as f32 / e.speed_ms.max(1) as f32,
        _ => 0.0,
    };
    mix(e.rest, e.echo, k)
}

// --------------------------------------------------------- screen sampler

/// A screen region: G HUB's `screen_sampler.Region` margins, fractions of
/// the screen from each side.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Region {
    /// Margin from the left edge.
    pub left: f32,
    /// Margin from the top edge.
    pub top: f32,
    /// Margin from the right edge.
    pub right: f32,
    /// Margin from the bottom edge.
    pub bottom: f32,
}

impl Region {
    /// The whole screen.
    pub const FULL: Self = Self { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 };
    /// G HUB's new region (0.4 on every side).
    pub const NEW: Self = Self { left: 0.4, top: 0.4, right: 0.4, bottom: 0.4 };

    /// The region of `x, y` (left / top corner) and `w × h`, fractions,
    /// kept inside the screen and at least [`MIN_REGION`] wide and high.
    pub fn from_rect(x: f32, y: f32, w: f32, h: f32) -> Self {
        let w = w.clamp(MIN_REGION, 1.0);
        let h = h.clamp(MIN_REGION, 1.0);
        let x = x.clamp(0.0, 1.0 - w);
        let y = y.clamp(0.0, 1.0 - h);
        Self { left: x, top: y, right: 1.0 - x - w, bottom: 1.0 - y - h }
    }

    /// Left / top corner and size, fractions.
    pub fn rect(&self) -> (f32, f32, f32, f32) {
        (self.left, self.top, self.width(), self.height())
    }

    /// Width, fraction of the screen.
    pub fn width(&self) -> f32 {
        (1.0 - self.left - self.right).max(0.0)
    }

    /// Height, fraction of the screen.
    pub fn height(&self) -> f32 {
        (1.0 - self.top - self.bottom).max(0.0)
    }

    /// Reads a `screen_sampler.Region`; G HUB refuses margins outside
    /// 0–1 ("Regions are not constrained within [0-1]"), and so does this.
    pub fn of(v: &Value) -> Option<Self> {
        let side = |k: &str| -> Option<f32> {
            match v.get(k) {
                None | Some(Value::Null) => Some(0.0),
                Some(x) => x.as_f64().filter(|x| (0.0..=1.0).contains(x)).map(|x| x as f32),
            }
        };
        let r = Self { left: side("left")?, top: side("top")?, right: side("right")?, bottom: side("bottom")? };
        (r.width() >= MIN_REGION - f32::EPSILON && r.height() >= MIN_REGION - f32::EPSILON).then_some(r)
    }

    /// The `screen_sampler.Region` written back.
    pub fn to_value(&self, id: &str, name: &str) -> Value {
        let round = |x: f32| (f64::from(x) * 10_000.0).round() / 10_000.0;
        json!({"id": id, "name": name, "left": round(self.left), "top": round(self.top),
               "right": round(self.right), "bottom": round(self.bottom), "colorFunction": "AVERAGE_COLOR"})
    }

    /// Pixel rectangle `(x0, y0, x1, y1)` (end exclusive, never empty) on
    /// a `w × h` screen.
    pub fn pixels(&self, w: u32, h: u32) -> (u32, u32, u32, u32) {
        let at = |f: f32, n: u32| ((f.clamp(0.0, 1.0) * n as f32).round() as u32).min(n.saturating_sub(1));
        let x0 = at(self.left, w);
        let y0 = at(self.top, h);
        let x1 = ((1.0 - self.right).clamp(0.0, 1.0) * w as f32).round() as u32;
        let y1 = ((1.0 - self.bottom).clamp(0.0, 1.0) * h as f32).round() as u32;
        (x0, y0, x1.clamp(x0 + 1, w.max(1)), y1.clamp(y0 + 1, h.max(1)))
    }
}

/// `screenSamplerMetadata` and the zone's region.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenSampler {
    /// The zone's region.
    pub region: Region,
    /// `colorBoost`, 0–3: saturation added to the average colour.
    pub color_boost: f32,
    /// `smoothing`: colours glide instead of jumping.
    pub smoothing: bool,
    /// `backgroundColor`: shown until a colour is sampled.
    pub background: Rgb8,
    /// Samples per second (Open G HUB's `frequency`).
    pub rate_hz: u8,
}

impl ScreenSampler {
    /// Reads `screenSamplerMetadata` and the zone's region (the whole
    /// screen when absent or invalid).
    pub fn of(meta: Option<&Value>, region: Option<&Value>) -> Self {
        let boost = member(meta, "colorBoost").and_then(Value::as_f64).unwrap_or(0.0) as f32;
        Self {
            region: region.and_then(Region::of).unwrap_or(Region::FULL),
            color_boost: if boost.is_finite() { boost.clamp(0.0, COLOR_BOOST_MAX) } else { 0.0 },
            smoothing: member(meta, "smoothing").and_then(Value::as_bool).unwrap_or(false),
            background: color(meta, "backgroundColor", BLACK),
            rate_hz: ranged(
                meta,
                "frequency",
                u32::from(DEFAULT_SAMPLE_RATE_HZ),
                (u32::from(SAMPLE_RATE_HZ.0), u32::from(SAMPLE_RATE_HZ.1)),
            ) as u8,
        }
    }

    /// The metadata block written back.
    pub fn metadata(&self) -> Value {
        json!({"colorBoost": f64::from((self.color_boost * 1000.0).round() / 1000.0), "smoothing": self.smoothing,
               "backgroundColor": hex(self.background), "frequency": self.rate_hz})
    }
}

/// Average colour `avg` with `boost` (0–3) more saturation: each channel
/// is pushed away from the luma by `1 + boost` (HYPOTHESIS: G HUB's boost
/// function is not observed).
pub fn boosted(avg: Rgb8, boost: f32) -> [f32; 3] {
    let c = unit(avg);
    let luma = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    let k = 1.0 + boost.clamp(0.0, COLOR_BOOST_MAX);
    c.map(|x| (luma + (x - luma) * k).clamp(0.0, 1.0))
}

// ------------------------------------------------------- audio visualizer

/// Colour mode of the audio visualizer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AudioColor {
    /// `colorModeFixed {color}`: the colour, brighter with the sound.
    Fixed(Rgb8),
    /// `colorModeReactive {colorLow, colorHigh}`: from one to the other
    /// with the sound.
    Reactive {
        /// Quiet.
        low: Rgb8,
        /// Loud.
        high: Rgb8,
    },
    /// `colorModeGradient {colorGradient}`: along the gradient with the
    /// sound (resampled to [`GRADIENT_STOPS`] colours).
    Gradient {
        /// Colours, the first `len`.
        stops: [Rgb8; GRADIENT_STOPS],
        /// Colours used.
        len: u8,
    },
}

/// `audioVisualizerMetadata`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AudioVisualizer {
    /// Colour mode.
    pub color: AudioColor,
    /// `backgroundColor`: silence.
    pub background: Rgb8,
    /// `frequencyDefaultRange`, Hz.
    pub low_hz: u16,
    /// Top of the range, Hz.
    pub high_hz: u16,
    /// `audioOptions.boostAmount`, 0–1.
    pub boost: f32,
    /// `audioOptions.customMaxAmplitude` (0–1 of full scale) when
    /// `adaptiveMaxAmplitude` is off; `None`: adaptive.
    pub max_amplitude: Option<f32>,
}

/// Hz of a `Frequency.Value` name (`LOW_16HZ` → 16).
pub fn frequency_hz(name: &str) -> Option<u16> {
    let (_, rest) = name.split_once('_')?;
    rest.strip_suffix("HZ")?.parse().ok().filter(|hz| (1..=10_000).contains(hz))
}

/// `Frequency.Value` name of `hz` (G HUB's band prefixes).
pub fn frequency_name(hz: u16) -> String {
    let band = match hz {
        0..=310 => "LOW",
        311..=3500 => "MID",
        _ => "HIGH",
    };
    format!("{band}_{hz}HZ")
}

impl AudioVisualizer {
    /// Reads an `audioVisualizerMetadata` block (G HUB's renderer
    /// defaults: fixed `#00FFFF`, reactive `#00FFFF` → `#FF0000`, range
    /// `LOW_16HZ`–`HIGH_10000HZ`; HYPOTHESIS: black background, adaptive
    /// amplitude).
    pub fn of(v: Option<&Value>) -> Self {
        let mode = |k: &str| member(v, k).filter(|m| m.is_object());
        let palette = if let Some(g) = mode("colorModeGradient") {
            let list: Vec<Rgb8> = g
                .get("colorGradient")
                .and_then(Value::as_array)
                .map(|l| {
                    l.iter()
                        .filter_map(|c| <crate::Color as serde::Deserialize>::deserialize(c).ok()?.to_rgb8())
                        .collect()
                })
                .unwrap_or_default();
            let mut stops = [BLACK; GRADIENT_STOPS];
            let len = list.len().min(GRADIENT_STOPS);
            for (i, s) in stops.iter_mut().enumerate().take(len) {
                // Evenly resampled: first and last colours kept.
                let j = if len > 1 { i * (list.len() - 1) / (len - 1) } else { 0 };
                *s = list[j];
            }
            if len == 0 {
                AudioColor::Fixed(CYAN)
            } else {
                AudioColor::Gradient { stops, len: len as u8 }
            }
        } else if let Some(r) = mode("colorModeReactive") {
            AudioColor::Reactive { low: color(Some(r), "colorLow", CYAN), high: color(Some(r), "colorHigh", RED) }
        } else {
            AudioColor::Fixed(color(mode("colorModeFixed"), "color", CYAN))
        };
        let range = member(v, "frequencyDefaultRange");
        let hz = |k: &str, default: u16| member(range, k).and_then(Value::as_str).and_then(frequency_hz).unwrap_or(default);
        let (mut low_hz, mut high_hz) = (hz("start", FULL_RANGE_HZ.0), hz("end", FULL_RANGE_HZ.1));
        if low_hz >= high_hz {
            (low_hz, high_hz) = FULL_RANGE_HZ;
        }
        let options = member(v, "audioOptions");
        let boost = member(options, "boostAmount").and_then(Value::as_f64).unwrap_or(0.0) as f32;
        let adaptive = member(options, "adaptiveMaxAmplitude").and_then(Value::as_bool).unwrap_or(true);
        let custom = member(options, "customMaxAmplitude").and_then(Value::as_f64).unwrap_or(0.0) as f32;
        Self {
            color: palette,
            background: color(v, "backgroundColor", BLACK),
            low_hz,
            high_hz,
            boost: if boost.is_finite() { boost.clamp(0.0, 1.0) } else { 0.0 },
            max_amplitude: (!adaptive && custom.is_finite() && custom > 0.0).then(|| (custom / 100.0).clamp(0.01, 1.0)),
        }
    }

    /// The block written back.
    pub fn to_value(&self) -> Value {
        let mut v = json!({
            "frequencyDefaultRange": {"start": frequency_name(self.low_hz), "end": frequency_name(self.high_hz)},
            "audioOptions": {
                "boostAmount": f64::from((self.boost * 100.0).round() / 100.0),
                "adaptiveMaxAmplitude": self.max_amplitude.is_none(),
                "customMaxAmplitude": self.max_amplitude.map_or(0.0, |m| f64::from((m * 100.0).round())),
            },
            "backgroundColor": hex(self.background),
        });
        match self.color {
            AudioColor::Fixed(c) => v["colorModeFixed"] = json!({"color": hex(c)}),
            AudioColor::Reactive { low, high } => {
                v["colorModeReactive"] = json!({"colorLow": hex(low), "colorHigh": hex(high)})
            }
            AudioColor::Gradient { stops, len } => {
                let list: Vec<Value> = stops[..usize::from(len)].iter().map(|c| hex(*c)).collect();
                v["colorModeGradient"] = json!({"colorGradient": list});
            }
        }
        v
    }

    /// Frequency band (Hz) of zone `zone` of `zones`: the range split in
    /// equal parts on a log scale, low frequencies on the first zone
    /// (HYPOTHESIS: G HUB's `frequencyLayout` of zonal devices is not
    /// observed).
    pub fn zone_band(&self, zone: usize, zones: usize) -> (f32, f32) {
        let zones = zones.max(1);
        let zone = zone.min(zones - 1);
        let (lo, hi) = (f32::from(self.low_hz.max(1)).ln(), f32::from(self.high_hz.max(2)).ln());
        let at = |i: usize| (lo + (hi - lo) * i as f32 / zones as f32).exp();
        (at(zone), at(zone + 1))
    }
}

/// Colour (0..1) of the audio visualizer at sound `level` (0..1).
pub fn audio_color(a: &AudioVisualizer, level: f32) -> [f32; 3] {
    let l = level.clamp(0.0, 1.0);
    match a.color {
        AudioColor::Fixed(c) => mix(a.background, c, l),
        AudioColor::Reactive { low, high } => {
            let c = quantize(mix(low, high, l), 1.0);
            mix(a.background, c, l.max(0.25))
        }
        AudioColor::Gradient { stops, len } => {
            let n = usize::from(len.max(1));
            let x = l * (n - 1) as f32;
            let i = (x.floor() as usize).min(n - 1);
            let c = quantize(mix(stops[i], stops[(i + 1).min(n - 1)], x - i as f32), 1.0);
            mix(a.background, c, l)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        audio_color, boosted, echo_color, frequency_hz, frequency_name, quantize, starlight_color, AudioColor,
        AudioVisualizer, EchoPress, Region, ScreenSampler, Starlight,
    };
    use serde_json::json;

    #[test]
    fn starlight_and_echo_parameters() {
        let s = Starlight::of(Some(&json!({"skyColor": {"hex": "#000010"}, "starColor": {"hex": "#FFFF00"},
                                            "starCount": 500, "speed": 50})));
        assert_eq!((s.sky, s.star, s.count, s.speed_ms), ([0, 0, 16], [255, 255, 0], 100, 100), "clamped to G HUB's ranges");
        assert_eq!(Starlight::of(Some(&s.to_value())), s);
        let e = EchoPress::of(Some(&json!({"echoColor": {"hex": "#FF0000"}, "speed": 20000})));
        assert_eq!((e.echo, e.rest, e.speed_ms), ([255, 0, 0], [0, 0, 0], 10_000));
        assert_eq!(EchoPress::of(Some(&e.to_value())), e);
    }

    #[test]
    fn stars_twinkle_with_the_density() {
        let lit = |count: u8| {
            let s = Starlight { sky: [0; 3], star: [255; 3], count, speed_ms: 1000 };
            (0..200u64)
                .flat_map(|t| (0..8).map(move |z| (t * 50, z)))
                .filter(|(t, z)| quantize(starlight_color(&s, *t, *z), 1.0)[0] > 128)
                .count()
        };
        let (few, many) = (lit(5), lit(100));
        assert!(few > 0, "a few stars");
        assert!(many > few * 5, "more stars: {few} / {many}");
        let s = Starlight { sky: [0, 0, 40], star: [255; 3], count: 50, speed_ms: 500 };
        assert_eq!(starlight_color(&s, 1234, 3), starlight_color(&s, 1234, 3), "deterministic (preview = device)");
    }

    #[test]
    fn echo_fades_back_to_rest() {
        let e = EchoPress { rest: [0, 0, 255], echo: [255, 0, 0], speed_ms: 1000 };
        assert_eq!(quantize(echo_color(&e, None), 1.0), [0, 0, 255]);
        assert_eq!(quantize(echo_color(&e, Some(0)), 1.0), [255, 0, 0]);
        assert_eq!(quantize(echo_color(&e, Some(500)), 1.0), [128, 0, 128]);
        assert_eq!(quantize(echo_color(&e, Some(1000)), 1.0), [0, 0, 255]);
    }

    #[test]
    fn regions_like_g_hub() {
        let r = Region::of(&json!({"left": 0.4, "right": 0.4, "top": 0.4, "bottom": 0.4, "id": "a"})).unwrap();
        assert_eq!(r, Region::NEW);
        assert!(Region::of(&json!({"left": 1.2})).is_none(), "outside [0-1]");
        assert!(Region::of(&json!({"left": 0.6, "right": 0.6})).is_none(), "empty");
        assert_eq!(Region::FULL.pixels(1920, 1080), (0, 0, 1920, 1080));
        assert_eq!(Region::NEW.pixels(1000, 100), (400, 40, 600, 60));
        let r = Region::from_rect(0.9, -1.0, 0.5, 0.001);
        assert!((r.width() - 0.5).abs() < 1e-6 && (r.height() - super::MIN_REGION).abs() < 1e-6);
        assert!((r.left - 0.5).abs() < 1e-6 && r.top == 0.0, "kept on screen: {r:?}");
        let back = Region::of(&r.to_value("id", "Zone")).unwrap();
        assert!((back.left - r.left).abs() < 1e-3 && (back.bottom - r.bottom).abs() < 1e-3);
        let s = ScreenSampler::of(Some(&json!({"colorBoost": 9, "smoothing": true, "frequency": 99})), None);
        assert_eq!((s.region, s.color_boost, s.smoothing, s.rate_hz), (Region::FULL, 3.0, true, 30));
        assert_eq!(ScreenSampler::of(Some(&s.metadata()), None), s);
    }

    #[test]
    fn boost_saturates_and_keeps_greys() {
        assert_eq!(quantize(boosted([128, 128, 128], 3.0), 1.0), [128, 128, 128]);
        let c = quantize(boosted([150, 100, 100], 1.0), 1.0);
        assert!(c[0] > 150 && c[1] < 100, "{c:?}");
        assert_eq!(quantize(boosted([150, 100, 100], 0.0), 1.0), [150, 100, 100]);
    }

    #[test]
    fn audio_parameters_and_colours() {
        assert_eq!((frequency_hz("LOW_16HZ"), frequency_hz("HIGH_10000HZ"), frequency_hz("INVALID")), (Some(16), Some(10_000), None));
        assert_eq!(frequency_name(310), "LOW_310HZ");
        let a = AudioVisualizer::of(Some(&json!({
            "frequencyDefaultRange": {"start": "LOW_16HZ", "end": "LOW_310HZ"},
            "colorModeReactive": {"colorLow": {"hex": "#0000FF"}, "colorHigh": {"hex": "#FF0000"}},
            "audioOptions": {"adaptiveMaxAmplitude": false, "customMaxAmplitude": 50, "boostAmount": 0.5}})));
        assert_eq!((a.low_hz, a.high_hz, a.max_amplitude, a.boost), (16, 310, Some(0.5), 0.5));
        assert_eq!(a.color, AudioColor::Reactive { low: [0, 0, 255], high: [255, 0, 0] });
        assert_eq!(AudioVisualizer::of(Some(&a.to_value())), a);
        assert_eq!(quantize(audio_color(&a, 1.0), 1.0), [255, 0, 0]);
        let fixed = AudioVisualizer::of(None);
        assert_eq!((fixed.color, fixed.max_amplitude, fixed.low_hz), (AudioColor::Fixed([0, 255, 255]), None, 16));
        assert_eq!(quantize(audio_color(&fixed, 0.0), 1.0), [0, 0, 0], "silence: background");
        assert_eq!(quantize(audio_color(&fixed, 1.0), 1.0), [0, 255, 255]);
        let grad = AudioVisualizer::of(Some(&json!({"colorModeGradient": {"colorGradient":
            (0..24).map(|i| json!({"hex": if i < 12 { "#FF0000" } else { "#0000FF" }})).collect::<Vec<_>>()}})));
        let AudioColor::Gradient { stops, len } = grad.color else { panic!("{grad:?}") };
        assert_eq!((len, stops[0], stops[7]), (8, [255, 0, 0], [0, 0, 255]));
        // Two zones split 16 Hz – 10 kHz at about 400 Hz (log scale).
        let (lo, mid) = fixed.zone_band(0, 2);
        let (mid2, hi) = fixed.zone_band(1, 2);
        assert!((lo - 16.0).abs() < 0.5 && (hi - 10_000.0).abs() < 5.0 && mid == mid2 && (380.0..420.0).contains(&mid));
    }
}
