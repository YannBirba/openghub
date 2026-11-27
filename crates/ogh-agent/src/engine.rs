//! Profile engine: which profile is active, and pushing its settings to
//! the devices.

use ogh_model::card_id::{self, BuiltinCardId};
use ogh_model::profile::ProfileId;
use ogh_model::resolution::{effective_card_for_slot, resolve_profile};
use ogh_model::slot::SlotId;
use ogh_model::{Card, PersistentFeatures};
use ogh_protocol::{AnyPayload, Broadcast};

use crate::agent::Inner;
use crate::db::{lock, Cache};
use crate::devices::convert::{led_effect, zone_type};
use crate::devices::{catalog, Connected};
use crate::error::ApiResult;
use crate::keys;
use crate::types::urls;

/// Mutable engine state (not persisted).
#[derive(Debug, Default)]
pub(crate) struct EngineState {
    /// Profile currently applied (`/profile/active`).
    pub active: String,
    /// Application owning the foreground window, if known.
    pub foreground_app: Option<String>,
    /// Profile chosen with `SET /profile/active`, until the next
    /// foreground application change.
    pub manual: Option<String>,
    /// Automatic switching paused (tray menu): the profile active when it
    /// was paused stays active whatever the foreground application.
    pub paused: Option<String>,
    /// `"<device id>:<slot>"` settings this agent wrote during the session
    /// (see [`Inner::apply_to`]).
    pub touched: std::collections::HashSet<String>,
    /// Lighting brightness per device signature, percent (F-ASG-08;
    /// session only, 100 when absent).
    pub brightness: std::collections::HashMap<String, u8>,
}

/// What [`Inner::apply_to`] pushed to a device (for logs and tests).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Applied {
    /// DPI written.
    pub dpi: Option<u16>,
    /// Report rate written (Hz).
    pub report_rate: Option<u32>,
    /// Wireless report rate written (Hz, F-DPI-11).
    pub wireless_report_rate: Option<u32>,
    /// Lighting zones written.
    pub zones: usize,
    /// Operating range written to a racing wheel (degrees, F-WHL-01).
    pub wheel_range: Option<u16>,
}

/// Persistent features document.
pub(crate) fn persistent_features(c: &Cache) -> PersistentFeatures {
    c.setting(keys::PERSISTENT_FEATURES).unwrap_or_default()
}

/// Settings key of a device's overall lighting brightness
/// (`/lighting/<id>/brightness`, F-LGT-15).
pub(crate) fn overall_brightness_key(signature: &str) -> String {
    format!("devices/{signature}/brightness")
}

/// Overall brightness of a device, percent. G HUB's renderer sends
/// `{value: percent / 100}` (`SET_DEVICE_BRIGHTNESS`) and shows
/// `100 * value`; absent or unreadable means 100 %.
pub(crate) fn overall_brightness(c: &Cache, signature: &str) -> u8 {
    c.settings
        .get(&overall_brightness_key(signature))
        .and_then(|v| v.get("value"))
        .and_then(serde_json::Value::as_f64)
        .map_or(100, |v| (v.clamp(0.0, 1.0) * 100.0).round() as u8)
}

/// `true` when a LIGHTSYNC card's `devices` (keyed by device signature,
/// G HUB renderer `syncLightingSettings.devices[deviceSignature]`) lists
/// the device: only listed devices follow the sync card, as in G HUB. No
/// `devices` at all (cards stored by G HUB itself): every device.
pub(crate) fn is_synced(sync: &ogh_model::lighting::SyncLightingSettings, signature: &str) -> bool {
    sync.devices.as_ref().is_none_or(|d| d.contains_key(signature))
}

/// `true` when the profile (or a persistent feature) assigns a card to
/// `slot`, as opposed to falling back to the device's default card.
pub(crate) fn is_assigned(c: &Cache, profile_id: &str, slot: &str) -> bool {
    let pf = persistent_features(c);
    effective_card_for_slot(c.profile(profile_id), Some(&pf), slot).is_some()
}

