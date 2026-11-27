//! Lighting view-model helpers: original colour palettes (the five palette
//! families G HUB exposes under `/lighting/palette/*`, with Open G HUB's own
//! colours) and animation prefabs mapped onto firmware effects.

use crate::mock::Effect;

/// Black (KITT's default background, G HUB's `bgColor`).
pub const BLACK: Hsl = Hsl { h: 0.0, s: 0.0, l: 0.0 };

/// A colour as hue (degrees), saturation and lightness (0..1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hsl {
    pub h: f32,
    pub s: f32,
    pub l: f32,
}

const fn c(h: f32, s: f32, l: f32) -> Hsl {
    Hsl { h, s, l }
}

/// Saturation / lightness used by the hue picker (vivid LED colours).
pub const VIVID_S: f32 = 0.85;
pub const VIVID_L: f32 = 0.55;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaletteKind {
    Signature,
    Vibrant,
    Pastel,
    Mono,
    Custom,
}

impl PaletteKind {
    pub const ALL: [PaletteKind; 5] = [Self::Signature, Self::Vibrant, Self::Pastel, Self::Mono, Self::Custom];

    pub fn label_key(self) -> &'static str {
        match self {
            Self::Signature => "OGH_PALETTE_SIGNATURE",
            Self::Vibrant => "OGH_PALETTE_VIBRANT",
            Self::Pastel => "OGH_PALETTE_PASTEL",
            Self::Mono => "OGH_PALETTE_MONO",
            Self::Custom => "OGH_PALETTE_CUSTOM",
        }
    }

    /// Built-in colours (empty for `Custom`, which the user fills).
    pub fn colors(self) -> &'static [Hsl] {
        match self {
            // Open G HUB signature: teal-led cool spectrum with warm accents.
            Self::Signature => const { &[
                c(172.0, 0.85, 0.55),
                c(190.0, 0.90, 0.55),
                c(220.0, 0.85, 0.58),
                c(265.0, 0.80, 0.62),
                c(310.0, 0.80, 0.58),
                c(8.0, 0.85, 0.62),
                c(40.0, 0.95, 0.55),
                c(95.0, 0.75, 0.50),
            ] },
            Self::Vibrant => const { &[
                c(0.0, 1.0, 0.50),
                c(28.0, 1.0, 0.50),
                c(54.0, 1.0, 0.50),
                c(120.0, 1.0, 0.45),
                c(180.0, 1.0, 0.45),
                c(225.0, 1.0, 0.55),
                c(275.0, 1.0, 0.55),
                c(325.0, 1.0, 0.55),
            ] },
            Self::Pastel => const { &[
                c(350.0, 0.70, 0.80),
                c(25.0, 0.75, 0.80),
                c(50.0, 0.75, 0.80),
                c(110.0, 0.55, 0.78),
                c(165.0, 0.55, 0.76),
                c(200.0, 0.70, 0.80),
                c(240.0, 0.65, 0.82),
                c(285.0, 0.60, 0.82),
            ] },
            Self::Mono => const { &[
                c(0.0, 0.0, 0.95),
                c(0.0, 0.0, 0.82),
                c(0.0, 0.0, 0.70),
                c(0.0, 0.0, 0.58),
                c(0.0, 0.0, 0.46),
                c(0.0, 0.0, 0.34),
                c(210.0, 0.18, 0.75),
                c(30.0, 0.18, 0.75),
            ] },
            Self::Custom => &[],
        }
    }
}

/// Effect period range (G HUB: 1000–20000 ms, 100 ms steps; F-LGT-03).
pub const PERIOD_MIN_MS: u32 = 1000;
pub const PERIOD_MAX_MS: u32 = 20000;

/// RIPPLE's rate range (G HUB: 2–200, 1 ms steps, default 20).
pub const RIPPLE_MIN_MS: u32 = 2;
pub const RIPPLE_MAX_MS: u32 = 200;

/// Rate range of effect `e`: `(min, max, step, default)`, ms. G HUB's
/// sliders: RIPPLE 2–200 (default 20), STARLIGHT's speed 100–10000,
/// ECHO_PRESS's 1000–10000, the others 1000–20000 (default 5000).
pub fn rate_range(e: Effect) -> (u32, u32, u32, u32) {
    use ogh_model::lighting_adv::{ECHO_SPEED, STARLIGHT_SPEED};
    match e {
        Effect::Ripple => (RIPPLE_MIN_MS, RIPPLE_MAX_MS, 1, 20),
        Effect::Starlight => (STARLIGHT_SPEED.0, STARLIGHT_SPEED.1, 100, 2000),
        Effect::EchoPress => (ECHO_SPEED.0, ECHO_SPEED.1, 100, 2000),
        _ => (PERIOD_MIN_MS, PERIOD_MAX_MS, 100, 5000),
    }
}

