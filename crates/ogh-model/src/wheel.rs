//! Racing wheel cards (F-WHL-01 – F-WHL-07), in G HUB's shapes (renderer
//! `app.asar`: attribute names `WHEEL_SETTINGS`, `TRUEFORCE_SETTINGS`,
//! `PEDAL_SETTINGS`, `PADDLES_SETTINGS`, `RS_SHIFTER_HANDBRAKE_SETTINGS`;
//! member names of its `mk`, `vk`, `Sk`, `Ek` tables).
//!
//! * `wheelSettings {wheelAperture, wheelSensitivity, centerSpringStrength,
//!   useCenterSpringStrength, torqueLimit, wheelDamping, ffbFilter}`, each
//!   value `{value, minimum, maximum, step}` (the renderer reads
//!   `wheelAperture.{minimum,maximum}` and `torqueLimit.{minimum,maximum,
//!   step}`); "restore defaults" sets the aperture to its maximum (900
//!   without one), sensitivity 50, centering spring 20 and off, torque 5,
//!   damping 10.
//! * `trueforceSettings {tfGain, kfGain, gameControl {enabled}, enabled}`,
//!   `pedalSettings {acceleratorSensitivity, clutchSensitivity,
//!   brakeSensitivity, brakeForce, useCombinedAxes}`, `paddlesSettings
//!   {leftPaddleReportIndex, rightPaddleReportIndex, leftPaddleIndex,
//!   rightPaddleIndex, useCombinedPedals, bitePoint}` and the shifter /
//!   handbrake body are kept member for member, never interpreted: the
//!   HID++ functions applying them (0x8139, 0x80A4, 0x8134, 0x80D0, 0x8127)
//!   are not public.

use serde::{Deserialize, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::num::f64_whole;

/// Renderer default of `wheelSensitivity` ("restore defaults").
pub const DEFAULT_SENSITIVITY: f64 = 50.0;
/// Renderer default of `centerSpringStrength`.
pub const DEFAULT_CENTER_SPRING: f64 = 20.0;
/// Renderer operating range when the card has no maximum.
pub const DEFAULT_APERTURE: f64 = 900.0;

fn opt_whole<S: Serializer>(v: &Option<f64>, s: S) -> Result<S::Ok, S::Error> {
    match v {
        Some(v) => f64_whole(v, s),
        None => s.serialize_none(),
    }
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// One adjustable value of a wheel card.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Ranged {
    /// Current value.
    #[serde(serialize_with = "f64_whole")]
    pub value: f64,
    /// Lowest value the device accepts.
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "opt_whole")]
    pub minimum: Option<f64>,
    /// Highest value the device accepts.
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "opt_whole")]
    pub maximum: Option<f64>,
    /// Slider step.
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "opt_whole")]
    pub step: Option<f64>,
}

impl Ranged {
    /// A value with bounds.
    pub fn new(value: f64, minimum: f64, maximum: f64) -> Self {
        Self { value, minimum: Some(minimum), maximum: Some(maximum), step: None }
    }

    /// The value kept within its bounds.
    pub fn clamped(&self) -> f64 {
        let lo = self.minimum.unwrap_or(f64::MIN);
        let hi = self.maximum.unwrap_or(f64::MAX).max(lo);
        self.value.clamp(lo, hi)
    }

    fn value_pct(&self) -> f64 {
        self.value.clamp(0.0, 100.0)
    }
}

/// `wheelSettings` of a `WHEEL_SETTINGS` card.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WheelSettings {
    /// Operating range in degrees.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wheel_aperture: Option<Ranged>,
    /// Steering sensitivity, 0–100 (50: linear).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wheel_sensitivity: Option<Ranged>,
    /// Centering spring strength, 0–100.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub center_spring_strength: Option<Ranged>,
    /// The centering spring is on.
    #[serde(skip_serializing_if = "is_false")]
    pub use_center_spring_strength: bool,
    /// Torque limit (Nm, direct-drive bases).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub torque_limit: Option<Ranged>,
    /// Damping, 0–100.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wheel_damping: Option<Ranged>,
    /// `{autoModeEnabled, filterValue}`, kept as is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ffb_filter: Option<Value>,
    /// Members not modelled here.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl WheelSettings {
    /// The renderer's "restore defaults" for a wheel whose range goes up to
    /// `max_range` degrees (torque, damping and FFB filter are only set on
    /// bases that have them; none is driven here).
    pub fn defaults(min_range: f64, max_range: f64) -> Self {
        Self {
            wheel_aperture: Some(Ranged::new(max_range, min_range, max_range)),
            wheel_sensitivity: Some(Ranged::new(DEFAULT_SENSITIVITY, 0.0, 100.0)),
            center_spring_strength: Some(Ranged::new(DEFAULT_CENTER_SPRING, 0.0, 100.0)),
            use_center_spring_strength: false,
            ..Default::default()
        }
    }

    /// Operating range to write, in whole degrees.
    pub fn range_degrees(&self) -> Option<u16> {
        let v = self.wheel_aperture.as_ref()?.clamped().round();
        (0.0..=f64::from(u16::MAX)).contains(&v).then_some(v as u16)
    }

    /// Centering force as a 16-bit magnitude (0: off).
    ///
    /// HYPOTHESIS: G HUB's 0–100 strength maps linearly onto the full
    /// magnitude of the Linux driver's autocenter spring.
    pub fn center_spring_magnitude(&self) -> u16 {
        if !self.use_center_spring_strength {
            return 0;
        }
        let pct = self.center_spring_strength.as_ref().map_or(DEFAULT_CENTER_SPRING, Ranged::value_pct);
        (pct / 100.0 * f64::from(u16::MAX)).round() as u16
    }
}

#[cfg(test)]
mod tests {
    use super::{Ranged, WheelSettings};
    use serde_json::json;

    #[test]
    fn renderer_shape_round_trips() {
        let v = json!({
            "wheelAperture": {"value": 540, "minimum": 180, "maximum": 900},
            "wheelSensitivity": {"value": 50},
            "centerSpringStrength": {"value": 20},
            "useCenterSpringStrength": true,
            "torqueLimit": {"value": 5.5, "minimum": 1, "maximum": 11, "step": 0.1},
            "ffbFilter": {"autoModeEnabled": true, "filterValue": {"value": 11}},
            "futureMember": 1
        });
        let w: WheelSettings = serde_json::from_value(v.clone()).unwrap();
        assert_eq!(w.range_degrees(), Some(540));
        assert_eq!(serde_json::to_value(&w).unwrap(), v);
    }

    #[test]
    fn defaults_and_conversions() {
        let mut w = WheelSettings::defaults(180.0, 900.0);
        assert_eq!(w.range_degrees(), Some(900));
        assert_eq!(w.center_spring_magnitude(), 0, "spring off by default");
        w.use_center_spring_strength = true;
        assert_eq!(w.center_spring_magnitude(), 13107);
        w.center_spring_strength = Some(Ranged { value: 140.0, ..Default::default() });
        assert_eq!(w.center_spring_magnitude(), u16::MAX);
        w.wheel_aperture = Some(Ranged::new(1080.0, 180.0, 900.0));
        assert_eq!(w.range_degrees(), Some(900), "kept within the card's bounds");
        let v = serde_json::to_value(WheelSettings::defaults(180.0, 900.0)).unwrap();
        assert!(v.get("useCenterSpringStrength").is_none(), "false omitted as proto3 JSON");
    }
}