/// The card (stored, bundled default or synthesized) effective for `slot`
/// of `dev` under `profile_id`.
pub(crate) fn card_for_slot(
    c: &Cache,
    profile_id: &str,
    dev: &Connected,
    slot: &str,
) -> Option<Card> {
    let profile = c.profile(profile_id);
    let pf = persistent_features(c);
    let card_id = effective_card_for_slot(profile, Some(&pf), slot)
        .map(str::to_owned)
        .or_else(|| {
            dev.info
                .default_card(slot)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        })?;
    c.card(&card_id)
        .cloned()
        .or_else(|| catalog::default_card(&card_id))
        .or_else(|| builtin_card(&card_id))
        .or_else(|| {
            dev.info
                .slots
                .get(slot)
                .and_then(|s| catalog::synthesized_default(s, &dev.probe))
        })
}

/// Built-in card (`0f82f693-…` ids and the `INVALID` "no action" card).
fn builtin_card(id: &str) -> Option<Card> {
    if id == card_id::INVALID_CARD_ID {
        return Some(card_id::invalid_card());
    }
    BuiltinCardId::decode(id).and_then(|b| card_id::builtin_card(&b))
}

impl Inner {
    /// The profile that should be active now.
    ///
    /// HYPOTHESIS (order of precedence): the persistent ("locked") profile,
    /// then a profile chosen with `SET /profile/active` (until the next
    /// foreground change), then — unless automatic switching is paused —
    /// the foreground application's active profile with the desktop
    /// fallback.
    pub(crate) fn compute_active(&self) -> String {
        let (foreground, manual, paused) = {
            let s = lock(&self.engine);
            (s.foreground_app.clone(), s.manual.clone(), s.paused.clone())
        };
        self.db.read(|c| {
            let exists = |id: &String| c.profile(id).is_some_and(|p| !p.disabled);
            let persistent = c
                .setting::<ProfileId>(keys::PERSISTENT_PROFILE)
                .map(|p| p.id)
                .filter(exists);
            persistent
                .or(manual.filter(exists))
                .or(paused.filter(exists))
                .or_else(|| {
                    resolve_profile(&c.profiles, &c.applications(), foreground.as_deref())
                        .map(|p| p.id.clone())
                })
                .unwrap_or_default()
        })
    }

    /// Recomputes the active profile; when it changed, broadcasts
    /// `/profile/active` and applies it to every device.
    pub(crate) async fn refresh_active(&self) -> bool {
        let new = self.compute_active();
        let changed = {
            let mut s = lock(&self.engine);
            if s.active == new {
                false
            } else {
                s.active = new.clone();
                true
            }
        };
        if changed {
            tracing::info!(profile = %new, "active profile changed");
            if let Ok(p) = AnyPayload::pack(&urls::profile_id(), &ProfileId { id: new }) {
                self.bus
                    .publish(Broadcast::new(keys::PATH_PROFILE_ACTIVE, Some(p)));
            }
            self.apply_all().await;
        }
        self.sync_script();
        changed
    }

    /// F-PRO-16: runs the active profile's script (or none).
    pub(crate) fn sync_script(&self) {
        let active = lock(&self.engine).active.clone();
        let script = self.db.read(|c| c.profile(&active).map(|p| p.script_id.clone())).filter(|id| !id.is_empty());
        // Labelled by name in the console (a rename reloads it: harmless).
        let loaded = script.and_then(|id| {
            self.scripts().scripts.into_iter().find(|s| s.script_id == id).map(|s| (s.name, s.content))
        });
        if loaded.is_some() {
            // F-LUA-04: macros by name, the profile's game first.
            let macros = self.db.read(|c| {
                let app = c.profile(&active).map(|p| p.application_id.clone()).unwrap_or_default();
                let mut out = std::collections::HashMap::new();
                for own in [false, true] {
                    for card in c.cards.iter().filter(|k| (k.application_id == app) == own) {
                        if let Some(m) = &card.macro_ {
                            out.insert(card.name.clone(), m.clone());
                        }
                    }
                }
                out
            });
            self.scripts_host.set_macros(macros);
        }
        self.scripts_host.load(loaded);
    }

    /// Pauses (`true`) or resumes automatic profile switching.
    pub(crate) async fn set_auto_switch_paused(&self, paused: bool) {
        {
            let mut s = lock(&self.engine);
            if s.paused.is_some() == paused {
                return;
            }
            s.paused = paused.then(|| s.active.clone());
            if paused {
                // The manual choice is now the paused profile.
                s.manual = None;
            }
        }
        tracing::info!(paused, "automatic profile switching");
        self.refresh_active().await;
    }

