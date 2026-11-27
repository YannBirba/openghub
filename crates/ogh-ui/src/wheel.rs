//! Racing wheel panel state (F-WHL-01) and axis monitor (F-WHL-04), in the
//! agent's G HUB formats: capabilities `operatingRange {minimum, maximum}`,
//! `disableCenterSpring`, `axes.info`; `/wheel/<id>/wheel_settings`
//! (`wheelSettings` of the `WHEEL_SETTINGS` card: `wheelAperture`,
//! `wheelSensitivity`, `centerSpringStrength`, `useCenterSpringStrength`);
//! `/axis_monitor/event {axes: [{axisId, value {value, minimum,
//! maximum}}]}`.

use serde_json::{json, Map, Value};

/// Operating range step of G HUB's slider (`stepSize: 10`).
pub const RANGE_STEP: u16 = 10;

/// Wheel settings shown by the panel; `doc` keeps the members the panel
/// does not edit (torque, damping, FFB filter…), sent back unchanged.
#[derive(Clone, Debug, PartialEq)]
pub struct WheelState {
    pub min_range: u16,
    pub max_range: u16,
    /// Operating range in degrees.
    pub range: u16,
    /// Sensitivity 0–100.
    pub sensitivity: u8,
    /// The centering spring can be switched (`disableCenterSpring`).
    pub has_spring: bool,
    pub spring_on: bool,
    /// Centering spring strength 0–100.
    pub spring: u8,
    /// The wheel reports its axes (`axes.info`): the axis monitor is shown.
    pub has_axes: bool,
    /// Last axis readings (`/axis_monitor/event`).
    pub axes: AxisMonitor,
    doc: Value,
}

fn num(v: &Value, member: &str) -> Option<f64> {
    v.get(member)?.get("value")?.as_f64()
}

fn pct(v: Option<f64>, default: u8) -> u8 {
    v.map_or(default, |v| v.clamp(0.0, 100.0).round() as u8)
}

impl WheelState {
    /// Panel state of a device whose capabilities announce an operating
    /// range; `settings` is the agent's `wheel.WheelSettings`.
    pub fn of(caps: &Map<String, Value>, settings: &Value) -> Option<Self> {
        let range = caps.get("operatingRange")?;
        let bound = |k: &str, d: u16| range.get(k).and_then(Value::as_u64).and_then(|v| u16::try_from(v).ok()).unwrap_or(d);
        let (min_range, max_range) = (bound("minimum", 180), bound("maximum", 900));
        let max_range = max_range.max(min_range);
        let current = num(settings, "wheelAperture").map_or(max_range, |v| v.round().clamp(0.0, f64::from(u16::MAX)) as u16);
        Some(Self {
            min_range,
            max_range,
            range: current.clamp(min_range, max_range),
            sensitivity: pct(num(settings, "wheelSensitivity"), 50),
            has_spring: caps.get("disableCenterSpring").and_then(Value::as_bool) == Some(true),
            spring_on: settings.get("useCenterSpringStrength").and_then(Value::as_bool) == Some(true),
            spring: pct(num(settings, "centerSpringStrength"), 20),
            has_axes: caps
                .get("axes")
                .and_then(|a| a.get("info"))
                .and_then(Value::as_array)
                .is_some_and(|a| !a.is_empty()),
            axes: AxisMonitor::default(),
            doc: if settings.is_object() { settings.clone() } else { json!({}) },
        })
    }

    /// `SET /wheel/<id>/wheel_settings` body.
    pub fn payload(&self) -> Value {
        let mut doc = self.doc.clone();
        let set = |doc: &mut Value, member: &str, value: Value| {
            if let Some(m) = doc.as_object_mut() {
                let entry = m.entry(member).or_insert_with(|| json!({}));
                if !entry.is_object() {
                    *entry = json!({});
                }
                entry["value"] = value;
            }
        };
        set(&mut doc, "wheelAperture", json!(self.range));
        set(&mut doc, "wheelSensitivity", json!(self.sensitivity));
        set(&mut doc, "centerSpringStrength", json!(self.spring));
        doc["useCenterSpringStrength"] = json!(self.spring_on);
        doc
    }

    /// G HUB's "restore defaults": full range, sensitivity 50, spring 20
    /// and off.
    pub fn restore_defaults(&mut self) {
        self.range = self.max_range;
        self.sensitivity = 50;
        self.spring = 20;
        self.spring_on = false;
    }

    /// Slider position of the range.
    pub fn range_frac(&self) -> f32 {
        let span = f32::from(self.max_range - self.min_range).max(1.0);
        f32::from(self.range - self.min_range) / span
    }

    /// Range at slider position `f`, in steps of [`RANGE_STEP`] from the
    /// minimum.
    pub fn range_at(&self, f: f32) -> u16 {
        let span = f32::from(self.max_range - self.min_range);
        let raw = f.clamp(0.0, 1.0) * span / f32::from(RANGE_STEP);
        (self.min_range + raw.round() as u16 * RANGE_STEP).min(self.max_range)
    }
}

/// Percent at slider position `f`.
pub fn pct_at(f: f32) -> u8 {
    (f.clamp(0.0, 1.0) * 100.0).round() as u8
}

/// Slider position of a percent.
pub fn pct_frac(v: u8) -> f32 {
    f32::from(v.min(100)) / 100.0
}

