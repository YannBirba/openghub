//! Lighting routes of devices and integrations Open G HUB does not drive
//! yet, in G HUB's shapes (renderer `resources/app.asar`, agent
//! `lghub_agent.exe`, conformance corpus `tests/corpus/ghub-2025.3`).
//!
//! * F-LGT-24 Litra lights (`illumination_light.proto`, HID++ 0x1990
//!   `Feature1990IlluminationLight`: `GetIllumination`, `SetIllumination`,
//!   `GetBrightness`, `GetColorTemperature`…):
//!   `/illumination_light/<id>/color_range` (`ColorRange
//!   {colorTemperatureRange, brightnessRange, brightnessNonLinearLevels,
//!   colorTemperatureNonLinearLevels, brightnessEffectiveMax}`, read by the
//!   renderer for an `isIlluminationLight()` device), `color_settings`
//!   (`Color {temperature, brightness, description, manualCard}`) and
//!   `power_settings` (`Power {on}`). G HUB answers NO_SUCH_PATH for the
//!   G502 and G213 (corpus).
//! * F-LGT-23 RPM LEDs of wheels (`rpm_indicator.proto`, HID++ 0x807A
//!   `Feature807ARpmIndicator`): `/rpm_indicator/<id>/{capabilities, leds,
//!   mode, mode_list, rpm}` (`Capabilities {type, ledCount, modeCount}`,
//!   `LedColor`, `DisplayMode {id}`, `SupportedModes`, `Rpm {firstLedOn,
//!   lastRpmOn, currentRpm}`), `/rpm_led_pattern/<id>/{info, name, pattern}`
//!   (`RpmLedDeviceInfo`, `RpmLedPattern {patternIndex, mode, name,
//!   colors}`; the renderer GETs `pattern {patternIndex}` and SETs
//!   `pattern`, `name`, `rpm`) and `/wheel/<id>/rpm_pattern_settings`
//!   (`RPMPatternSettings {effectIndex, brightness}`, card
//!   `RPM_PATTERN_SETTINGS`).
//!
//!   The functions of 0x1990 and 0x807A are not public: a device with the
//!   feature answers NOT_SUPPORTED, any other NO_SUCH_PATH (G HUB's answer
//!   without the capability). HYPOTHESIS: the verbs of the routes the
//!   renderer does not call (`color_settings`, `power_settings`, `leds`,
//!   `mode`, `capabilities`; only named in G HUB's agent).
//! * F-LGT-21 Windows Dynamic Lighting: `/lighting/lamparray/state
//!   {deviceId}` → `software_lighting.Lamparray.Device {status, deviceId}`
//!   (statuses `NOT_SUPPORTED, UNINITIALIZED, UNAVAILABLE, ACTIVE,
//!   INACTIVE, ERROR, NEEDS_REBOOT, ONBOARD_MODE`); the renderer's
//!   `isWindowsLightingActive()` is `status == ACTIVE` (G HUB answered
//!   ACTIVE for the G502 of the recording machine). Under Windows the
//!   device's LampArray is looked up through the documented WinRT API
//!   (`Windows.Devices.Lights.LampArray`, matched by vendor and product
//!   id): enabled → `ACTIVE`, else `INACTIVE`. HYPOTHESIS: `IsEnabled`
//!   means Windows drives the device (G HUB's own test is not known); a
//!   receiver-connected device is matched by its own product id; no change
//!   is watched (nothing is published on the subscription).
//! * F-LGT-20 games' LED SDK: `/integration_manager/settings/led_sdk_enabled`
//!   (`integrations.IntegrationManagerSettings {allowLedSdk}`, default
//!   `true` as G HUB, `#allow-illumination-toggle` of its settings).
//!   HYPOTHESIS: how games reach G HUB is not identifiable from
//!   `lghub_agent.exe` (a `legacy_sdk_relay`, `LEGACY_LED_SDK` effects, an
//!   echo server and a named-pipe API server whose pipe name is built at
//!   run time; the LED SDK library itself is not shipped with G HUB): Open
//!   G HUB keeps the setting and serves no SDK channel, so a game never
//!   takes the lighting over.

use ogh_hid::features::ids;
use ogh_protocol::{AnyPayload, PathParams, Request, TypeUrl, Verb};
use serde::Deserialize;
use serde_json::json;

use crate::agent::Inner;
use crate::api::{device_id, pack, payload};
use crate::devices::Connected;
use crate::error::{ApiError, ApiResult};

/// `(template, verbs)`, same letters as the main route table.
pub(crate) const ROUTES: &[(&str, &str)] = &[
    // F-LGT-24.
    ("/illumination_light/%(id)s/color_range", "G"),
    ("/illumination_light/%(id)s/color_settings", "GSU"),
    ("/illumination_light/%(id)s/power_settings", "GSU"),
    // F-LGT-23.
    ("/rpm_indicator/%(id)s/capabilities", "G"),
    ("/rpm_indicator/%(id)s/leds", "S"),
    ("/rpm_indicator/%(id)s/mode", "GSU"),
    ("/rpm_indicator/%(id)s/mode_list", "G"),
    ("/rpm_indicator/%(id)s/rpm", "S"),
    ("/rpm_led_pattern/%(id)s/info", "G"),
    ("/rpm_led_pattern/%(id)s/name", "S"),
    ("/rpm_led_pattern/%(id)s/pattern", "GS"),
    ("/wheel/%(id)s/rpm_pattern_settings", "GS"),
];

/// Settings key of the LED SDK switch (F-LGT-20).
pub(crate) const LED_SDK_KEY: &str = "integration_manager_settings";

fn t(package: &str, message: &str) -> TypeUrl {
    TypeUrl::logi(package, message)
}

