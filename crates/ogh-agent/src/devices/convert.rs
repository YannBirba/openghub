//! Conversions between `ogh-hid` device structures and `ogh-model` /
//! G HUB payloads.

use ogh_hid::features::color_led::{LedEffect, Rgb, ZoneLocation};
use ogh_hid::features::onboard::{ButtonBinding, OnboardProfile as HidProfile, OnboardProfiles};
use ogh_model::lighting::{BreathingParams, CycleParams, FixedParams, ZoneState};
use ogh_model::macros::{Keystroke, MediaMacro, SimpleAction};
use ogh_model::onboard::{ButtonMapping, Enable, OnboardLighting};
use ogh_model::profile::DEFAULT_PROFILE_NAME;
use ogh_model::{
    Color, DpiTable, EffectId, LightingEffect, LightingState, Macro, MacroType, MouseAction,
    MouseSettings, OnboardProfile, OnboardProfileDirectory, ReportRate, ZoneType,
};

/// G HUB zone type of a HID++ LED zone location.
///
/// HYPOTHESIS: `Primary` ↔ `ZONE_PRIMARY`, `Logo` ↔ `ZONE_BRANDING` (the
/// two zones of the G502 HERO); other locations get a descriptive name.
pub fn zone_type(loc: ZoneLocation) -> ZoneType {
    match loc {
        ZoneLocation::Primary => ZoneType::Primary,
        ZoneLocation::Logo => ZoneType::Branding,
        ZoneLocation::Left => ZoneType::Unknown("ZONE_LEFT".into()),
        ZoneLocation::Right => ZoneType::Unknown("ZONE_RIGHT".into()),
        ZoneLocation::Combined => ZoneType::Unknown("ZONE_COMBINED".into()),
        ZoneLocation::PrimaryN(n) => ZoneType::Unknown(format!("ZONE_PRIMARY_{n}")),
        ZoneLocation::Undefined => ZoneType::Unknown("ZONE_UNDEFINED".into()),
        ZoneLocation::Other(n) => ZoneType::Unknown(format!("ZONE_{n}")),
    }
}

fn rgb(c: &Color) -> Rgb {
    let [r, g, b] = c.to_rgb8().unwrap_or([255, 255, 255]);
    Rgb::new(r, g, b)
}

/// A colour in the `rgba` form (components in `[0, 1]`) that G HUB uses
/// for device state and onboard profiles (cards use `hex`).
pub fn rgba_color(r: u8, g: u8, b: u8) -> Color {
    let unit = |v: u8| f64::from(v) / 255.0;
    Color {
        hex: None,
        rgba: Some(ogh_model::Rgba {
            red: unit(r),
            green: unit(g),
            blue: unit(b),
            alpha: 1.0,
        }),
        tag: String::new(),
    }
}

fn color(c: Rgb) -> Color {
    rgba_color(c.r, c.g, c.b)
}

fn clamp_u16(v: u32) -> u16 {
    u16::try_from(v).unwrap_or(u16::MAX)
}

fn intensity(v: f64) -> u8 {
    // 1..=100 %, 0 = device default (100 %).
    ogh_model::lighting::intensity_percent(v)
}

/// Firmware effect for a G HUB effect; `None` when the effect has no
/// firmware equivalent.
///
/// `intensity` is G HUB's 0–1 ratio (a percent above 1, older cards);
/// `saturation` has no HID++ counterpart and is ignored.
pub fn led_effect(e: &LightingEffect) -> Option<LedEffect> {
    Some(match e.id {
        EffectId::Off => LedEffect::Off,
        EffectId::Fixed => LedEffect::Fixed {
            color: e
                .fixed_params
                .as_ref()
                .map_or(Rgb::new(255, 255, 255), |p| rgb(&p.color)),
        },
        EffectId::Cycle => {
            let p = e.cycle_params.clone().unwrap_or_default();
            LedEffect::Cycle {
                period_ms: clamp_u16(if p.period_in_ms == 0 {
                    10_000
                } else {
                    p.period_in_ms
                }),
                intensity: intensity(p.intensity),
            }
        }
        EffectId::Breathing => {
            let p = e.breathing_params.clone().unwrap_or_default();
            LedEffect::Breathing {
                color: rgb(&p.color),
                period_ms: clamp_u16(if p.period_in_ms == 0 {
                    4_000
                } else {
                    p.period_in_ms
                }),
                waveform: 0,
                intensity: intensity(p.intensity),
            }
        }
        EffectId::Unknown(_) => return None,
    })
}

