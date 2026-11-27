//! F-ONG-04: presentation of a newly connected model (G HUB's
//! `DEVICE_SPLASH_OVERLAY`, "device slide show").
//!
//! G HUB shows a short slide show the first time a model is used: the
//! slides come from the model's `splash` depot resource
//! (`slideShow[{slideTitleKey, slideDescriptionKey, …}]`), it is offered
//! when the device has `capabilities.presentSplashScreen` and its
//! `persistentData` has neither `knownDevice` nor `deviceSplashShown`, and
//! SKIP or the last slide stores `SET /devices/<id>/persistent_data
//! {deviceSplashShown: {value: true}}` for every connected device of the
//! same model (renderer, observed in the bundle).
//!
//! Open G HUB has no depot `splash` resource (nor Logitech's images): the
//! slides are G HUB's `DEVICE_ONBOARDING_SLIDE_SHOW_*` texts, tied to their
//! models below. HYPOTHESIS: the key ↔ model link is read from the key
//! names (`…_G604_SLIDE_1_TITLE` → `g604`), the depot `splash` files that
//! hold it being absent here; the model ids not seen in G HUB's own lists
//! (headsets, racing gear, PRO mice) are guesses.
//!
//! A model is new when the agent's known-devices list first saw it during
//! this UI session (or shortly before it opened), so devices used before
//! this feature existed are not presented.

use std::collections::HashSet;

use serde_json::{json, Value};

use crate::agent_sync::KnownEntry;
use crate::views::onboarding::Onboarding;

/// One slide: title key and paragraph keys.
#[derive(Debug, PartialEq, Eq)]
pub struct Slide {
    pub title: &'static str,
    pub body: &'static [&'static str],
}

/// The slide show of some models.
struct Show {
    models: &'static [&'static str],
    slides: &'static [Slide],
}

