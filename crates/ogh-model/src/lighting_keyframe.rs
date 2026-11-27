//! G HUB's keyframe animations (F-LGT-08): frames of colours played one
//! after the other, each transition with its own easing curve.
//!
//! Format (renderer `resources/app.asar`, `lighting/effects/*.json` of G
//! HUB's depot): a `KEYFRAME` software effect keeps
//! `info.keyframeInfo {direction, speed, keyframeMap}`;
//! `keyframeMap` maps the frame index (`"0"`, `"1"`…) to
//! `{curveType, length, lightingSlots: {infoMap: {<slot>: …}}}`, a slot
//! being `{perKeyMap: {colorCodeMap: {<key>: {hex, tag}}}}` (per-key
//! devices) or `{zoneColor: …}` (zonal ones). The card's layer copies
//! `speed` and `direction` into `metadata.keyframeMetadata {index, speed,
//! direction}` (the renderer's speed slider writes both).
//!
//! * frames: 2 to 27 (the editor never deletes below two); a new frame has
//!   `length` 5 and `curveType` `LINEAR` (renderer `l1`);
//! * `speed`: 50–1000 ms (100–1000 on RGB per-key headsets), default 200;
//! * `direction`: `CYCLE`, `REVERSE_CYCLE`, `BOUNCE`, `RANDOM` (the editor
//!   offers cycle, bounce and random);
//! * curves (renderer `kb`): `NONE` (`step-start`), `LINEAR` and eight
//!   `cubic-bezier` presets.
//!
//! Timing, from the renderer's preview (`cUe`): frame `i` lasts
//! `length × speed` ms and is the transition from its colour to the next
//! frame's, eased by its own `curveType`; after the last frame the
//! animation goes back to the first.
//!
//! HYPOTHESIS:
//! * Open G HUB keeps the animation per zone in its lighting card, like its
//!   other effects: `{id: "KEYFRAME", zoneType, keyframeInfo}` whose
//!   frames hold only that zone's slot, `{zoneColor: {hex}}` (the colour
//!   member of a zonal slot is not observed; screen sampler slots use
//!   `zoneColor.tag`);
//! * `NONE` holds a frame's colour for its length (the renderer's CSS
//!   `step-start` shows the next colour at once instead);
//! * `BOUNCE` plays the frames forward then backward (the last transition,
//!   back to the first frame, is skipped); `REVERSE_CYCLE` is `CYCLE` with
//!   time reversed; `RANDOM` plays the frames in a new pseudo-random order
//!   on every pass (the same order for every zone of a device).

use serde_json::{json, Map, Value};

use crate::lighting_fx::Rgb8;

/// Effect id.
pub const KEYFRAME: &str = "KEYFRAME";
/// Member holding the frames.
pub const KEYFRAME_INFO: &str = "keyframeInfo";
/// Member of the card's layer overriding `speed` and `direction`.
pub const KEYFRAME_METADATA: &str = "keyframeMetadata";
/// Frames of an animation, at least.
pub const MIN_FRAMES: usize = 2;
/// Frames of an animation, at most.
pub const MAX_FRAMES: usize = 27;
/// Speed range (ms per length unit) of G HUB's slider.
pub const SPEED_MS: (u16, u16) = (50, 1000);
/// Step of the speed slider, ms.
pub const SPEED_STEP_MS: u16 = 10;
/// Speed of a new animation, ms.
pub const DEFAULT_SPEED_MS: u16 = 200;
/// Length of a new frame.
pub const DEFAULT_LENGTH: u16 = 5;
/// Longest frame (HYPOTHESIS: G HUB's timeline has no maximum).
pub const MAX_LENGTH: u16 = 100;

