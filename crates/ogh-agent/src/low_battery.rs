//! Low battery lighting effect (F-LGT-18), G HUB's routes as its renderer
//! uses them:
//!
//! * `GET / SET /lighting/<id>/low_battery` `{enabled}` (on / off per
//!   device, `SET_LOW_BATTERY_ENABLED`);
//! * `GET / SET /lighting/<id>/firmware/battery/warning` `{effect}`, one of
//!   `BREATHING`, `PRIMARY_BREATHING` (mice) / `BRANDING_BREATHING`
//!   (keyboards), `FIXED`, `OFF` (the renderer's list);
//! * `SET /lighting/<id>/low_battery/dismiss` `{enabled: true}`
//!   (`DISMISS_LOW_BATTERY_EFFECT`).
//!
//! While the battery is low (the F-NOT-07 thresholds), the device is not
//! charging, the effect is on and was not dismissed, the device's lighting
//! is replaced by the warning effect in red; it ends on "dismiss", when the
//! battery is charged again or when the effect is turned off, and the
//! profile's lighting comes back. A dismissed alert comes back after the
//! next recharge only.
//!
//! HYPOTHESIS: G HUB plays this effect from the device firmware
//! (`firmware/…`); its colour, period and default are not observed. Open
//! G HUB plays it from the agent, in red (`#ff0000`), breathing over 2 s,
//! on by default with `BREATHING`.

use std::collections::HashMap;
use std::sync::Mutex;

use ogh_hid::features::color_led::LedEffect;
use ogh_hid::features::ids;
use ogh_model::lighting::BreathingParams;
use ogh_model::{Color, EffectId, LightingEffect, ZoneType};
use ogh_protocol::{AnyPayload, Broadcast, PathParams, Request, TypeUrl, Verb};
use serde_json::{json, Value};

use crate::agent::Inner;
use crate::api::{device_id, pack, require_feature};
use crate::db::lock;
use crate::devices::convert::zone_type;
use crate::devices::Connected;
use crate::error::{ApiError, ApiResult};

/// Effects the renderer offers.
pub(crate) const EFFECTS: &[&str] = &["BREATHING", "PRIMARY_BREATHING", "BRANDING_BREATHING", "FIXED", "OFF"];
/// Default effect (HYPOTHESIS).
pub(crate) const DEFAULT_EFFECT: &str = "BREATHING";
/// Breathing period (HYPOTHESIS).
const PERIOD_MS: u32 = 2_000;

/// Settings key of the on / off choice of a device.
pub(crate) fn enabled_key(signature: &str) -> String {
    format!("devices/{signature}/low_battery")
}

/// Settings key of the chosen effect of a device.
pub(crate) fn effect_key(signature: &str) -> String {
    format!("devices/{signature}/low_battery_effect")
}

/// Zone effects read from a device before its alert, `(zone index, effect)`.
pub(crate) type SavedLighting = Vec<(u8, LedEffect)>;

/// Low battery state per device id: `true` once dismissed.
#[derive(Default)]
pub(crate) struct LowBattery {
    low: Mutex<HashMap<String, bool>>,
    /// The lighting the alert covered, per device id: written back when
    /// the alert ends and the profile has no lighting of its own.
    saved: Mutex<HashMap<String, SavedLighting>>,
}

impl LowBattery {
    /// Records the battery of `id` as low or not; `true` when it changed.
    /// Back to normal forgets a dismissal.
    pub(crate) fn set_low(&self, id: &str, low: bool) -> bool {
        let mut m = lock(&self.low);
        if low {
            if m.contains_key(id) {
                return false;
            }
            m.insert(id.to_owned(), false);
            true
        } else {
            m.remove(id).is_some()
        }
    }

    /// Dismisses the alert of `id`; `true` when one was playing.
    pub(crate) fn dismiss(&self, id: &str) -> bool {
        match lock(&self.low).get_mut(id) {
            Some(d) if !*d => {
                *d = true;
                true
            }
            _ => false,
        }
    }

    /// The battery of `id` is low and the alert was not dismissed.
    pub(crate) fn alerting(&self, id: &str) -> bool {
        lock(&self.low).get(id) == Some(&false)
    }

    /// The battery of `id` is low (dismissed or not).
    pub(crate) fn is_low(&self, id: &str) -> bool {
        lock(&self.low).contains_key(id)
    }

    /// Whether the lighting under the alert of `id` is already kept.
    pub(crate) fn has_saved(&self, id: &str) -> bool {
        lock(&self.saved).contains_key(id)
    }

    /// Keeps the lighting under the alert of `id` (the first one only).
    pub(crate) fn save(&self, id: &str, lighting: SavedLighting) {
        lock(&self.saved).entry(id.to_owned()).or_insert(lighting);
    }