    /// Whether automatic profile switching is paused.
    pub(crate) fn auto_switch_paused(&self) -> bool {
        lock(&self.engine).paused.is_some()
    }

    /// Makes `id` the active profile of its application and the manual
    /// choice (as `SET /profile/active`), then applies it.
    pub(crate) async fn activate_profile(&self, id: &str) {
        if let Err(e) = self.db.write(|c| c.set_active_for_application(id)) {
            tracing::warn!("cannot activate profile {id}: {e}");
            return;
        }
        {
            let mut s = lock(&self.engine);
            s.manual = Some(id.to_owned());
            if s.paused.is_some() {
                s.paused = Some(id.to_owned());
            }
        }
        let profiles = self.db.read(|c| ogh_model::Profiles {
            profiles: c.profiles.clone(),
        });
        if let Ok(p) = AnyPayload::pack(&urls::profiles(), &profiles) {
            self.bus
                .publish(Broadcast::new(keys::PATH_PROFILES_UPDATE, Some(p)));
        }
        self.refresh_active().await;
    }

    /// Id of the active profile.
    pub(crate) fn active_profile(&self) -> String {
        lock(&self.engine).active.clone()
    }

    /// Applies the active profile to every connected device.
    pub(crate) async fn apply_all(&self) {
        for dev in self.devices.connected_handles() {
            if let Err(e) = self.apply_to(&dev).await {
                tracing::warn!(device = %dev.info.id, "cannot apply profile: {e}");
            }
        }
    }

    /// Pushes the active profile's mouse settings and firmware lighting to
    /// one device. Devices running from onboard memory are left alone.
    /// Brightness of the device's lighting (percent; F-ASG-08).
    pub(crate) fn brightness_of(&self, signature: &str) -> u8 {
        lock(&self.engine).brightness.get(signature).copied().unwrap_or(100)
    }

    /// F-ASG-08 "cycle brightness" card: the next step, then the lighting
    /// is written again at that brightness.
    pub(crate) async fn cycle_brightness(&self, dev: &Connected) -> u8 {
        let steps = crate::devices::convert::BRIGHTNESS_STEPS;
        let next = {
            let mut s = lock(&self.engine);
            let now = s.brightness.get(&dev.info.device_signature).copied().unwrap_or(100);
            let i = steps.iter().position(|v| *v == now).map_or(0, |i| (i + 1) % steps.len());
            s.brightness.insert(dev.info.device_signature.clone(), steps[i]);
            steps[i]
        };
        if let Err(e) = self.apply_to(dev).await {
            tracing::warn!(device = %dev.info.id, "brightness not applied: {e}");
        }
        next
    }