fn has(dev: &Connected, feature: u16) -> bool {
    dev.probe.identity.features.iter().any(|f| f.id == feature)
}

/// G HUB's answer without the capability, NOT_SUPPORTED with it.
fn refusal(dev: &Connected, feature: u16, what: &str) -> ApiError {
    if has(dev, feature) {
        ApiError::not_supported(format!("{what} is not supported: the functions of HID++ 0x{feature:04X} are not known"))
    } else {
        ApiError::no_such_path()
    }
}

/// `{deviceId}` of `/lighting/lamparray/state`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct DeviceIdPayload {
    device_id: String,
}

/// `integrations.IntegrationManagerSettings`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LedSdk {
    allow_led_sdk: bool,
}

/// `Lamparray.Device.Status` of a device's LampArray: `Some(enabled)`
/// when Windows exposes one, `None` otherwise.
pub(crate) fn lamparray_status(lamp_array: Option<bool>) -> &'static str {
    match lamp_array {
        Some(true) => "ACTIVE",
        _ => "INACTIVE",
    }
}

impl Inner {
    /// F-LGT-23 / F-LGT-24.
    pub(crate) fn light_route(&self, tpl: &str, p: &PathParams) -> ApiResult<Option<AnyPayload>> {
        let dev = self.devices.get(device_id(p)?)?;
        if tpl.starts_with("/illumination_light/") {
            Err(refusal(&dev, ids::ILLUMINATION_LIGHT, "the illumination light"))
        } else {
            Err(refusal(&dev, ids::RPM_INDICATOR, "the RPM indicator"))
        }
    }

    /// F-LGT-21: `GET /lighting/lamparray/state {deviceId}`.
    pub(crate) async fn lamparray_state(&self, req: &Request) -> ApiResult<Option<AnyPayload>> {
        let DeviceIdPayload { device_id } = payload(req)?;
        let pid = self.devices.get(&device_id).ok().and_then(|d| u16::try_from(d.info.pid).ok());
        let enabled = match pid {
            Some(pid) => tokio::task::spawn_blocking(move || lamp_array_enabled(pid)).await.unwrap_or(None),
            None => None,
        };
        pack(
            t("software_lighting", "Lamparray.Device"),
            &json!({"status": lamparray_status(enabled), "deviceId": device_id}),
        )
    }

    /// F-LGT-20: games may drive the lighting (G HUB's default: yes).
    pub(crate) fn led_sdk_allowed(&self) -> bool {
        self.db
            .read(|c| c.settings.get(LED_SDK_KEY).and_then(|v| v.get("allowLedSdk")).and_then(|v| v.as_bool()))
            .unwrap_or(true)
    }

    /// F-LGT-20: the LED SDK switch; `SET {allowLedSdk}` is stored and
    /// broadcast on the path.
    pub(crate) fn led_sdk_setting(&self, req: &Request) -> ApiResult<Option<AnyPayload>> {
        let url = t("integrations", "IntegrationManagerSettings");
        if req.verb == Verb::Set {
            let LedSdk { allow_led_sdk } = payload(req)?;
            let doc = json!({ "allowLedSdk": allow_led_sdk });
            self.db.write(|c| c.set_setting_value(LED_SDK_KEY, doc.clone()));
            if let Ok(p) = AnyPayload::pack(&url, &doc) {
                self.bus.publish(ogh_protocol::Broadcast::new(req.path.clone(), Some(p)));
            }
            return pack(url, &doc);
        }
        pack(url, &json!({ "allowLedSdk": self.led_sdk_allowed() }))
    }
}

/// Logitech's USB vendor id.
#[cfg(windows)]
const LOGITECH_VID: u16 = 0x046D;

/// Whether Windows Dynamic Lighting drives device `pid` (`None`: Windows
/// exposes no LampArray for it, or the lookup failed).
#[cfg(windows)]
fn lamp_array_enabled(pid: u16) -> Option<bool> {
    match wdl::lamp_array(LOGITECH_VID, pid) {
        Ok(found) => found,
        Err(e) => {
            tracing::debug!("LampArray lookup failed: {e}");
            None
        }
    }
}

/// No Windows Dynamic Lighting outside Windows.
#[cfg(not(windows))]
fn lamp_array_enabled(_pid: u16) -> Option<bool> {
    None
}

#[cfg(windows)]
mod wdl {
    use windows::core::Result;
    use windows::Devices::Enumeration::DeviceInformation;
    use windows::Devices::Lights::LampArray;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

    /// `Some(IsEnabled)` of the LampArray of `vid:pid`, `None` when there
    /// is none (documented WinRT API, Windows 11).
    pub(super) fn lamp_array(vid: u16, pid: u16) -> Result<Option<bool>> {
        // SAFETY: initialises COM on this (blocking pool) thread; an
        // already initialised apartment answers S_FALSE / RPC_E_CHANGED_MODE,
        // both fine for WinRT calls.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let selector = LampArray::GetDeviceSelector()?;
        let infos = DeviceInformation::FindAllAsyncAqsFilter(&selector)?.join()?;
        for info in infos {
            let lamps = LampArray::FromIdAsync(&info.Id()?)?.join()?;
            if lamps.HardwareVendorId()? == vid && lamps.HardwareProductId()? == pid {
                return Ok(Some(lamps.IsEnabled()?));
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::lamparray_status;

    #[test]
    fn windows_lighting_status() {
        assert_eq!(lamparray_status(Some(true)), "ACTIVE");
        assert_eq!(lamparray_status(Some(false)), "INACTIVE");
        assert_eq!(lamparray_status(None), "INACTIVE");
    }
}
