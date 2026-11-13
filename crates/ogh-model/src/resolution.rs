//! Profile resolution, assignment lookup and persistent-feature overrides.

use crate::application::{Application, Applications};
use crate::card_id::G_SHIFT_DEFAULT_CARD_ID;
use crate::device::DeviceInfo;
use crate::profile::{Assignment, PersistentFeatures, Profile};
use crate::slot::SlotId;

/// The active profile of an application: the non-disabled profile with
/// `activeForApplication`, else the first non-disabled profile of the
/// application.
///
/// HYPOTHESIS: the fallback to the first profile covers inconsistent
/// documents (G HUB always keeps exactly one active profile per application
/// in the captures).
pub fn active_profile_for_application<'a>(
    profiles: &'a [Profile],
    application_id: &str,
) -> Option<&'a Profile> {
    let mut of_app = profiles
        .iter()
        .filter(|p| p.application_id == application_id && !p.disabled);
    let first = of_app.clone().next();
    of_app.find(|p| p.active_for_application).or(first)
}

/// Profile to apply when `application_id` (if any) is in the foreground:
/// the application's active profile, falling back to the desktop
/// application's active profile when the application is unknown, disabled
/// or has no usable profile.
pub fn resolve_profile<'a>(
    profiles: &'a [Profile],
    applications: &Applications,
    application_id: Option<&str>,
) -> Option<&'a Profile> {
    let app = application_id.and_then(|id| applications.get(id));
    if let Some(app) = app.filter(|a| !a.is_disabled) {
        if let Some(p) = active_profile_for_application(profiles, app.id()) {
            return Some(p);
        }
    }
    let desktop = applications.desktop()?;
    active_profile_for_application(profiles, desktop.id())
}

fn normalize_path(p: &str) -> String {
    p.replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

/// Application owning the executable `exe_path` (for automatic profile
/// switching), ignoring disabled applications and the desktop one.
///
/// HYPOTHESIS: an exact (case-insensitive, `/` ≡ `\`) match on one of the
/// `userPaths` wins; otherwise the executable must live under
/// `applicationFolder` (or `applicationPath`), longest folder first.
pub fn application_for_executable<'a>(
    applications: &'a Applications,
    exe_path: &str,
) -> Option<&'a Application> {
    let exe = normalize_path(exe_path);
    let candidates = || {
        applications
            .applications
            .iter()
            .filter(|a| !a.is_disabled && !a.is_desktop())
    };
    if let Some(a) = candidates().find(|a| a.user_paths.iter().any(|u| normalize_path(u) == exe)) {
        return Some(a);
    }
    candidates()
        .filter_map(|a| {
            let folder = if a.application_folder.is_empty() {
                &a.application_path
            } else {
                &a.application_folder
            };
            let folder = normalize_path(folder);
            (!folder.is_empty() && exe.starts_with(&format!("{folder}\\")))
                .then_some((folder.len(), a))
        })
        .max_by_key(|(len, _)| *len)
        .map(|(_, a)| a)
}

/// `true` when `slot_id` is locked by a persistent feature: listed in a
/// feature's `configuringSlots`, or (instance slots) belonging to a
/// feature's `deviceSignature`.
///
/// HYPOTHESIS: the WEBCAM feature lists model-level slot names
/// (`streamcam_camera_crop_settings`) while its assignments use instance
/// slots (`CAMERA.streamcam.1.<unit>:CROP_SETTINGS`); matching on the
/// signature reconciles both.
pub fn is_locked_slot(persistent: &PersistentFeatures, slot_id: &str) -> bool {
    persistent.features.iter().any(|f| {
        f.configuring_slots.iter().any(|s| s == slot_id)
            || (!f.device_signature.is_empty()
                && slot_id
                    .strip_prefix(f.device_signature.as_str())
                    .is_some_and(|rest| rest.starts_with(':')))
    })
}

/// Card for `slot_id` once persistent features are applied: a persistent
/// assignment wins over the profile for locked slots; otherwise the
/// profile assignment is used.
pub fn effective_card_for_slot<'a>(
    profile: Option<&'a Profile>,
    persistent: Option<&'a PersistentFeatures>,
    slot_id: &str,
) -> Option<&'a str> {
    if let Some(pf) = persistent {
        if is_locked_slot(pf, slot_id) {
            if let Some(a) = pf.assignments.iter().find(|a| a.slot_id == slot_id) {
                return Some(&a.card_id);
            }
        }
    }
    profile.and_then(|p| p.card_for_slot(slot_id))
}