    pub(crate) async fn apply_to(&self, dev: &Connected) -> ApiResult<Applied> {
        let mut applied = Applied::default();
        if dev.probe.onboard_mode {
            self.soft_fx.stop(&dev.info.id);
            tracing::debug!(device = %dev.info.id, "onboard mode: profile not applied");
            self.configure_buttons(dev, None).await;
            return Ok(applied);
        }
        let active = self.active_profile();
        let prefix = dev.info.slot_prefix.clone();
        let mouse_slot = SlotId::mouse_settings(&prefix).to_string();
        let light_slot = SlotId::firmware_lighting(&prefix).to_string();
        // HYPOTHESIS (G HUB's behaviour unknown, non-destructive choice):
        // a setting the profile does not assign is left as the device has
        // it, so a first start with an empty store does not overwrite the
        // user's DPI and lighting with factory defaults (hardware test
        // g502-write-test-1). Once the agent has written a setting during
        // the session, an unassigned slot gets the device default back, so
        // leaving a game profile does not keep the game's DPI.
        let touched = |slot: &str| {
            lock(&self.engine)
                .touched
                .contains(&format!("{}:{slot}", dev.info.id))
        };
        let (mouse_assigned, light_assigned) = self.db.read(|c| {
            (
                is_assigned(c, &active, &mouse_slot),
                is_assigned(c, &active, &light_slot),
            )
        });
        let want_mouse = mouse_assigned || touched(&mouse_slot);
        // LIGHTSYNC (F-LGT-12): the profile's sync card replaces the device's
        // own lighting effects on every device that has zones.
        let sync_effects: Option<Vec<ogh_model::LightingEffect>> = self.db.read(|c| {
            c.profile(&active)
                .map(|p| p.sync_lighting_card.clone())
                .filter(|id| !id.is_empty())
                .and_then(|id| c.card(&id).cloned())
                .and_then(|card| card.sync_lighting_settings)
                .filter(|s| is_synced(s, &dev.info.device_signature))
                .map(|s| s.effects)
        });
        // F-ASG-08: a dimmed device gets its lighting written (dimmed), at
        // the cycle step scaled by the overall brightness (F-LGT-15).
        let overall = self.db.read(|c| overall_brightness(c, &dev.info.device_signature));
        let brightness = u8::try_from(u16::from(self.brightness_of(&dev.info.device_signature)) * u16::from(overall) / 100)
            .unwrap_or(100);
        let want_light = light_assigned || touched(&light_slot) || sync_effects.is_some() || brightness < 100;
        let (mouse_card, light_card) = self.db.read(|c| {
            (
                want_mouse
                    .then(|| card_for_slot(c, &active, dev, &mouse_slot))
                    .flatten(),
                want_light
                    .then(|| card_for_slot(c, &active, dev, &light_slot))
                    .flatten(),
            )
        });
        let mark = |slot: &str| {
            lock(&self.engine)
                .touched
                .insert(format!("{}:{slot}", dev.info.id));
        };

        let mut card_wireless_rate = None;
        let mouse_settings = mouse_card
            .and_then(|c| c.mouse_settings)
            .filter(|_| dev.probe.dpi.is_some() || dev.probe.dpi_ext.is_some());
        if let Some(ms) = mouse_settings {
            card_wireless_rate = ms.report_rate.wireless_rate.filter(|hz| *hz != 0);
            // F-DPI-12: a card with an advanced table sets X / Y / LOD
            // through 0x2202 when the device has it; otherwise its levels
            // are used as a plain table.
            let advanced = ms.advanced_dpi_table.as_ref().filter(|t| t.levels().next().is_some());
            let xy = advanced.zip(dev.probe.dpi_ext.as_ref()).and_then(|(t, ext)| xy_target(t, ext));
            let plain = advanced.map_or_else(|| ms.dpi_table.clone(), ogh_model::AdvancedDpiTable::to_dpi_table);
            let t = &plain;
            let wanted = [t.active_dpi, t.default_dpi]
                .into_iter()
                .chain(t.levels.iter().copied())
                .find(|v| *v != 0);
            let dpi = wanted
                .and_then(|v| u16::try_from(v).ok())
                .and_then(|v| dev.probe.dpi.as_ref()?.supported.snap(v))
                .filter(|_| xy.is_none());
            let rate = dev
                .probe
                .report_rate
                .as_ref()
                .filter(|r| r.supported_hz.contains(&ms.report_rate.value))
                .map(|_| ms.report_rate.value);
            let (d, r) = dev
                .worker
                .call(move |h| -> ogh_hid::Result<(Option<u16>, Option<u32>)> {
                    let d = match (xy, dpi) {
                        (Some((mut p, keep_lod)), _) => {
                            // The probe's LOD may be stale: keep the one the
                            // sensor has now.
                            if keep_lod {
                                p.lod = h.dpi_ext()?.parameters.current.lod;
                            }
                            Some(h.set_dpi_xy(p)?.x)
                        }
                        (None, Some(v)) => Some(h.set_dpi(v)?),
                        (None, None) => None,
                    };
                    if let Some(hz) = rate {
                        h.set_report_rate(hz)?;
                    }
                    Ok((d, rate))
                })
                .await??;
            applied.dpi = d;
            applied.report_rate = r;
            mark(&mouse_slot);
        }

        // F-WHL-01: a racing wheel's range and centering spring (0x8123),
        // under the same non-destructive rule as the mouse settings.
        if dev.probe.wheel.is_some() {
            let slot = SlotId::wheel_settings(&prefix).to_string();
            let want = self.db.read(|c| is_assigned(c, &active, &slot)) || touched(&slot);
            let settings = want
                .then(|| self.db.read(|c| card_for_slot(c, &active, dev, &slot)))
                .flatten()
                .and_then(|c| c.wheel_settings);
            if let Some(w) = settings {
                // A wheel that refuses is logged; the rest of the profile
                // is applied all the same.
                match crate::wheel_routes::apply(dev, &w).await {
                    Ok(range) => {
                        applied.wheel_range = Some(range);
                        mark(&slot);
                    }
                    Err(e) => tracing::warn!(id = %dev.info.id, "wheel settings not applied: {e}"),
                }
            }
        }

        // F-DPI-11: the profile's `wirelessRate`, else the device's choice
        // (`/wireless/<id>/report_rate`), on a device reached through a
        // receiver (0x8061 sets the rate of the connection in use).
        if let Some(w) = dev.probe.wireless_report_rate.as_ref().filter(|_| dev.probe.identity.wireless_link()) {
            let key = keys::wireless_report_rate(&dev.info.device_signature);
            let stored = self.db.read(|c| c.setting::<u32>(&key));
            if let Some(hz) = card_wireless_rate.or(stored).filter(|hz| w.supported_hz.contains(hz)) {
                applied.wireless_report_rate = dev
                    .worker
                    .call(move |h| -> ogh_hid::Result<Option<u32>> {
                        // A rate the receiver cannot carry is left alone.
                        if !h.actual_report_rates()?.contains(&hz) {
                            return Ok(None);
                        }
                        h.set_wireless_report_rate(hz).map(|()| Some(hz))
                    })
                    .await??;
            }
        }

        // F-INT-05: while a game drives the lighting, the profile's waits.
        if self.integrations.game.active() {
            self.soft_fx.stop(&dev.info.id);
        } else {
            // F-LGT-18: a low battery alert replaces the lighting meanwhile;
            // what it covered comes back when the profile has no lighting.
            let alert = self.low_battery_effects(dev);
            let restore = if alert.is_some() {
                self.low_battery_save(dev).await;
                None
            } else {
                self.low_battery.take_saved(&dev.info.id)
            };
            let light_effects = alert.or(sync_effects).or_else(|| {
                light_card
                    .and_then(|c| c.firmware_lighting_settings)
                    .map(|fl| fl.effects)
            });
            if let Some(effects) = light_effects {
                // F-LGT-06: effects the zone's firmware cannot run are animated
                // by the agent; the others are written once.
                let mut soft = Vec::new();
                let mut writes = Vec::new();
                for e in &effects {
                    let Some(zone) = dev.probe.zones.iter().find(|z| zone_type(z.location) == e.zone_type) else {
                        continue;
                    };
                    match crate::lighting_fx::soft_effect(e, &zone.supported_effect_ids()) {
                        Some(_) if brightness == 0 => writes.push((zone.index, ogh_hid::features::color_led::LedEffect::Off)),
                        Some(fx) => soft.push((zone.index, fx)),
                        None => {
                            if let Some(effect) = led_effect(e) {
                                writes.push((zone.index, crate::devices::convert::dimmed(effect, brightness)));
                            }
                        }
                    }
                }
                let animation = crate::lighting_fx::Animation::new(&soft, brightness);
                self.soft_fx.play(&dev.info.id, &dev.worker, animation, self.shutdown_signal());
                applied.zones += soft.len();
                if !soft.is_empty() {
                    mark(&light_slot);
                }
                if !writes.is_empty() {
                    applied.zones += dev
                        .worker
                        .call(move |h| -> ogh_hid::Result<usize> {
                            for (zone, effect) in &writes {
                                h.set_zone_effect(*zone, effect, false)?;
                            }
                            Ok(writes.len())
                        })
                        .await??;
                    mark(&light_slot);
                }
            } else {
                self.soft_fx.stop(&dev.info.id);
                if let Some(saved) = restore.filter(|s| !s.is_empty()) {
                    applied.zones += dev
                        .worker
                        .call(move |h| -> ogh_hid::Result<usize> {
                            for (zone, effect) in &saved {
                                h.set_zone_effect(*zone, effect, false)?;
                            }
                            Ok(saved.len())
                        })
                        .await??;
                    mark(&light_slot);
                }
            }
        }
        self.configure_buttons(dev, applied.dpi).await;
        tracing::debug!(device = %dev.info.id, ?applied, "profile applied");
        Ok(applied)
    }
}

