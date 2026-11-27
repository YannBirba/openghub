//! Every fixture deserialises, round-trips, and (for API payloads) is
//! re-serialised losslessly.

use std::fmt::Debug;

use ogh_model::card_id::{builtin_card, BuiltinCardId};
use ogh_model::lighting::EffectPrefabs;
use ogh_model::sparse::to_sparse;
use ogh_model::*;
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;

fn load(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    serde_json::from_str(&text).unwrap()
}

/// Paths where two JSON values differ (for readable assertion failures).
fn diff(a: &Value, b: &Value, path: &str, out: &mut Vec<String>) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for k in x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))) {
                match (x.get(k), y.get(k)) {
                    (Some(va), Some(vb)) => diff(va, vb, &format!("{path}.{k}"), out),
                    (va, vb) => out.push(format!("{path}.{k}: {va:?} vs {vb:?}")),
                }
            }
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            for (i, (va, vb)) in x.iter().zip(y).enumerate() {
                diff(va, vb, &format!("{path}[{i}]"), out);
            }
        }
        _ if a != b => out.push(format!("{path}: {a} vs {b}")),
        _ => {}
    }
}

fn assert_json_eq(actual: &Value, expected: &Value, what: &str) {
    let mut d = Vec::new();
    diff(actual, expected, "", &mut d);
    assert!(
        d.is_empty(),
        "{what}: {} differences, first: {:#?}",
        d.len(),
        &d[..d.len().min(8)]
    );
}

fn without_type(mut v: Value) -> Value {
    if let Value::Object(m) = &mut v {
        m.remove("@type");
    }
    v
}

/// Deserialise → serialise → deserialise gives an equal value.
fn round_trip<T: DeserializeOwned + Serialize + PartialEq + Debug>(name: &str) -> (T, Value) {
    let raw = without_type(load(name));
    let typed: T = serde_json::from_value(raw.clone()).unwrap_or_else(|e| panic!("{name}: {e}"));
    let ser = serde_json::to_value(&typed).unwrap();
    let again: T = serde_json::from_value(ser.clone()).unwrap();
    assert_eq!(typed, again, "{name}: round trip");
    (typed, ser)
}

/// Same, plus the serialised JSON equals the fixture (API full form).
fn lossless<T: DeserializeOwned + Serialize + PartialEq + Debug>(name: &str) -> T {
    let (typed, ser) = round_trip::<T>(name);
    assert_json_eq(&ser, &without_type(load(name)), name);
    typed
}

#[test]
fn devices_list() {
    let list: DeviceInfoList = lossless("devices_list.json");
    assert_eq!(list.device_infos.len(), 2);
    let mouse = &list.device_infos[0];
    assert_eq!(mouse.slot_prefix, "g502hero");
    assert_eq!(mouse.device_signature, "MOUSE.g502_hero.0.100000001");
    assert_eq!(
        mouse.device_signature,
        DeviceInfo::make_signature("MOUSE", "g502_hero", 0, &mouse.device_unit_id)
    );
    assert_eq!(mouse.mstate_count(), 1);
    assert_eq!(
        mouse.default_card("g502hero_g7_m1_shifted"),
        Some(G_SHIFT_DEFAULT_CARD_ID)
    );
    let ls = mouse.capabilities.lighting_support.as_ref().unwrap();
    assert_eq!(ls.zones.len(), 2);
    for slot in mouse.slots.keys() {
        assert_eq!(SlotId::parse(slot).to_string(), *slot);
    }
    let cam = &list.device_infos[1];
    assert!(cam.capabilities.webcam_support.is_some());
    assert!(cam
        .slots
        .keys()
        .any(|s| matches!(SlotId::parse(s), SlotId::Instance { .. })));
}

#[test]
fn profiles() {
    let p: Profiles = lossless("profiles.json");
    assert_eq!(p.profiles.len(), 15);
    for prof in &p.profiles {
        assert_eq!(
            prof.id, prof.application_id,
            "default profile shares the app id"
        );
        assert!(prof.active_for_application);
        for a in &prof.assignments {
            assert_eq!(SlotId::parse(&a.slot_id).to_string(), a.slot_id);
        }
    }
}

