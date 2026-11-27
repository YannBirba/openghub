//! Webcam settings as cards (F-CAM-14) in per-instance slots (F-DEV-10).
//!
//! Like G HUB, a webcam's settings live in cards assigned to persistent
//! slots of that camera instance: `<deviceSignature>:<ATTRIBUTE>`, e.g.
//! `CAMERA.streamcam.1.ABCD0001:IMAGE_SETTINGS`. The agent applies them to
//! the camera's UVC controls when it is plugged in, and records every change
//! made from the UI back into them. A read-only (built-in) card is never
//! edited: a "manual adjustment" card is made from it and assigned instead,
//! as G HUB does (`WEBCAM_*_MANUAL_ADJUSTMENT`).

use ogh_model::{Card, CardAttribute, CardBody, CropSettings, WebcamControl, WebcamSettings};
use serde_json::Value;

use crate::webcam::{Control, SetControl};

/// The card attributes mapped to UVC controls, with their control names
/// (card member name = UVC control name). `fov` (F-CAM-08) and `audioMode`
/// (F-CAM-09) are Logitech extension controls (`crate::webcam::Feature`).
pub(crate) const ATTRIBUTES: [(&str, &[&str]); 5] = [
    ("CROP_SETTINGS", &["zoom", "pan", "tilt", "fov"]),
    (
        "IMAGE_SETTINGS",
        &["brightness", "contrast", "saturation", "sharpness", "whiteBalance"],
    ),
    ("EXPOSURE_SETTINGS", &["exposure", "gain", "exposurePriority", "backlightCompensation"]),
    ("FOCUS_SETTINGS", &["focus"]),
    ("WEBCAM_MICROPHONE_SETTINGS", &["audioMode"]),
];

/// Card value of `name` → camera value. G HUB's cards keep exposure as a
/// 1/s denominator (30 = 1/30 s) and gain as ISO (100–1600); the camera
/// takes UVC units (100 µs) and raw gain (ISO/100 − 1) × 16. Exposure
/// values off the table (older cards) snap to the nearest step.
pub(crate) fn to_device(name: &str, card: i64) -> i64 {
    match name {
        "exposure" => i64::from(
            crate::webcam::EXPOSURE_TABLE
                .iter()
                .min_by_key(|e| (i64::from(e.0) - card).abs())
                .map_or(0, |e| e.1),
        ),
        "gain" => (card.clamp(100, 1600) / 100 - 1) * 16,
        _ => card,
    }
}

/// Camera value of `name` → card value (inverse of [`to_device`]).
pub(crate) fn to_card(name: &str, device: i32) -> i64 {
    match name {
        "exposure" => i64::from(
            crate::webcam::EXPOSURE_TABLE
                .iter()
                .min_by_key(|e| (e.1 - device).abs())
                .map_or(0, |e| e.0),
        ),
        "gain" => ((i64::from(device.max(0)) + 8) / 16 * 100 + 100).min(1600),
        _ => i64::from(device),
    }
}

/// G HUB's `exposureSettings.priority` values (UVC AE priority 1 / 0).
const PRIORITY_EXPOSURE: &str = "PRIORITY_EXPOSURE";
const PRIORITY_FRAME_RATE: &str = "PRIORITY_FRAME_RATE";

/// Attribute of the card holding UVC control `control`.
pub(crate) fn attribute_of(control: &str) -> Option<&'static str> {
    ATTRIBUTES
        .iter()
        .find(|(_, names)| names.contains(&control))
        .map(|(attr, _)| *attr)
}

/// Per-instance slot of `attribute` for camera `signature` (F-DEV-10).
pub(crate) fn slot(signature: &str, attribute: &str) -> String {
    format!("{signature}:{attribute}")
}

/// The `{value, mode}` controls a card holds, by UVC name.
pub(crate) fn card_controls(card: &Card) -> Vec<(&'static str, WebcamControl)> {
    let Some((_, names)) = ATTRIBUTES
        .iter()
        .find(|(attr, _)| *attr == card.attribute.as_str())
    else {
        return Vec::new();
    };
    names
        .iter()
        .filter_map(|name| {
            let c = match card.body() {
                CardBody::Crop(crop) => match *name {
                    "zoom" => crop.zoom.clone(),
                    "pan" => crop.pan.clone(),
                    "tilt" => crop.tilt.clone(),
                    // G HUB keeps the field of view in degrees, 0 = unset.
                    "fov" if crop.fov != 0 => WebcamControl { value: crop.fov, mode: "MANUAL".into() },
                    _ => return None,
                },
                // `MONO` / `STEREO` (or their numbers).
                CardBody::Webcam(s) if *name == "audioMode" => {
                    let mode = crate::webcam::audio_mode_value(s.0.get("audioMode")?)?;
                    WebcamControl { value: i64::from(mode), mode: "MANUAL".into() }
                }
                // G HUB keeps the priority as `priority` (F-CAM-04).
                CardBody::Webcam(s) if *name == "exposurePriority" => {
                    let p = s.0.get("priority")?.as_str()?;
                    WebcamControl { value: i64::from(p == PRIORITY_EXPOSURE), mode: "MANUAL".into() }
                }
                // G HUB's HDR switch (`hdr`) is UVC backlight compensation.
                CardBody::Webcam(s) if *name == "backlightCompensation" => {
                    let on = s.0.get("hdr")?.as_bool()?;
                    WebcamControl { value: i64::from(on), mode: "MANUAL".into() }
                }
                CardBody::Webcam(s) => s.control(name)?,
                _ => return None,
            };
            (!c.mode.is_empty()).then(|| (*name, WebcamControl { value: to_device(name, c.value), ..c }))
        })
        .collect()
}