/// F-DPI-12: X / Y / LOD of the default level of an advanced table,
/// snapped to the sensor ranges. Y follows X when the sensor cannot
/// separate them; the LOD is kept as the sensor has it when the table is
/// not in advanced mode, has none, or the sensor cannot set it (second
/// member `true`: the LOD given is the probed one, to refresh before use).
fn xy_target(
    t: &ogh_model::AdvancedDpiTable,
    ext: &ogh_hid::DpiExtState,
) -> Option<(ogh_hid::features::dpi_ext::DpiParameters, bool)> {
    use ogh_hid::features::dpi_ext::{lod_from_card, DpiParameters};
    let entry = t.level(t.default_index)?;
    let (x, y) = entry.xy(t.advanced_enabled);
    let x = ext.ranges_x.snap(u16::try_from(x).ok()?)?;
    let y = match (&ext.ranges_y, ext.capabilities.separate_y) {
        (Some(list), true) => list.snap(u16::try_from(y).ok()?)?,
        _ => x,
    };
    let set_lod = t.advanced_enabled && entry.lod != 0 && ext.capabilities.lod;
    let lod = if set_lod { lod_from_card(entry.lod) } else { ext.parameters.current.lod };
    Some((DpiParameters { x, y, lod }, !set_lod))
}

#[cfg(test)]
mod xy_tests {
    use super::xy_target;
    use ogh_hid::features::dpi::{DpiList, DpiListEntry};
    use ogh_hid::features::dpi_ext::{DpiParameters, ExtDpiCapabilities, SensorDpiParameters};
    use ogh_hid::DpiExtState;
    use ogh_model::{AdvancedDpiEntry, AdvancedDpiTable};