const fn slide(title: &'static str, body: &'static [&'static str]) -> Slide {
    Slide { title, body }
}

const G735_EQ_BODY: &str = if cfg!(target_os = "macos") {
    "DEVICE_ONBOARDING_SLIDE_SHOW_G735_SLIDE_3_BODY_MAC"
} else {
    "DEVICE_ONBOARDING_SLIDE_SHOW_G735_SLIDE_3_BODY_WINDOWS"
};

/// Slide shows by model (G HUB's texts; intro and marketing-only slides
/// left out).
const SHOWS: &[Show] = &[
    Show {
        models: &["g604"],
        slides: &[
            slide("DEVICE_ONBOARDING_SLIDE_SHOW_G604_SLIDE_1_TITLE", &["DEVICE_ONBOARDING_SLIDE_SHOW_G604_SLIDE_1_BODY"]),
            slide("DEVICE_ONBOARDING_SLIDE_SHOW_G604_SLIDE_2_TITLE", &["DEVICE_ONBOARDING_SLIDE_SHOW_G604_SLIDE_2_BODY"]),
            slide("DEVICE_ONBOARDING_SLIDE_SHOW_G604_SLIDE_3_TITLE", &["DEVICE_ONBOARDING_SLIDE_SHOW_G604_SLIDE_3_BODY"]),
            slide("DEVICE_ONBOARDING_SLIDE_SHOW_G604_SLIDE_4_TITLE", &["DEVICE_ONBOARDING_SLIDE_SHOW_G604_SLIDE_4_BODY"]),
        ],
    },
    Show {
        models: &["g915", "g915_tkl"],
        slides: &[
            slide("DEVICE_ONBOARDING_SLIDE_SHOW_G915_SLIDE_1_TITLE", &["DEVICE_ONBOARDING_SLIDE_SHOW_G915_SLIDE_1_BODY"]),
            slide("DEVICE_ONBOARDING_SLIDE_SHOW_G915_SLIDE_2_TITLE", &["DEVICE_ONBOARDING_SLIDE_SHOW_G915_SLIDE_2_BODY"]),
            slide(
                "DEVICE_ONBOARDING_SLIDE_SHOW_G915_SLIDE_3_TITLE",
                &[
                    "DEVICE_ONBOARDING_SLIDE_SHOW_G915_SLIDE_3_BODY_1",
                    "DEVICE_ONBOARDING_SLIDE_SHOW_G915_SLIDE_3_BODY_2",
                    "DEVICE_ONBOARDING_SLIDE_SHOW_G915_SLIDE_3_BODY_3",
                ],
            ),
            slide(
                "DEVICE_ONBOARDING_SLIDE_SHOW_G915_SLIDE_4_TITLE",
                &[
                    "DEVICE_ONBOARDING_SLIDE_SHOW_G915_SLIDE_4_BODY_1",
                    "DEVICE_ONBOARDING_SLIDE_SHOW_G915_SLIDE_4_BODY_2",
                    "DEVICE_ONBOARDING_SLIDE_SHOW_G915_SLIDE_4_BODY_3",
                ],
            ),
        ],
    },
    Show {
        models: &["g535"],
        slides: &[
            slide("DEVICE_ONBOARDING_SLIDE_SHOW_G535_SLIDE_1_TITLE", &["DEVICE_ONBOARDING_SLIDE_SHOW_G535_SLIDE_1_BODY"]),
            slide("DEVICE_ONBOARDING_SLIDE_SHOW_G535_SLIDE_2_TITLE", &["DEVICE_ONBOARDING_SLIDE_SHOW_G535_SLIDE_2_BODY"]),
        ],
    },
    Show {
        models: &["g733"],
        slides: &[
            slide("DEVICE_ONBOARDING_SLIDE_SHOW_G733_SLIDE_1_TITLE", &["DEVICE_ONBOARDING_SLIDE_SHOW_G733_SLIDE_1_BODY"]),
            slide("DEVICE_ONBOARDING_SLIDE_SHOW_G733_SLIDE_2_TITLE", &["DEVICE_ONBOARDING_SLIDE_SHOW_G733_SLIDE_2_BODY"]),
            slide("DEVICE_ONBOARDING_SLIDE_SHOW_G733_SLIDE_3_TITLE", &["DEVICE_ONBOARDING_SLIDE_SHOW_G733_SLIDE_3_BODY"]),
        ],
    },
    Show {
        models: &["g735"],
        slides: &[
            slide("DEVICE_ONBOARDING_SLIDE_SHOW_G735_SLIDE_1_TITLE", &["DEVICE_ONBOARDING_SLIDE_SHOW_G735_SLIDE_1_BODY"]),
            slide("DEVICE_ONBOARDING_SLIDE_SHOW_G735_SLIDE_2_TITLE", &["DEVICE_ONBOARDING_SLIDE_SHOW_G735_SLIDE_2_BODY"]),
            slide("DEVICE_ONBOARDING_SLIDE_SHOW_G735_SLIDE_3_TITLE", &[G735_EQ_BODY]),
            slide(
                "DEVICE_ONBOARDING_SLIDE_SHOW_G735_SLIDE_4_TITLE",
                &[
                    "DEVICE_ONBOARDING_SLIDE_SHOW_G735_SLIDE_4_BODY",
                    "DEVICE_ONBOARDING_SLIDE_SHOW_G735_SLIDE_4_BODY_SECONDARY",
                ],
            ),
            slide(
                "DEVICE_ONBOARDING_SLIDE_SHOW_G735_SLIDE_5_TITLE",
                &[
                    "DEVICE_ONBOARDING_SLIDE_SHOW_G735_SLIDE_5_BODY",
                    "DEVICE_ONBOARDING_SLIDE_SHOW_G735_SLIDE_5_BODY_SECONDARY",
                ],
            ),
            slide("DEVICE_ONBOARDING_SLIDE_SHOW_G735_SLIDE_6_TITLE", &["DEVICE_ONBOARDING_SLIDE_SHOW_G735_SLIDE_6_BODY"]),
        ],
    },
    Show {
        models: &["pro_x_2_lightspeed"],
        slides: &[
            slide(
                "DEVICE_ONBOARDING_SLIDE_SHOW_PROX_2_WIRELESS_HEADSET_SLIDE_1_TITLE",
                &["DEVICE_ONBOARDING_SLIDE_SHOW_PROX_2_WIRELESS_HEADSET_SLIDE_1_BODY"],
            ),
            slide(
                "DEVICE_ONBOARDING_SLIDE_SHOW_PROX_2_WIRELESS_HEADSET_SLIDE_2_TITLE",
                &["DEVICE_ONBOARDING_SLIDE_SHOW_PROX_2_WIRELESS_HEADSET_SLIDE_2_BODY"],
            ),
            slide(
                "DEVICE_ONBOARDING_SLIDE_SHOW_PROX_2_WIRELESS_HEADSET_SLIDE_3_TITLE",
                &["DEVICE_ONBOARDING_SLIDE_SHOW_PROX_2_WIRELESS_HEADSET_SLIDE_3_BODY"],
            ),
            slide(
                "DEVICE_ONBOARDING_SLIDE_SHOW_PROX_2_WIRELESS_HEADSET_SLIDE_4_TITLE",
                &["DEVICE_ONBOARDING_SLIDE_SHOW_PROX_2_WIRELESS_HEADSET_SLIDE_4_BODY"],
            ),
        ],
    },
    Show {
        models: &["pro_x_superlight_2", "pro_2_lightspeed"],
        slides: &[
            slide(
                "DEVICE_ONBOARDING_SLIDE_SHOW_PRO_WIRELESS_MOUSE_SLIDE_1_TITLE",
                &["DEVICE_ONBOARDING_SLIDE_SHOW_PRO_WIRELESS_MICE_SLIDE_1_BODY"],
            ),
            slide(
                "DEVICE_ONBOARDING_SLIDE_SHOW_PRO_WIRELESS_MICE_SLIDE_2_TITLE",
                &["DEVICE_ONBOARDING_SLIDE_SHOW_PRO_WIRELESS_MICE_SLIDE_2_BODY"],
            ),
            slide(
                "DEVICE_ONBOARDING_SLIDE_SHOW_PRO_WIRELESS_MICE_SLIDE_3_TITLE",
                &["DEVICE_ONBOARDING_SLIDE_SHOW_PRO_WIRELESS_MICE_SLIDE_3_BODY"],
            ),
            slide(
                "DEVICE_ONBOARDING_SLIDE_SHOW_PRO_WIRELESS_MICE_SLIDE_4_TITLE_2",
                &["DEVICE_ONBOARDING_SLIDE_SHOW_PRO_WIRELESS_MICE_SLIDE_4_BODY_1"],
            ),
            slide(
                "DEVICE_ONBOARDING_SLIDE_SHOW_PRO_WIRELESS_MICE_SLIDE_5_TITLE",
                &["DEVICE_ONBOARDING_SLIDE_SHOW_PRO_WIRELESS_MICE_SLIDE_5_BODY"],
            ),
        ],
    },
    Show {
        models: &["pro_racing_wheel"],
        slides: &[
            slide(
                "DEVICE_ONBOARDING_SLIDE_SHOW_PRO_RACING_WHEEL_SLIDE_1_TITLE",
                &["DEVICE_ONBOARDING_SLIDE_SHOW_PRO_RACING_WHEEL_SLIDE_1_BODY"],
            ),
            slide(
                "DEVICE_ONBOARDING_SLIDE_SHOW_PRO_RACING_WHEEL_SLIDE_2_TITLE",
                &["DEVICE_ONBOARDING_SLIDE_SHOW_PRO_RACING_WHEEL_SLIDE_2_BODY"],
            ),
            slide(
                "DEVICE_ONBOARDING_SLIDE_SHOW_PRO_RACING_WHEEL_SLIDE_3_TITLE",
                &["DEVICE_ONBOARDING_SLIDE_SHOW_PRO_RACING_WHEEL_SLIDE_3_BODY"],
            ),
            slide(
                "DEVICE_ONBOARDING_SLIDE_SHOW_PRO_RACING_WHEEL_SLIDE_4_TITLE",
                &["DEVICE_ONBOARDING_SLIDE_SHOW_PRO_RACING_WHEEL_SLIDE_4_BODY"],
            ),
        ],
    },
    Show {
        models: &["pro_racing_pedals"],
        slides: &[
            slide("DEVICE_ONBOARDING_SLIDE_SHOW_PRO_PEDALS_TITLE", &["DEVICE_ONBOARDING_SLIDE_SHOW_PRO_PEDALS_BODY"]),
            slide(
                "DEVICE_ONBOARDING_SLIDE_SHOW_PRO_RACING_PEDALS_SLIDE_2_TITLE",
                &["DEVICE_ONBOARDING_SLIDE_SHOW_PRO_RACING_PEDALS_SLIDE_2_BODY"],
            ),
            slide(
                "DEVICE_ONBOARDING_SLIDE_SHOW_PRO_RACING_PEDALS_SLIDE_3_TITLE",
                &["DEVICE_ONBOARDING_SLIDE_SHOW_PRO_RACING_PEDALS_SLIDE_3_BODY"],
            ),
        ],
    },
];

/// A model first seen this long before the UI opened still counts as new
/// (plugged in, then the UI started).
pub const NEW_MODEL_MARGIN_MS: i64 = 10 * 60 * 1000;

/// Model id without its colour extension (`streamcam_ext1` → `streamcam`).
pub fn base_model(model: &str) -> &str {
    model.split("_ext").next().unwrap_or(model)
}

/// The slides of a model, if it has a presentation.
pub fn slides_for(model: &str) -> Option<&'static [Slide]> {
    let base = base_model(model);
    SHOWS.iter().find(|s| s.models.contains(&base)).map(|s| s.slides)
}