/// Axes of G HUB's monitor (`fk`), in display order.
pub const AXES: [&str; 7] = ["WHEEL", "ACCELERATOR", "BRAKE", "CLUTCH", "HANDBRAKE", "AXIS_A", "AXIS_B"];

/// One axis reading.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Axis {
    pub value: f64,
    pub minimum: f64,
    pub maximum: f64,
}

impl Axis {
    /// Fill of a pedal bar, `0..=1`.
    pub fn frac(&self) -> f32 {
        let span = self.maximum - self.minimum;
        if span <= 0.0 {
            return 0.0;
        }
        ((self.value - self.minimum) / span).clamp(0.0, 1.0) as f32
    }

    /// Steering angle in degrees for an operating range of `aperture`
    /// (renderer `Vz`: `ceil(value / max * aperture - aperture / 2)`, a
    /// maximum below 1 counting as 255).
    pub fn angle(&self, aperture: u16) -> i32 {
        let max = if self.maximum < 1.0 { 255.0 } else { self.maximum };
        let a = f64::from(aperture);
        (self.value / max * a - 0.5 * a).ceil() as i32
    }
}

/// Last reading of every axis; fixed size, nothing allocated per event.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AxisMonitor {
    axes: [Option<Axis>; AXES.len()],
}

impl AxisMonitor {
    /// Takes an `/axis_monitor/event` message; `true` only when a reading
    /// changed, so the panel is redrawn on change only.
    pub fn update(&mut self, event: &Value) -> bool {
        let Some(list) = event.get("axes").and_then(Value::as_array) else {
            return false;
        };
        let mut changed = false;
        for a in list {
            let Some(i) = a.get("axisId").and_then(Value::as_str).and_then(|id| AXES.iter().position(|k| *k == id)) else {
                continue;
            };
            let v = a.get("value").unwrap_or(&Value::Null);
            let f = |k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(0.0);
            let next = Some(Axis { value: f("value"), minimum: f("minimum"), maximum: f("maximum") });
            if self.axes[i] != next {
                self.axes[i] = next;
                changed = true;
            }
        }
        changed
    }

    /// Reading of `axis` (one of [`AXES`]).
    pub fn get(&self, axis: &str) -> Option<Axis> {
        AXES.iter().position(|k| *k == axis).and_then(|i| self.axes[i])
    }
}

#[cfg(test)]
mod tests {
    use super::{pct_at, pct_frac, Axis, AxisMonitor, WheelState};
    use serde_json::json;

    fn caps() -> serde_json::Map<String, serde_json::Value> {
        json!({"operatingRange": {"minimum": 180, "maximum": 900}, "disableCenterSpring": true})
            .as_object()
            .cloned()
            .unwrap()
    }

    #[test]
    fn state_needs_the_capability() {
        assert!(WheelState::of(&serde_json::Map::new(), &json!({})).is_none());
        let s = WheelState::of(&caps(), &json!({})).unwrap();
        assert_eq!((s.range, s.sensitivity, s.spring, s.spring_on, s.has_spring, s.has_axes), (900, 50, 20, false, true, false));
    }

    #[test]
    fn payload_keeps_unedited_members() {
        let settings = json!({
            "wheelAperture": {"value": 540, "minimum": 180, "maximum": 900},
            "torqueLimit": {"value": 5},
            "useCenterSpringStrength": true
        });
        let mut s = WheelState::of(&caps(), &settings).unwrap();
        assert_eq!(s.range, 540);
        assert!(s.spring_on);
        s.range = s.range_at(0.5);
        assert_eq!(s.range, 540);
        s.spring = pct_at(0.75);
        let p = s.payload();
        assert_eq!(p["wheelAperture"], json!({"value": 540, "minimum": 180, "maximum": 900}));
        assert_eq!(p["centerSpringStrength"]["value"], 75);
        assert_eq!(p["torqueLimit"]["value"], 5, "kept");
        s.restore_defaults();
        assert_eq!((s.range, s.sensitivity, s.spring, s.spring_on), (900, 50, 20, false));
        assert!((s.range_frac() - 1.0).abs() < 1e-6);
        assert!((pct_frac(50) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn range_steps_by_ten() {
        let s = WheelState::of(&caps(), &json!({})).unwrap();
        assert_eq!(s.range_at(0.0), 180);
        assert_eq!(s.range_at(1.0), 900);
        assert_eq!(s.range_at(0.0105), 190);
        assert_eq!(s.range_at(2.0), 900);
    }

    #[test]
    fn monitor_reports_changes_only() {
        let mut m = AxisMonitor::default();
        let ev = json!({"axes": [{"axisId": "WHEEL", "value": {"value": 32768, "maximum": 65535}}]});
        assert!(m.update(&ev));
        assert!(!m.update(&ev), "same reading: no redraw");
        assert!(!m.update(&json!({"axes": [{"axisId": "UNKNOWN", "value": {"value": 1}}]})));
        let w = m.get("WHEEL").unwrap();
        assert_eq!(w.angle(900), 1);
        assert_eq!(Axis { value: 0.0, minimum: 0.0, maximum: 65535.0 }.angle(900), -450);
        assert_eq!(Axis { value: 128.0, minimum: 0.0, maximum: 255.0 }.frac(), 128.0 / 255.0);
        assert!(m.get("BRAKE").is_none());
    }
}
