//! Known device models and the generic description of other HID++ devices.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use ogh_hid::features::device_name::DeviceKind;
use ogh_hid::features::fw_version::FirmwareKind;
use ogh_hid::features::ids;
use ogh_model::card_id::{
    device_default_card_id, DEVICE_DEFAULT_FIRMWARE_LIGHTING, DEVICE_DEFAULT_MOUSE_SETTINGS,
};
use ogh_model::device::{
    BoolValue, DpiAxisRanges, DpiInfo, DpiRange, LightingSupport, LightingZone, OnboardProfilesSupport, ReportRates,
    SupportedEffect,
};
use ogh_model::slot::SlotId;
use ogh_model::{Card, CardAttribute, DeviceInfo, DeviceSlot, MouseInfo};
use serde::Deserialize;

use super::convert::zone_type;
use super::Probe;

/// A device model described by a JSON asset.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelTemplate {
    /// USB product id.
    pub pid: u16,
    /// `Device.Info` without the per-instance members.
    pub device: DeviceInfo,
    /// Factory default settings cards (`9b85425b-…` ids).
    #[serde(default)]
    pub default_cards: Vec<Card>,
}

const ASSETS: &[&str] = &[include_str!("../../assets/models/g502_hero.json")];

/// Every bundled model.
pub fn templates() -> &'static [ModelTemplate] {
    static T: OnceLock<Vec<ModelTemplate>> = OnceLock::new();
    T.get_or_init(|| {
        ASSETS
            .iter()
            .filter_map(|s| match serde_json::from_str(s) {
                Ok(t) => Some(t),
                Err(e) => {
                    tracing::error!("invalid model asset: {e}");
                    None
                }
            })
            .collect()
    })
}

/// Template of a product id.
pub fn template_for_pid(pid: u16) -> Option<&'static ModelTemplate> {
    templates().iter().find(|t| t.pid == pid)
}

/// A factory default card of a bundled model.
pub fn default_card(id: &str) -> Option<Card> {
    templates()
        .iter()
        .flat_map(|t| t.default_cards.iter())
        .find(|c| c.id == id)
        .cloned()
}

fn device_type(kind: Option<DeviceKind>) -> &'static str {
    match kind {
        Some(DeviceKind::Keyboard | DeviceKind::Numpad) => "KEYBOARD",
        Some(DeviceKind::Mouse | DeviceKind::Trackball | DeviceKind::Trackpad) => "MOUSE",
        Some(DeviceKind::Headset) => "HEADSET",
        Some(DeviceKind::Webcam) => "CAMERA",
        Some(DeviceKind::Speaker) => "SPEAKER",
        Some(DeviceKind::Microphone) => "MICROPHONE",
        // Renderer `NC` / `isPedals()`.
        Some(DeviceKind::SteeringWheel) => "STEERING_WHEEL",
        Some(DeviceKind::CarSimPedals) => "PEDALS",
        _ => "HID_DEVICE",
    }
}

fn firmware_name(p: &Probe) -> String {
    p.identity
        .firmware
        .iter()
        .find(|f| f.kind == FirmwareKind::MainApplication)
        .or_else(|| p.identity.firmware.first())
        .map(|f| format!("{}{:02X}", f.prefix.trim(), f.number))
        .unwrap_or_default()
}

fn firmware_version(p: &Probe) -> String {
    p.identity
        .firmware
        .iter()
        .find(|f| f.kind == FirmwareKind::MainApplication)
        .map(|f| format!("{:X}.{}.{}", f.number, f.revision, f.build))
        .unwrap_or_default()
}

/// `mouse.Info` from what the device reported.
pub fn mouse_info(p: &Probe) -> Option<MouseInfo> {
    let dpi = p.dpi.as_ref()?;
    let list = &dpi.supported;
    Some(MouseInfo {
        report_rates: ReportRates {
            rates: p
                .report_rate
                .as_ref()
                .map(|r| r.supported_hz.clone())
                .unwrap_or_default(),
            wireless_rates: p
                .wireless_report_rate
                .as_ref()
                .map(|r| r.supported_hz.clone())
                .unwrap_or_default(),
        },
        dpi_info: DpiInfo {
            range: DpiRange {
                min: list.min().map_or(0, u32::from),
                max: list.max().map_or(0, u32::from),
                steps: list.step().map_or(1, u32::from),
                max_levels: 0,
            },
            default_dpi: u32::from(dpi.default),
            ..advanced_dpi_info(p)
        },
        is_bunny_hopping_supported: false,
    })
}

