//! Open G HUB design system.
//!
//! Visual identity ("desk light", reviewed with the unslop method): a quiet
//! graphite chrome, and one accent that is the light of the user's own
//! device. The accent follows the active device's LED colour (a fixed colour:
//! an animated effect never makes the interface blink), and falls back to the
//! brand teal. Depth comes from surface steps and hairlines, never from
//! glows; only the lighting previews carry coloured light ([`led_glow`]).
//! Tokens are plain functions and constants so every view reads from one
//! place; [`apply`] maps them onto the gpui-kit component theme so stock
//! components (switches, scrollbars…) match.

use std::time::Duration;

use gpui_kit::base::Spring;
use gpui_kit::component::theme::{Theme, ThemeMode};
use gpui_kit::*;

/// Builds an opaque color from a `0xRRGGBB` literal.
pub fn hex(rgb_hex: u32) -> Hsla {
    rgb(rgb_hex).into()
}

/// Builds a color from a `0xRRGGBB` literal and an alpha in `0..=1`.
pub fn hexa(rgb_hex: u32, alpha: f32) -> Hsla {
    hex(rgb_hex).alpha(alpha)
}

/// The accent colour (`0xRRGGBB`): the active device's LED colour, else the
/// brand teal. Set by [`set_accent`].
static ACCENT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(color::BRAND);

/// Makes `rgb` (`0xRRGGBB`) the accent; `None` restores the brand teal.
/// Colours too dark to read on the chrome are lifted. Returns `true` when
/// the accent changed (the caller re-applies the theme and redraws).
pub fn set_accent(rgb: Option<u32>) -> bool {
    let next = rgb.map(readable_accent).unwrap_or(color::BRAND);
    ACCENT.swap(next, std::sync::atomic::Ordering::Relaxed) != next
}

