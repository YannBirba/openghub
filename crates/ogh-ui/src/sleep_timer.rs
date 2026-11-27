//! F-BAT-02: sleep timer of wireless devices, G HUB's
//! `/battery/<id>/sleep_timer` (`logi.protocol.devices.SleepTimer
//! {shutdown, shallow, deep}`, minutes). The renderer shows it for the
//! `sleepTimer` or `powerOffTimer` capability and changes `shutdown` only,
//! sending the whole message back (`SET_SLEEP_TIMER`).

use gpui_kit::SharedString;
use serde_json::{Map, Value, json};

use crate::i18n::{t, t_args};

/// Which of G HUB's sleep timer controls a device gets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    /// No sleep timer.
    #[default]
    None,
    /// `sleepTimer`: "SHUTDOWN TIMER".
    Shutdown,
    /// `sleepTimer` + `advancedSleepTimer` (headsets): idle sleep after.
    Advanced,
    /// `powerOffTimer`: "Power off after".
    PowerOff,
    /// `powerOffTimer` + `autoSleep`: "SLEEP AFTER".
    AutoSleep,
}

impl Kind {
    /// From `capabilities` (members absent or `false`: not announced).
    pub fn of(caps: &Map<String, Value>) -> Self {
        let on = |k: &str| caps.get(k).and_then(Value::as_bool) == Some(true);
        match (on("sleepTimer"), on("powerOffTimer")) {
            (true, _) if on("advancedSleepTimer") => Self::Advanced,
            (true, _) => Self::Shutdown,
            (false, true) if on("autoSleep") => Self::AutoSleep,
            (false, true) => Self::PowerOff,
            (false, false) => Self::None,
        }
    }

    /// Minutes offered (`0`: never), the renderer's lists.
    pub fn options(self) -> &'static [u32] {
        match self {
            Self::None => &[],
            Self::Shutdown => &[0, 5, 15, 30, 60],
            Self::Advanced | Self::PowerOff => &[0, 1, 2, 5, 10, 15, 30],
            Self::AutoSleep => &[0, 15, 30, 60],
        }
    }

    /// Title of the option list.
    pub fn title_key(self) -> &'static str {
        match self {
            Self::None | Self::Shutdown => "DEVICE_SETTINGS_SLEEP_TIMER",
            Self::Advanced => "DEVICE_SETTINGS_SLEEP_TIMER_AUDIO_DEVICES",
            Self::PowerOff => "DEVICE_SETTINGS_POWER_OFF_TIMER",
            Self::AutoSleep => "DEVICE_SETTINGS_SLEEP_AFTER",
        }
    }
}

/// `SleepTimer`, minutes (proto3: absent members are 0).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SleepTimer {
    pub shutdown: u32,
    pub shallow: u32,
    pub deep: u32,
}

impl SleepTimer {
    /// From a `GET /battery/<id>/sleep_timer` answer.
    pub fn of(v: &Value) -> Self {
        let m = |k: &str| v.get(k).and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).unwrap_or(0);
        Self { shutdown: m("shutdown"), shallow: m("shallow"), deep: m("deep") }
    }

    /// `SET` body with `shutdown` set to `minutes`, the rest as read.
    pub fn payload(self, minutes: u32) -> Value {
        json!({ "shutdown": minutes, "shallow": self.shallow, "deep": self.deep })
    }
}

/// Label of one option.
pub fn option_label(minutes: u32) -> SharedString {
    match minutes {
        0 => t("DEVICE_SETTINGS_SLEEP_TIMER_OPTIONS_NEVER"),
        1 => t_args("DEVICE_SETTINGS_SLEEP_TIMER_OPTIONS_MINUTE_SINGULAR", &[("VALUE", "1")]),
        m => t_args("DEVICE_SETTINGS_SLEEP_TIMER_OPTIONS_MINUTES_PLURAL", &[("VALUE", &m.to_string())]),
    }
}

#[cfg(test)]
mod tests {
    use super::{Kind, SleepTimer};
    use serde_json::json;

    #[test]
    fn kind_follows_the_capabilities() {
        let caps = |v: serde_json::Value| v.as_object().cloned().unwrap();
        assert_eq!(Kind::of(&caps(json!({"sleepTimer": false, "advancedSleepTimer": false}))), Kind::None);
        assert_eq!(Kind::of(&caps(json!({"sleepTimer": true}))), Kind::Shutdown);
        assert_eq!(Kind::of(&caps(json!({"sleepTimer": true, "advancedSleepTimer": true}))), Kind::Advanced);
        assert_eq!(Kind::of(&caps(json!({"powerOffTimer": true}))), Kind::PowerOff);
        assert_eq!(Kind::of(&caps(json!({"powerOffTimer": true, "autoSleep": true}))), Kind::AutoSleep);
        assert_eq!(Kind::Shutdown.options(), [0, 5, 15, 30, 60]);
        assert_eq!(Kind::AutoSleep.options(), [0, 15, 30, 60]);
        assert!(Kind::None.options().is_empty());
    }

    /// Like G HUB's renderer: only `shutdown` changes, the rest goes back.
    #[test]
    fn payload_keeps_the_other_timers() {
        let t = SleepTimer::of(&json!({"shutdown": 5, "deep": 30}));
        assert_eq!(t, SleepTimer { shutdown: 5, shallow: 0, deep: 30 });
        assert_eq!(t.payload(15), json!({"shutdown": 15, "shallow": 0, "deep": 30}));
        assert_eq!(SleepTimer::of(&json!({})), SleepTimer::default());
    }
}
