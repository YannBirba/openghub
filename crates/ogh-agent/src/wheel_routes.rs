//! Racing wheel, pedal and accessory routes (F-WHL-01 – F-WHL-07), paths
//! from G HUB's agent (`lghub_agent.exe` strings) and renderer
//! (`app.asar`), messages from `logi.protocol.{wheel,pedals,axis_monitor,
//! banded_axis}`. The conformance corpus has no wheel: G HUB's answers for
//! the G502 and G213 are not recorded for these paths, NO_SUCH_PATH is its
//! answer for a device without a capability elsewhere.
//!
//! Driven here, on a wheel with HID++ 0x8123 ForceFeedback (Linux
//! `hid-logitech-hidpp.c`, see [`ogh_hid::features::force_feedback`]):
//!
//! * the `WHEEL_SETTINGS` card of the `<prefix>_wheel_settings` slot
//!   (renderer `mk`: `wheelSettings {wheelAperture, wheelSensitivity,
//!   centerSpringStrength, useCenterSpringStrength…}`): the operating range
//!   is written with `setAperture`, the centering spring with the kernel's
//!   autocenter spring. HYPOTHESIS: `wheelSensitivity` is not applied (G
//!   HUB's own transformation is not known; the card keeps it);
//! * capabilities `operatingRange {minimum, maximum}` (180–900, the
//!   kernel's bounds) and `disableCenterSpring` (renderer
//!   `hasCenterSpring()`). No `torqueLimit`, `hasGlobalDamping`,
//!   `ffbFilter`, `trueforce`, `axes` nor `hasConfigurationProfiles`: the
//!   features behind them (0x8136, 0x8133, 0x8140, 0x8139, axis input,
//!   0x8137) are not public;
//! * `/wheel/<id>/wheel_settings` (`wheel.WheelSettings`): GET gives the
//!   settings in effect, SET stores them in the active profile's card and
//!   applies them. HYPOTHESIS: the renderer edits the card itself; the
//!   verbs and body of this agent-only path are not observed.
//!
//! Every other path answers NOT_SUPPORTED on a device that has the
//! feature or kind behind it, NO_SUCH_PATH otherwise; no protocol is
//! guessed: TRUEFORCE (`/trueforce/<id>/settings`, 0x8139), paddles and
//! dual clutch (`/wheel/<id>/paddles_settings`, `/dual_clutch/<id>/*`,
//! 0x8127), wheel and pedal onboard profiles (`/wheel|pedals/<id>/
//! onboard_profile`, 0x8137), centre calibration, pedal settings and
//! status (0x80A4, 0x8134, 0x8135), the axis monitor (`/axis_monitor/<id>/
//! {list,monitor,packed_monitor}`: the wheel's joystick input is not read),
//! banded axes (shifter / handbrake, 0x80B1) and gaming attachments
//! (racing adapter, 0x8120). HYPOTHESIS: the verbs of the paths the
//! renderer does not call.

use ogh_hid::features::device_name::DeviceKind;
use ogh_hid::features::{force_feedback, ids};
use ogh_model::slot::SlotId;
use ogh_model::wheel::{Ranged, WheelSettings};
use ogh_model::{Card, CardAttribute};
use ogh_protocol::{AnyPayload, PathParams, Request, TypeUrl, Verb};
use serde_json::{json, Map, Value};

use crate::agent::Inner;
use crate::api::{device_id, pack, payload};
use crate::devices::Connected;
use crate::error::{ApiError, ApiResult};

