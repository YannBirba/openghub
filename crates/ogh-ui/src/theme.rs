//! Open G HUB design system.
//!
//! Original visual identity: near-black backgrounds with a slight blue tint,
//! a single electric teal accent, restrained glow. Tokens are plain functions
//! and constants so every view reads from one place; [`apply`] maps them onto
//! the gpui-kit component theme so stock components (switches, scrollbars…)
//! match.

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

/// Color tokens.
pub mod color {
    use super::{hex, hexa};
    use gpui_kit::Hsla;

    /// Window background (deepest layer).
    pub fn bg() -> Hsla {
        hex(0x07090D)
    }
    /// Page background, slightly lifted.
    pub fn bg_raised() -> Hsla {
        hex(0x0B0E14)
    }
    /// Cards, panels.
    pub fn surface() -> Hsla {
        hex(0x11151E)
    }
    /// Hovered / nested surfaces.
    pub fn surface_2() -> Hsla {
        hex(0x171C28)
    }
    /// Controls (tracks, inputs).
    pub fn surface_3() -> Hsla {
        hex(0x1F2534)
    }
    pub fn border() -> Hsla {
        hex(0x1E2432)
    }
    pub fn border_strong() -> Hsla {
        hex(0x2C3447)
    }
    /// The single accent: an electric teal.
    pub fn accent() -> Hsla {
        hex(0x19E3C9)
    }
    pub fn accent_soft() -> Hsla {
        hexa(0x19E3C9, 0.14)
    }
    /// Text drawn on top of the accent.
    pub fn on_accent() -> Hsla {
        hex(0x03110F)
    }
    pub fn text() -> Hsla {
        hex(0xE8EDF6)
    }
    pub fn text_secondary() -> Hsla {
        hex(0xA2ACC1)
    }
    pub fn text_muted() -> Hsla {
        hex(0x67718A)
    }
    pub fn text_disabled() -> Hsla {
        hex(0x434B60)
    }
    pub fn success() -> Hsla {
        hex(0x4ADE80)
    }
    pub fn warning() -> Hsla {
        hex(0xF5B83D)
    }
    pub fn danger() -> Hsla {
        hex(0xFF5A6E)
    }
    pub fn scrim() -> Hsla {
        hexa(0x000000, 0.35)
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

/// Motion tokens: springs are slightly under-damped (0.72–0.85) so motion
/// feels organic without bouncing around.
pub mod motion {
    use super::*;

    /// Hover / press feedback on small controls.
    pub fn spring_control() -> Spring {
        Spring::new(Duration::from_millis(260)).with_damping(0.72)
    }
    /// Cards and markers growing or lifting.
    pub fn spring_card() -> Spring {
        Spring::new(Duration::from_millis(380)).with_damping(0.74)
    }
    /// Large surfaces sliding (side panel, carousel strip).
    pub fn spring_panel() -> Spring {
        Spring::new(Duration::from_millis(460))
            .with_damping(0.8)
            .with_epsilon(0.002)
    }
    /// Value tracks (DPI markers), expressed in normalized track units.
    pub fn spring_value() -> Spring {
        Spring::new(Duration::from_millis(340))
            .with_damping(0.82)
            .with_epsilon(0.0005)
    }

    pub const PAGE_ENTER: Duration = Duration::from_millis(320);
    /// Toast slide-in from the bottom edge (F-NOT-01).
    pub const TOAST_SLIDE: Duration = Duration::from_millis(350);
    pub const PAGE_EXIT: Duration = Duration::from_millis(180);
    pub const STAGGER_STEP: Duration = Duration::from_millis(55);
    pub const OVERLAY: Duration = Duration::from_millis(180);
    pub const BREATHE: Duration = Duration::from_millis(2400);
    pub const TOAST_LIFETIME: Duration = Duration::from_secs(5);
}

/// A soft outer glow in `color`, scaled by `strength` (0 = none).
pub fn glow(color: Hsla, strength: f32) -> Vec<BoxShadow> {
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
        theme.selection = color::accent_soft();
        theme.radius = radius::MD;
        theme.radius_lg = radius::LG;
        theme.font_size = text_size::BODY;
        theme.font_family = crate::fonts::ui_family();
        theme.mono_font_family = crate::fonts::mono_family();
        theme.shadow = true;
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