/// Whether a `/devices/<id>/persistent_data` answer marks the presentation
/// as seen (G HUB's `isSplashScreenShown`: `knownDevice` or
/// `deviceSplashShown.value`).
pub fn seen_in(persistent: &Value) -> bool {
    persistent["knownDevice"] == true || persistent["deviceSplashShown"]["value"] == true
}

/// `SET /devices/<id>/persistent_data` body storing the presentation as
/// seen (G HUB's `SET_SPLASH_SCREEN_SEEN`).
pub fn seen_payload() -> Value {
    json!({"deviceSplashShown": {"value": true}})
}

/// Milliseconds since the epoch (the known-devices timestamps' unit).
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// Whether `model` is new: the agent first saw it during this session
/// (from `session_start_ms` minus [`NEW_MODEL_MARGIN_MS`]), or has not
/// listed it yet. Unreadable dates count as old.
pub fn model_is_new(model: &str, known: &[KnownEntry], session_start_ms: i64) -> bool {
    let base = base_model(model);
    let mut entries = known.iter().filter(|k| k.base_model() == base).peekable();
    if entries.peek().is_none() {
        return true;
    }
    entries
        .map(|k| k.timestamp.parse::<i64>().unwrap_or(i64::MIN))
        .min()
        .is_some_and(|first| first >= session_start_ms.saturating_sub(NEW_MODEL_MARGIN_MS))
}