    fn ext(separate_y: bool, lod: bool) -> DpiExtState {
        let list = DpiList { entries: vec![DpiListEntry::Range { min: 100, max: 25600, step: 50 }] };
        DpiExtState {
            capabilities: ExtDpiCapabilities { dpi_levels: 5, separate_y, lod },
            parameters: SensorDpiParameters {
                current: DpiParameters { x: 800, y: 800, lod: 1 },
                default_x: 1000,
                default_y: 1000,
            },
            ranges_x: list.clone(),
            ranges_y: separate_y.then_some(list),
        }
    }

    fn table(advanced: bool) -> AdvancedDpiTable {
        let e = |dpi, x, y, lod| AdvancedDpiEntry { dpi, dpi_x: x, dpi_y: y, asymmetric: x != y, lod, disabled: false };
        AdvancedDpiTable {
            advanced_enabled: advanced,
            default_index: 2,
            shift_index: 1,
            entries: [(1, e(400, 400, 400, 1)), (2, e(1600, 1610, 820, 3))].into(),
        }
    }

    #[test]
    fn default_level_is_snapped_and_follows_capabilities() {
        assert_eq!(xy_target(&table(true), &ext(true, true)), Some((DpiParameters { x: 1600, y: 800, lod: 2 }, false)));
        assert_eq!(xy_target(&table(true), &ext(false, false)), Some((DpiParameters { x: 1600, y: 1600, lod: 1 }, true)));
        assert_eq!(xy_target(&table(false), &ext(true, true)), Some((DpiParameters { x: 1600, y: 1600, lod: 1 }, true)));
        assert_eq!(xy_target(&AdvancedDpiTable::default(), &ext(true, true)), None);
    }
}

#[cfg(test)]
mod sync_tests {
    use super::is_synced;
    use ogh_model::lighting::SyncLightingSettings;

    /// G HUB's own sync cards carry no `devices`: every device follows them.
    #[test]
    fn missing_device_list_syncs_every_device() {
        let all: SyncLightingSettings = serde_json::from_str(r#"{"effects": []}"#).unwrap();
        assert!(is_synced(&all, "MOUSE.g502hero.00.X"));
        let listed: SyncLightingSettings = serde_json::from_str(r#"{"devices": {"A": "MOUSE_RGB_ZONAL"}}"#).unwrap();
        assert!(is_synced(&listed, "A") && !is_synced(&listed, "B"));
        let none: SyncLightingSettings = serde_json::from_str(r#"{"devices": {}}"#).unwrap();
        assert!(!is_synced(&none, "A"));
    }
}