/// Rate of effect `e` at the (inverted) rate slider position `f`.
pub fn rate_of_frac(e: Effect, f: f32) -> u32 {
    let (min, max, step, _) = rate_range(e);
    let ms = max as f32 - f.clamp(0.0, 1.0) * (max - min) as f32;
    ((ms / step as f32).round() as u32 * step).clamp(min, max)
}

/// Rate slider position of `period_ms` for effect `e`.
pub fn frac_of_rate(e: Effect, period_ms: u32) -> f32 {
    let (min, max, _, _) = rate_range(e);
    (max - period_ms.clamp(min, max)) as f32 / (max - min) as f32
}

/// `period_ms` kept when it is in `e`'s range, else G HUB's default for
/// `e`.
pub fn rate_for(e: Effect, period_ms: u32) -> u32 {
    let (min, max, _, default) = rate_range(e);
    if (min..=max).contains(&period_ms) {
        period_ms
    } else {
        default
    }
}

/// F-LGT-11: star count (5–100) of slider position `f`.
pub fn star_count_of_frac(f: f32) -> u8 {
    let (min, max) = ogh_model::lighting_adv::STAR_COUNT;
    (f32::from(min) + f.clamp(0.0, 1.0) * f32::from(max - min)).round() as u8
}

/// Slider position of a star count.
pub fn frac_of_star_count(n: u8) -> f32 {
    let (min, max) = ogh_model::lighting_adv::STAR_COUNT;
    f32::from(n.clamp(min, max) - min) / f32::from(max - min)
}

/// F-LGT-09: colour boost (0–3, G HUB's 0–100 %) of slider position `f`,
/// on whole percents.
pub fn color_boost_of_frac(f: f32) -> f32 {
    (f.clamp(0.0, 1.0) * 100.0).round() / 100.0 * ogh_model::lighting_adv::COLOR_BOOST_MAX
}

/// Percent shown for a colour boost.
pub fn percent_of_color_boost(boost: f32) -> u32 {
    (boost / ogh_model::lighting_adv::COLOR_BOOST_MAX * 100.0).round().clamp(0.0, 100.0) as u32
}

/// F-LGT-09: sampling frequency (Hz) of slider position `f`.
pub fn sample_rate_of_frac(f: f32) -> u8 {
    let (min, max) = ogh_model::lighting_adv::SAMPLE_RATE_HZ;
    (f32::from(min) + f.clamp(0.0, 1.0) * f32::from(max - min)).round() as u8
}

/// Slider position of a sampling frequency.
pub fn frac_of_sample_rate(hz: u8) -> f32 {
    let (min, max) = ogh_model::lighting_adv::SAMPLE_RATE_HZ;
    f32::from(hz.clamp(min, max) - min) / f32::from(max - min)
}

/// F-LGT-09: screen regions offered by the region editor: the whole
/// screen, then G HUB's named samples (`DEVICE_LIGHTING_EFFECT_SCREEN_
/// SAMPLER_*`; HYPOTHESIS: a third of the screen each, their geometry is
/// not observed).
pub fn region_presets() -> [(&'static str, ogh_model::lighting_adv::Region); 9] {
    use ogh_model::lighting_adv::Region;
    let third = |col: f32, row: f32| Region::from_rect(col / 3.0, row / 3.0, 1.0 / 3.0, 1.0 / 3.0);
    // Laid out as the screen, three by three.
    [
        ("DEVICE_LIGHTING_EFFECT_SCREEN_SAMPLER_TOP_LEFT", third(0.0, 0.0)),
        ("OGH_SCREEN_SAMPLER_WHOLE_SCREEN", Region::FULL),
        ("DEVICE_LIGHTING_EFFECT_SCREEN_SAMPLER_TOP_RIGHT", third(2.0, 0.0)),
        ("DEVICE_LIGHTING_EFFECT_SCREEN_SAMPLER_MID_LEFT", third(0.0, 1.0)),
        ("DEVICE_LIGHTING_EFFECT_SCREEN_SAMPLER_CENTER", third(1.0, 1.0)),
        ("DEVICE_LIGHTING_EFFECT_SCREEN_SAMPLER_MID_RIGHT", third(2.0, 1.0)),
        ("DEVICE_LIGHTING_EFFECT_SCREEN_SAMPLER_BOTTOM_LEFT", third(0.0, 2.0)),
        ("DEVICE_LIGHTING_EFFECT_SCREEN_SAMPLER_BOTTOM_CENTER", third(1.0, 2.0)),
        ("DEVICE_LIGHTING_EFFECT_SCREEN_SAMPLER_BOTTOM_RIGHT", third(2.0, 2.0)),
    ]
}

/// A region edit of the region editor's sliders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegionEdge {
    /// Left edge position.
    X,
    /// Top edge position.
    Y,
    /// Width.
    Width,
    /// Height.
    Height,
}