/// A connected device, as the presentation needs it.
#[derive(Debug, Clone, Copy)]
pub struct Candidate<'a> {
    pub id: &'a str,
    /// Agent `deviceModel`.
    pub model: &'a str,
    pub ready: bool,
    pub simulated: bool,
}

/// The device to present, if any: an active, real device of a model with a
/// presentation, not seen (`seen`: device ids), not already presented this
/// session (`done`: base models) and new to the agent.
pub fn to_present<'a>(
    devices: impl IntoIterator<Item = Candidate<'a>>,
    seen: &HashSet<String>,
    done: &HashSet<String>,
    known: &[KnownEntry],
    session_start_ms: i64,
) -> Option<Candidate<'a>> {
    devices.into_iter().find(|d| {
        d.ready
            && !d.simulated
            && slides_for(d.model).is_some()
            && !seen.contains(d.id)
            && !done.contains(base_model(d.model))
            && model_is_new(d.model, known, session_start_ms)
    })
}

/// Text of a G HUB slide key: `{DEVICE}` is the device name, line breaks
/// become new lines, the shop link (`{WEBSITE}`) is left out.
pub fn slide_text(key: &str, device: &str) -> String {
    crate::i18n::t_args(key, &[("DEVICE", device), ("LINE_BREAK", "\n"), ("WEBSITE", "")])
        .trim()
        .to_owned()
}

/// The presentation on screen.
#[derive(Debug, Clone)]
pub struct DeviceSplash {
    pub device_id: String,
    /// Agent `deviceModel`.
    pub model: String,
    pub name: String,
    pub slides: &'static [Slide],
    pub state: Onboarding,
}

