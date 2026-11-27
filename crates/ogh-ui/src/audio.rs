//! Headset audio settings (F-AUD-04): the sidetone slider of G HUB's
//! device settings (`DEVICE_SETTINGS_TITLE_SIDETONE`), shown for a device
//! whose `capabilities.audio.hasSidetoneInSettings` is set. G HUB's renderer
//! reads `GET /audio/<id>/sidetone {channel: SIDETONE}` (`100 * gain`) and
//! writes `{muted: 0 === t, gain: t / 100, channel: "SIDETONE"}`.
//!
//! The other audio and microphone panels of G HUB (equalizers, surround,
//! mixer, Blue VO!CE, polar pattern, microphone test…) need protocols that
//! are not known: no device here gets them, so none is drawn.

use serde_json::{Map, Value, json};

/// Whether the device announces the sidetone slider.
pub fn has_sidetone(caps: &Map<String, Value>) -> bool {
    caps.get("audio").and_then(|a| a.get("hasSidetoneInSettings")).and_then(Value::as_bool) == Some(true)
}

/// Body of `GET /audio/<id>/sidetone`.
pub fn sidetone_request() -> Value {
    json!({ "channel": "SIDETONE" })
}

/// Gain (`0.0`–`1.0`) of a sidetone answer, as the renderer reads it
/// (`gain`, absent = 0).
pub fn sidetone_of(v: &Value) -> f32 {
    v.get("gain").and_then(Value::as_f64).map_or(0.0, |g| (g as f32).clamp(0.0, 1.0))
}

/// Gain of a slider position, in whole percent like the renderer.
pub fn sidetone_at(frac: f32) -> f32 {
    (frac.clamp(0.0, 1.0) * 100.0).round() / 100.0
}

/// `SET /audio/<id>/sidetone` body for `gain`.
pub fn sidetone_payload(gain: f32) -> Value {
    let g = gain.clamp(0.0, 1.0);
    json!({ "muted": g == 0.0, "gain": g, "channel": "SIDETONE" })
}

/// Percent shown next to the slider.
pub fn sidetone_label(gain: f32) -> String {
    format!("{} %", (gain.clamp(0.0, 1.0) * 100.0).round())
}

#[cfg(test)]
mod tests {
    use super::{has_sidetone, sidetone_at, sidetone_label, sidetone_of, sidetone_payload};
    use serde_json::json;

    #[test]
    fn slider_only_with_the_capability() {
        let caps = |v: serde_json::Value| v.as_object().cloned().unwrap();
        assert!(has_sidetone(&caps(json!({"audio": {"hasSidetoneInSettings": true}}))));
        assert!(!has_sidetone(&caps(json!({"audio": {"hasSidetoneInSettings": false}}))));
        assert!(!has_sidetone(&caps(json!({"audio": {}}))));
        assert!(!has_sidetone(&caps(json!({"angleSnapping": true}))), "a G502");
    }

    /// The renderer's message both ways.
    #[test]
    fn sidetone_round_trip() {
        assert_eq!(sidetone_payload(0.4), json!({"muted": false, "gain": 0.4f32, "channel": "SIDETONE"}));
        assert_eq!(sidetone_payload(0.0)["muted"], true);
        assert_eq!(sidetone_payload(3.0)["gain"], 1.0);
        assert!((sidetone_of(&json!({"gain": 0.25, "muted": false})) - 0.25).abs() < 1e-6);
        assert_eq!(sidetone_of(&json!({"muted": true})), 0.0, "proto3: gain 0 omitted");
        assert_eq!(sidetone_at(0.333), 0.33);
        assert_eq!(sidetone_label(0.33), "33 %");
    }
}