/// Brightness steps of the "cycle brightness" cards (F-ASG-08), percent.
pub const BRIGHTNESS_STEPS: [u8; 4] = [100, 66, 33, 0];

/// `effect` at `pct` % of its brightness: colours dimmed, cycle and
/// breathing intensities scaled; 0 % turns the zone off.
pub fn dimmed(effect: LedEffect, pct: u8) -> LedEffect {
    let pct = pct.min(100);
    if pct == 100 {
        return effect;
    }
    if pct == 0 {
        return LedEffect::Off;
    }
    let scale = |v: u8| u8::try_from(u16::from(v) * u16::from(pct) / 100).unwrap_or(v);
    // Intensity 0 is the device default, 100 %.
    let level = |i: u8| scale(if i == 0 { 100 } else { i }).max(1);
    let rgb = |c: Rgb| Rgb::new(scale(c.r), scale(c.g), scale(c.b));
    match effect {
        LedEffect::Fixed { color } => LedEffect::Fixed { color: rgb(color) },
        LedEffect::Cycle { period_ms, intensity } => LedEffect::Cycle { period_ms, intensity: level(intensity) },
        LedEffect::Breathing { color, period_ms, waveform, intensity } => {
            LedEffect::Breathing { color, period_ms, waveform, intensity: level(intensity) }
        }
        other => other,
    }
}

/// G HUB effect for a firmware effect.
pub fn lighting_effect(zone: ZoneType, e: &LedEffect) -> LightingEffect {
    let mut out = LightingEffect {
        zone_type: zone,
        ..Default::default()
    };
    match *e {
        LedEffect::Off => out.id = EffectId::Off,
        LedEffect::Fixed { color: c } => {
            out.id = EffectId::Fixed;
            out.fixed_params = Some(FixedParams { color: color(c) });
        }
        LedEffect::Cycle {
            period_ms,
            intensity,
        } => {
            out.id = EffectId::Cycle;
            out.cycle_params = Some(CycleParams {
                period_in_ms: u32::from(period_ms),
                intensity: f64::from(intensity) / 100.0,
                saturation: 255,
            });
        }
        LedEffect::Breathing {
            color: c,
            period_ms,
            intensity,
            ..
        } => {
            out.id = EffectId::Breathing;
            out.breathing_params = Some(BreathingParams {
                color: color(c),
                period_in_ms: u32::from(period_ms),
                intensity: f64::from(intensity) / 100.0,
                ..Default::default()
            });
        }
        LedEffect::Raw { effect_id, .. } => out.id = EffectId::Unknown(format!("RAW_{effect_id}")),
    }
    out
}

/// Colour shown by a zone running `e`.
///
/// HYPOTHESIS: animated effects report their base colour (white for the
/// colour cycle); G HUB's exact behaviour for animated zones is unknown.
pub fn zone_color(e: Option<&LedEffect>) -> Color {
    match e {
        Some(LedEffect::Off) => rgba_color(0, 0, 0),
        Some(LedEffect::Fixed { color: c }) | Some(LedEffect::Breathing { color: c, .. }) => {
            color(*c)
        }
        _ => rgba_color(255, 255, 255),
    }
}

/// `lighting_support.Slots` for the given `(zone, current effect)` pairs.
pub fn lighting_state<'a>(
    zones: impl IntoIterator<Item = (ZoneType, Option<&'a LedEffect>)>,
) -> LightingState {
    LightingState {
        info_map: zones
            .into_iter()
            .map(|(z, e)| {
                (
                    z.as_str().to_owned(),
                    ZoneState {
                        zone_color: zone_color(e),
                    },
                )
            })
            .collect(),
        persistent: false,
    }
}

fn report_rate_hz(ms: u8) -> u32 {
    if ms == 0 {
        1000
    } else {
        1000 / u32::from(ms)
    }
}