/// F-DPI-12: the per-axis part of `dpiInfo` from 0x2202 (empty without
/// it): `ranges.rangesX / rangesY` (one range each, `{"1": …}` as the
/// renderer indexes them), `supportsAsymmetric`, `supportsLod`, and
/// `supportsTuning` (HYPOTHESIS: DPI corrections, F-DPI-16, go with 0x2202).
fn advanced_dpi_info(p: &Probe) -> DpiInfo {
    let Some(ext) = p.dpi_ext.as_ref() else {
        return DpiInfo::default();
    };
    let range = |l: &ogh_hid::features::dpi::DpiList| DpiRange {
        min: l.min().map_or(0, u32::from),
        max: l.max().map_or(0, u32::from),
        steps: l.step().map_or(1, u32::from),
        max_levels: 0,
    };
    let x = range(&ext.ranges_x);
    let y = ext.ranges_y.as_ref().map_or(x, range);
    DpiInfo {
        ranges: Some(DpiAxisRanges {
            ranges_x: [(1, x)].into(),
            ranges_y: [(1, y)].into(),
        }),
        supports_asymmetric: BoolValue::some_if(ext.capabilities.separate_y),
        supports_lod: BoolValue::some_if(ext.capabilities.lod),
        supports_tuning: BoolValue::some_if(true),
        ..DpiInfo::default()
    }
}

/// Builds `Device.Info` for an opened device: the bundled template when the
/// model is known, otherwise a description generated from its HID++
/// features.
pub fn device_info(id: &str, path: &str, p: &Probe) -> DeviceInfo {
    let unit = p
        .identity
        .unit_id
        .clone()
        .filter(|u| !u.is_empty())
        .unwrap_or_else(|| format!("{:04x}{:04x}", p.identity.vid, p.identity.pid));
    let mut info = match template_for_pid(p.identity.pid) {
        Some(t) => t.device.clone(),
        None => generic(p),
    };
    info.id = id.to_owned();
    info.state = "ACTIVE".into();
    info.firmware_name = firmware_name(p);
    info.device_unit_id = unit.clone();
    info.device_signature = DeviceInfo::make_signature(
        &info.device_type,
        &info.device_model,
        info.device_ext,
        &unit,
    );
    info.onboard_mode = p.onboard_mode;
    // F-PAI-08: reached through a receiver (index 1–6). HYPOTHESIS:
    // shown as LIGHTSPEED for every receiver (G gear pairs with those).
    if (1..=6).contains(&p.identity.device_index) {
        info.connection_type = "LIGHTSPEED".into();
        info.display_connection_type = "LIGHTSPEED".into();
    }
    if p.identity.bluetooth {
        info.connection_type = "BLUETOOTH".into();
        info.display_connection_type = "BLUETOOTH".into();
    }
    // F-BAT-01: wireless devices report their battery (0x1000/1/4).
    use ogh_hid::features::ids;
    info.capabilities.has_battery_status |= p
        .identity
        .features
        .iter()
        .any(|f| matches!(f.id, ids::UNIFIED_BATTERY | ids::BATTERY_STATUS | ids::BATTERY_VOLTAGE));
    // F-DPI-13: G HUB's agent has a `feature_2230_angle_snapping` handler;
    // a device announcing 0x2230 gets the switch.
    info.capabilities.angle_snapping |= p.identity.features.iter().any(|f| f.id == ids::ANGLE_SNAPPING);
    // F-ASG-20 / F-ASG-19: keyboard switches (see `keyboard_routes`).
    let has = |id: u16| p.identity.features.iter().any(|f| f.id == id);
    if ogh_hid::features::fn_inversion::variant_in(has).is_ok() {
        info.capabilities.extra.insert(crate::keyboard_routes::CAP_FN_INVERSION.into(), true.into());
    }
    if has(ids::KEYBOARD_DISABLE_KEYS) {
        info.capabilities.extra.insert(crate::keyboard_routes::CAP_DISABLE_KEYS.into(), true.into());
    }
    // F-DPI-11: 0x8061 with wireless rates gives the wireless rate menu
    // (renderer: `capabilities.wirelessReportRate`). `wirelessSupport.
    // supports2khz` is the member the renderer tests for its 2 kHz receiver
    // warning (with the receiver's own `supports2khz`).
    if let Some(w) = &p.wireless_report_rate {
        info.capabilities.wireless_report_rate = true;
        let supports2khz = w.supported_hz.iter().any(|hz| *hz > 1000);
        info.capabilities
            .extra
            .insert("wirelessSupport".into(), serde_json::json!({ "supports2khz": supports2khz }));
    }
    // F-PAI-05: multi-host devices (0x1814 / 0x1815, see `hosts_routes`).
    // Members of G HUB's `Device.Info` (`hasWirelessInterface`, which makes
    // its renderer read `/hosts_info/<id>/{current,ble}`) and
    // `Capabilities` (`hostInfos`, `hostRemovalSupport`).
    if has(ids::HOSTS_INFO) || has(ids::CHANGE_HOST) {
        info.extra.insert("hasWirelessInterface".into(), true.into());
        info.capabilities.extra.insert(crate::hosts_routes::CAP_HOST_INFOS.into(), true.into());
        let removable = p.host_capabilities.is_some_and(|c| c & ogh_hid::features::hosts::caps::DELETE != 0);
        info.capabilities
            .extra
            .insert(crate::hosts_routes::CAP_HOST_REMOVAL.into(), removable.into());
    }
    // F-WHL-01: a 0x8123 wheel (see `wheel_routes`).
    if p.wheel.is_some() {
        crate::wheel_routes::add_capabilities(&mut info.capabilities.extra);
    }
    let s = |v: &str| serde_json::Value::String(v.to_owned());
    // Members of the observed `Device.Info` not modelled by `DeviceInfo`.
    info.extra.insert("path".into(), s(path));
    info.extra.insert("parentPath".into(), s(""));
    let fw_name = info.firmware_name.clone();
    for itf in &mut info.active_interfaces {
        itf.serial_number = unit.clone();
        itf.unit_id = unit.clone();
        itf.firmware_version = firmware_version(p);
        for (k, v) in [
            ("path", s(path)),
            ("containerId", s("00000000-0000-0000-0000-000000000000")),
            ("firmwareName", s(&fw_name)),
            // G HUB hashes serials for analytics; Open G HUB has none.
            ("hashedSerialNumber", s("")),
            ("hashedUnitId", s("")),
        ] {
            itf.extra.insert(k.into(), v);
        }
    }
    info
}

