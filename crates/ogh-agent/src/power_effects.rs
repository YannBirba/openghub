//! Startup and shutdown effects (F-LGT-16).
//!
//! G HUB's renderer reads and writes three per-device documents:
//! * `/lighting/<id>/firmware/startup` and `/lighting/<id>/firmware/shutdown`,
//!   message `firmware_lighting.Boot.Effect` (agent descriptor: `enabled`
//!   bool, `color_one` / `color_two` `util.Color`, `intensity` float). The
//!   renderer sends `{enabled, colorOne: {rgba: {red, green, blue, alpha}},
//!   colorTwo, intensity}` with channels in 0..1 (`SET_STARTUP_EFFECT`,
//!   `SET_SHUTDOWN_EFFECT`); a G502 HERO answered `{enabled: true,
//!   intensity: 0}` for `startup`.
//! * `/lighting/<id>/firmware/pc_shutdown`, `{value: bool}`: "PC-state
//!   LIGHTSYNC" (`SET_PC_STATE_SYNC`), the device's lights go off with the
//!   PC. HYPOTHESIS: message `util.BoolValue` (the only `util` message with
//!   a bool `value`).
//!
//! G HUB writes these to the device firmware (0x8071 `on_pc_shutdown`
//! "Sending shutdown effect command"); the HID++ functions are not public.
//! Open G HUB plays the shutdown side in software instead: when the
//! session ends, [`on_pc_shutdown`] sets every LED zone of each device
//! (not persisted) to the effect chosen by [`shutdown_effect`]. The
//! startup document is only stored: nothing is written to the device's
//! non-volatile memory.
//!
//! F-BAT-07, "PC-state LIGHTSYNC" (`SET_PC_STATE_SYNC`, capability
//! `lightingSupport.hasPcStateSync`; G HUB: "turn off or sleep your
//! computer and your lights will shut off too") also follows the system's
//! sleep: [`on_pc_suspend`] darkens every LED zone of the devices with the
//! setting on (what they showed is kept in memory, software effects
//! paused) and [`on_pc_resume`] puts it back on waking. Sleep and wake come
//! from `ogh_input::session` (Windows `WM_POWERBROADCAST`, Linux logind
//! `PrepareForSleep`). HYPOTHESIS: G HUB's firmware does the same on its
//! own; nothing is written to the device's memory here.

use std::sync::atomic::Ordering;

use ogh_hid::features::color_led::{LedEffect, Rgb};
use serde_json::Value;

use crate::agent::Inner;

/// Settings key of a device's startup effect document.
pub(crate) fn startup_key(signature: &str) -> String {
    format!("devices/{signature}/startup_effect")
}

/// Settings key of a device's shutdown effect document.
pub(crate) fn shutdown_key(signature: &str) -> String {
    format!("devices/{signature}/shutdown_effect")
}

/// Settings key of a device's "PC-state LIGHTSYNC" document.
pub(crate) fn pc_shutdown_key(signature: &str) -> String {
    format!("devices/{signature}/pc_shutdown")
}

/// Colour of a `util.Color` JSON value: `rgba` channels in 0..1 (the
/// renderer's `asRGBAObject`), or `hex` (`#RRGGBB`).
pub(crate) fn color_of(v: &Value) -> Option<Rgb> {
    if let Some(rgba) = v.get("rgba") {
        // A protobuf zero is omitted: a missing channel is 0.
        let ch = |k: &str| {
            let f = rgba.get(k).and_then(Value::as_f64).unwrap_or(0.0);
            (f.clamp(0.0, 1.0) * 255.0).round() as u8
        };
        return Some(Rgb::new(ch("red"), ch("green"), ch("blue")));
    }
    let hex = v.get("hex")?.as_str()?.trim_start_matches('#');
    let n = u32::from_str_radix(hex.get(..6)?, 16).ok()?;
    Some(Rgb::new((n >> 16) as u8, (n >> 8) as u8, n as u8))
}