/// Mapping of a stored button binding.
///
/// HYPOTHESIS: `button` carries the native mouse button number when the
/// binding is a plain button; every other binding is described by a macro
/// with `button = 0` (as in the captured directory).
fn button_mapping(b: &ButtonBinding) -> ButtonMapping {
    use ogh_hid::features::onboard::profile::special;
    let mouse = |action: MouseAction| Macro::mouse(action, 0);
    let device = |action: &str| Macro {
        macro_type: MacroType::Device,
        device: Some(SimpleAction {
            action: action.into(),
        }),
        ..Default::default()
    };
    let macro_ = match *b {
        ButtonBinding::MouseButtons(mask) if mask != 0 => {
            return ButtonMapping {
                button: mask.trailing_zeros() + 1,
                macro_: None,
            }
        }
        ButtonBinding::Key { modifiers, key } => Some(Macro {
            macro_type: MacroType::Keystroke,
            keystroke: Some(Keystroke {
                code: u32::from(key),
                modifiers: vec![u32::from(modifiers)],
                display_character: String::new(),
            }),
            ..Default::default()
        }),
        ButtonBinding::Consumer(usage) => Some(Macro {
            macro_type: MacroType::Media,
            media: Some(MediaMacro {
                usage: match usage {
                    0xCD => "PLAY_PAUSE".into(),
                    0xB7 => "STOP".into(),
                    0xB5 => "NEXT_TRACK".into(),
                    0xB6 => "PREVIOUS_TRACK".into(),
                    0xE9 => "VOLUME_UP".into(),
                    0xEA => "VOLUME_DOWN".into(),
                    0xE2 => "MUTE".into(),
                    other => format!("USAGE_{other:#06x}"),
                },
            }),
            ..Default::default()
        }),
        ButtonBinding::Special { function, .. } => match function {
            special::TILT_LEFT => Some(mouse(MouseAction::WheelLeft)),
            special::TILT_RIGHT => Some(mouse(MouseAction::WheelRight)),
            special::SCROLL_UP => Some(mouse(MouseAction::WheelUp)),
            special::SCROLL_DOWN => Some(mouse(MouseAction::WheelDown)),
            special::NEXT_DPI => Some(mouse(MouseAction::DpiUp)),
            special::PREV_DPI => Some(mouse(MouseAction::DpiDown)),
            special::CYCLE_DPI => Some(mouse(MouseAction::DpiCycle)),
            special::DEFAULT_DPI => Some(mouse(MouseAction::DpiDefault)),
            special::SHIFT_DPI => Some(mouse(MouseAction::DpiShift)),
            special::NEXT_PROFILE | special::PREV_PROFILE | special::CYCLE_PROFILE => {
                Some(device("PROFILE_CYCLE"))
            }
            special::G_SHIFT => Some(device("G_SHIFT")),
            special::BATTERY_STATUS => Some(device("BATTERY_LIFE")),
            _ => None,
        },
        _ => None,
    };
    ButtonMapping { button: 0, macro_ }
}

/// Angle snapping state of byte 17 of an onboard profile.
/// HYPOTHESIS: any value other than 0 / 0xFF (erased flash) means enabled.
pub fn angle_snapping_on(byte: u8) -> bool {
    !matches!(byte, 0 | 0xFF)
}

/// Byte 17 of an onboard profile for an angle snapping state.
/// HYPOTHESIS: 1 = on, 0 = off; the value G HUB writes was not observed.
pub fn angle_snapping_byte(on: bool) -> u8 {
    u8::from(on)
}

fn onboard_profile(slot: u8, enabled: bool, p: &HidProfile, buttons: usize) -> OnboardProfile {
    let dpi_at = |i: u8| p.dpi.get(usize::from(i)).copied().map_or(0, u32::from);
    let default_dpi = dpi_at(p.default_dpi_index);
    let effects = p
        .leds
        .iter()
        .zip([ZoneType::Primary, ZoneType::Branding])
        .map(|(e, z)| lighting_effect(z, e))
        .collect();
    OnboardProfile {
        onboard_slot_id: format!("PROFILE_{slot}"),
        enabled,
        name: p
            .name
            .clone()
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| DEFAULT_PROFILE_NAME.to_owned()),
        mouse_settings: MouseSettings {
            report_rate: ReportRate {
                value: report_rate_hz(p.report_rate_ms),
                wireless_rate: None,
            },
            dpi_table: DpiTable {
                levels: p.dpi.iter().map(|&d| u32::from(d)).collect(),
                default_dpi,
                shift_dpi: dpi_at(p.shift_dpi_index),
                active_dpi: default_dpi,
            },
            ..Default::default()
        },
        angle_snapping: Enable {
            enabled: angle_snapping_on(p.angle_snapping),
        },
        lighting: OnboardLighting { effects },
        button_mappings: p.buttons.iter().take(buttons).map(button_mapping).collect(),
        gshift_mappings: p
            .gshift_buttons
            .iter()
            .take(buttons)
            .map(button_mapping)
            .collect(),
        ..Default::default()
    }
}