/// The UVC writes that bring `camera` to the card values. Only controls the
/// camera has are written. A value outside the camera's range (G HUB units
/// differ for some controls, e.g. exposure) is not written; its automatic
/// mode still is.
pub(crate) fn plan(card: &[(&'static str, WebcamControl)], camera: &[Control]) -> Vec<SetControl> {
    card.iter()
        .filter_map(|(name, want)| {
            let have = camera.iter().find(|c| c.name == *name)?;
            let auto = want.mode == "AUTO";
            if auto {
                return have.auto_supported.then(|| SetControl {
                    name: (*name).into(),
                    value: have.value,
                    auto: Some(true),
                });
            }
            let value = i32::try_from(want.value).ok()?;
            (have.min..=have.max).contains(&value).then(|| SetControl {
                name: (*name).into(),
                value,
                auto: have.auto_supported.then_some(false),
            })
        })
        .collect()
}

/// Records a UVC change into `card` (its attribute must hold `set.name`).
pub(crate) fn record(card: &mut Card, set: &SetControl) {
    let auto = set.auto == Some(true);
    let control = WebcamControl {
        value: to_card(&set.name, set.value),
        mode: if auto { "AUTO" } else { "MANUAL" }.into(),
    };
    match card.attribute {
        CardAttribute::CropSettings => {
            let crop = card.crop_settings.get_or_insert_with(CropSettings::default);
            match set.name.as_str() {
                "zoom" => crop.zoom = control,
                "pan" => crop.pan = control,
                "tilt" => crop.tilt = control,
                "fov" => crop.fov = control.value,
                _ => {}
            }
        }
        CardAttribute::WebcamMicrophoneSettings => {
            let mode = u32::try_from(set.value).ok().and_then(crate::webcam::audio_mode_name);
            if let (true, Some(mode)) = (set.name == "audioMode", mode) {
                card.webcam_microphone_settings
                    .get_or_insert_with(WebcamSettings::default)
                    .0
                    .insert("audioMode".into(), Value::String(mode.into()));
            }
        }
        _ => {
            let body = match card.attribute {
                CardAttribute::ImageSettings => &mut card.image_settings,
                CardAttribute::ExposureSettings => &mut card.exposure_settings,
                CardAttribute::FocusSettings => &mut card.focus_settings,
                _ => return,
            };
            let body = body.get_or_insert_with(WebcamSettings::default);
            if set.name == "backlightCompensation" {
                body.0.insert("hdr".into(), Value::Bool(set.value != 0));
            } else if set.name == "exposurePriority" {
                let p = if set.value != 0 { PRIORITY_EXPOSURE } else { PRIORITY_FRAME_RATE };
                body.0.insert("priority".into(), Value::String(p.into()));
            } else if let Ok(v) = serde_json::to_value(&control) {
                body.0.insert(set.name.clone(), v);
            }
        }
    }
}

/// An editable "manual adjustment" card of `attribute` for camera model
/// `model_signature` (`CAMERA.streamcam`), starting from `base` (the card
/// currently in the slot) when there is one.
pub(crate) fn manual_card(id: String, attribute: &str, model_signature: &str, base: Option<&Card>) -> Card {
    let short = attribute.trim_end_matches("_SETTINGS").trim_start_matches("WEBCAM_");
    let mut card = base.cloned().unwrap_or_default();
    card.id = id;
    card.name = format!("WEBCAM_{short}_MANUAL_ADJUSTMENT");
    card.attribute = CardAttribute::parse(attribute);
    card.read_only = false;
    card.profile_id.clear();
    card.application_id.clear();
    card.device_signature = model_signature.into();
    match card.attribute {
        CardAttribute::CropSettings => {
            card.crop_settings.get_or_insert_with(CropSettings::default).manual_card = true;
        }
        CardAttribute::ImageSettings => mark_manual(&mut card.image_settings),
        CardAttribute::ExposureSettings => mark_manual(&mut card.exposure_settings),
        CardAttribute::FocusSettings => mark_manual(&mut card.focus_settings),
        _ => {}
    }
    card
}

fn mark_manual(body: &mut Option<WebcamSettings>) {
    body.get_or_insert_with(WebcamSettings::default)
        .0
        .insert("manualCard".into(), Value::Bool(true));
}

/// `CAMERA.streamcam` from `CAMERA.streamcam.1.ABCD0001`.
pub(crate) fn model_signature(signature: &str) -> String {
    signature.split('.').take(2).collect::<Vec<_>>().join(".")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn cam(name: &str, min: i32, max: i32, auto: bool) -> Control {
        Control {
            name: name.into(),
            min,
            max,
            step: 1,
            default: min,
            value: min,
            auto_supported: auto,
            auto: false,
        }
    }

    fn card(v: serde_json::Value) -> Card {
        serde_json::from_value(v).unwrap()
    }

    /// G HUB's cards (as imported from the user's settings) become UVC
    /// writes (exposure in UVC 100 µs units on every platform, priority from
    /// `priority`); out-of-range values keep only their mode.
    #[test]
    fn cards_become_uvc_writes() {
        let image = card(json!({"id": "i", "attribute": "IMAGE_SETTINGS",
            "imageSettings": {"brightness": {"mode": "MANUAL", "value": 139},
                              "whiteBalance": {"mode": "AUTO", "value": 4000}}}));
        let exposure = card(json!({"id": "e", "attribute": "EXPOSURE_SETTINGS",
            "exposureSettings": {"exposure": {"mode": "MANUAL", "value": 30},
                                 "gain": {"mode": "MANUAL", "value": 400},
                                 "priority": "PRIORITY_FRAME_RATE", "hdr": true}}));
        let crop = card(json!({"id": "c", "attribute": "CROP_SETTINGS",
            "cropSettings": {"zoom": {"mode": "MANUAL", "value": 150}}}));
        let camera = [
            cam("brightness", 0, 255, false),
            cam("whiteBalance", 2000, 7500, true),
            cam("exposure", 5, 2500, true),
            cam("exposurePriority", 0, 1, false),
            cam("backlightCompensation", 0, 1, false),
            cam("gain", 0, 255, false),
            cam("zoom", 100, 400, false),
        ];
        let mut writes = Vec::new();
        for c in [&image, &exposure, &crop] {
            writes.extend(plan(&card_controls(c), &camera));
        }
        let got: Vec<(&str, i32, Option<bool>)> = writes
            .iter()
            .map(|w| (w.name.as_str(), w.value, w.auto))
            .collect();
        assert_eq!(
            got,
            [
                ("brightness", 139, None),
                ("whiteBalance", 2000, Some(true)),
                ("exposure", 312, Some(false)),
                ("gain", 48, None),
                ("exposurePriority", 0, None),
                ("backlightCompensation", 1, None),
                ("zoom", 150, None),
            ],
            "1/30 s is 312 UVC units, ISO 400 is raw 48"
        );
    }

    /// A change from the UI lands in the card; a read-only card is copied
    /// into an editable manual card first.
    #[test]
    fn changes_are_recorded_in_manual_cards() {
        let builtin = card(json!({"id": "f", "attribute": "FOCUS_SETTINGS", "readOnly": true,
            "deviceSignature": "CAMERA.streamcam",
            "focusSettings": {"focus": {"mode": "AUTO", "value": 1}}}));
        let mut manual = manual_card("new".into(), "FOCUS_SETTINGS", "CAMERA.streamcam", Some(&builtin));
        assert_eq!(manual.name, "WEBCAM_FOCUS_MANUAL_ADJUSTMENT");
        assert!(!manual.read_only);
        record(&mut manual, &SetControl { name: "focus".into(), value: 42, auto: None });
        let v = serde_json::to_value(&manual).unwrap();
        assert_eq!(v["focusSettings"]["focus"], json!({"value": 42, "mode": "MANUAL"}));
        assert_eq!(v["focusSettings"]["manualCard"], json!(true));

        let mut crop = manual_card("c".into(), "CROP_SETTINGS", "CAMERA.streamcam", None);
        record(&mut crop, &SetControl { name: "zoom".into(), value: 200, auto: None });
        assert_eq!(card_controls(&crop), [("zoom", WebcamControl { value: 200, mode: "MANUAL".into() })]);

        // The priority is kept in G HUB's form.
        let mut exp = manual_card("e".into(), "EXPOSURE_SETTINGS", "CAMERA.streamcam", None);
        record(&mut exp, &SetControl { name: "exposurePriority".into(), value: 1, auto: None });
        let v = serde_json::to_value(&exp).unwrap();
        assert_eq!(v["exposureSettings"]["priority"], json!("PRIORITY_EXPOSURE"));
        record(&mut exp, &SetControl { name: "backlightCompensation".into(), value: 0, auto: None });
        let v = serde_json::to_value(&exp).unwrap();
        assert_eq!(v["exposureSettings"]["hdr"], json!(false));
        assert_eq!(
            card_controls(&exp),
            [
                ("exposurePriority", WebcamControl { value: 1, mode: "MANUAL".into() }),
                ("backlightCompensation", WebcamControl { value: 0, mode: "MANUAL".into() }),
            ]
        );
    }

    /// F-CAM-08 / F-CAM-09: the field of view (degrees, `cropSettings.fov`)
    /// and the audio mode (`webcamMicrophoneSettings.audioMode`) are card
    /// settings like the others, in both directions.
    #[test]
    fn fov_and_audio_mode_cards() {
        let crop = card(json!({"id": "c", "attribute": "CROP_SETTINGS",
            "cropSettings": {"zoom": {"mode": "MANUAL", "value": 100}, "fov": 78}}));
        let mic = card(json!({"id": "m", "attribute": "WEBCAM_MICROPHONE_SETTINGS",
            "webcamMicrophoneSettings": {"audioMode": "MONO", "volume": {"gain": 0.5}}}));
        let camera = [cam("zoom", 100, 400, false), cam("fov", 78, 90, false), cam("audioMode", 1, 2, false)];
        let writes: Vec<(String, i32)> = [&crop, &mic]
            .into_iter()
            .flat_map(|c| plan(&card_controls(c), &camera))
            .map(|w| (w.name, w.value))
            .collect();
        assert_eq!(writes, [("zoom".into(), 100), ("fov".into(), 78), ("audioMode".into(), 1)]);
        let unset = card(json!({"id": "c", "attribute": "CROP_SETTINGS", "cropSettings": {}}));
        assert!(card_controls(&unset).iter().all(|(n, _)| *n != "fov"), "fov 0: left as is");

        let mut crop = crop;
        record(&mut crop, &SetControl { name: "fov".into(), value: 90, auto: None });
        assert_eq!(crop.crop_settings.as_ref().map(|c| c.fov), Some(90));
        let mut mic = mic;
        record(&mut mic, &SetControl { name: "audioMode".into(), value: 2, auto: None });
        let body = &mic.webcam_microphone_settings.as_ref().unwrap().0;
        assert_eq!((body["audioMode"].as_str(), body["volume"]["gain"].as_f64()), (Some("STEREO"), Some(0.5)));
        assert_eq!(attribute_of("audioMode"), Some("WEBCAM_MICROPHONE_SETTINGS"));
        let manual = manual_card("n".into(), "WEBCAM_MICROPHONE_SETTINGS", "CAMERA.streamcam", Some(&mic));
        assert_eq!(manual.name, "WEBCAM_MICROPHONE_MANUAL_ADJUSTMENT");
    }

    /// G HUB's value maps (device depot): exposure 1/s ↔ UVC, ISO ↔ raw.
    #[test]
    fn ghub_value_maps() {
        assert_eq!(to_device("exposure", 2000), 5);
        assert_eq!(to_device("exposure", 30), 312);
        assert_eq!(to_device("exposure", 17), 2047);
        assert_eq!(to_device("exposure", 25), 625, "off-table snaps to 1/24");
        for (card, uvc, _) in crate::webcam::EXPOSURE_TABLE {
            assert_eq!(to_card("exposure", uvc), i64::from(card));
        }
        for iso in (100..=1600).step_by(100) {
            assert_eq!(to_card("gain", to_device("gain", iso) as i32), iso, "ISO {iso}");
        }
        assert_eq!(to_device("gain", 100), 0);
        assert_eq!(to_device("gain", 1600), 240);
        assert_eq!(to_card("gain", 255), 1600, "raw above the table stays ISO 1600");
        assert_eq!(to_card("gain", 39), 300, "nearest ISO step");
        assert_eq!(to_device("zoom", 150), 150);
    }

    #[test]
    fn slots_and_signatures() {
        assert_eq!(attribute_of("whiteBalance"), Some("IMAGE_SETTINGS"));
        assert_eq!(attribute_of("backlightCompensation"), Some("EXPOSURE_SETTINGS"));
        assert_eq!(attribute_of("unknown"), None);
        assert_eq!(
            slot("CAMERA.streamcam.1.ABCD0001", "CROP_SETTINGS"),
            "CAMERA.streamcam.1.ABCD0001:CROP_SETTINGS"
        );
        assert_eq!(model_signature("CAMERA.streamcam.1.ABCD0001"), "CAMERA.streamcam");
    }
}