/// Effect shown when the PC shuts down, from the stored `shutdown` and
/// `pc_shutdown` documents; `None`: the lighting is left as it is.
///
/// * PC-state LIGHTSYNC on: lights off (G HUB: "turn off … your computer
///   and your lights will shut off too").
/// * Shutdown effect enabled: its first colour, dimmed by `intensity`
///   (0 or missing: full). HYPOTHESIS: G HUB's firmware plays an animation;
///   its last frame is not known, the fixed colour stands for it. Without
///   a colour, or black, the lights go off.
pub(crate) fn shutdown_effect(shutdown: Option<&Value>, pc_shutdown: Option<&Value>) -> Option<LedEffect> {
    if pc_state_sync(pc_shutdown) {
        return Some(LedEffect::Off);
    }
    let doc = shutdown?;
    if doc.get("enabled").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let Some(c) = doc.get("colorOne").and_then(color_of) else {
        return Some(LedEffect::Off);
    };
    let intensity = doc.get("intensity").and_then(Value::as_f64).unwrap_or(0.0);
    let k = if intensity > 0.0 && intensity < 1.0 { intensity } else { 1.0 };
    let dim = |x: u8| (f64::from(x) * k).round() as u8;
    let c = Rgb::new(dim(c.r), dim(c.g), dim(c.b));
    Some(if c == Rgb::default() { LedEffect::Off } else { LedEffect::Fixed { color: c } })
}

/// Whether a device's PC-state LIGHTSYNC document is on.
pub(crate) fn pc_state_sync(pc_shutdown: Option<&Value>) -> bool {
    pc_shutdown.and_then(|v| v.get("value")).and_then(Value::as_bool) == Some(true)
}

/// F-BAT-07: the system is about to sleep. The devices with PC-state
/// LIGHTSYNC go dark, what their zones showed is kept until
/// [`on_pc_resume`]. Returns how many devices were darkened.
pub(crate) async fn on_pc_suspend(inner: &Inner) -> usize {
    if inner.pc_shutting_down.load(Ordering::SeqCst) {
        return 0;
    }
    let devices: Vec<_> = inner
        .devices
        .connected_handles()
        .into_iter()
        .filter(|d| !d.probe.onboard_mode && !d.probe.zones.is_empty())
        .filter(|d| {
            let key = pc_shutdown_key(&d.info.device_signature);
            inner.db.read(|c| pc_state_sync(c.settings.get(&key)))
        })
        .collect();
    let mut darkened = 0;
    for dev in devices {
        let id = dev.info.id.clone();
        if crate::db::lock(&inner.pc_asleep).contains_key(&id) {
            continue;
        }
        // A running software animation would light the zones again.
        inner.soft_fx.set_asleep(&id, true);
        match dev.worker.call(|d| d.lights_off()).await {
            Ok(Ok(zones)) => {
                crate::db::lock(&inner.pc_asleep).insert(id, zones);
                darkened += 1;
            }
            Ok(Err(e)) => {
                inner.soft_fx.set_asleep(&id, false);
                tracing::warn!(%id, "lights not turned off for sleep: {e}");
            }
            Err(e) => {
                inner.soft_fx.set_asleep(&id, false);
                tracing::warn!("worker: {e}");
            }
        }
    }
    if darkened > 0 {
        tracing::info!(devices = darkened, "lighting off while the PC sleeps");
    }
    darkened
}

/// F-BAT-07: the system woke up. The devices darkened by [`on_pc_suspend`]
/// show again what they showed (devices gone meanwhile are forgotten).
/// Returns how many were restored.
pub(crate) async fn on_pc_resume(inner: &Inner) -> usize {
    let asleep: Vec<_> = crate::db::lock(&inner.pc_asleep).drain().collect();
    let mut restored = 0;
    for (id, zones) in asleep {
        if let Ok(dev) = inner.devices.get(&id) {
            match dev.worker.call(move |d| d.restore_lights(&zones)).await {
                Ok(Ok(())) => restored += 1,
                Ok(Err(e)) => tracing::warn!(%id, "lights not restored after sleep: {e}"),
                Err(e) => tracing::warn!("worker: {e}"),
            }
        }
        inner.soft_fx.set_asleep(&id, false);
    }
    if restored > 0 {
        tracing::info!(devices = restored, "lighting back after sleep");
    }
    restored
}