#[test]
fn cards_sample() {
    let (c, _) = round_trip::<CardCollection>("cards_sample.json");
    assert!(c.cards.len() >= 40);
    let attrs: std::collections::BTreeSet<_> =
        c.cards.iter().map(|c| c.attribute.clone()).collect();
    // MOUSE_SETTINGS_ADVANCED (F-DPI-12) and the racing wheel cards
    // (F-WHL-*) come from the renderer, not from the captured G502 HERO
    // store.
    let from_renderer = [
        CardAttribute::MouseSettingsAdvanced,
        CardAttribute::WheelSettings,
        CardAttribute::TrueforceSettings,
        CardAttribute::PedalSettings,
        CardAttribute::PaddlesSettings,
        CardAttribute::RsShifterHandbrakeSettings,
    ];
    for a in CardAttribute::ALL.iter().filter(|a| !from_renderer.contains(a)) {
        assert!(attrs.contains(a), "missing attribute {a}");
    }
    let types: std::collections::BTreeSet<_> = c
        .cards
        .iter()
        .filter_map(|c| c.macro_.as_ref())
        .map(|m| m.effective_type())
        .collect();
    for t in [
        MacroType::Keystroke,
        MacroType::Mouse,
        MacroType::Media,
        MacroType::Sequence,
        MacroType::Action,
        MacroType::Device,
        MacroType::Audio,
        MacroType::Lighting,
        MacroType::Ghub,
    ] {
        assert!(types.contains(&t), "missing macro type {t}");
    }
    for card in &c.cards {
        assert!(card.is_consistent(), "{}", card.id);
        assert!(card.extra.is_empty(), "unmodelled body in {}", card.id);
        if let Some(m) = &card.macro_ {
            assert_eq!(m.macro_type, m.effective_type());
        }
        // Built-in cards must match the agent's output except for keystroke names.
        if let Some(id) = BuiltinCardId::decode(&card.id) {
            let mut synth = builtin_card(&id).unwrap();
            let mut expected = card.clone();
            if id.category == BuiltinCategory::Keystroke {
                synth.name = expected.name.clone();
                synth.category = expected.category.clone();
            }
            // actionName/displayCharacter are UI labels not reproduced.
            let m = expected.macro_.as_mut().unwrap();
            m.action_name.clear();
            if let Some(k) = m.keystroke.as_mut() {
                k.display_character.clear();
            }
            if let Some(a) = m.audio.as_mut() {
                a.audio_device_only = false;
            }
            assert_eq!(synth, expected, "builtin {}", card.id);
        }
    }
    // Lossless except float formatting, which `num` keeps integral.
    let raw = without_type(load("cards_sample.json"));
    assert_json_eq(&serde_json::to_value(&c).unwrap(), &raw, "cards");
    let seq = c
        .cards
        .iter()
        .filter_map(|c| c.macro_.as_ref()?.sequence.as_ref())
        .find(|s| s.use_simple_actions)
        .unwrap();
    assert!(seq
        .simple_sequence
        .components
        .iter()
        .any(|c| matches!(c.kind(), macros::ComponentKind::Mouse(_))));
}

#[test]
fn applications_sample() {
    let apps: Applications = lossless("applications_sample.json");
    let desktop = apps.desktop().unwrap();
    assert!(is_localization_key(&desktop.name));
    assert!(!desktop.commands.is_empty());
    assert_eq!(apps.applications.len(), 2);
    let game = apps.applications.iter().find(|a| !a.is_desktop()).unwrap();
    assert!(game.user_paths[0].ends_with("csgo.exe"));
    let exe = game.user_paths[0].clone();
    assert_eq!(
        resolution::application_for_executable(&apps, &exe).map(|a| a.id()),
        Some(game.id())
    );
}