/// Relative luminance (WCAG) of `0xRRGGBB`.
fn luminance(rgb: u32) -> f32 {
    let c = |v: u32| {
        let s = ((rgb >> v) & 0xFF) as f32 / 255.0;
        if s <= 0.03928 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * c(16) + 0.7152 * c(8) + 0.0722 * c(0)
}

/// A LED colour as an accent: black or very dark colours (LEDs off, deep
/// blue) are mixed with white until they read on the graphite chrome
/// (luminance ≥ 0.18, about 4.5:1 against the surfaces).
pub fn readable_accent(rgb: u32) -> u32 {
    let mut c = rgb & 0xFF_FFFF;
    if c == 0 {
        return color::BRAND;
    }
    for _ in 0..12 {
        if luminance(c) >= 0.18 {
            break;
        }
        let mix = |v: u32| {
            let x = (c >> v) & 0xFF;
            (x + (255 - x) / 4) << v
        };
        c = mix(16) | mix(8) | mix(0);
    }
    c
}

/// Color tokens.
pub mod color {
    use super::{hex, hexa};
    use gpui_kit::Hsla;

    /// Brand teal: the accent when no device colour is known.
    pub const BRAND: u32 = 0x19E3C9;

    /// Window background (deepest layer).
    pub fn bg() -> Hsla {
        hex(0x090A0C)
    }
    /// Page background, slightly lifted.
    pub fn bg_raised() -> Hsla {
        hex(0x0C0D0F)
    }
    /// Cards, panels.
    pub fn surface() -> Hsla {
        hex(0x131417)
    }
    /// Hovered / nested surfaces.
    pub fn surface_2() -> Hsla {
        hex(0x17181C)
    }
    /// Controls (tracks, inputs).
    pub fn surface_3() -> Hsla {
        hex(0x1E2024)
    }
    /// Hairline: primary text at 8 %.
    pub fn border() -> Hsla {
        hexa(0xECEEF2, 0.08)
    }
    pub fn border_strong() -> Hsla {
        hexa(0xECEEF2, 0.16)
    }
    /// The accent: the active device's light (see [`super::set_accent`]).
    pub fn accent() -> Hsla {
        hex(super::ACCENT.load(std::sync::atomic::Ordering::Relaxed))
    }
    /// Selected fill: a surface step barely tinted by the accent (6 %), so
    /// a selection reads without a coloured slab; the accent itself goes on
    /// a small mark (text, edge, dot).
    pub fn accent_soft() -> Hsla {
        surface_3().blend(accent().alpha(0.06))
    }
    /// Text drawn on top of the accent (accents are kept light enough).
    pub fn on_accent() -> Hsla {
        hex(0x0A0B0D)
    }
    pub fn text() -> Hsla {
        hex(0xECEEF2)
    }
    pub fn text_secondary() -> Hsla {
        hex(0xA3A7B0)
    }
    pub fn text_muted() -> Hsla {
        hex(0x858A96)
    }
    pub fn text_disabled() -> Hsla {
        hex(0x4A4E57)
    }
    pub fn success() -> Hsla {
        hex(0x4CC38A)
    }
    pub fn warning() -> Hsla {
        hex(0xF5B547)
    }
    pub fn danger() -> Hsla {
        hex(0xE5484D)
    }
    pub fn scrim() -> Hsla {
        hexa(0x000000, 0.45)
    }
}

/// Spacing scale (4 px grid).
pub mod space {
    use gpui_kit::{Pixels, px};
    pub const XS: Pixels = px(4.);
    pub const SM: Pixels = px(8.);
    pub const MD: Pixels = px(12.);
    pub const LG: Pixels = px(16.);
    pub const XL: Pixels = px(24.);
    pub const XXL: Pixels = px(32.);
}

/// Corner radii.
pub mod radius {
    use gpui_kit::{Pixels, px};
    pub const SM: Pixels = px(6.);
    pub const MD: Pixels = px(8.);
    pub const LG: Pixels = px(12.);
    pub const XL: Pixels = px(18.);
    pub const PILL: Pixels = px(999.);
}

/// Type scale.
pub mod text_size {
    use gpui_kit::{Pixels, px};
    pub const CAPTION: Pixels = px(11.);
    pub const SMALL: Pixels = px(12.);
    pub const BODY: Pixels = px(14.);
    pub const LARGE: Pixels = px(16.);
    pub const TITLE: Pixels = px(20.);
    pub const DISPLAY: Pixels = px(28.);
}

/// Fixed layout metrics.
pub mod layout {
    use gpui_kit::{Pixels, px};
    pub const TOP_BAR_HEIGHT: Pixels = px(56.);
    /// Window opened at this size, and never smaller (F-SET-11).
    pub const WINDOW_DEFAULT_WIDTH: Pixels = px(1280.);
    pub const WINDOW_DEFAULT_HEIGHT: Pixels = px(800.);
    pub const WINDOW_MIN_WIDTH: Pixels = px(1024.);
    pub const WINDOW_MIN_HEIGHT: Pixels = px(768.);
    pub const TOOL_RAIL_WIDTH: Pixels = px(84.);
    pub const PANEL_WIDTH: Pixels = px(380.);
}

/// Motion tokens: critically damped springs (no overshoot, no bounce) and
/// short durations; one ease-out feel everywhere.
pub mod motion {
    use super::*;

    /// Hover / press feedback on small controls.
    pub fn spring_control() -> Spring {
        Spring::new(Duration::from_millis(180)).with_damping(1.0)
    }
    /// Cards and markers growing or lifting.
    pub fn spring_card() -> Spring {
        Spring::new(Duration::from_millis(260)).with_damping(1.0)
    }
    /// Large surfaces sliding (side panel, carousel strip).
    pub fn spring_panel() -> Spring {
        Spring::new(Duration::from_millis(340))
            .with_damping(1.0)
            .with_epsilon(0.002)
    }
    /// Value tracks (DPI markers), expressed in normalized track units.
    pub fn spring_value() -> Spring {
        Spring::new(Duration::from_millis(260))
            .with_damping(1.0)
            .with_epsilon(0.0005)
    }

    pub const PAGE_ENTER: Duration = Duration::from_millis(300);
    /// Rise distance of an entering page or popover, in px.
    pub const RISE: f32 = 8.0;
    /// Toast slide-in from the bottom edge (F-NOT-01).
    pub const TOAST_SLIDE: Duration = Duration::from_millis(350);
    pub const PAGE_EXIT: Duration = Duration::from_millis(180);
    pub const STAGGER_STEP: Duration = Duration::from_millis(55);
    pub const OVERLAY: Duration = Duration::from_millis(180);
    pub const TOAST_LIFETIME: Duration = Duration::from_secs(5);
}

/// Selection ring in `color` (1.5 px, no blur), shown from `strength` > 0:
/// chrome is outlined, never lit.
pub fn glow(color: Hsla, strength: f32) -> Vec<BoxShadow> {
    let s = strength.clamp(0.0, 1.0);
    if s <= 0.001 {
        return vec![];
    }
    vec![BoxShadow {
        color: color.opacity(0.75 * s),
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(1.5),
        inset: false,
    }]
}

/// The light of a LED in `color`, scaled by `strength`: only for what shows
/// the device's lighting (zone previews, keyframes, the light a device
/// casts on its card).
pub fn led_glow(color: Hsla, strength: f32) -> Vec<BoxShadow> {
    let s = strength.clamp(0.0, 1.5);
    if s <= 0.001 {
        return vec![];
    }
    vec![
        BoxShadow {
            color: color.opacity(0.40 * s.min(1.0)),
            offset: point(px(0.), px(0.)),
            blur_radius: px(16. * s),
            spread_radius: px(0.),
            inset: false,
        },
        BoxShadow {
            color: color.opacity(0.16 * s.min(1.0)),
            offset: point(px(0.), px(0.)),
            blur_radius: px(40. * s),
            spread_radius: px(2. * s),
            inset: false,
        },
    ]
}

/// A neutral drop shadow for floating surfaces.
pub fn elevation() -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: hexa(0x000000, 0.55),
        offset: point(px(0.), px(12.)),
        blur_radius: px(32.),
        spread_radius: px(0.),
        inset: false,
    }]
}

