//! Typed HID++ 2.0 feature APIs.
//!
//! Each sub-module exposes free functions taking the [`Channel`] and the
//! feature *index* (as resolved through the root feature), plus the data types
//! and pure encoders/decoders for that feature, so they can be unit-tested
//! without a device.
//!
//! Feature ids and function numbers come from Logitech's public "HID++ 2.0
//! draft specification" feature documents (x0000, x0001, x0003, x0005, x1b04,
//! x2201, x8060, x8070, x8100) as mirrored and used by libratbag
//! (`src/hidpp20.c`) and Solaar (`lib/logitech_receiver/hidpp20.py`). 0x8110
//! is documented in [`button_spy`], 0x8061 in [`ext_report_rate`], the
//! keyboard features 0x40A0/0x40A2/0x40A3 in [`fn_inversion`], 0x4521 in
//! [`disable_keys`] (Solaar `settings_templates.py`), 0x1814 / 0x1815 in
//! [`hosts`] and the fixed-index headset commands of HeadsetControl in
//! [`headset`].

use crate::error::{Error, Result};
use crate::hidpp::{Channel, Report};

pub mod battery;
pub mod button_spy;
pub mod color_led;
pub mod device_name;
pub mod disable_keys;
pub mod led_sw;
pub mod dpi;
pub mod ext_report_rate;
pub mod dpi_ext;
pub mod feature_set;
pub mod fn_inversion;
pub mod fw_version;
pub mod headset;
pub mod hosts;
pub mod onboard;
pub mod report_rate;
pub mod reprog;
pub mod root;

/// Well-known feature ids.
pub mod ids {
    pub const ROOT: u16 = 0x0000;
    pub const FEATURE_SET: u16 = 0x0001;
    pub const DEVICE_FW_VERSION: u16 = 0x0003;
    pub const DEVICE_NAME: u16 = 0x0005;
    pub const RESET: u16 = 0x0020;
    pub const DFU_CONTROL_SIGNED: u16 = 0x00C2;
    pub const BATTERY_STATUS: u16 = 0x1000;
    pub const BATTERY_VOLTAGE: u16 = 0x1001;
    pub const UNIFIED_BATTERY: u16 = 0x1004;
    pub const LED_SW_CONTROL: u16 = 0x1300;
    /// Litra lights (`Feature1990IlluminationLight` in G HUB's agent:
    /// colour temperature, brightness, power; functions not known here).
    pub const ILLUMINATION_LIGHT: u16 = 0x1990;
    pub const REPROG_CONTROLS_V4: u16 = 0x1B04;
    /// Host switch of a multi-host device ([`super::hosts`]).
    pub const CHANGE_HOST: u16 = 0x1814;
    /// Hosts of a multi-host device ([`super::hosts`]; fn 0 byte 3 is the
    /// current host, also used by [`super::fn_inversion`]).
    pub const HOSTS_INFO: u16 = 0x1815;
    /// Analog keys (`Feature1B08AnalogKeys` in G HUB's agent:
    /// `/analog/<id>/*`, rapid trigger, actuation points; functions not
    /// known here).
    pub const ANALOG_KEYS: u16 = 0x1B08;
    pub const ENABLE_HIDDEN_FEATURES: u16 = 0x1E00;
    pub const ADJUSTABLE_DPI: u16 = 0x2201;
    /// Separate X / Y DPI and lift-off distance ([`super::dpi_ext`]); G
    /// HUB's agent also drives the sensor calibration `dpi_tune/*` with it
    /// (calibration functions not known here).
    pub const EXTENDED_ADJUSTABLE_DPI: u16 = 0x2202;
    /// Angle snapping (`Feature2230AngleSnapping` in G HUB's agent; its
    /// functions are not known here).
    pub const ANGLE_SNAPPING: u16 = 0x2230;
    /// Surface tuning (`Feature2240SurfaceTuning`, `/surface_tuning/*`;
    /// functions not known here).
    pub const SURFACE_TUNING: u16 = 0x2240;
    /// Hybrid tracking (`Feature2400HybridTracking`: `EnableHybridEngine`,
    /// `IsHybridEngineEnabled`, `/mouse/<id>/hybrid_engine`; functions not
    /// known here).
    pub const HYBRID_TRACKING: u16 = 0x2400;
    /// Fn inversion ([`super::fn_inversion`]).
    pub const FN_INVERSION: u16 = 0x40A0;
    pub const NEW_FN_INVERSION: u16 = 0x40A2;
    pub const MULTI_HOST_FN_INVERSION: u16 = 0x40A3;
    /// Fixed keys disabled by bit ([`super::disable_keys`]).
    pub const KEYBOARD_DISABLE_KEYS: u16 = 0x4521;
    /// Keys disabled by HID usage (`Feature4522DisableKeysByUsage`,
    /// `/disable_key/<id>/*` in G HUB's agent; functions not known here).
    pub const KEYBOARD_DISABLE_BY_USAGE: u16 = 0x4522;
    /// Controls disabled in game mode (`Feature4523DisableControls`,
    /// `/keyboard/<id>/game_mode`; functions not known here).
    pub const KEYBOARD_DISABLE_CONTROLS: u16 = 0x4523;
    pub const ADJUSTABLE_REPORT_RATE: u16 = 0x8060;
    pub const EXTENDED_REPORT_RATE: u16 = 0x8061;
    pub const COLOR_LED_EFFECTS: u16 = 0x8070;
    pub const RGB_EFFECTS: u16 = 0x8071;
    /// Mode status (`Feature8090ModeStatus`, `/mouse/<id>/mode_status`;
    /// functions not known here).
    pub const MODE_STATUS: u16 = 0x8090;
    /// Bunny hopping (`Feature80E0BunnyHopping`, `/mouse/<id>/bunny_hopping`;
    /// functions not known here).
    pub const BUNNY_HOPPING: u16 = 0x80E0;
    /// RPM LEDs of wheels (`Feature807ARpmIndicator` in G HUB's agent;
    /// functions not known here).
    pub const RPM_INDICATOR: u16 = 0x807A;
    pub const ONBOARD_PROFILES: u16 = 0x8100;
    pub const MOUSE_BUTTON_SPY: u16 = 0x8110;
}