/// Easing of a transition (`curveType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Curve {
    /// `linear`.
    #[default]
    Linear,
    /// `cubic-bezier(0.45, 0, 0.55, 1)`.
    InOutQuad,
    /// `cubic-bezier(.5, 1, .5, 0)`.
    OutInQuad,
    /// `cubic-bezier(0.65, 0, 0.35, 1)`.
    InOutCubic,
    /// `cubic-bezier(0, 0.55, 0.45, 1)`.
    OutCirc,
    /// `cubic-bezier(0.55, 0, 1, 0.45)`.
    InCirc,
    /// `cubic-bezier(.3, 1, .7, 0)`.
    OutInCubic,
    /// `cubic-bezier(0.85, 0, 0.15, 1)`.
    InOutCirc,
    /// `cubic-bezier(.25, 1.3, .75, -0.3)`.
    OutInBack,
    /// No transition.
    None,
}

impl Curve {
    /// G HUB's presets, in its editor's order (`Oy`).
    pub const ALL: [Curve; 10] = [
        Curve::Linear,
        Curve::InOutQuad,
        Curve::OutInQuad,
        Curve::InOutCubic,
        Curve::OutCirc,
        Curve::InCirc,
        Curve::OutInCubic,
        Curve::InOutCirc,
        Curve::OutInBack,
        Curve::None,
    ];

    /// `curveType` value.
    pub fn name(self) -> &'static str {
        match self {
            Self::Linear => "LINEAR",
            Self::InOutQuad => "INOUTQUAD",
            Self::OutInQuad => "OUTINQUAD",
            Self::InOutCubic => "INOUTCUBIC",
            Self::OutCirc => "OUTCIRC",
            Self::InCirc => "INCIRC",
            Self::OutInCubic => "OUTINCUBIC",
            Self::InOutCirc => "INOUTCIRC",
            Self::OutInBack => "OUTINBACK",
            Self::None => "NONE",
        }
    }

    /// The curve named `name` (absent or unknown: linear, the renderer's
    /// default).
    pub fn of(name: &str) -> Self {
        Self::ALL.into_iter().find(|c| c.name() == name).unwrap_or_default()
    }

    /// Control points of the `cubic-bezier` presets.
    fn bezier(self) -> Option<[f32; 4]> {
        Some(match self {
            Self::InOutQuad => [0.45, 0.0, 0.55, 1.0],
            Self::OutInQuad => [0.5, 1.0, 0.5, 0.0],
            Self::InOutCubic => [0.65, 0.0, 0.35, 1.0],
            Self::OutCirc => [0.0, 0.55, 0.45, 1.0],
            Self::InCirc => [0.55, 0.0, 1.0, 0.45],
            Self::OutInCubic => [0.3, 1.0, 0.7, 0.0],
            Self::InOutCirc => [0.85, 0.0, 0.15, 1.0],
            Self::OutInBack => [0.25, 1.3, 0.75, -0.3],
            Self::Linear | Self::None => return None,
        })
    }

    /// Progress of the transition at `x` (0..1) of its time; may leave
    /// 0..1 (`OUTINBACK` overshoots).
    pub fn ease(self, x: f32) -> f32 {
        let x = x.clamp(0.0, 1.0);
        match self {
            Self::None => 0.0,
            Self::Linear => x,
            _ => match self.bezier() {
                Some([x1, y1, x2, y2]) => cubic_bezier(x1, y1, x2, y2, x),
                None => x,
            },
        }
    }
}

/// `t ↦ (x, y)` of a CSS cubic Bézier at parameter `s`, one coordinate.
fn bezier_at(p1: f32, p2: f32, s: f32) -> f32 {
    let r = 1.0 - s;
    3.0 * r * r * s * p1 + 3.0 * r * s * s * p2 + s * s * s
}

/// CSS `cubic-bezier(x1, y1, x2, y2)` at time `x`: `s` such that the curve's
/// x is `x` (x1, x2 in 0..1: monotonic), found by bisection.
fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
    let mut s = x;
    for _ in 0..24 {
        let at = bezier_at(x1, x2, s);
        if (at - x).abs() < 1e-5 {
            break;
        }
        if at < x {
            lo = s;
        } else {
            hi = s;
        }
        s = (lo + hi) / 2.0;
    }
    bezier_at(y1, y2, s)
}