impl DeviceSplash {
    /// Opens on the first slide; `None` for a model without slides.
    pub fn new(device_id: &str, model: &str, name: &str) -> Option<Self> {
        let slides = slides_for(model)?;
        let mut state = Onboarding::default();
        state.restart();
        Some(Self { device_id: device_id.to_owned(), model: model.to_owned(), name: name.to_owned(), slides, state })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use serde_json::json;

    use super::{
        model_is_new, seen_in, seen_payload, slide_text, slides_for, to_present, Candidate, DeviceSplash, NEW_MODEL_MARGIN_MS,
        SHOWS,
    };
    use crate::agent_sync::KnownEntry;

    fn known(model: &str, ts: i64) -> KnownEntry {
        KnownEntry { model_id: model.into(), timestamp: ts.to_string(), ..Default::default() }
    }

    fn dev<'a>(id: &'a str, model: &'a str) -> Candidate<'a> {
        Candidate { id, model, ready: true, simulated: false }
    }

    /// Every slide names G HUB texts that exist; colour variants share the
    /// slides of their model; models without slides have none.
    #[test]
    fn slides_use_ghub_texts() {
        for show in SHOWS {
            assert!(!show.slides.is_empty());
            for s in show.slides {
                assert!(crate::i18n::has(s.title), "{}", s.title);
                for k in s.body {
                    assert!(crate::i18n::has(k), "{k}");
                }
            }
        }
        for key in ["DEVICE_ONBOARDING_SLIDE_SHOW_SKIP_BUTTON_TEXT", "INSTALLER_GENERIC_LETS_PARTY"] {
            assert!(crate::i18n::has(key), "{key}");
        }
        assert!(slides_for("g604").is_some());
        assert_eq!(slides_for("g915_tkl_ext1").map(<[_]>::len), slides_for("g915").map(<[_]>::len));
        assert!(slides_for("g502_hero").is_none());
        assert!(DeviceSplash::new("d", "g502_hero", "G502").is_none());
        let s = DeviceSplash::new("d", "g604", "G604 LIGHTSPEED").unwrap();
        assert!(s.state.open);
        assert_eq!(s.state.slide, 0);
    }

    #[test]
    fn device_names_fill_the_texts() {
        let body = slide_text("DEVICE_ONBOARDING_SLIDE_SHOW_G604_SLIDE_1_BODY", "G604 LIGHTSPEED");
        assert!(body.contains("G604 LIGHTSPEED") && !body.contains('{'), "{body}");
        let shop = slide_text("DEVICE_ONBOARDING_SLIDE_SHOW_G535_SLIDE_3_BODY", "G535");
        assert!(!shop.contains("{WEBSITE}"), "{shop}");
    }

    /// Seen: G HUB's `deviceSplashShown` or `knownDevice`; stored as
    /// `{deviceSplashShown: {value: true}}`.
    #[test]
    fn seen_comes_from_persistent_data() {
        assert!(!seen_in(&json!({})));
        assert!(!seen_in(&json!({"preferredImage": {"imageKey": "x"}})));
        assert!(seen_in(&json!({"deviceSplashShown": {"value": true}})));
        assert!(seen_in(&json!({"knownDevice": true})));
        assert!(seen_in(&seen_payload()));
    }

    /// A model is new when the agent first saw it during the session (or
    /// just before), or has not listed it yet.
    #[test]
    fn new_models_are_first_seen_during_the_session() {
        let start = 1_700_000_000_000;
        assert!(model_is_new("g604", &[], start));
        assert!(model_is_new("g604", &[known("g604", start + 5)], start));
        assert!(model_is_new("g604", &[known("g604", start - NEW_MODEL_MARGIN_MS)], start));
        assert!(!model_is_new("g604", &[known("g604", start - NEW_MODEL_MARGIN_MS - 1)], start));
        // Another unit of the same model seen long ago: not new.
        assert!(!model_is_new("g604", &[known("g604", start + 5), known("g604", 1)], start));
        assert!(!model_is_new("g604", &[KnownEntry { model_id: "g604".into(), timestamp: "x".into(), ..Default::default() }], start));
        assert!(model_is_new("g604", &[known("g502_hero", 1)], start));
    }

    #[test]
    fn presents_an_active_new_unseen_model_once() {
        let start = 1_700_000_000_000;
        let none = HashSet::new();
        let k = [known("g604", start + 1)];
        let pick = |devs: Vec<Candidate<'static>>, seen: &HashSet<String>, done: &HashSet<String>| {
            to_present(devs, seen, done, &k, start).map(|d| d.id)
        };
        assert_eq!(pick(vec![dev("a", "g502_hero"), dev("b", "g604")], &none, &none), Some("b"));
        let inactive = Candidate { ready: false, ..dev("b", "g604") };
        assert_eq!(pick(vec![inactive], &none, &none), None);
        let simulated = Candidate { simulated: true, ..dev("b", "g604") };
        assert_eq!(pick(vec![simulated], &none, &none), None);
        let seen: HashSet<String> = ["b".to_owned()].into();
        assert_eq!(pick(vec![dev("b", "g604")], &seen, &none), None);
        let done: HashSet<String> = ["g604".to_owned()].into();
        assert_eq!(pick(vec![dev("b", "g604")], &none, &done), None);
        assert_eq!(to_present(vec![dev("b", "g604")], &none, &none, &[known("g604", 1)], start).map(|d| d.id), None);
    }
}