#[test]
fn configuration() {
    let c: Configuration = lossless("configuration.json");
    assert_eq!(c.language, "fr-FR");
    assert_eq!(c.home_layout, "grid");
}

#[test]
fn onboard_profiles() {
    let d: OnboardProfileDirectory = lossless("onboard_profiles.json");
    assert_eq!(d.directory_entries.len(), 5);
    let active = d.active().unwrap();
    assert_eq!(active.mouse_settings.dpi_table.levels.len(), MAX_DPI_LEVELS);
    let levels = dpi::strip_onboard_padding(&active.mouse_settings.dpi_table.levels);
    assert_eq!(
        dpi::pad_onboard_levels(&levels, MAX_DPI_LEVELS),
        active.mouse_settings.dpi_table.levels
    );
}

#[test]
fn mouse_info() {
    let info: MouseInfo = lossless("mouse_info.json");
    assert_eq!(
        DpiConstraints::from_mouse_info(&info),
        DpiConstraints::G502_HERO
    );
    assert_eq!(info.report_rates.rates, vec![1000, 500, 250, 125]);
}

#[test]
fn lighting_state() {
    let s: LightingState = lossless("lighting_state.json");
    let c = &s.info_map["ZONE_PRIMARY"].zone_color;
    assert_eq!(c.to_rgb8(), Some([45, 125, 153]));
}

#[test]
fn effect_prefabs() {
    let p: EffectPrefabs = lossless("effect_prefabs.json");
    assert_eq!(p.list.len(), 42);
    assert!(p
        .list
        .iter()
        .any(|x| x.prefab_type == "KEYFRAME" && x.info_path == "contrastic.json"));
}

#[test]
fn palette() {
    let p: Palette = lossless("palette_gsignature.json");
    assert_eq!(p.colors[0].to_rgb8(), Some([0xff, 0x00, 0x9e]));
}

#[test]
fn persistent_features() {
    let pf: PersistentFeatures = lossless("persistent_features.json");
    for a in &pf.assignments {
        assert!(resolution::is_locked_slot(&pf, &a.slot_id), "{}", a.slot_id);
    }
}

#[test]
fn settings_doc_sample() {
    let raw = load("settings_doc_sample.json");
    let (doc, _) = round_trip::<GhubSettingsDocument>("settings_doc_sample.json");
    assert_eq!(doc.profiles.profiles.len(), 2);
    assert!(doc.cards.cards.len() > 20);
    assert!(doc.other.contains_key("language"));
    assert!(doc
        .other
        .get("analytics")
        .and_then(|a| a.get("hostId"))
        .is_none());
    for card in &doc.cards.cards {
        assert!(card.extra.is_empty(), "{}", card.id);
        assert!(card.is_consistent(), "{}", card.id);
    }
    // Stored (sparse) form is reproduced exactly.
    assert_json_eq(&doc.to_ghub_value().unwrap(), &raw, "settings doc");
    // Profile resolution on the real document.
    let p = resolution::resolve_profile(&doc.profiles.profiles, &doc.applications, Some("unknown"))
        .unwrap();
    assert_eq!(
        Some(p.application_id.as_str()),
        doc.applications.desktop().map(|a| a.id())
    );
}

#[test]
fn api_form_and_stored_form_agree() {
    // The API card form, made sparse, parses back to the same card (loosely
    // typed webcam bodies cannot restore defaults, so compare sparse forms).
    let cards: CardCollection =
        serde_json::from_value(without_type(load("cards_sample.json"))).unwrap();
    for card in &cards.cards {
        let sparse = to_sparse(&serde_json::to_value(card).unwrap());
        let back: Card = serde_json::from_value(sparse.clone()).unwrap();
        let back_sparse = to_sparse(&serde_json::to_value(&back).unwrap());
        assert_json_eq(&back_sparse, &sparse, &card.id);
        if card.attribute == CardAttribute::MacroPlayback {
            assert_eq!(&back, card, "{}", card.id);
        }
    }
}