/// Order of the frames (`direction`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Direction {
    /// First to last, again and again.
    #[default]
    Cycle,
    /// Last to first.
    ReverseCycle,
    /// Forward then backward.
    Bounce,
    /// A random order.
    Random,
}

impl Direction {
    /// The choices of G HUB's editor.
    pub const OFFERED: [Direction; 3] = [Direction::Cycle, Direction::Bounce, Direction::Random];

    /// `direction` value.
    pub fn name(self) -> &'static str {
        match self {
            Self::Cycle => "CYCLE",
            Self::ReverseCycle => "REVERSE_CYCLE",
            Self::Bounce => "BOUNCE",
            Self::Random => "RANDOM",
        }
    }

    /// The direction named `name` (absent or unknown: cycle, G HUB's
    /// default `jy`).
    pub fn of(name: &str) -> Self {
        [Self::Cycle, Self::ReverseCycle, Self::Bounce, Self::Random]
            .into_iter()
            .find(|d| d.name() == name)
            .unwrap_or_default()
    }
}

/// One frame of a zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    /// The zone's colour.
    pub color: Rgb8,
    /// Duration, in `speed` units (1–[`MAX_LENGTH`]).
    pub length: u16,
    /// Easing of the transition to the next frame.
    pub curve: Curve,
}

impl Frame {
    /// A new frame of `color` (G HUB's defaults).
    pub fn new(color: Rgb8) -> Self {
        Self { color, length: DEFAULT_LENGTH, curve: Curve::Linear }
    }
}

/// A zone's keyframe animation, fixed size (no allocation, `Copy`: played
/// frame by frame by the agent and previewed by the UI).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Keyframes {
    frames: [Frame; MAX_FRAMES],
    len: u8,
    /// Milliseconds per length unit, 50–1000.
    pub speed_ms: u16,
    /// Order of the frames.
    pub direction: Direction,
}

impl Default for Keyframes {
    /// White to black, G HUB's default timing.
    fn default() -> Self {
        Self::new([255; 3], [0; 3])
    }
}

fn hex(c: Rgb8) -> Value {
    json!({ "hex": format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]) })
}

/// A colour member (`{hex}` or `{rgba}`).
fn color_of(v: &Value) -> Option<Rgb8> {
    <crate::Color as serde::Deserialize>::deserialize(v).ok().and_then(|c| c.to_rgb8())
}

/// The colour of a frame's slot: `zoneColor`, or a per-key slot's first
/// key colour.
fn slot_color(slot: &Value) -> Option<Rgb8> {
    if let Some(c) = slot.get("zoneColor").and_then(color_of) {
        return Some(c);
    }
    slot.get("perKeyMap")?.get("colorCodeMap")?.as_object()?.values().find_map(color_of)
}

/// Mixes `a` into `b` by `k` (any real: curves may overshoot).
fn mix(a: Rgb8, b: Rgb8, k: f32) -> [f32; 3] {
    [0, 1, 2].map(|i| {
        let (a, b) = (f32::from(a[i]) / 255.0, f32::from(b[i]) / 255.0);
        a + (b - a) * k
    })
}

