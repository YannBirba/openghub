//! Lighting view-model helpers: original colour palettes (the five palette
//! families G HUB exposes under `/lighting/palette/*`, with Open G HUB's own
//! colours) and animation prefabs mapped onto firmware effects.

use crate::mock::Effect;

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

/// Maximum colours kept in the custom palette.
pub const CUSTOM_MAX: usize = 8;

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
mod tests {
    use super::*;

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