/// Human-readable name of a feature id (best effort, for diagnostics).
pub fn feature_name(id: u16) -> &'static str {
    match id {
        0x0000 => "Root",
        0x0001 => "FeatureSet",
        0x0002 => "FeatureInfo",
        0x0003 => "DeviceFwVersion",
        0x0005 => "DeviceName",
        0x0007 => "DeviceFriendlyName",
        0x0020 => "ConfigChange",
        0x00C2 => "DfuControlSigned",
        0x00D0 => "Dfu",
        0x1000 => "BatteryStatus",
        0x1004 => "UnifiedBattery",
        0x1300 => "LedSwControl",
        0x1814 => "ChangeHost",
        0x1815 => "HostsInfo",
        0x1990 => "IlluminationLight",
        0x1802..=0x18FF => "Internal",
        0x1B04 => "ReprogControlsV4",
        0x1B08 => "AnalogKeys",
        0x1D4B => "WirelessDeviceStatus",
        0x1E00 => "EnableHiddenFeatures",
        0x1EB0 => "TdeAccessToNvm",
        0x2201 => "AdjustableDpi",
        0x2202 => "ExtendedAdjustableDpi",
        0x2205 => "PointerMotionScaling",
        0x40A0 => "FnInversion",
        0x40A2 => "NewFnInversion",
        0x40A3 => "MultiHostFnInversion",
        0x4521 => "KeyboardDisableKeys",
        0x4522 => "KeyboardDisableByUsage",
        0x4523 => "KeyboardDisableControls",
        0x8060 => "AdjustableReportRate",
        0x8061 => "ExtendedAdjustableReportRate",
        0x8070 => "ColorLedEffects",
        0x8071 => "RgbEffects",
        0x807A => "RpmIndicator",
        0x80E0 => "BunnyHopping",
        0x8100 => "OnboardProfiles",
        0x8110 => "MouseButtonSpy",
        _ => "Unknown",
    }
}

/// Flags byte of a feature (FeatureSet.getFeatureID / Root.getFeature).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct FeatureFlags(pub u8);

impl FeatureFlags {
    pub fn obsolete(self) -> bool {
        self.0 & 0x80 != 0
    }
    pub fn hidden(self) -> bool {
        self.0 & 0x40 != 0
    }
    pub fn engineering(self) -> bool {
        self.0 & 0x20 != 0
    }
}

/// One entry of the device feature table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FeatureEntry {
    pub index: u8,
    pub id: u16,
    pub flags: FeatureFlags,
    pub version: u8,
}

/// Reads a big-endian `u16` at `i`, failing on short replies.
pub(crate) fn be16(p: &[u8], i: usize) -> Result<u16> {
    p.get(i..i + 2)
        .map(|b| u16::from_be_bytes([b[0], b[1]]))
        .ok_or_else(|| Error::Protocol(format!("reply too short for u16 at {i}")))
}

/// Reads a byte at `i`, failing on short replies.
pub(crate) fn byte(p: &[u8], i: usize) -> Result<u8> {
    p.get(i)
        .copied()
        .ok_or_else(|| Error::Protocol(format!("reply too short for byte at {i}")))
}

/// Helper used by feature functions: `ch.request(idx, function, params)`.
pub(crate) fn call(ch: &mut Channel, idx: u8, function: u8, params: &[u8]) -> Result<Report> {
    ch.request(idx, function, params)
}