/// Generic description of an unknown HID++ 2.0 device.
///
/// HYPOTHESIS: model id `hidpp_<pid>` and slot prefix `p<pid>` (prefixes
/// never contain `_`); only the settings slots backed by discovered
/// features are exposed (button slots need a per-model control map).
fn generic(p: &Probe) -> DeviceInfo {
    let pid = p.identity.pid;
    let prefix = format!("p{pid:04x}");
    let has = |f: u16| p.identity.features.iter().any(|e| e.id == f);
    let mut slots = BTreeMap::new();
    let mut slot = |id: SlotId, attribute: CardAttribute, kind: u8| {
        let id = id.to_string();
        slots.insert(
            id.clone(),
            DeviceSlot {
                id,
                attribute,
                disabled: false,
                default_card: device_default_card_id(kind, pid),
            },
        );
    };
    if has(ids::ADJUSTABLE_DPI) {
        slot(
            SlotId::mouse_settings(&prefix),
            CardAttribute::MouseSettings,
            DEVICE_DEFAULT_MOUSE_SETTINGS,
        );
    }
    if has(ids::COLOR_LED_EFFECTS) && !p.zones.is_empty() {
        slot(
            SlotId::firmware_lighting(&prefix),
            CardAttribute::FirmwareLightingSettings,
            DEVICE_DEFAULT_FIRMWARE_LIGHTING,
        );
    }
    if p.wheel.is_some() {
        slot(
            SlotId::wheel_settings(&prefix),
            CardAttribute::WheelSettings,
            ogh_model::card_id::DEVICE_DEFAULT_WHEEL_SETTINGS,
        );
    }
    // F-PAI-03: G HUB's model id and names when the product id is known.
    let known = crate::pairing::model_for_pid(pid);
    let model = known.map_or_else(|| format!("hidpp_{pid:04x}"), |m| m.model_id.clone());
    let mut info = DeviceInfo {
        pid: u32::from(pid),
        connection_type: "USB".into(),
        display_connection_type: "USB".into(),
        device_type: device_type(p.identity.kind).into(),
        device_model: model.clone(),
        device_base_model: model,
        display_name: known.map_or_else(|| p.identity.name.clone(), |m| m.display_name.clone()),
        extended_display_name: known.map_or_else(|| p.identity.name.clone(), |m| m.extended_display_name.clone()),
        slot_prefix: prefix,
        slots,
        ..Default::default()
    };
    if !p.zones.is_empty() {
        info.capabilities.lighting_support = Some(LightingSupport {
            device_category: "GENERIC_RGB_ZONAL".into(),
            zones: p
                .zones
                .iter()
                .map(|z| LightingZone {
                    zone_type: zone_type(z.location).as_str().to_owned(),
                    supported_effects: z
                        .effects
                        .iter()
                        .filter_map(|e| effect_name(e.effect_id))
                        .map(|id| SupportedEffect {
                            id: id.into(),
                            syncable: true,
                            ..Default::default()
                        })
                        .collect(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        });
    }
    if has(ids::ONBOARD_PROFILES) {
        info.capabilities.onboard_profiles = Some(OnboardProfilesSupport {
            supports_onboard_mode: true,
            ..Default::default()
        });
    }
    // F-AUD-04: a headset of HeadsetControl's table (fixed-index commands,
    // see `ogh_hid::features::headset`), described by its product id.
    if let Some(m) = ogh_hid::features::headset::model(pid) {
        let name = m.name.trim_start_matches("Logitech ").to_owned();
        info.device_type = "HEADSET".into();
        info.device_model = m.model_id.into();
        info.device_base_model = m.model_id.into();
        info.display_name = name.clone();
        info.extended_display_name = name;
        info.capabilities.extra.insert("audio".into(), crate::audio_routes::capabilities(m));
    }
    info
}

fn effect_name(id: u16) -> Option<&'static str> {
    use ogh_hid::features::color_led::effect_id as e;
    let id = u8::try_from(id).ok()?;
    Some(match id {
        e::OFF => "OFF",
        e::FIXED => "FIXED",
        e::CYCLE => "CYCLE",
        e::BREATHING => "BREATHING",
        _ => return None,
    })
}

/// Default card used when a slot has nothing assigned and its declared
/// default card is not bundled: a settings card derived from the device.
///
/// HYPOTHESIS: for unknown models, the factory default is "current DPI as
/// a single level" and the current lighting.
pub fn synthesized_default(slot: &DeviceSlot, p: &Probe) -> Option<Card> {
    match slot.attribute {
        CardAttribute::MouseSettings => {
            let dpi = p.dpi.as_ref()?;
            let d = u32::from(dpi.default);
            Some(Card::new_mouse_settings(
                slot.default_card.clone(),
                ogh_model::MouseSettings {
                    report_rate: ogh_model::ReportRate {
                        value: p.report_rate.as_ref().map_or(1000, |r| r.current_hz),
                        wireless_rate: None,
                    },
                    dpi_table: ogh_model::DpiTable {
                        levels: vec![d],
                        default_dpi: d,
                        shift_dpi: d,
                        active_dpi: d,
                    },
                    ..Default::default()
                },
            ))
        }
        // F-WHL-01: the renderer's defaults at the range the wheel has.
        CardAttribute::WheelSettings => {
            let w = p.wheel.as_ref()?;
            Some(crate::wheel_routes::default_card(slot.default_card.clone(), w))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn g502_template_loads() {
        let t = template_for_pid(0xC08B).expect("G502 HERO template");
        assert_eq!(t.device.slot_prefix, "g502hero");
        assert_eq!(t.device.device_model, "g502_hero");
        assert!(t.device.slots.contains_key("g502hero_mouse_settings"));
        assert_eq!(t.default_cards.len(), 2);
        assert!(default_card("9b85425b-8c71-4b15-808c-1204c08b0000").is_some());
        assert!(default_card("nope").is_none());
    }
}