/// `region` with `edge` at slider position `f` (positions span the room
/// the size leaves; sizes keep the position, shrinking it when needed).
pub fn region_with(region: ogh_model::lighting_adv::Region, edge: RegionEdge, f: f32) -> ogh_model::lighting_adv::Region {
    use ogh_model::lighting_adv::{Region, MIN_REGION};
    let (x, y, w, h) = region.rect();
    let f = (f.clamp(0.0, 1.0) * 100.0).round() / 100.0;
    match edge {
        RegionEdge::X => Region::from_rect(f * (1.0 - w), y, w, h),
        RegionEdge::Y => Region::from_rect(x, f * (1.0 - h), w, h),
        RegionEdge::Width => {
            let w = MIN_REGION + f * (1.0 - MIN_REGION);
            Region::from_rect(x.min(1.0 - w), y, w, h)
        }
        RegionEdge::Height => {
            let h = MIN_REGION + f * (1.0 - MIN_REGION);
            Region::from_rect(x, y.min(1.0 - h), w, h)
        }
    }
}

/// Slider position of `edge` of `region`.
pub fn region_frac(region: ogh_model::lighting_adv::Region, edge: RegionEdge) -> f32 {
    use ogh_model::lighting_adv::MIN_REGION;
    let (x, y, w, h) = region.rect();
    let pos = |p: f32, size: f32| if size >= 1.0 { 0.0 } else { (p / (1.0 - size)).clamp(0.0, 1.0) };
    match edge {
        RegionEdge::X => pos(x, w),
        RegionEdge::Y => pos(y, h),
        RegionEdge::Width => ((w - MIN_REGION) / (1.0 - MIN_REGION)).clamp(0.0, 1.0),
        RegionEdge::Height => ((h - MIN_REGION) / (1.0 - MIN_REGION)).clamp(0.0, 1.0),
    }
}

/// Brightness (1–100 %) of slider position `f`.
pub fn brightness_of_frac(f: f32) -> u8 {
    (1.0 + f.clamp(0.0, 1.0) * 99.0).round() as u8
}

/// Maximum colours kept in the custom palette.
pub const CUSTOM_MAX: usize = 8;

/// F-LGT-19: `frameRate` of a `CUSTOM` effect for a slider position
/// (G HUB's 50–100 %, step 2).
pub fn frame_rate_of_frac(f: f32) -> u32 {
    use ogh_model::lighting::custom_effect::{MAX_PERCENT, MIN_PERCENT, frame_rate_of_percent};
    let span = (MAX_PERCENT - MIN_PERCENT) as f32;
    frame_rate_of_percent(MIN_PERCENT + (f.clamp(0.0, 1.0) * span).round() as u32)
}

/// Slider position of a `frameRate`.
pub fn frac_of_frame_rate(frame_rate: u32) -> f32 {
    use ogh_model::lighting::custom_effect::{MAX_PERCENT, MIN_PERCENT, percent_of_frame_rate};
    (percent_of_frame_rate(frame_rate) - MIN_PERCENT) as f32 / (MAX_PERCENT - MIN_PERCENT) as f32
}

/// Adds a colour to the custom palette (most recent first, no duplicates,
/// oldest dropped beyond [`CUSTOM_MAX`]).
pub fn add_custom(palette: &mut Vec<Hsl>, color: Hsl) {
    palette.retain(|c| (c.h - color.h).abs() > 0.5 || (c.s - color.s).abs() > 0.01 || (c.l - color.l).abs() > 0.01);
    palette.insert(0, color);
    palette.truncate(CUSTOM_MAX);
}