/// SplitMix64: the random order of pass `seed`.
fn splitmix(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

impl Keyframes {
    /// Two frames, `first` then `second`, G HUB's default timing.
    pub fn new(first: Rgb8, second: Rgb8) -> Self {
        let mut frames = [Frame::new([0; 3]); MAX_FRAMES];
        frames[0] = Frame::new(first);
        frames[1] = Frame::new(second);
        Self { frames, len: 2, speed_ms: DEFAULT_SPEED_MS, direction: Direction::Cycle }
    }

    /// The frames.
    pub fn frames(&self) -> &[Frame] {
        &self.frames[..usize::from(self.len)]
    }

    /// Frame `i`, to change it.
    pub fn frame_mut(&mut self, i: usize) -> Option<&mut Frame> {
        self.frames[..usize::from(self.len)].get_mut(i)
    }

    /// Number of frames.
    pub fn len(&self) -> usize {
        usize::from(self.len)
    }

    /// Never: an animation has at least two frames.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// `frame` inserted at `at` (clamped to the end); `false` when full.
    pub fn insert(&mut self, at: usize, frame: Frame) -> bool {
        let n = self.len();
        if n >= MAX_FRAMES {
            return false;
        }
        let at = at.min(n);
        self.frames.copy_within(at..n, at + 1);
        self.frames[at] = Self::bounded(frame);
        self.len += 1;
        true
    }

    /// Frame `at` removed; `false` at two frames (G HUB keeps two).
    pub fn remove(&mut self, at: usize) -> bool {
        let n = self.len();
        if n <= MIN_FRAMES || at >= n {
            return false;
        }
        self.frames.copy_within(at + 1..n, at);
        self.len -= 1;
        true
    }

    /// Frame `from` moved to `to` (the others shift, as G HUB's drag).
    pub fn move_frame(&mut self, from: usize, to: usize) {
        let n = self.len();
        if from >= n || to >= n || from == to {
            return;
        }
        let f = self.frames[from];
        if from < to {
            self.frames.copy_within(from + 1..=to, from);
        } else {
            self.frames.copy_within(to..from, to + 1);
        }
        self.frames[to] = f;
    }

    /// `speed` on G HUB's grid (50–1000 ms by 10).
    pub fn speed_of(ms: f64) -> u16 {
        let step = f64::from(SPEED_STEP_MS);
        ((ms / step).round() * step).clamp(f64::from(SPEED_MS.0), f64::from(SPEED_MS.1)) as u16
    }

    fn bounded(mut f: Frame) -> Frame {
        f.length = f.length.clamp(1, MAX_LENGTH);
        f
    }

    /// Reads `keyframeInfo` (`info`), with the layer's `keyframeMetadata`
    /// (`metadata`, its `speed` and `direction` win) for zone `zone`
    /// (`ZONE_PRIMARY`…): each frame's `zone` slot, or its first slot.
    /// Frames beyond 27 are dropped; fewer than two are padded with black.
    pub fn of(info: Option<&Value>, metadata: Option<&Value>, zone: &str) -> Self {
        let mut out = Self::new([0; 3], [0; 3]);
        out.len = 0;
        let pick = |key: &str| {
            metadata
                .and_then(|m| m.get(key))
                .filter(|v| !v.is_null())
                .or_else(|| info.and_then(|i| i.get(key)))
        };
        if let Some(ms) = pick("speed").and_then(Value::as_f64).filter(|ms| *ms >= 1.0) {
            out.speed_ms = Self::speed_of(ms);
        }
        out.direction = pick("direction").and_then(Value::as_str).map(Direction::of).unwrap_or_default();
        if let Some(map) = info.and_then(|i| i.get("keyframeMap")).and_then(Value::as_object) {
            // Keys are indices: their numeric order (a map may come
            // unordered, and "10" sorts before "2").
            for i in 0..MAX_FRAMES {
                let mut key = [0u8; 2];
                let key = format_index(i, &mut key);
                let Some(f) = map.get(key) else { break };
                let slots = f.get("lightingSlots").and_then(|s| s.get("infoMap")).and_then(Value::as_object);
                let color = slots
                    .and_then(|s| s.get(zone).and_then(slot_color).or_else(|| s.values().find_map(slot_color)))
                    .unwrap_or([0; 3]);
                let length = f.get("length").and_then(Value::as_u64).filter(|l| *l >= 1).unwrap_or(1);
                let curve = f.get("curveType").and_then(Value::as_str).map(Curve::of).unwrap_or_default();
                out.frames[i] = Frame { color, length: length.min(u64::from(MAX_LENGTH)) as u16, curve };
                out.len += 1;
            }
        }
        while out.len() < MIN_FRAMES {
            out.frames[out.len()] = Frame::new([0; 3]);
            out.len += 1;
        }
        out
    }

    /// `keyframeInfo` of zone `zone` (G HUB's shape).
    pub fn to_info(&self, zone: &str) -> Value {
        let mut map = Map::new();
        for (i, f) in self.frames().iter().enumerate() {
            let mut slots = Map::new();
            slots.insert(zone.to_owned(), json!({ "zoneColor": hex(f.color) }));
            map.insert(
                i.to_string(),
                json!({ "curveType": f.curve.name(), "length": f.length, "lightingSlots": { "infoMap": slots } }),
            );
        }
        json!({ "direction": self.direction.name(), "speed": self.speed_ms, "keyframeMap": map })
    }

    /// `keyframeMetadata` of the layer (`index`: the frame shown first).
    pub fn metadata(&self) -> Value {
        json!({ "index": 0, "speed": self.speed_ms, "direction": self.direction.name() })
    }

    /// Duration of frame `i`, ms.
    fn duration(&self, i: usize) -> u64 {
        u64::from(self.frames[i].length.max(1)) * u64::from(self.speed_ms.max(1))
    }

    /// One pass over every frame, ms.
    pub fn pass_ms(&self) -> u64 {
        (0..self.len()).map(|i| self.duration(i)).sum::<u64>().max(1)
    }

    /// Time after which the animation repeats, ms (`RANDOM` never does: a
    /// preview loops over sixteen passes).
    pub fn cycle_ms(&self) -> u64 {
        match self.direction {
            Direction::Bounce => 2 * self.forward_ms(),
            Direction::Random => 16 * self.pass_ms(),
            Direction::Cycle | Direction::ReverseCycle => self.pass_ms(),
        }
    }

    /// Frames 0 to last without the way back, ms.
    fn forward_ms(&self) -> u64 {
        (0..self.len().saturating_sub(1)).map(|i| self.duration(i)).sum::<u64>().max(1)
    }

    /// Transition `from` → `to`, `elapsed` ms into frame `from`'s time.
    fn between(&self, from: usize, to: usize, elapsed: u64) -> [f32; 3] {
        let f = self.frames[from];
        let x = elapsed as f32 / self.duration(from) as f32;
        mix(f.color, self.frames[to].color, f.curve.ease(x))
    }

    /// Frame order of `RANDOM` pass `pass` (first [`Self::len`] entries).
    fn order(&self, pass: u64) -> [u8; MAX_FRAMES] {
        let mut order: [u8; MAX_FRAMES] = std::array::from_fn(|i| i as u8);
        let mut state = pass;
        for i in (1..self.len()).rev() {
            let j = (splitmix(&mut state) % (i as u64 + 1)) as usize;
            order.swap(i, j);
        }
        order
    }

    /// The colour at `t_ms` (0..1 per channel, may overshoot with
    /// `OUTINBACK`).
    pub fn color_at(&self, t_ms: u64) -> [f32; 3] {
        let n = self.len();
        match self.direction {
            Direction::Cycle => self.cycle_at(t_ms % self.pass_ms()),
            Direction::ReverseCycle => {
                let pass = self.pass_ms();
                self.cycle_at((pass - t_ms % pass) % pass)
            }
            Direction::Bounce => {
                let forward = self.forward_ms();
                let p = t_ms % (2 * forward);
                let mut q = if p < forward { p } else { 2 * forward - p };
                for i in 0..n - 1 {
                    let d = self.duration(i);
                    if q < d {
                        return self.between(i, i + 1, q);
                    }
                    q -= d;
                }
                mix(self.frames[n - 1].color, self.frames[n - 1].color, 0.0)
            }
            Direction::Random => {
                let pass = self.pass_ms();
                let (index, mut q) = (t_ms / pass, t_ms % pass);
                let order = self.order(index);
                for k in 0..n {
                    let from = usize::from(order[k]);
                    let d = self.duration(from);
                    if q < d {
                        let to = if k + 1 < n { usize::from(order[k + 1]) } else { usize::from(self.order(index + 1)[0]) };
                        return self.between(from, to, q);
                    }
                    q -= d;
                }
                mix(self.frames[0].color, self.frames[0].color, 0.0)
            }
        }
    }

    /// `CYCLE` at `q` ms into a pass.
    fn cycle_at(&self, mut q: u64) -> [f32; 3] {
        let n = self.len();
        for i in 0..n {
            let d = self.duration(i);
            if q < d {
                return self.between(i, (i + 1) % n, q);
            }
            q -= d;
        }
        mix(self.frames[0].color, self.frames[0].color, 0.0)
    }

    /// Where frame `i` starts in a pass (forward order), ms.
    pub fn start_ms(&self, i: usize) -> u64 {
        (0..i.min(self.len())).map(|j| self.duration(j)).sum()
    }
}

/// `i` (< 100) as decimal text in `buf`, without allocating.
fn format_index(i: usize, buf: &mut [u8; 2]) -> &str {
    let len = if i < 10 {
        buf[0] = b'0' + i as u8;
        1
    } else {
        buf[0] = b'0' + (i / 10) as u8;
        buf[1] = b'0' + (i % 10) as u8;
        2
    };
    std::str::from_utf8(&buf[..len]).unwrap_or("0")
}

#[cfg(test)]
mod tests {
    use super::{Curve, Direction, Frame, Keyframes, MAX_FRAMES};
    use serde_json::json;

    fn rgb(c: [f32; 3]) -> [u8; 3] {
        c.map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8)
    }

    /// G HUB's shape (`lighting/effects/*.json`): frames by index, the zone
    /// slot's colour, `length × speed` per frame; the layer's metadata
    /// wins over `info`.
    #[test]
    fn reads_and_writes_g_hub_frames() {
        let info = json!({"direction": "BOUNCE", "speed": 150, "keyframeMap": {
            "1": {"curveType": "INCIRC", "length": 3, "lightingSlots": {"infoMap": {
                "ZONE_PRIMARY": {"zoneColor": {"hex": "#00FF00"}}}}},
            "0": {"length": 5, "lightingSlots": {"infoMap": {
                "ZONE_BRANDING": {"zoneColor": {"hex": "#0000FF"}},
                "ZONE_PRIMARY": {"zoneColor": {"hex": "#FF0000"}}}}},
        }});
        let k = Keyframes::of(Some(&info), None, "ZONE_PRIMARY");
        assert_eq!((k.len(), k.speed_ms, k.direction), (2, 150, Direction::Bounce));
        assert_eq!(k.frames()[0], Frame { color: [255, 0, 0], length: 5, curve: Curve::Linear });
        assert_eq!(k.frames()[1], Frame { color: [0, 255, 0], length: 3, curve: Curve::InCirc });
        let branding = Keyframes::of(Some(&info), None, "ZONE_BRANDING");
        assert_eq!(branding.frames()[0].color, [0, 0, 255]);
        assert_eq!(branding.frames()[1].color, [0, 255, 0], "a frame without the zone: its first slot");

        let meta = json!({"index": 0, "speed": 333, "direction": "RANDOM"});
        let k2 = Keyframes::of(Some(&info), Some(&meta), "ZONE_PRIMARY");
        assert_eq!((k2.speed_ms, k2.direction), (330, Direction::Random), "metadata wins, speed on the 10 ms grid");

        let back = Keyframes::of(Some(&k.to_info("ZONE_PRIMARY")), None, "ZONE_PRIMARY");
        assert_eq!(back, k, "round trip");
        assert_eq!(k.to_info("ZONE_PRIMARY")["keyframeMap"]["1"]["curveType"], "INCIRC");

        // A per-key slot (G HUB's keyboard prefabs): its first key colour.
        let perkey = json!({"keyframeMap": {"0": {"length": 2, "lightingSlots": {"infoMap": {
            "PERKEY_KEYBOARD": {"perKeyMap": {"colorCodeMap": {"4": {"hex": "#123456", "tag": ""}}}}}}}}});
        let k3 = Keyframes::of(Some(&perkey), None, "ZONE_PRIMARY");
        assert_eq!((k3.len(), k3.frames()[0].color, k3.speed_ms), (2, [0x12, 0x34, 0x56], 200), "padded to two");
    }

    #[test]
    fn frames_are_bounded_and_moved() {
        let mut k = Keyframes::new([1; 3], [2; 3]);
        assert!(!k.remove(0), "two frames at least");
        for i in 2..MAX_FRAMES {
            assert!(k.insert(i, Frame::new([i as u8; 3])));
        }
        assert!(!k.insert(0, Frame::new([0; 3])), "27 frames at most");
        k.move_frame(0, 3);
        assert_eq!(k.frames()[..4].iter().map(|f| f.color[0]).collect::<Vec<_>>(), vec![2, 2, 3, 1]);
        k.move_frame(3, 0);
        assert_eq!(k.frames()[0].color, [1; 3]);
        assert!(k.remove(1));
        assert_eq!((k.len(), k.frames()[2].color), (MAX_FRAMES - 1, [3; 3]));
        assert_eq!(Keyframes::speed_of(5.0), 50);
        assert_eq!(Keyframes::speed_of(5000.0), 1000);
    }

    /// Frame `i` is the transition from its colour to the next one, over
    /// `length × speed` ms, eased by its curve; the last goes back to the
    /// first.
    #[test]
    fn cycle_timing_and_curves() {
        let mut k = Keyframes::new([255, 0, 0], [0, 0, 255]);
        k.speed_ms = 100;
        k.frame_mut(1).unwrap().length = 10;
        assert_eq!(k.pass_ms(), 1500);
        assert_eq!(rgb(k.color_at(0)), [255, 0, 0]);
        assert_eq!(rgb(k.color_at(250)), [128, 0, 128], "half way, linear");
        assert_eq!(rgb(k.color_at(500)), [0, 0, 255]);
        assert_eq!(rgb(k.color_at(1000)), [128, 0, 128], "back to the first frame");
        assert_eq!(rgb(k.color_at(1500)), [255, 0, 0], "periodic");
        k.frame_mut(0).unwrap().curve = Curve::None;
        assert_eq!(rgb(k.color_at(499)), [255, 0, 0], "NONE holds the colour");
        k.frame_mut(0).unwrap().curve = Curve::InOutCubic;
        let early = rgb(k.color_at(100))[2];
        assert!(early < 51, "ease-in starts slowly: {early}");
        assert!((Curve::InOutQuad.ease(0.5) - 0.5).abs() < 0.01);
        assert!(Curve::OutInBack.ease(0.1) > 0.1, "overshoot curves stay finite");
        assert_eq!(Curve::of("OUTCIRC"), Curve::OutCirc);
        assert_eq!(Curve::of("bogus"), Curve::Linear);
    }

    #[test]
    fn bounce_reverse_and_random() {
        let mut k = Keyframes::new([255, 0, 0], [0, 255, 0]);
        k.insert(2, Frame::new([0, 0, 255]));
        k.speed_ms = 100;
        k.direction = Direction::Bounce;
        assert_eq!(k.cycle_ms(), 2000);
        assert_eq!(rgb(k.color_at(1000)), [0, 0, 255], "the last frame, then back");
        assert_eq!(rgb(k.color_at(1500)), [0, 255, 0]);
        assert_eq!(rgb(k.color_at(2000)), [255, 0, 0]);

        k.direction = Direction::ReverseCycle;
        assert_eq!(rgb(k.color_at(500)), [0, 0, 255], "time reversed: the last frame first");

        k.direction = Direction::Random;
        let pass = k.pass_ms();
        for p in 0..4 {
            let starts: Vec<[u8; 3]> = (0..3).map(|i| rgb(k.color_at(p * pass + i * 500))).collect();
            let mut sorted = starts.clone();
            sorted.sort_unstable();
            assert_eq!(sorted, vec![[0, 0, 255], [0, 255, 0], [255, 0, 0]], "each frame once per pass");
        }
        assert_eq!(k.color_at(1234), k.color_at(1234), "deterministic: every zone agrees");
    }
}