/// Maps the tokens onto the gpui-kit component theme.
pub fn apply(cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);
    Theme::update(cx, |theme| {
        theme.background = color::bg();
        theme.foreground = color::text();
        theme.muted = color::surface_2();
        theme.muted_foreground = color::text_muted();
        theme.border = color::border();
        theme.input = color::border_strong();
        theme.ring = color::accent();
        theme.primary = color::accent();
        theme.primary_hover = color::accent().opacity(0.9);
        theme.primary_active = color::accent().opacity(0.8);
        theme.primary_foreground = color::on_accent();
        theme.accent = color::surface_2();
        theme.accent_foreground = color::text();
        theme.secondary = color::surface_2();
        theme.secondary_hover = color::surface_3();
        theme.secondary_active = color::surface_3();
        theme.secondary_foreground = color::text();
        theme.popover = color::surface();
        theme.popover_foreground = color::text();
        theme.switch = color::surface_3();
        theme.switch_thumb = color::text();
        theme.slider_bar = color::accent();
        theme.slider_thumb = color::text();
        theme.success = color::success();
        theme.warning = color::warning();
        theme.danger = color::danger();
        theme.title_bar = color::bg();
        theme.title_bar_border = color::border();
        theme.scrollbar = color::bg();
        theme.scrollbar_thumb = color::surface_3();
        theme.scrollbar_thumb_hover = color::border_strong();
        theme.radius = radius::MD;
        theme.radius_lg = radius::LG;
        theme.font_size = text_size::BODY;
        theme.font_family = crate::fonts::ui_family();
        theme.mono_font_family = crate::fonts::mono_family();
        theme.shadow = true;
        theme.selection = color::accent().alpha(0.25);
        theme.motion.spring_control = motion::spring_control();
        theme.motion.spring_move = Spring::new(Duration::from_millis(320))
            .with_damping(0.8)
            .with_epsilon(0.1);
    });
}

#[cfg(test)]
mod tests {
    use super::{layout, motion};
    use gpui_kit::Pixels;
    use std::time::Duration;

    /// F-SET-11 and F-NOT-01: the window and the toast timings the spec gives.
    #[test]
    fn window_and_toast_timings_match_the_spec() {
        let f = |p: Pixels| f32::from(p);
        assert_eq!((f(layout::WINDOW_DEFAULT_WIDTH), f(layout::WINDOW_DEFAULT_HEIGHT)), (1280.0, 800.0));
        assert_eq!((f(layout::WINDOW_MIN_WIDTH), f(layout::WINDOW_MIN_HEIGHT)), (1024.0, 768.0));
        assert_eq!(motion::TOAST_SLIDE, Duration::from_millis(350));
        assert_eq!(motion::TOAST_LIFETIME, Duration::from_secs(5));
    }
}