    /// The lighting under the alert of `id`, once (the alert is over).
    pub(crate) fn take_saved(&self, id: &str) -> Option<SavedLighting> {
        lock(&self.saved).remove(id)
    }
}

const RED: [u8; 3] = [255, 0, 0];

fn breathing(zone: ZoneType) -> LightingEffect {
    LightingEffect {
        id: EffectId::Breathing,
        zone_type: zone,
        breathing_params: Some(BreathingParams {
            color: Color::from_rgb8(RED[0], RED[1], RED[2]),
            period_in_ms: PERIOD_MS,
            intensity: 1.0,
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn off(zone: ZoneType) -> LightingEffect {
    LightingEffect { id: EffectId::Off, zone_type: zone, ..Default::default() }
}

/// The warning effect `effect` on `zones`, one effect per zone.
/// `PRIMARY_BREATHING` / `BRANDING_BREATHING` breathe on that zone only,
/// the others are off; an unknown name is the default.
pub(crate) fn alert_effects(effect: &str, zones: &[ZoneType]) -> Vec<LightingEffect> {
    let effect = if EFFECTS.contains(&effect) { effect } else { DEFAULT_EFFECT };
    zones
        .iter()
        .cloned()
        .map(|z| match effect {
            "FIXED" => LightingEffect::fixed(z, Color::from_rgb8(RED[0], RED[1], RED[2])),
            "OFF" => off(z),
            "PRIMARY_BREATHING" if z != ZoneType::Primary => off(z),
            "BRANDING_BREATHING" if z != ZoneType::Branding => off(z),
            _ => breathing(z),
        })
        .collect()
}

/// `{enabled}` / `{effect}` body.
#[derive(Debug, Default, serde::Deserialize)]
#[serde(default)]
struct Body {
    enabled: Option<bool>,
    effect: Option<String>,
}

impl Inner {
    fn low_battery_enabled(&self, signature: &str) -> bool {
        self.db.read(|c| c.setting::<bool>(&enabled_key(signature))).unwrap_or(true)
    }

    fn low_battery_effect(&self, signature: &str) -> String {
        self.db
            .read(|c| c.setting::<String>(&effect_key(signature)))
            .filter(|e| EFFECTS.contains(&e.as_str()))
            .unwrap_or_else(|| DEFAULT_EFFECT.to_owned())
    }

    /// Effects replacing the lighting of `dev` while its low battery alert
    /// plays (`None`: no alert).
    pub(crate) fn low_battery_effects(&self, dev: &Connected) -> Option<Vec<LightingEffect>> {
        if dev.probe.zones.is_empty()
            || !self.low_battery.alerting(&dev.info.id)
            || !self.low_battery_enabled(&dev.info.device_signature)
        {
            return None;
        }
        let zones: Vec<ZoneType> = dev.probe.zones.iter().map(|z| zone_type(z.location)).collect();
        Some(alert_effects(&self.low_battery_effect(&dev.info.device_signature), &zones))
    }

    /// Reads and keeps the lighting of `dev` before its alert covers it
    /// (once per alert; a device that cannot be read keeps nothing).
    pub(crate) async fn low_battery_save(&self, dev: &Connected) {
        if self.low_battery.has_saved(&dev.info.id) {
            return;
        }
        match dev.worker.call(|d| d.lighting_zones()).await {
            Ok(Ok(zones)) => {
                let saved = zones.iter().filter_map(|z| Some((z.index, z.current?))).collect();
                self.low_battery.save(&dev.info.id, saved);
            }
            Ok(Err(e)) => tracing::debug!(device = %dev.info.id, "lighting not read before the alert: {e}"),
            Err(e) => tracing::debug!(device = %dev.info.id, "lighting not read before the alert: {e}"),
        }
    }

    /// The battery poller's reading: starts or ends the alert of `dev`.
    pub(crate) async fn low_battery_reading(&self, dev: &Connected, low: bool) {
        // F-LGT-16: the shutdown effect stays until the session ends.
        if self.pc_shutting_down.load(std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        if self.low_battery.set_low(&dev.info.id, low) && !dev.probe.zones.is_empty() {
            tracing::info!(device = %dev.info.id, low, "low battery lighting");
            self.reapply_lighting(dev).await;
        }
    }

    async fn reapply_lighting(&self, dev: &Connected) {
        if let Err(e) = self.apply_to(dev).await {
            tracing::warn!(device = %dev.info.id, "lighting not applied: {e}");
        }
    }

    /// The three low battery routes.
    pub(crate) async fn low_battery_route(
        &self,
        tpl: &str,
        req: &Request,
        p: &PathParams,
    ) -> ApiResult<Option<AnyPayload>> {
        let dev = self.devices.get(device_id(p)?)?;
        require_feature(&dev, ids::COLOR_LED_EFFECTS)?;
        // Only devices with a battery have the effect (G HUB:
        // `hasLowBatteryEffectCapability`).
        if !dev.info.capabilities.has_battery_status {
            return Err(ApiError::no_such_path());
        }
        let sig = dev.info.device_signature.clone();
        let body: Body = match &req.payload {
            Some(_) if req.verb == Verb::Set => crate::api::payload(req)?,
            _ => Body::default(),
        };
        match tpl {
            "/lighting/%(id)s/low_battery/dismiss" => {
                if self.low_battery.dismiss(&dev.info.id) {
                    self.reapply_lighting(&dev).await;
                }
                pack(TypeUrl::logi("util", "Enable"), &json!({"enabled": true}))
            }
            "/lighting/%(id)s/low_battery" => {
                if req.verb == Verb::Set {
                    let on = body.enabled.ok_or_else(ApiError::wrong_payload)?;
                    self.db.write(|c| c.set_setting_value(&enabled_key(&sig), json!(on)));
                    if self.low_battery.is_low(&dev.info.id) {
                        self.reapply_lighting(&dev).await;
                    }
                }
                let v = json!({"enabled": self.low_battery_enabled(&sig)});
                self.publish_low_battery(req, "util", "Enable", &v, &dev.info.id)?;
                pack(TypeUrl::logi("util", "Enable"), &v)
            }
            _ => {
                if req.verb == Verb::Set {
                    let effect = body.effect.ok_or_else(ApiError::wrong_payload)?;
                    if !EFFECTS.contains(&effect.as_str()) {
                        return Err(ApiError::invalid_arg(format!("unknown low battery effect '{effect}'")));
                    }
                    self.db.write(|c| c.set_setting_value(&effect_key(&sig), json!(effect)));
                    if self.low_battery.alerting(&dev.info.id) {
                        self.reapply_lighting(&dev).await;
                    }
                }
                let v = json!({"effect": self.low_battery_effect(&sig)});
                self.publish_low_battery(req, "firmware_lighting", "Battery.Warning", &v, &dev.info.id)?;
                pack(TypeUrl::logi("firmware_lighting", "Battery.Warning"), &v)
            }
        }
    }

    /// A `SET` is broadcast on its path (HYPOTHESIS, like the other
    /// stored settings).
    fn publish_low_battery(&self, req: &Request, pkg: &str, msg: &str, v: &Value, id: &str) -> ApiResult<()> {
        if req.verb == Verb::Set {
            let p = AnyPayload::pack(&TypeUrl::logi(pkg, msg), v)?;
            self.bus.publish(Broadcast::new(req.path.clone(), Some(p)));
            tracing::debug!(device = %id, path = %req.path, "low battery setting changed");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{alert_effects, LowBattery};
    use ogh_model::{EffectId, ZoneType};

    #[test]
    fn effects_per_zone() {
        let zones = [ZoneType::Primary, ZoneType::Branding];
        let ids = |e: &str| alert_effects(e, &zones).into_iter().map(|e| e.id).collect::<Vec<_>>();
        assert_eq!(ids("BREATHING"), [EffectId::Breathing, EffectId::Breathing]);
        assert_eq!(ids("PRIMARY_BREATHING"), [EffectId::Breathing, EffectId::Off]);
        assert_eq!(ids("BRANDING_BREATHING"), [EffectId::Off, EffectId::Breathing]);
        assert_eq!(ids("FIXED"), [EffectId::Fixed, EffectId::Fixed]);
        assert_eq!(ids("OFF"), [EffectId::Off, EffectId::Off]);
        assert_eq!(ids("bogus"), ids("BREATHING"));
        let red = alert_effects("FIXED", &zones)[0].fixed_params.clone().unwrap().color;
        assert_eq!(red.to_rgb8(), Some([255, 0, 0]));
    }

    #[test]
    fn dismissal_lasts_until_the_battery_is_charged() {
        let s = LowBattery::default();
        assert!(!s.alerting("d"));
        assert!(s.set_low("d", true));
        assert!(!s.set_low("d", true));
        assert!(s.alerting("d"));
        assert!(s.dismiss("d"));
        assert!(!s.dismiss("d"));
        assert!(!s.alerting("d") && s.is_low("d"));
        // Still low: the dismissal holds.
        assert!(!s.set_low("d", true));
        assert!(!s.alerting("d"));
        // Charged, then low again: the alert is back.
        assert!(s.set_low("d", false));
        assert!(s.set_low("d", true));
        assert!(s.alerting("d"));
    }
}
