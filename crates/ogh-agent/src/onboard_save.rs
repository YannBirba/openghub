//! Copies a software profile (DPI, report rate, lighting, buttons) into an
//! onboard memory slot, so the mouse keeps it without the agent.
//!
//! Only actions the onboard format can express are written. Anything else
//! (macros, media keys beyond the consumer table, profile cycling…) is refused
//! with an error naming the button, instead of being stored as a wrong action.
//!
//! F-ONB-11: a lighting effect the profile cannot hold (a zone beyond its
//! LED slots, or an effect without a firmware equivalent such as a software
//! COLORWAVE) is refused before anything is written, with G HUB's
//! `software_lighting.DeviceSave.Event` (`FAILED`, `NOT_ENOUGH_MEMORY`) as the
//! error payload and on `/lighting/<id>/custom/effect/save`; G HUB's renderer
//! shows it as `PROGRESS_EFFECT_ERROR` ("… effect is too large to store on
//! this device"). HYPOTHESIS: G HUB raises this event for its custom effect
//! downloads; the 0x8100 profile has no room for anything but its two
//! 11-byte LED records, so the same refusal is used here.
//!
//! HYPOTHESIS (not confirmed on hardware): LED effect `i` is written to the
//! i-th lighting zone reported by the device, and button `Gn` to binding `n-1`.

use ogh_hid::features::onboard::profile::special;
use ogh_hid::features::onboard::{ButtonBinding, OnboardProfile};
use ogh_model::macros::{MacroKind, MouseAction};
use ogh_model::slot::SlotId;
use ogh_model::{Card, CardAttribute};
use ogh_protocol::{AnyPayload, TypeUrl};
use serde_json::json;

use crate::db::Cache;
use crate::devices::convert::{led_effect, zone_type};
use crate::devices::Connected;
use crate::engine::card_for_slot;
use crate::error::{ApiError, ApiResult};

/// Path of G HUB's effect download progress (`DeviceSave.Event`).
pub(crate) fn save_event_path(device_id: &str) -> String {
    format!("/lighting/{device_id}/custom/effect/save")
}

/// `software_lighting.DeviceSave.Event`.
pub(crate) fn save_event_url() -> TypeUrl {
    TypeUrl::logi("software_lighting", "DeviceSave.Event")
}

/// Refusal of an effect that does not fit in the onboard memory, carrying
/// G HUB's failed download event (proto3: `progress` 0 omitted).
pub(crate) fn effect_too_large(device_id: &str, card: &Card) -> ApiError {
    let event = json!({
        "deviceId": device_id,
        "effectUid": card.id,
        "state": "FAILED",
        "error": "NOT_ENOUGH_MEMORY",
    });
    let err = ApiError::invalid_arg(format!("effect '{}' is too large to store on this device", card.name));
    match AnyPayload::pack(&save_event_url(), &event) {
        Ok(p) => err.with_payload(p),
        Err(_) => err,
    }
}

/// Consumer-control usage (page 0x0C) of a media key name.
fn consumer_usage(usage: &str) -> Option<u16> {
    Some(match usage {
        "PLAY_PAUSE" => 0x00CD,
        "NEXT_TRACK" => 0x00B5,
        "PREVIOUS_TRACK" => 0x00B6,
        "STOP" => 0x00B7,
        "MUTE" => 0x00E2,
        "VOLUME_UP" => 0x00E9,
        "VOLUME_DOWN" => 0x00EA,
        _ => return None,
    })
}

/// Onboard binding of a button card, or `None` when it cannot be expressed.
pub(crate) fn binding_for(card: Option<&Card>) -> Option<ButtonBinding> {
    let Some(card) = card else {
        return Some(ButtonBinding::Disabled);
    };
    if card.attribute == CardAttribute::Invalid {
        return Some(ButtonBinding::Disabled);
    }
    let special = |function| ButtonBinding::Special { function, data: 0 };
    match card.macro_.as_ref()?.kind() {
        MacroKind::Keystroke(k) => {
            let key = u8::try_from(k.code).ok()?;
            let modifiers = k
                .modifiers
                .iter()
                .filter(|m| (224..=231).contains(*m))
                .fold(0u8, |acc, m| acc | (1 << (m - 224)));
            Some(ButtonBinding::Key { modifiers, key })
        }
        MacroKind::Mouse(m) => match m.action {
            MouseAction::Button if (1..=16).contains(&m.hid_usage) => {
                Some(ButtonBinding::MouseButtons(1 << (m.hid_usage - 1)))
            }
            MouseAction::WheelUp => Some(special(special::SCROLL_UP)),
            MouseAction::WheelDown => Some(special(special::SCROLL_DOWN)),
            MouseAction::WheelLeft => Some(special(special::TILT_LEFT)),
            MouseAction::WheelRight => Some(special(special::TILT_RIGHT)),
            MouseAction::DpiUp => Some(special(special::NEXT_DPI)),
            MouseAction::DpiDown => Some(special(special::PREV_DPI)),
            MouseAction::DpiCycle => Some(special(special::CYCLE_DPI)),
            MouseAction::DpiDefault => Some(special(special::DEFAULT_DPI)),
            MouseAction::DpiShift => Some(special(special::SHIFT_DPI)),
            _ => None,
        },
        MacroKind::Media(m) => consumer_usage(&m.usage).map(ButtonBinding::Consumer),
        MacroKind::Device(a) => match a.action.as_str() {
            "G_SHIFT" => Some(special(special::G_SHIFT)),
            // HYPOTHESIS: G HUB's profile cycle maps to cycling the onboard slots.
            "PROFILE_CYCLE" => Some(special(special::CYCLE_PROFILE)),
            _ => None,
        },
        _ => None,
    }
}