/// `(template, verbs)`, same letters as the main route table.
pub(crate) const ROUTES: &[(&str, &str)] = &[
    // F-WHL-01.
    ("/wheel/%(id)s/wheel_settings", "GS"),
    ("/wheel/%(id)s/calibration/center_position", "S"),
    ("/wheel/%(id)s/calibration/current_position", "G"),
    ("/wheel/%(id)s/legacy_settings_for", "G"),
    // F-WHL-02.
    ("/trueforce/%(id)s/settings", "GS"),
    // F-WHL-03.
    ("/pedals/%(id)s/pedal_settings", "GS"),
    ("/pedals/%(id)s/status", "G"),
    ("/pedals/%(id)s/brake_force/changed", "U"),
    ("/pedals/%(id)s/legacy_settings_for", "G"),
    // F-WHL-04.
    ("/axis_monitor/%(id)s/list", "G"),
    ("/axis_monitor/%(id)s/monitor", "S"),
    ("/axis_monitor/%(id)s/packed_monitor", "S"),
    // HYPOTHESIS: nothing is published (the joystick input is not read).
    ("/axis_monitor/event", "U"),
    // F-WHL-05.
    ("/banded_axis/%(id)s/info", "G"),
    ("/banded_axis/%(id)s/band", "G"),
    ("/banded_axis/%(id)s/save", "S"),
    ("/banded_axis/%(id)s/load", "S"),
    ("/banded_axis/%(id)s/reset", "S"),
    ("/banded_axis/%(id)s/broadcast", "S"),
    ("/gaming_attachments/%(id)s/current", "G"),
    ("/gaming_attachments/%(id)s/supported", "G"),
    ("/gaming_attachments/%(id)s/changed", "U"),
    // F-WHL-06.
    ("/wheel/%(id)s/onboard_profile", "GS"),
    ("/wheel/%(id)s/obm/activated", "G"),
    ("/pedals/%(id)s/onboard_profile", "GS"),
    // F-WHL-07.
    ("/wheel/%(id)s/paddles_settings", "GS"),
    ("/dual_clutch/%(id)s/settings", "GS"),
    ("/dual_clutch/%(id)s/settings/changed", "U"),
];

/// Capability members of a 0x8123 wheel.
pub(crate) fn add_capabilities(extra: &mut Map<String, Value>) {
    extra.insert(
        "operatingRange".into(),
        json!({"minimum": force_feedback::MIN_RANGE, "maximum": force_feedback::MAX_RANGE}),
    );
    extra.insert("disableCenterSpring".into(), true.into());
}

/// Default `WHEEL_SETTINGS` card of a wheel: the renderer's "restore
/// defaults", at the range the wheel has now (nothing changes until the
/// user does).
pub(crate) fn default_card(id: String, state: &force_feedback::State) -> Card {
    let mut w = WheelSettings::defaults(f64::from(force_feedback::MIN_RANGE), f64::from(force_feedback::MAX_RANGE));
    if let Some(a) = w.wheel_aperture.as_mut() {
        a.value = f64::from(state.range);
    }
    Card {
        id,
        // HYPOTHESIS: named like the other default settings cards.
        name: "DEFAULT_CARD_NAME_WHEEL_SETTINGS".into(),
        attribute: CardAttribute::WheelSettings,
        read_only: true,
        wheel_settings: Some(w),
        ..Default::default()
    }
}

/// Writes range and centering spring; returns the range read back.
pub(crate) async fn apply(dev: &Connected, w: &WheelSettings) -> ApiResult<u16> {
    let range = w.range_degrees();
    let spring = w.center_spring_magnitude();
    let now = dev
        .worker
        .call(move |d| -> ogh_hid::Result<u16> {
            let r = match range {
                Some(r) => d.set_wheel_range(r)?,
                None => d.force_feedback()?.range,
            };
            d.set_wheel_autocenter(spring)?;
            Ok(r)
        })
        .await??;
    tracing::info!(id = %dev.info.id, range = now, spring, "wheel settings applied");
    Ok(now)
}

fn has(dev: &Connected, feature: u16) -> bool {
    dev.probe.identity.features.iter().any(|f| f.id == feature)
}

fn is_wheel(dev: &Connected) -> bool {
    dev.probe.identity.kind == Some(DeviceKind::SteeringWheel) || has(dev, ids::FORCE_FEEDBACK)
}

fn is_pedals(dev: &Connected) -> bool {
    dev.probe.identity.kind == Some(DeviceKind::CarSimPedals)
        || [ids::PEDAL_STATUS, ids::AXIS_RESPONSE_CURVE, ids::BRAKE_FORCE, ids::COMBINED_PEDALS]
            .iter()
            .any(|f| has(dev, *f))
}

/// NOT_SUPPORTED when the device has what the path drives, G HUB's
/// NO_SUCH_PATH otherwise.
fn refusal(applies: bool, what: &str) -> ApiError {
    if applies {
        ApiError::not_supported(format!("{what} is not supported: its HID++ functions are not public"))
    } else {
        ApiError::no_such_path()
    }
}