/// Plays the shutdown effect of every connected device (session end).
/// Returns how many devices were changed. From then on the lights are
/// left alone (no wake after inactivity, no restore when the agent stops).
pub(crate) async fn on_pc_shutdown(inner: &Inner) -> usize {
    inner.pc_shutting_down.store(true, Ordering::SeqCst);
    let devices: Vec<_> = inner
        .devices
        .connected_handles()
        .into_iter()
        .filter(|d| !d.probe.onboard_mode && !d.probe.zones.is_empty())
        .collect();
    let mut changed = 0;
    for dev in devices {
        let sig = dev.info.device_signature.clone();
        let effect = inner.db.read(|c| {
            shutdown_effect(c.settings.get(&shutdown_key(&sig)), c.settings.get(&pc_shutdown_key(&sig)))
        });
        let Some(effect) = effect else { continue };
        // A running software animation would overwrite it on its next frame.
        inner.soft_fx.stop(&dev.info.id);
        let zones: Vec<u8> = dev.probe.zones.iter().map(|z| z.index).collect();
        let done = dev
            .worker
            .call(move |d| zones.iter().try_for_each(|z| d.set_zone_effect(*z, &effect, false)))
            .await;
        match done {
            Ok(Ok(())) => changed += 1,
            Ok(Err(e)) => tracing::warn!(id = %dev.info.id, "shutdown effect not shown: {e}"),
            Err(e) => tracing::warn!("worker: {e}"),
        }
    }
    if changed > 0 {
        tracing::info!(devices = changed, "shutdown effect shown");
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::{color_of, pc_state_sync, shutdown_effect};
    use ogh_hid::features::color_led::{LedEffect, Rgb};
    use serde_json::json;

    #[test]
    fn colors_from_rgba_or_hex() {
        let c = json!({"rgba": {"red": 1.0, "green": 0.5, "alpha": 1.0}});
        assert_eq!(color_of(&c), Some(Rgb::new(255, 128, 0)));
        assert_eq!(color_of(&json!({"hex": "#FE8385"})), Some(Rgb::new(0xFE, 0x83, 0x85)));
        assert_eq!(color_of(&json!({})), None);
    }

    /// PC-state sync turns the lights off; else the enabled shutdown
    /// effect's colour, dimmed by its intensity.
    #[test]
    fn shutdown_effect_rules() {
        let on = json!({"value": true});
        let off = json!({"value": false});
        let red = json!({"enabled": true, "colorOne": {"rgba": {"red": 1.0, "alpha": 1.0}}});
        let fixed_red = Some(LedEffect::Fixed { color: Rgb::new(255, 0, 0) });
        assert_eq!(shutdown_effect(None, None), None);
        assert_eq!(shutdown_effect(None, Some(&off)), None);
        assert_eq!(shutdown_effect(Some(&red), Some(&on)), Some(LedEffect::Off), "PC sync wins");
        assert_eq!(shutdown_effect(Some(&red), Some(&off)), fixed_red);
        assert_eq!(shutdown_effect(Some(&red), None), fixed_red);
        let mut half = red.clone();
        half["intensity"] = json!(0.5);
        assert_eq!(shutdown_effect(Some(&half), None), Some(LedEffect::Fixed { color: Rgb::new(128, 0, 0) }));
        let mut disabled = red.clone();
        disabled["enabled"] = json!(false);
        assert_eq!(shutdown_effect(Some(&disabled), None), None);
        assert_eq!(shutdown_effect(Some(&json!({"enabled": true})), None), Some(LedEffect::Off));
        let black = json!({"enabled": true, "colorOne": {"rgba": {"alpha": 1.0}}});
        assert_eq!(shutdown_effect(Some(&black), None), Some(LedEffect::Off));
    }

    /// F-BAT-07: only `{value: true}` turns PC-state LIGHTSYNC on.
    #[test]
    fn pc_state_sync_document() {
        assert!(pc_state_sync(Some(&json!({"value": true}))));
        assert!(!pc_state_sync(Some(&json!({"value": false}))));
        assert!(!pc_state_sync(Some(&json!({}))), "proto3: absent is false");
        assert!(!pc_state_sync(None));
    }
}