/// An animation prefab: an original name and its firmware approximation.
pub struct Prefab {
    pub key: &'static str,
    pub effect: Effect,
    pub color: Hsl,
    pub period_ms: u32,
}

pub const PREFABS: &[Prefab] = &[
    Prefab { key: "OGH_ANIM_AURORA", effect: Effect::Cycle, color: c(150.0, 0.8, 0.55), period_ms: 12000 },
    Prefab { key: "OGH_ANIM_EMBER", effect: Effect::Breathing, color: c(15.0, 0.95, 0.55), period_ms: 4000 },
    Prefab { key: "OGH_ANIM_TIDE", effect: Effect::Cycle, color: c(190.0, 0.9, 0.55), period_ms: 6000 },
    Prefab { key: "OGH_ANIM_STARFIELD", effect: Effect::Breathing, color: c(220.0, 0.6, 0.75), period_ms: 8000 },
    Prefab { key: "OGH_ANIM_HEARTBEAT", effect: Effect::Breathing, color: c(350.0, 0.9, 0.55), period_ms: 1200 },
    Prefab { key: "OGH_ANIM_PRISM", effect: Effect::Cycle, color: c(0.0, 0.9, 0.55), period_ms: 2500 },
    Prefab { key: "OGH_ANIM_NEON_RAIN", effect: Effect::Breathing, color: c(300.0, 0.85, 0.6), period_ms: 3000 },
    Prefab { key: "OGH_ANIM_CAMPFIRE", effect: Effect::Breathing, color: c(28.0, 1.0, 0.52), period_ms: 2200 },
];

#[cfg(test)]
mod rate_tests {
    use super::{frac_of_rate, rate_for, rate_of_frac};
    use crate::mock::Effect;

    /// F-LGT-06: RIPPLE's rate slider covers G HUB's 2–200 (inverted), the
    /// other effects 1000–20000; changing effect brings the rate into the
    /// new range.
    #[test]
    fn rate_per_effect() {
        assert_eq!(rate_of_frac(Effect::Ripple, 0.0), 200);
        assert_eq!(rate_of_frac(Effect::Ripple, 1.0), 2);
        assert_eq!(rate_of_frac(Effect::Kitt, 1.0), 1000);
        for p in [2, 20, 117, 200] {
            assert_eq!(rate_of_frac(Effect::Ripple, frac_of_rate(Effect::Ripple, p)), p, "round trip {p}");
        }
        assert_eq!(rate_for(Effect::Ripple, 5000), 20);
        assert_eq!(rate_for(Effect::Ripple, 50), 50);
        assert_eq!(rate_for(Effect::Kitt, 20), 5000);
        assert_eq!(rate_for(Effect::Decomposition, 8000), 8000);
    }
}

#[cfg(test)]
mod tests {
    use super::{add_custom, brightness_of_frac, c, frac_of_rate, rate_of_frac, PaletteKind, CUSTOM_MAX};
    use crate::mock::Effect;

    /// F-LGT-03: the rate slider covers 1000–20000 ms in 100 ms steps,
    /// inverted (right is faster); brightness 1–100 %.
    #[test]
    fn effect_ranges() {
        assert_eq!(rate_of_frac(Effect::Cycle, 0.0), 20000);
        assert_eq!(rate_of_frac(Effect::Cycle, 1.0), 1000);
        assert_eq!(rate_of_frac(Effect::Cycle, 0.5), 10500);
        assert_eq!(rate_of_frac(Effect::Cycle, -3.0), 20000);
        assert_eq!(rate_of_frac(Effect::Cycle, 7.0), 1000);
        for f in [0.0, 0.123, 0.5, 0.999, 1.0] {
            let p = rate_of_frac(Effect::Cycle, f);
            assert_eq!(p % 100, 0, "100 ms steps");
            assert_eq!(rate_of_frac(Effect::Cycle, frac_of_rate(Effect::Cycle, p)), p, "round trip {p}");
        }
        assert_eq!(frac_of_rate(Effect::Cycle, 500), 1.0, "below range clamps to fastest");
        assert_eq!(brightness_of_frac(0.0), 1);
        assert_eq!(brightness_of_frac(1.0), 100);
    }