/// The onboard profile that holds the software profile `profile_id` on `dev`,
/// built on `base` (the slot's current contents, so fields not modelled here
/// are kept). Refuses a button whose action the memory cannot store.
pub(crate) fn onboard_profile_for(
    c: &Cache,
    profile_id: &str,
    dev: &Connected,
    base: &OnboardProfile,
    button_count: usize,
) -> ApiResult<OnboardProfile> {
    let profile = c
        .profile(profile_id)
        .ok_or_else(|| ApiError::invalid_arg(format!("unknown profile '{profile_id}'")))?;
    let prefix = dev.info.slot_prefix.clone();
    let mut out = base.clone();
    out.name = Some(profile.name.clone());

    let mouse_slot = SlotId::mouse_settings(&prefix).to_string();
    if let Some(ms) = card_for_slot(c, profile_id, dev, &mouse_slot).and_then(|card| card.mouse_settings) {
        let t = &ms.dpi_table;
        let levels: Vec<u16> = t
            .levels
            .iter()
            .filter(|v| **v != 0)
            .take(out.dpi.len())
            .filter_map(|v| u16::try_from(*v).ok())
            .collect();
        if !levels.is_empty() {
            out.dpi = [0; 5];
            out.dpi[..levels.len()].copy_from_slice(&levels);
            let index = |v: u32| {
                levels
                    .iter()
                    .position(|l| u32::from(*l) == v)
                    .unwrap_or(0) as u8
            };
            out.default_dpi_index = index(t.default_dpi);
            out.shift_dpi_index = index(t.shift_dpi);
        }
        if let Some(period) = match ms.report_rate.value {
            1000 => Some(1u8),
            500 => Some(2),
            250 => Some(4),
            125 => Some(8),
            _ => None,
        } {
            out.report_rate_ms = period;
        }
    }

    // F-ONB-11: every effect fits, or nothing is written.
    let light_slot = SlotId::firmware_lighting(&prefix).to_string();
    if let Some(card) = card_for_slot(c, profile_id, dev, &light_slot) {
        for e in card.firmware_lighting_settings.iter().flat_map(|fl| &fl.effects) {
            // A zone the device does not have is not part of its profile.
            let Some(pos) = dev.probe.zones.iter().position(|z| zone_type(z.location) == e.zone_type) else {
                continue;
            };
            let stored = led_effect(e).is_some_and(|fx| out.set_led(pos, fx).is_ok());
            if !stored {
                return Err(effect_too_large(&dev.info.id, &card));
            }
        }
    }

    // F-DPI-13: the device's angle snapping choice goes with the profile
    // (byte 17); without a stored choice the slot's byte is kept.
    if dev.info.capabilities.angle_snapping {
        let key = crate::keys::angle_snapping(&dev.info.device_signature);
        if let Some(on) = c.setting::<bool>(&key) {
            if crate::devices::convert::angle_snapping_on(out.angle_snapping) != on {
                out.angle_snapping = crate::devices::convert::angle_snapping_byte(on);
            }
        }
    }

    out.buttons.resize(button_count.max(out.buttons.len()), ButtonBinding::Disabled);
    for g in 1..=button_count {
        let slot = SlotId::Button {
            prefix: prefix.clone(),
            g: g as u32,
            m: 1,
            shifted: false,
        }
        .to_string();
        let card = card_for_slot(c, profile_id, dev, &slot);
        let binding = binding_for(card.as_ref()).ok_or_else(|| {
            ApiError::invalid_arg(format!("button G{g} cannot be stored in onboard memory"))
        })?;
        out.buttons[g - 1] = binding;
    }
    Ok(out)
}