impl Inner {
    /// F-WHL-01 – F-WHL-07.
    pub(crate) async fn wheel_route(&self, tpl: &str, req: &Request, p: &PathParams) -> ApiResult<Option<AnyPayload>> {
        let dev = self.devices.get(device_id(p)?)?;
        let section = tpl.split('/').nth(1).unwrap_or_default();
        match (section, tpl) {
            (_, "/wheel/%(id)s/wheel_settings") if dev.probe.wheel.is_some() => self.wheel_settings(&dev, req).await,
            (_, "/wheel/%(id)s/onboard_profile" | "/pedals/%(id)s/onboard_profile") => {
                Err(refusal(has(&dev, ids::CONFIGURATION_PROFILES), "onboard wheel profiles"))
            }
            (_, "/wheel/%(id)s/paddles_settings") | ("dual_clutch", _) => {
                Err(refusal(has(&dev, ids::DUAL_CLUTCH), "the dual clutch"))
            }
            ("wheel", _) => Err(refusal(is_wheel(&dev), "this wheel setting")),
            ("trueforce", _) => Err(refusal(has(&dev, ids::TRUEFORCE), "TRUEFORCE")),
            ("pedals", _) => Err(refusal(is_pedals(&dev), "pedal settings")),
            ("axis_monitor", _) => Err(refusal(is_wheel(&dev) || is_pedals(&dev), "the axis monitor")),
            ("banded_axis", _) => Err(refusal(has(&dev, ids::BANDED_AXIS), "banded axes")),
            ("gaming_attachments", _) => Err(refusal(has(&dev, ids::GAMING_ATTACHMENTS), "gaming attachments")),
            _ => Err(ApiError::no_such_path()),
        }
    }

    /// `/wheel/<id>/wheel_settings`: the settings in effect; `SET` stores
    /// them in the active profile's card (a new one when the slot has the
    /// default) and applies them.
    async fn wheel_settings(&self, dev: &Connected, req: &Request) -> ApiResult<Option<AnyPayload>> {
        let url = TypeUrl::logi("wheel", "WheelSettings");
        let slot = SlotId::wheel_settings(&dev.info.slot_prefix).to_string();
        let active = self.active_profile();
        if req.verb != Verb::Set {
            let w = self
                .db
                .read(|c| crate::engine::card_for_slot(c, &active, dev, &slot))
                .and_then(|c| c.wheel_settings)
                .or_else(|| dev.probe.wheel.as_ref().and_then(|s| default_card(String::new(), s).wheel_settings))
                .unwrap_or_default();
            return pack(url, &w);
        }
        let mut w: WheelSettings = payload(req)?;
        // The bounds are the wheel's, whatever the request says.
        if let Some(a) = w.wheel_aperture.as_mut() {
            let v = a.value;
            *a = Ranged::new(v, f64::from(force_feedback::MIN_RANGE), f64::from(force_feedback::MAX_RANGE));
        }
        let assigned = self.db.read(|c| {
            c.profile(&active)
                .and_then(|p| p.assignments.iter().find(|a| a.slot_id == slot))
                .and_then(|a| c.card(&a.card_id).cloned())
                .filter(|card| !card.read_only && card.attribute == CardAttribute::WheelSettings)
        });
        let is_new = assigned.is_none();
        let mut card = assigned.unwrap_or_else(|| Card {
            name: "DEFAULT_CARD_NAME_WHEEL_SETTINGS".into(),
            attribute: CardAttribute::WheelSettings,
            profile_id: active.clone(),
            ..Default::default()
        });
        card.wheel_settings = Some(w.clone());
        let card = self.store_card(card).await?;
        if is_new {
            let found = self.db.write(|c| {
                c.profile_mut(&active).map(|p| {
                    p.assign(&slot, &card.id);
                })
            });
            if found.is_none() {
                return Err(ApiError::not_found(format!("profile '{active}' not found")));
            }
            self.publish_profiles();
            self.apply_all().await;
        }
        self.publish(&req.path, url.clone(), &w);
        pack(url, &w)
    }
}

#[cfg(test)]
mod tests {
    use super::{add_capabilities, default_card, refusal};
    use ogh_hid::features::force_feedback::State;

    #[test]
    fn capabilities_and_default_card() {
        let mut m = serde_json::Map::new();
        add_capabilities(&mut m);
        assert_eq!(m["operatingRange"], serde_json::json!({"minimum": 180, "maximum": 900}));
        assert_eq!(m["disableCenterSpring"], true);
        let card = default_card("x".into(), &State { slots: 16, range: 540, gain: 0xFFFF });
        assert!(card.read_only && card.is_consistent());
        let w = card.wheel_settings.expect("body");
        assert_eq!(w.range_degrees(), Some(540));
        assert_eq!(w.center_spring_magnitude(), 0);
    }

    #[test]
    fn refusals() {
        assert_eq!(refusal(true, "x").code, ogh_protocol::ResultCode::NotSupported);
        assert_eq!(refusal(false, "x").code, ogh_protocol::ResultCode::NoSuchPath);
    }
}
