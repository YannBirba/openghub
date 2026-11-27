//! Startup and shutdown effects (F-LGT-16): the agent requests the lighting
//! panel sends, in the G HUB renderer's shapes, and the state read back.
//!
//! * Startup (`SET_STARTUP_EFFECT`, renderer `MU`):
//!   `SET /lighting/<id>/firmware/startup {enabled}` (the agent merges it
//!   over the stored `firmware_lighting.Boot.Effect`).
//! * Shutdown (`SET_SHUTDOWN_EFFECT`, renderer `jU`):
//!   `SET /lighting/<id>/firmware/shutdown {enabled, colorOne: {rgba},
//!   intensity}`, channels in 0..1 (`asRGBAObject`).
//! * PC-state LIGHTSYNC (`SET_PC_STATE_SYNC`):
//!   `SET /lighting/<id>/firmware/pc_shutdown {value}`.
//!
//! Open G HUB's agent shows the shutdown side in software when the session
//! ends: [`ShutdownChoice::LightsOff`] is PC-state LIGHTSYNC,
//! [`ShutdownChoice::Color`] the shutdown effect with the device's colour.

use ogh_protocol::Verb;
use serde_json::{Value, json};

use crate::lightsync::AgentRequest;

/// What the device shows when the session ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ShutdownChoice {
    /// Left as it is.
    #[default]
    Nothing,
    /// Lights off (PC-state LIGHTSYNC).
    LightsOff,
    /// The shutdown effect's colour.
    Color,
}

impl ShutdownChoice {
    pub const ALL: [Self; 3] = [Self::Nothing, Self::LightsOff, Self::Color];

    /// Label key (Open G HUB's own: G HUB shows switches).
    pub fn label_key(self) -> &'static str {
        match self {
            Self::Nothing => "OGH_SHUTDOWN_EFFECT_NOTHING",
            Self::LightsOff => "OGH_SHUTDOWN_EFFECT_LIGHTS_OFF",
            Self::Color => "OGH_SHUTDOWN_EFFECT_COLOR",
        }
    }
}

/// A device's settings as read from the agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PowerEffects {
    pub startup: bool,
    pub shutdown: ShutdownChoice,
}

fn enabled(v: Option<&Value>) -> bool {
    v.and_then(|v| v.get("enabled")).and_then(Value::as_bool) == Some(true)
}

/// State from the three answers (`None`: not answered). PC-state
/// LIGHTSYNC wins, as in the agent.
pub fn power_effects_of(startup: Option<&Value>, shutdown: Option<&Value>, pc_shutdown: Option<&Value>) -> PowerEffects {
    let pc = pc_shutdown.and_then(|v| v.get("value")).and_then(Value::as_bool) == Some(true);
    let shutdown = if pc {
        ShutdownChoice::LightsOff
    } else if enabled(shutdown) {
        ShutdownChoice::Color
    } else {
        ShutdownChoice::Nothing
    };
    PowerEffects { startup: enabled(startup), shutdown }
}

/// `SET /lighting/<id>/firmware/startup` request.
pub fn startup_request(device_id: &str, on: bool) -> AgentRequest {
    (Verb::Set, format!("/lighting/{device_id}/firmware/startup"), json!({ "enabled": on }))
}

/// Requests for a shutdown choice; `rgb` (0..1) is the colour of
/// [`ShutdownChoice::Color`] (the device's current main colour).
pub fn shutdown_requests(device_id: &str, choice: ShutdownChoice, rgb: [f32; 3]) -> Vec<AgentRequest> {
    let shutdown = match choice {
        ShutdownChoice::Color => {
            let [r, g, b] = rgb.map(|c| f64::from((c.clamp(0.0, 1.0) * 1000.0).round()) / 1000.0);
            json!({"enabled": true, "intensity": 1,
                   "colorOne": {"rgba": {"red": r, "green": g, "blue": b, "alpha": 1}}})
        }
        _ => json!({ "enabled": false }),
    };
    vec![
        (Verb::Set, format!("/lighting/{device_id}/firmware/shutdown"), shutdown),
        (
            Verb::Set,
            format!("/lighting/{device_id}/firmware/pc_shutdown"),
            json!({ "value": choice == ShutdownChoice::LightsOff }),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::{PowerEffects, ShutdownChoice, power_effects_of, shutdown_requests, startup_request};
    use serde_json::json;

    #[test]
    fn state_read_back() {
        assert_eq!(power_effects_of(None, None, None), PowerEffects::default());
        // G HUB's answer for the G502 HERO.
        let g502 = json!({"enabled": true, "intensity": 0});
        assert!(power_effects_of(Some(&g502), None, None).startup);
        let color = json!({"enabled": true, "colorOne": {"rgba": {"red": 1}}});
        let pc_on = json!({"value": true});
        let pc_off = json!({"value": false});
        assert_eq!(power_effects_of(None, Some(&color), Some(&pc_off)).shutdown, ShutdownChoice::Color);
        assert_eq!(power_effects_of(None, Some(&color), Some(&pc_on)).shutdown, ShutdownChoice::LightsOff);
        assert_eq!(power_effects_of(None, Some(&json!({"enabled": false})), None).shutdown, ShutdownChoice::Nothing);
    }

    /// Every choice reads back as itself once the agent stored it.
    #[test]
    fn requests_round_trip() {
        assert_eq!(startup_request("d", false).2, json!({"enabled": false}));
        for choice in ShutdownChoice::ALL {
            let reqs = shutdown_requests("d", choice, [1.0, 0.5, 0.0]);
            assert_eq!(reqs[0].1, "/lighting/d/firmware/shutdown");
            assert_eq!(reqs[1].1, "/lighting/d/firmware/pc_shutdown");
            assert_eq!(power_effects_of(None, Some(&reqs[0].2), Some(&reqs[1].2)).shutdown, choice);
        }
        let color = &shutdown_requests("d", ShutdownChoice::Color, [1.0, 0.5, 0.0])[0].2;
        assert_eq!(color["colorOne"]["rgba"], json!({"red": 1.0, "green": 0.5, "blue": 0.0, "alpha": 1}));
    }
}
