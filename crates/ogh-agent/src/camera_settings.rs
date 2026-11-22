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
/// (card member name = UVC control name).
pub(crate) const ATTRIBUTES: [(&str, &[&str]); 4] = [
    ("CROP_SETTINGS", &["zoom", "pan", "tilt"]),
    (
        "IMAGE_SETTINGS",
        &["brightness", "contrast", "saturation", "sharpness", "whiteBalance"],
    ),
    ("EXPOSURE_SETTINGS", &["exposure", "gain"]),
    ("FOCUS_SETTINGS", &["focus"]),
];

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
                    _ => return None,
                },
                CardBody::Webcam(s) => s.control(name)?,
                _ => return None,
            };
            (!c.mode.is_empty()).then_some((*name, c))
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
        value: i64::from(set.value),
        mode: if auto { "AUTO" } else { "MANUAL" }.into(),
    };
    match card.attribute {
        CardAttribute::CropSettings => {
            let crop = card.crop_settings.get_or_insert_with(CropSettings::default);
            match set.name.as_str() {
                "zoom" => crop.zoom = control,
                "pan" => crop.pan = control,
                "tilt" => crop.tilt = control,
                _ => {}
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
            if let Ok(v) = serde_json::to_value(&control) {
                body.0.insert(set.name.clone(), v);
            }
        }
    }
}

/// An editable "manual adjustment" card of `attribute` for camera model
/// `model_signature` (`CAMERA.streamcam`), starting from `base` (the card
/// currently in the slot) when there is one.
pub(crate) fn manual_card(id: String, attribute: &str, model_signature: &str, base: Option<&Card>) -> Card {
    let short = attribute.trim_end_matches("_SETTINGS");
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
    /// writes; out-of-range values (exposure units) keep only their mode.
    #[test]
    fn cards_become_uvc_writes() {
        let image = card(json!({"id": "i", "attribute": "IMAGE_SETTINGS",
            "imageSettings": {"brightness": {"mode": "MANUAL", "value": 139},
                              "whiteBalance": {"mode": "AUTO", "value": 4000}}}));
        let exposure = card(json!({"id": "e", "attribute": "EXPOSURE_SETTINGS",
            "exposureSettings": {"exposure": {"mode": "AUTO", "value": 30},
                                 "gain": {"mode": "MANUAL", "value": 5000}}}));
        let crop = card(json!({"id": "c", "attribute": "CROP_SETTINGS",
            "cropSettings": {"zoom": {"mode": "MANUAL", "value": 150}}}));
        let camera = [
            cam("brightness", 0, 255, false),
            cam("whiteBalance", 2000, 7500, true),
            cam("exposure", -11, -2, true),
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
                ("exposure", -11, Some(true)),
                ("zoom", 150, None),
            ],
            "gain 5000 is out of range: not written"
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
    }

    #[test]
    fn slots_and_signatures() {
        assert_eq!(attribute_of("whiteBalance"), Some("IMAGE_SETTINGS"));
        assert_eq!(attribute_of("backlightCompensation"), None);
        assert_eq!(
            slot("CAMERA.streamcam.1.ABCD0001", "CROP_SETTINGS"),
            "CAMERA.streamcam.1.ABCD0001:CROP_SETTINGS"
        );
        assert_eq!(model_signature("CAMERA.streamcam.1.ABCD0001"), "CAMERA.streamcam");
    }
}