/// All assignments of `profile` with persistent overrides applied
/// (profile order kept; locked persistent slots missing from the profile
/// are appended).
pub fn effective_assignments(
    profile: &Profile,
    persistent: &PersistentFeatures,
) -> Vec<Assignment> {
    let mut out: Vec<Assignment> = profile
        .assignments
        .iter()
        .map(|a| {
            let card = effective_card_for_slot(Some(profile), Some(persistent), &a.slot_id)
                .unwrap_or(&a.card_id);
            Assignment::new(a.slot_id.clone(), card)
        })
        .collect();
    for a in &persistent.assignments {
        if is_locked_slot(persistent, &a.slot_id) && !out.iter().any(|o| o.slot_id == a.slot_id) {
            out.push(a.clone());
        }
    }
    out
}

/// Card executed when button `g` of `device` is pressed, given the M-state
/// and whether G-Shift is held.
///
/// Lookup order for one layer: persistent/profile assignment, then the
/// device slot's `defaultCard`. On the G-Shift layer, a missing slot or the
/// `G_SHIFT_DEFAULT` card (the factory default of every `_shifted` slot)
/// falls through to the unshifted layer.
///
/// HYPOTHESIS: M-states are independent banks (no fallback from `m2` to
/// `m1`), and an `mstate` beyond the device count is clamped to 1.
pub fn card_for_button(
    device: &DeviceInfo,
    profile: Option<&Profile>,
    persistent: Option<&PersistentFeatures>,
    g: u32,
    mstate: u32,
    gshift: bool,
) -> Option<String> {
    let m = if mstate == 0 || mstate > device.mstate_count() {
        1
    } else {
        mstate
    };
    let lookup = |shifted: bool| -> Option<String> {
        let slot = SlotId::button(&device.slot_prefix, g, m, shifted).to_string();
        effective_card_for_slot(profile, persistent, &slot)
            .or_else(|| device.default_card(&slot).filter(|c| !c.is_empty()))
            .map(str::to_owned)
    };
    if gshift {
        if let Some(card) = lookup(true).filter(|c| c != G_SHIFT_DEFAULT_CARD_ID) {
            return Some(card);
        }
    }
    lookup(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::{DeviceSlot, MStateSupport};
    use crate::profile::PersistentFeature;
    use crate::{CardAttribute, DESKTOP_APPLICATION_NAME};

    fn app(id: &str, name: &str) -> Application {
        Application {
            application_id: id.into(),
            name: name.into(),
            ..Default::default()
        }
    }

    fn profile(id: &str, app: &str, active: bool) -> Profile {
        Profile {
            id: id.into(),
            application_id: app.into(),
            active_for_application: active,
            ..Default::default()
        }
    }

    fn apps() -> Applications {
        let mut game = app("game", "Game");
        game.user_paths = vec![r"C:\Games\Game\bin\game.exe".into()];
        game.application_folder = r"C:\Games\Game\".into();
        let mut other = app("other", "Other");
        other.application_folder = r"C:\Games\".into();
        let mut off = app("off", "Off");
        off.is_disabled = true;
        off.user_paths = vec![r"C:\off.exe".into()];
        Applications {
            applications: vec![app("desk", DESKTOP_APPLICATION_NAME), game, other, off],
        }
    }

    #[test]
    fn profile_resolution_with_desktop_fallback() {
        let profiles = vec![
            profile("d1", "desk", true),
            profile("g1", "game", false),
            profile("g2", "game", true),
            profile("o1", "off", true),
        ];
        let apps = apps();
        assert_eq!(
            resolve_profile(&profiles, &apps, Some("game")).unwrap().id,
            "g2"
        );
        assert_eq!(
            resolve_profile(&profiles, &apps, Some("unknown"))
                .unwrap()
                .id,
            "d1"
        );
        assert_eq!(resolve_profile(&profiles, &apps, None).unwrap().id, "d1");
        // Disabled application → desktop.
        assert_eq!(
            resolve_profile(&profiles, &apps, Some("off")).unwrap().id,
            "d1"
        );
        // Application without profiles → desktop.
        assert_eq!(
            resolve_profile(&profiles, &apps, Some("other")).unwrap().id,
            "d1"
        );
        // No active flag → first profile.
        let p2 = vec![profile("a", "game", false), profile("b", "game", false)];
        assert_eq!(active_profile_for_application(&p2, "game").unwrap().id, "a");
        // Disabled profile skipped.
        let mut p3 = vec![profile("x", "game", true), profile("y", "game", false)];
        p3[0].disabled = true;
        assert_eq!(active_profile_for_application(&p3, "game").unwrap().id, "y");
        assert!(resolve_profile(&[], &Applications::default(), Some("game")).is_none());
    }

    #[test]
    fn executable_matching() {
        let apps = apps();
        let id = |p: &str| application_for_executable(&apps, p).map(|a| a.id().to_owned());
        assert_eq!(id("c:/games/game/bin/GAME.exe").as_deref(), Some("game"));
        assert_eq!(id(r"C:\Games\Game\launcher.exe").as_deref(), Some("game"));
        assert_eq!(id(r"C:\Games\Foo\foo.exe").as_deref(), Some("other"));
        assert_eq!(id(r"C:\off.exe"), None);
        assert_eq!(id(r"D:\x.exe"), None);
    }

    fn pf() -> PersistentFeatures {
        PersistentFeatures {
            features: vec![
                PersistentFeature {
                    feature_type: "MOUSE_SETTINGS".into(),
                    configuring_slots: vec!["g502hero_mouse_settings".into()],
                    device_prefix: "g502hero".into(),
                    ..Default::default()
                },
                PersistentFeature {
                    feature_type: "WEBCAM".into(),
                    configuring_slots: vec!["streamcam_camera_crop_settings".into()],
                    device_signature: "CAMERA.streamcam.1.ABCD0001".into(),
                    ..Default::default()
                },
            ],
            assignments: vec![
                Assignment::new("g502hero_mouse_settings", "persist-mouse"),
                Assignment::new("CAMERA.streamcam.1.ABCD0001:CROP_SETTINGS", "persist-crop"),
                Assignment::new("g502hero_g1_m1", "not-locked"),
            ],
            ..Default::default()
        }
    }

    #[test]
    fn persistent_override() {
        let pf = pf();
        let mut p = profile("p", "desk", true);
        p.assign("g502hero_mouse_settings", "profile-mouse");
        p.assign("g502hero_g1_m1", "profile-g1");
        assert!(is_locked_slot(&pf, "g502hero_mouse_settings"));
        assert!(is_locked_slot(
            &pf,
            "CAMERA.streamcam.1.ABCD0001:CROP_SETTINGS"
        ));
        assert!(!is_locked_slot(
            &pf,
            "CAMERA.streamcam.1.ABCD0001X:CROP_SETTINGS"
        ));
        assert!(!is_locked_slot(&pf, "g502hero_g1_m1"));
        assert_eq!(
            effective_card_for_slot(Some(&p), Some(&pf), "g502hero_mouse_settings"),
            Some("persist-mouse")
        );
        assert_eq!(
            effective_card_for_slot(Some(&p), Some(&pf), "g502hero_g1_m1"),
            Some("profile-g1")
        );
        assert_eq!(
            effective_card_for_slot(Some(&p), None, "g502hero_mouse_settings"),
            Some("profile-mouse")
        );
        let eff = effective_assignments(&p, &pf);
        assert_eq!(
            eff,
            vec![
                Assignment::new("g502hero_mouse_settings", "persist-mouse"),
                Assignment::new("g502hero_g1_m1", "profile-g1"),
                Assignment::new("CAMERA.streamcam.1.ABCD0001:CROP_SETTINGS", "persist-crop"),
            ]
        );
    }

    fn device() -> DeviceInfo {
        let mut d = DeviceInfo {
            slot_prefix: "g502hero".into(),
            ..Default::default()
        };
        for (slot, card) in [
            ("g502hero_g1_m1", "primary"),
            ("g502hero_g1_m1_shifted", G_SHIFT_DEFAULT_CARD_ID),
            ("g502hero_g2_m1", "secondary"),
            ("g502hero_g2_m1_shifted", G_SHIFT_DEFAULT_CARD_ID),
            ("g502hero_g1_m2", "bank2"),
        ] {
            d.slots.insert(
                slot.into(),
                DeviceSlot {
                    id: slot.into(),
                    attribute: CardAttribute::MacroPlayback,
                    disabled: false,
                    default_card: card.into(),
                },
            );
        }
        d
    }

    #[test]
    fn button_lookup_with_gshift_and_mstate() {
        let mut dev = device();
        let mut p = profile("p", "desk", true);
        p.assign("g502hero_g2_m1", "custom");
        p.assign("g502hero_g2_m1_shifted", "shifted-custom");
        let pf = PersistentFeatures::default();
        let card = |dev: &DeviceInfo, g, m, gs| card_for_button(dev, Some(&p), Some(&pf), g, m, gs);
        assert_eq!(card(&dev, 1, 1, false).as_deref(), Some("primary"));
        // G_SHIFT_DEFAULT on the shifted layer falls back to the base layer.
        assert_eq!(card(&dev, 1, 1, true).as_deref(), Some("primary"));
        assert_eq!(card(&dev, 2, 1, false).as_deref(), Some("custom"));
        assert_eq!(card(&dev, 2, 1, true).as_deref(), Some("shifted-custom"));
        assert_eq!(card(&dev, 9, 1, false), None);
        // Only one M-state: m2 is clamped to m1.
        assert_eq!(card(&dev, 1, 2, false).as_deref(), Some("primary"));
        dev.capabilities.mstate_support = Some(MStateSupport {
            count: 3,
            time_out: 0,
        });
        assert_eq!(card(&dev, 1, 2, false).as_deref(), Some("bank2"));
        assert_eq!(card(&dev, 2, 3, false), None);
        assert_eq!(card(&dev, 1, 0, false).as_deref(), Some("primary"));
    }
}