/// Slot number (1-based) of an onboard profile id (`0x0001…` user,
/// `0x0101…` ROM).
pub fn slot_of_profile_id(id: u16) -> u16 {
    id & 0x00FF
}

/// `onboard_profiles.ProfileDirectory` of a device.
pub fn onboard_directory(p: &OnboardProfiles) -> OnboardProfileDirectory {
    let buttons = usize::from(p.description.button_count);
    OnboardProfileDirectory {
        active_profile: format!("PROFILE_{}", slot_of_profile_id(p.active)),
        directory_entries: p
            .slots
            .iter()
            .map(|s| onboard_profile(s.slot, s.enabled, &s.profile, buttons))
            .collect(),
    }
}

/// Parses `PROFILE_<n>` (or a bare number).
pub fn parse_slot_name(s: &str) -> Option<u16> {
    s.strip_prefix("PROFILE_")
        .unwrap_or(s)
        .parse()
        .ok()
        .filter(|n| *n > 0)
}

#[cfg(test)]
mod tests {

    /// F-ASG-08: dimming scales colours and intensities; 0 % is off.
    #[test]
    fn dimming() {
        use super::{dimmed, BRIGHTNESS_STEPS};
        let white = LedEffect::Fixed { color: Rgb::new(255, 128, 0) };
        assert_eq!(dimmed(white, 100), white);
        assert_eq!(dimmed(white, 50), LedEffect::Fixed { color: Rgb::new(127, 64, 0) });
        assert_eq!(dimmed(white, 0), LedEffect::Off);
        let cycle = LedEffect::Cycle { period_ms: 4000, intensity: 0 };
        assert_eq!(dimmed(cycle, 33), LedEffect::Cycle { period_ms: 4000, intensity: 33 }, "0 = default 100 %");
        assert_eq!(dimmed(LedEffect::Cycle { period_ms: 1, intensity: 1 }, 33), LedEffect::Cycle { period_ms: 1, intensity: 1 }, "never 0");
        assert_eq!(BRIGHTNESS_STEPS[0], 100);
        assert_eq!(*BRIGHTNESS_STEPS.last().unwrap(), 0);
    }

    use super::*;

    #[test]
    fn effects_round_trip() {
        let fixed = LedEffect::Fixed {
            color: Rgb::new(0, 0xd0, 0xff),
        };
        let e = lighting_effect(ZoneType::Primary, &fixed);
        assert_eq!(led_effect(&e), Some(fixed));
        let cycle = LedEffect::Cycle {
            period_ms: 8000,
            intensity: 50,
        };
        assert_eq!(
            led_effect(&lighting_effect(ZoneType::Branding, &cycle)),
            Some(cycle)
        );
        let b = LedEffect::Breathing {
            color: Rgb::new(1, 2, 3),
            period_ms: 3000,
            waveform: 0,
            intensity: 0,
        };
        assert_eq!(led_effect(&lighting_effect(ZoneType::Primary, &b)), Some(b));
        assert_eq!(
            led_effect(&lighting_effect(ZoneType::Primary, &LedEffect::Off)),
            Some(LedEffect::Off)
        );
    }

    #[test]
    fn zones_and_slots() {
        assert_eq!(zone_type(ZoneLocation::Primary), ZoneType::Primary);
        assert_eq!(zone_type(ZoneLocation::Logo), ZoneType::Branding);
        assert_eq!(parse_slot_name("PROFILE_3"), Some(3));
        assert_eq!(parse_slot_name("2"), Some(2));
        assert_eq!(parse_slot_name("PROFILE_0"), None);
        assert_eq!(slot_of_profile_id(0x0102), 2);
        let st = lighting_state([(ZoneType::Primary, Some(&LedEffect::Off))]);
        assert_eq!(
            st.info_map["ZONE_PRIMARY"].zone_color.to_rgb8(),
            Some([0, 0, 0])
        );
    }
}