    #[test]
    fn palettes_are_full_and_custom_is_bounded() {
        for kind in PaletteKind::ALL {
            let n = kind.colors().len();
            assert!(kind == PaletteKind::Custom || n == 8, "{kind:?}");
        }
        let mut custom = Vec::new();
        for i in 0..12 {
            add_custom(&mut custom, c(i as f32 * 20.0, 0.8, 0.5));
        }
        assert_eq!(custom.len(), CUSTOM_MAX);
        assert_eq!(custom[0].h, 220.0);
        add_custom(&mut custom, c(160.0, 0.8, 0.5));
        assert_eq!(custom.len(), CUSTOM_MAX, "re-adding moves to front");
        assert_eq!(custom[0].h, 160.0);
    }
}

#[cfg(test)]
mod advanced_tests {
    use super::{
        color_boost_of_frac, frac_of_rate, frac_of_sample_rate, frac_of_star_count, percent_of_color_boost, rate_for,
        rate_of_frac, region_frac, region_presets, region_with, sample_rate_of_frac, star_count_of_frac, RegionEdge,
    };
    use crate::mock::Effect;
    use ogh_model::lighting_adv::Region;

    /// F-LGT-11: G HUB's speed sliders (inverted) and star count.
    #[test]
    fn starlight_and_echo_sliders() {
        assert_eq!((rate_of_frac(Effect::Starlight, 0.0), rate_of_frac(Effect::Starlight, 1.0)), (10_000, 100));
        assert_eq!((rate_of_frac(Effect::EchoPress, 0.0), rate_of_frac(Effect::EchoPress, 1.0)), (10_000, 1000));
        assert_eq!(rate_of_frac(Effect::EchoPress, frac_of_rate(Effect::EchoPress, 4300)), 4300);
        assert_eq!((rate_for(Effect::Starlight, 50), rate_for(Effect::EchoPress, 500)), (2000, 2000));
        assert_eq!((star_count_of_frac(0.0), star_count_of_frac(1.0)), (5, 100));
        assert_eq!(star_count_of_frac(frac_of_star_count(42)), 42);
    }

    /// F-LGT-09: colour boost 0–100 % (0–3), frequency 1–30 Hz, regions.
    #[test]
    fn screen_sampler_sliders() {
        assert_eq!((color_boost_of_frac(0.0), color_boost_of_frac(1.0)), (0.0, 3.0));
        assert_eq!(percent_of_color_boost(color_boost_of_frac(0.37)), 37);
        assert_eq!((sample_rate_of_frac(0.0), sample_rate_of_frac(1.0)), (1, 30));
        assert_eq!(sample_rate_of_frac(frac_of_sample_rate(20)), 20);
        let presets = region_presets();
        assert_eq!(presets[1].1, Region::FULL);
        assert!(presets.iter().filter(|(_, r)| *r != Region::FULL).all(|(_, r)| (r.width() - 1.0 / 3.0).abs() < 1e-5));
        // Moving keeps the size and the region on screen; resizing keeps it
        // on screen too.
        let r = region_with(Region::NEW, RegionEdge::X, 1.0);
        assert!((r.right).abs() < 1e-5 && (r.width() - 0.2).abs() < 1e-5, "{r:?}");
        let r = region_with(r, RegionEdge::Width, 1.0);
        assert_eq!((r.left, r.right), (0.0, 0.0));
        assert!((region_frac(r, RegionEdge::Width) - 1.0).abs() < 1e-5);
        let r = region_with(Region::FULL, RegionEdge::Height, 0.5);
        assert!((region_frac(r, RegionEdge::Height) - 0.5).abs() < 0.01 && r.top == 0.0);
        assert!((region_frac(region_with(r, RegionEdge::Y, 0.3), RegionEdge::Y) - 0.3).abs() < 0.01);
    }
}

#[cfg(test)]
mod frame_rate_tests {
    use super::{frac_of_frame_rate, frame_rate_of_frac};

    /// F-LGT-19: the slider spans G HUB's 50–100 % (`frameRate` 64–32).
    #[test]
    fn frame_rate_slider() {
        assert_eq!(frame_rate_of_frac(0.0), 64);
        assert_eq!(frame_rate_of_frac(1.0), 32);
        assert_eq!(frame_rate_of_frac(-1.0), 64);
        assert_eq!(frac_of_frame_rate(32), 1.0);
        assert_eq!(frac_of_frame_rate(64), 0.0);
        assert_eq!(frame_rate_of_frac(frac_of_frame_rate(40)), 40);
    }
}
