//! Lighting state routes (F-LGT-25) and the screen sampler preview
//! (F-LGT-09).
//!
//! * `GET / SUBSCRIBE /lighting/<id>/mode` → `lighting_support.Lighting.Mode
//!   {control, enabled, sources}`, enums of G HUB's `lighting_support.proto`
//!   (`Control`: FIRMWARE, SOFTWARE, LAMPARRAY, POWER_SAVING, LOW_BATTERY…;
//!   `Source`: PROFILE, LOW_BATTERY_WARNING, DEVICE_INACTIVITY…). Only
//!   `LAMPARRAY` / `LAMPARRAY_LIGHTING` were observed (Windows Dynamic
//!   Lighting owning the device); HYPOTHESIS for the others: what drives
//!   the lighting now (inactivity, battery alert, software effect, device).
//! * `SET /lighting/<id>/mode/wake` (renderer, no payload): HYPOTHESIS, a
//!   request to light up a device resting after inactivity; the inactivity
//!   task already brings the lighting back at the next input, so it is
//!   only acknowledged.
//! * `SUBSCRIBE /lighting/<id>/master_switch_on` (renderer, when the device
//!   `hasMasterSwitch`) and `SET /lighting/<id>/keep_alive {value}` (devices
//!   that `needKeepAliveSignal`): G HUB drives them with HID++ 0x0008
//!   `SwitchAndKeepAlive` (`lghub_agent.exe`: `keepAlive(requestedTimeout,
//!   finalTimeout)`, `getTimeoutRange`). Without the capability the path
//!   does not exist for the device (`NO_SUCH_PATH`); with it, 0x0008 is not
//!   implemented by Open G HUB: `NOT_SUPPORTED`. The subscription itself
//!   is accepted (G HUB answers none) and nothing is ever published.
//! * `SET /lighting/screen_sampler/refresh_preview {}` →
//!   `software_lighting.ScreenSamplerEffect.Preview {url}`: a small picture
//!   of the screen (192 pixels wide BMP) written to the temporary folder,
//!   behind the region editor. Refused when the screen cannot be read.

use ogh_hid::features::ids;
use ogh_protocol::{AnyPayload, PathParams, Request, TypeUrl, Verb};
use serde_json::{json, Map, Value};

use crate::agent::Inner;
use crate::api::{device_id, require_feature};
use crate::devices::Connected;
use crate::error::{ApiError, ApiResult};

/// File of the screen sampler preview.
const PREVIEW_FILE: &str = "open-g-hub-screen-preview.bmp";

fn message(package: &str, name: &str, fields: Value) -> ApiResult<Option<AnyPayload>> {
    let fields = match fields {
        Value::Object(m) => m,
        _ => Map::new(),
    };
    Ok(Some(AnyPayload::new(TypeUrl::logi(package, name).to_string(), fields)))
}

/// Capability `name` of the device's `lightingSupport` (`hasMasterSwitch`…).
fn lighting_capability(dev: &Connected, name: &str) -> bool {
    dev.info
        .capabilities
        .lighting_support
        .as_ref()
        .and_then(|l| l.extra.get(name))
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

/// `file://` URL of `path`.
fn file_url(path: &std::path::Path) -> String {
    let p = path.to_string_lossy().replace('\\', "/");
    if p.starts_with('/') {
        format!("file://{p}")
    } else {
        format!("file:///{p}")
    }
}

/// `Lighting.Mode` of what drives the lighting of a device now.
pub(crate) fn mode(asleep: bool, low_battery: bool, software: bool) -> Value {
    let (control, source) = if asleep {
        ("POWER_SAVING", "DEVICE_INACTIVITY")
    } else if low_battery {
        ("LOW_BATTERY", "LOW_BATTERY_WARNING")
    } else if software {
        ("SOFTWARE", "PROFILE")
    } else {
        ("FIRMWARE", "PROFILE")
    };
    json!({"control": control, "enabled": true, "sources": [source]})
}

impl Inner {
    pub(crate) async fn lighting_live_route(
        &self,
        tpl: &str,
        req: &Request,
        p: &PathParams,
    ) -> ApiResult<Option<AnyPayload>> {
        if tpl == "/lighting/screen_sampler/refresh_preview" {
            return self.screen_preview().await;
        }
        let dev = self.devices.get(device_id(p)?)?;
        require_feature(&dev, ids::COLOR_LED_EFFECTS)?;
        let id = dev.info.id.as_str();
        match tpl {
            "/lighting/%(id)s/mode" => {
                let asleep = self.soft_fx.is_asleep(id);
                let alert = self.low_battery_effects(&dev).is_some();
                let software = self.soft_fx.frame_now(id).is_some();
                message("lighting_support", "Lighting.Mode", mode(asleep, alert, software))
            }
            "/lighting/%(id)s/mode/wake" => Ok(None),
            "/lighting/%(id)s/keep_alive" => {
                if !lighting_capability(&dev, "needKeepAliveSignal") {
                    return Err(ApiError::no_such_path());
                }
                if req.verb == Verb::Set && req.payload.is_none() {
                    return Err(ApiError::wrong_payload());
                }
                Err(ApiError::not_supported("lighting keep-alive: HID++ feature 0x0008 is not implemented"))
            }
            // Subscriptions are answered by the router; any other verb.
            _ => {
                if !lighting_capability(&dev, "hasMasterSwitch") {
                    return Err(ApiError::no_such_path());
                }
                Err(ApiError::not_supported("lighting master switch: HID++ feature 0x0008 is not implemented"))
            }
        }
    }

    async fn screen_preview(&self) -> ApiResult<Option<AnyPayload>> {
        let hub = self.soft_fx.live().clone();
        let file = tokio::task::spawn_blocking(move || hub.preview())
            .await
            .map_err(|e| ApiError::runtime(e.to_string()))?
            .map_err(|e| ApiError::not_supported(format!("screen preview: {e}")))?;
        let path = std::env::temp_dir().join(PREVIEW_FILE);
        std::fs::write(&path, file).map_err(|e| ApiError::runtime(format!("screen preview: {e}")))?;
        message("software_lighting", "ScreenSamplerEffect.Preview", json!({"url": file_url(&path)}))
    }
}

#[cfg(test)]
mod tests {
    use super::{file_url, mode};
    use serde_json::json;

    #[test]
    fn modes_of_lighting_support() {
        assert_eq!(mode(false, false, false), json!({"control": "FIRMWARE", "enabled": true, "sources": ["PROFILE"]}));
        assert_eq!(mode(false, false, true)["control"], "SOFTWARE");
        assert_eq!(mode(true, true, true)["sources"], json!(["DEVICE_INACTIVITY"]));
        assert_eq!(mode(false, true, true)["control"], "LOW_BATTERY");
    }

    #[test]
    fn preview_urls() {
        assert_eq!(file_url(std::path::Path::new("/tmp/a.bmp")), "file:///tmp/a.bmp");
        assert_eq!(file_url(std::path::Path::new(r"C:\Temp\a.bmp")), "file:///C:/Temp/a.bmp");
    }
}
