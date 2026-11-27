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

/// Period of the (inverted, right is faster) rate slider position `f`.
pub fn period_of_frac(f: f32) -> u32 {
    let span = (PERIOD_MAX_MS - PERIOD_MIN_MS) as f32;
    let ms = PERIOD_MAX_MS as f32 - f.clamp(0.0, 1.0) * span;
    ((ms / 100.0).round() as u32 * 100).clamp(PERIOD_MIN_MS, PERIOD_MAX_MS)
}

/// Rate slider position of `period_ms`.
pub fn frac_of_period(period_ms: u32) -> f32 {
    let p = period_ms.clamp(PERIOD_MIN_MS, PERIOD_MAX_MS);
    (PERIOD_MAX_MS - p) as f32 / (PERIOD_MAX_MS - PERIOD_MIN_MS) as f32
}

/// RIPPLE's rate range (G HUB: 2–200, 1 ms steps, default 20).
pub const RIPPLE_MIN_MS: u32 = 2;
pub const RIPPLE_MAX_MS: u32 = 200;

/// Rate of effect `e` at the (inverted) rate slider position `f`.
pub fn rate_of_frac(e: Effect, f: f32) -> u32 {
    if e == Effect::Ripple {
        let span = (RIPPLE_MAX_MS - RIPPLE_MIN_MS) as f32;
        (RIPPLE_MAX_MS as f32 - f.clamp(0.0, 1.0) * span).round() as u32
    } else {
        period_of_frac(f)
    }
}

/// Rate slider position of `period_ms` for effect `e`.
pub fn frac_of_rate(e: Effect, period_ms: u32) -> f32 {
    if e == Effect::Ripple {
        let p = period_ms.clamp(RIPPLE_MIN_MS, RIPPLE_MAX_MS);
        (RIPPLE_MAX_MS - p) as f32 / (RIPPLE_MAX_MS - RIPPLE_MIN_MS) as f32
    } else {
        frac_of_period(period_ms)
    }
}

/// `period_ms` kept when it is in `e`'s range, else G HUB's default for
/// `e` (RIPPLE 20, the others 5000).
pub fn rate_for(e: Effect, period_ms: u32) -> u32 {
    match e {
        Effect::Ripple if (RIPPLE_MIN_MS..=RIPPLE_MAX_MS).contains(&period_ms) => period_ms,
        Effect::Ripple => 20,
        _ if (PERIOD_MIN_MS..=PERIOD_MAX_MS).contains(&period_ms) => period_ms,
        _ => 5000,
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
    use super::*;

    /// F-LGT-03: the rate slider covers 1000–20000 ms in 100 ms steps,
    /// inverted (right is faster); brightness 1–100 %.
    #[test]
    fn effect_ranges() {
        assert_eq!(period_of_frac(0.0), 20000);
        assert_eq!(period_of_frac(1.0), 1000);
        assert_eq!(period_of_frac(0.5), 10500);
        assert_eq!(period_of_frac(-3.0), 20000);
        assert_eq!(period_of_frac(7.0), 1000);
        for f in [0.0, 0.123, 0.5, 0.999, 1.0] {
            let p = period_of_frac(f);
            assert_eq!(p % 100, 0, "100 ms steps");
            assert_eq!(period_of_frac(frac_of_period(p)), p, "round trip {p}");
        }
        assert_eq!(frac_of_period(500), 1.0, "below range clamps to fastest");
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
