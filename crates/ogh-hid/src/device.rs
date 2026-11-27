//! High-level device facade: open → discover features → typed accessors.
//!
//! The types here are deliberately close to `ogh-model`'s device / onboard
//! profile structures without depending on that crate; the agent maps them.

use std::collections::BTreeMap;
use std::time::Duration;

use crate::error::{Error, Hidpp20ErrorCode, Result};
use crate::features::button_spy::{self, ButtonMapping};
use crate::features::color_led::{self, EffectInfo, LedEffect, LedInfo, ZoneLocation};
use crate::features::device_name::{self, DeviceKind};
use crate::features::dpi::{self, DpiList};
use crate::features::dpi_ext;
use crate::features::fw_version::{self, FirmwareInfo};
use crate::features::onboard::{
    self, OnboardDescription, OnboardMode, OnboardProfile, OnboardProfiles, ProfileDirectory,
    WriteOptions,
};
use crate::features::reprog::{self, ControlInfo};
use crate::features::ext_report_rate::{self, ConnectionType};
use crate::features::{disable_keys, feature_set, fn_inversion, force_feedback, hosts, ids, report_rate, root, FeatureEntry};
use crate::hidpp::report::DEVICE_INDEX_WIRED;
use crate::hidpp::{Channel, ProtocolVersion};
use crate::notify::NotificationListener;
use crate::sim::{self, SimHandle, SimTransport};
use crate::transport::{self, DeviceInfo, Transport};

/// Longest onboard profile name, in characters (UTF-16 units): the
/// profile's 48-byte name area.
pub const ONBOARD_NAME_MAX: usize = 24;

/// Static identity of an opened device.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DeviceIdentity {
    pub path: String,
    pub vid: u16,
    pub pid: u16,
    pub device_index: u8,
    pub protocol: ProtocolVersion,
    /// Marketing name from feature 0x0005 (falls back to the HID product string).
    pub name: String,
    pub kind: Option<DeviceKind>,
    pub unit_id: Option<String>,
    pub model_id: Option<String>,
    pub firmware: Vec<FirmwareInfo>,
    pub features: Vec<FeatureEntry>,
    /// Reached over Bluetooth.
    pub bluetooth: bool,
}

impl DeviceIdentity {
    /// Reached through a (LIGHTSPEED / Unifying) receiver, i.e. on a
    /// receiver slot (1–6) and not over Bluetooth.
    pub fn wireless_link(&self) -> bool {
        !self.bluetooth && crate::transport::RECEIVER_SLOTS.contains(&self.device_index)
    }
}

/// DPI state of sensor 0.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DpiState {
    pub current: u16,
    pub default: u16,
    pub supported: DpiList,
}

/// 0x2202 state of sensor 0: capabilities, X / Y ranges, current values.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DpiExtState {
    pub capabilities: dpi_ext::ExtDpiCapabilities,
    pub parameters: dpi_ext::SensorDpiParameters,
    pub ranges_x: DpiList,
    /// `None` when X and Y cannot differ.
    pub ranges_y: Option<DpiList>,
}

impl DpiExtState {
    /// Checks a value set against the device ranges and capabilities.
    pub fn check(&self, p: dpi_ext::DpiParameters) -> Result<()> {
        let y_list = self.ranges_y.as_ref().unwrap_or(&self.ranges_x);
        if !self.ranges_x.contains(p.x) || !y_list.contains(p.y) {
            return Err(Error::InvalidArgument(format!("{}x{} DPI not supported", p.x, p.y)));
        }
        if !self.capabilities.separate_y && p.x != p.y {
            return Err(Error::InvalidArgument("separate Y DPI not supported".into()));
        }
        if p.lod > dpi_ext::LOD_MAX || (!self.capabilities.lod && p.lod != self.parameters.current.lod) {
            return Err(Error::InvalidArgument(format!("LOD {} not supported", p.lod)));
        }
        Ok(())
    }
}

/// Report rate state.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ReportRateState {
    pub current_hz: u32,
    /// Descending (1000, 500, 250, 125 …).
    pub supported_hz: Vec<u32>,
}

/// Where [`LightingZone::current`] comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum EffectSource {
    /// Read back from the device (`getZoneEffect`, when ext caps bit 0 is set).
    Device,
    /// Last effect applied through this [`Device`] (the device cannot be read).
    SetByHost,
    /// LED slot of the active onboard profile (device in onboard mode).
    OnboardProfile,
}

/// What an LED zone showed before [`Device::lights_off`] (F-LGT-14).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SavedZone {
    pub zone: u8,
    pub raw: Option<(u8, [u8; 10])>,
    pub effect: Option<LedEffect>,
}

impl SavedZone {
    /// The effect the zone showed (decoded from the raw bytes when read
    /// from the device).
    pub fn shown(&self) -> Option<LedEffect> {
        self.raw.map(|(id, params)| LedEffect::decode(id, &params)).or(self.effect)
    }
}

/// A LED zone with its capabilities and (when known) current effect.
///
/// The current effect is read with `getZoneEffect` whenever the device
/// answers it — the real G502 HERO (0x8070 v3) does, although its ext caps do
/// not advertise it. Otherwise the last effect set by this host, then the
/// active onboard profile's LED, are used.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LightingZone {
    pub index: u8,
    pub location: ZoneLocation,
    pub effects: Vec<EffectInfo>,
    pub current: Option<LedEffect>,
    pub current_source: Option<EffectSource>,
    /// Raw `(effect id, params)` when read from the device (keeps e.g. the
    /// Fixed ramp byte, which [`LedEffect`] does not model).
    pub current_raw: Option<(u8, [u8; 10])>,
}

impl LightingZone {
    /// Effect ids supported by this zone.
    pub fn supported_effect_ids(&self) -> Vec<u16> {
        self.effects.iter().map(|e| e.effect_id).collect()
    }
}

/// Cached 0x8070 description: info + per-zone (zone info, effect list).
type LedTables = (LedInfo, Vec<(color_led::ZoneInfo, Vec<EffectInfo>)>);

/// An opened HID++ 2.0 device.
pub struct Device {
    ch: Channel,
    identity: DeviceIdentity,
    index: BTreeMap<u16, u8>,
    led: Option<LedTables>,
    led_cache: BTreeMap<u8, LedEffect>,
    /// `Some(false)` once `getZoneEffect` failed with an unsupported error.
    zone_effect_readable: Option<bool>,
    /// 0x8123 slot of the centering spring, once downloaded.
    autocenter_slot: u8,
}

impl Drop for Device {
    /// Frees the slot of the centering spring: a later opening starts
    /// without one, so the wheel's slots do not run out.
    fn drop(&mut self) {
        if self.autocenter_slot != 0 {
            if let Some(i) = self.feature_index(ids::FORCE_FEEDBACK) {
                let _ = self.drop_wheel_autocenter(i);
            }
        }
    }
}

impl Device {
    /// Opens an enumerated device.
    pub fn open(info: &DeviceInfo) -> Result<Self> {
        let t = transport::open(&info.path)?;
        Self::from_transport(t, info)
    }

    /// Opens by path (`/dev/hidrawN`, a Windows HID path, or [`sim::SIM_G502_PATH`]).
    pub fn open_path(path: &str) -> Result<Self> {
        let info = if path == sim::SIM_G502_PATH {
            sim::sim_device_info()
        } else {
            transport::enumerate()?
                .into_iter()
                .find(|d| d.path == path)
                .unwrap_or_else(|| DeviceInfo {
                    vid: 0,
                    pid: 0,
                    interface: -1,
                    usage_page: 0,
                    usage: 0,
                    path: path.to_string(),
                    product: None,
                    serial: None,
                    bluetooth: false,
                })
        };
        Self::open(&info)
    }

    /// Opens a fresh simulated G502 HERO and returns a handle on its state.
    pub fn open_simulated() -> Result<(Self, SimHandle)> {
        Self::open_simulated_device(sim::SimDevice::g502_hero())
    }

    /// Opens an emulated device (e.g. a wireless variant).
    pub fn open_simulated_device(dev: sim::SimDevice) -> Result<(Self, SimHandle)> {
        let mut info = sim::sim_device_info();
        if let Some(pid) = dev.usb_pid {
            info.pid = pid;
            info.product = Some(format!("{} (simulated)", dev.name));
        }
        if dev.bluetooth {
            info.bluetooth = true;
            info.pid = dev.transport_pid;
            info.usage_page = transport::HIDPP_BLE_USAGE_PAGE;
            info.usage = transport::HIDPP_BLE_USAGE;
        }
        let t = SimTransport::new(dev);
        let h = t.handle();
        Ok((
            Self::from_transport(Box::new(t), &info)?,
            h,
        ))
    }

    /// Discovers protocol version and features over an already-open transport.
    pub fn from_transport(t: Box<dyn Transport + Send>, info: &DeviceInfo) -> Result<Self> {
        Self::from_transport_at(t, info, None)
    }

    /// Opens the device paired at `index` (1–6) of a receiver, on its own
    /// handle (the OS gives every handle every report; replies are told
    /// apart by device index). Its identity carries the wireless product
    /// id, not the receiver's.
    pub fn open_paired(info: &DeviceInfo, index: u8) -> Result<Self> {
        let t = transport::open(&info.path)?;
        Self::from_transport_at(t, info, Some(index))
    }

    /// The devices paired to receiver `info` that answer now, with their
    /// index (sleeping or switched-off devices do not).
    pub fn open_all_paired(info: &DeviceInfo, open: impl Fn() -> Result<Box<dyn Transport + Send>>) -> Vec<(u8, Self)> {
        transport::RECEIVER_SLOTS
            .filter_map(|i| {
                let t = open().ok()?;
                match Self::from_transport_at(t, info, Some(i)) {
                    Ok(d) => Some((i, d)),
                    Err(e) => {
                        tracing::debug!(path = %info.path, index = i, "no device: {e}");
                        None
                    }
                }
            })
            .collect()
    }

    /// [`Self::from_transport`] at a receiver `index`; `None`: a corded
    /// device (index 0xFF, or 0x00 for some).
    pub fn from_transport_at(t: Box<dyn Transport + Send>, info: &DeviceInfo, slot: Option<u8>) -> Result<Self> {
        let mut ch = Channel::new(t, slot.unwrap_or(DEVICE_INDEX_WIRED));
        if slot.is_some() {
            // An empty slot answers at once; a sleeping device not at all.
            ch.set_timeout(Duration::from_millis(400));
        }
        let protocol = match ch.ping(0x5A) {
            Ok(v) => v,
            Err(Error::Timeout) if slot.is_none() => {
                // Some corded devices answer on index 0x00 instead of 0xFF.
                ch.set_device_index(0x00);
                let saved = ch.timeout();
                ch.set_timeout(Duration::from_millis(300));
                let r = ch.ping(0x5A);
                ch.set_timeout(saved);
                r?
            }
            Err(e) => return Err(e),
        };
        if !protocol.is_hidpp20() {
            return Err(Error::Protocol(format!(
                "HID++ {protocol} device: only HID++ 2.0+ is supported"
            )));
        }
        let features = match root::get_feature(&mut ch, ids::FEATURE_SET)? {
            Some(fs) => feature_set::enumerate(&mut ch, fs.index)?,
            None => vec![],
        };
        let index: BTreeMap<u16, u8> = features.iter().map(|f| (f.id, f.index)).collect();

        let (name, kind) = match index.get(&ids::DEVICE_NAME) {
            Some(&i) => (
                device_name::name(&mut ch, i).ok(),
                device_name::kind(&mut ch, i).ok(),
            ),
            None => (None, None),
        };
        let (unit_id, model_id, firmware) = match index.get(&ids::DEVICE_FW_VERSION) {
            Some(&i) => match fw_version::all(&mut ch, i) {
                Ok((s, list)) => (Some(s.unit_id), Some(s.model_id), list),
                Err(e) => {
                    tracing::warn!("firmware query failed: {e}");
                    (None, None, vec![])
                }
            },
            None => (None, None, vec![]),
        };
        // Behind a receiver: the device's own (wireless) product id, from
        // its active firmware entry, and the normal wireless timeout.
        let pid = match slot {
            Some(_) => {
                ch.set_timeout(crate::hidpp::channel::DEFAULT_TIMEOUT);
                firmware.iter().find(|f| f.active && f.transport_pid != 0).map_or(info.pid, |f| f.transport_pid)
            }
            None => info.pid,
        };
        let identity = DeviceIdentity {
            path: info.path.clone(),
            vid: info.vid,
            pid,
            device_index: ch.device_index(),
            protocol,
            name: name
                .or_else(|| info.product.clone())
                .unwrap_or_else(|| format!("{:04x}:{:04x}", info.vid, info.pid)),
            kind,
            unit_id,
            model_id,
            firmware,
            features,
            bluetooth: info.bluetooth,
        };
        Ok(Self {
            ch,
            identity,
            index,
            led: None,
            led_cache: BTreeMap::new(),
            zone_effect_readable: None,
            autocenter_slot: 0,
        })
    }

    /// Identity gathered at open time.
    pub fn info(&self) -> &DeviceIdentity {
        &self.identity
    }

    /// Index of a feature, if present.
    pub fn feature_index(&self, id: u16) -> Option<u8> {
        self.index.get(&id).copied()
    }

    /// Whether the device has a feature.
    pub fn has_feature(&self, id: u16) -> bool {
        self.index.contains_key(&id)
    }

    fn require(&self, id: u16) -> Result<u8> {
        self.feature_index(id).ok_or(Error::FeatureNotSupported(id))
    }

    /// Low-level access for features not wrapped here.
    pub fn channel(&mut self) -> &mut Channel {
        &mut self.ch
    }

    // ---- DPI (0x2201) ----------------------------------------------------

    /// Current / default / supported DPI of sensor 0.
    pub fn dpi(&mut self) -> Result<DpiState> {
        let i = self.require(ids::ADJUSTABLE_DPI)?;
        let s = dpi::get_dpi(&mut self.ch, i, 0)?;
        let supported = dpi::dpi_list(&mut self.ch, i, 0)?;
        Ok(DpiState {
            current: s.current,
            default: s.default,
            supported,
        })
    }

    /// Sets the DPI of sensor 0 (must be exactly supported). Returns the
    /// value echoed by the device.
    pub fn set_dpi(&mut self, value: u16) -> Result<u16> {
        let i = self.require(ids::ADJUSTABLE_DPI)?;
        let list = dpi::dpi_list(&mut self.ch, i, 0)?;
        if !list.contains(value) {
            return Err(Error::InvalidArgument(format!(
                "{value} DPI not supported (closest: {:?})",
                list.snap(value)
            )));
        }
        dpi::set_dpi(&mut self.ch, i, 0, value)
    }

    // ---- Extended DPI (0x2202) -------------------------------------------

    /// Capabilities, X / Y ranges and current values of sensor 0.
    pub fn dpi_ext(&mut self) -> Result<DpiExtState> {
        let i = self.require(ids::EXTENDED_ADJUSTABLE_DPI)?;
        let capabilities = dpi_ext::capabilities(&mut self.ch, i, 0)?;
        let parameters = dpi_ext::get_parameters(&mut self.ch, i, 0)?;
        let ranges_x = dpi_ext::dpi_ranges(&mut self.ch, i, 0, dpi_ext::DIRECTION_X)?;
        let ranges_y = if capabilities.separate_y {
            Some(dpi_ext::dpi_ranges(&mut self.ch, i, 0, dpi_ext::DIRECTION_Y)?)
        } else {
            None
        };
        Ok(DpiExtState { capabilities, parameters, ranges_x, ranges_y })
    }

    /// Sets X / Y DPI and LOD of sensor 0 (values must be exactly
    /// supported). Returns the values echoed by the device.
    pub fn set_dpi_xy(&mut self, p: dpi_ext::DpiParameters) -> Result<dpi_ext::DpiParameters> {
        let st = self.dpi_ext()?;
        st.check(p)?;
        let i = self.require(ids::EXTENDED_ADJUSTABLE_DPI)?;
        dpi_ext::set_parameters(&mut self.ch, i, 0, p)
    }

    // ---- Report rate (0x8060) ---------------------------------------------

    /// Current and supported report rates.
    pub fn report_rate(&mut self) -> Result<ReportRateState> {
        let i = self.require(ids::ADJUSTABLE_REPORT_RATE)?;
        let periods = report_rate::supported_periods(&mut self.ch, i)?;
        let cur = report_rate::get_period(&mut self.ch, i)?;
        Ok(ReportRateState {
            current_hz: report_rate::ms_to_hz(cur),
            supported_hz: periods.into_iter().map(report_rate::ms_to_hz).collect(),
        })
    }

    /// Sets the report rate in Hz (must be supported).
    pub fn set_report_rate(&mut self, hz: u32) -> Result<()> {
        let i = self.require(ids::ADJUSTABLE_REPORT_RATE)?;
        let ms = report_rate::hz_to_ms(hz)?;
        if !report_rate::supported_periods(&mut self.ch, i)?.contains(&ms) {
            return Err(Error::InvalidArgument(format!("{hz} Hz not supported")));
        }
        report_rate::set_period(&mut self.ch, i, ms)
    }

    // ---- Extended report rate (0x8061) -------------------------------------

    /// Gaming wireless report rate (0x8061): rate kept for the wireless
    /// connection and the rates the device supports on it. `None` when the
    /// device has no wireless rates.
    pub fn wireless_report_rate(&mut self) -> Result<Option<ReportRateState>> {
        let i = self.require(ids::EXTENDED_REPORT_RATE)?;
        let supported_hz = ext_report_rate::capabilities(&mut self.ch, i, ConnectionType::Wireless)?;
        if supported_hz.is_empty() {
            return Ok(None);
        }
        let current_hz = ext_report_rate::get_rate(&mut self.ch, i, ConnectionType::Wireless)?;
        Ok(Some(ReportRateState { current_hz, supported_hz }))
    }

    /// Rates usable on the connection in use now (0x8061 fn 1; a receiver
    /// may carry fewer rates than the device supports).
    pub fn actual_report_rates(&mut self) -> Result<Vec<u32>> {
        let i = self.require(ids::EXTENDED_REPORT_RATE)?;
        ext_report_rate::actual_rates(&mut self.ch, i)
    }

    /// Sets the wireless report rate (0x8061). The device applies a rate to
    /// the connection in use, so this fails unless the device is reached
    /// through a receiver, and for a rate not usable on that link.
    pub fn set_wireless_report_rate(&mut self, hz: u32) -> Result<()> {
        let i = self.require(ids::EXTENDED_REPORT_RATE)?;
        if !self.identity.wireless_link() {
            return Err(Error::InvalidArgument("not connected through a receiver".into()));
        }
        if !ext_report_rate::actual_rates(&mut self.ch, i)?.contains(&hz) {
            return Err(Error::InvalidArgument(format!("{hz} Hz not supported on this link")));
        }
        ext_report_rate::set_rate(&mut self.ch, i, hz)
    }

    // ---- Lighting (0x8070) -------------------------------------------------

    fn led_tables(&mut self) -> Result<&LedTables> {
        if self.led.is_none() {
            let i = self.require(ids::COLOR_LED_EFFECTS)?;
            let info = color_led::info(&mut self.ch, i)?;
            let mut zones = Vec::new();
            for z in 0..info.zone_count {
                let zi = color_led::zone_info(&mut self.ch, i, z)?;
                let effects = (0..zi.effect_count)
                    .map(|e| color_led::effect_info(&mut self.ch, i, z, e))
                    .collect::<Result<Vec<_>>>()?;
                zones.push((zi, effects));
            }
            self.led = Some((info, zones));
        }
        self.led
            .as_ref()
            .ok_or(Error::FeatureNotSupported(ids::COLOR_LED_EFFECTS))
    }

    /// The battery feature of the device, newest first (0x1004, 0x1000,
    /// 0x1001); `None` for wired-only devices.
    pub fn battery_feature(&self) -> Option<u16> {
        [ids::UNIFIED_BATTERY, ids::BATTERY_STATUS, ids::BATTERY_VOLTAGE].into_iter().find(|f| self.has_feature(*f))
    }

    /// Battery reading (`None` without a battery feature).
    pub fn battery(&mut self) -> Result<Option<crate::features::battery::Battery>> {
        let Some(f) = self.battery_feature() else { return Ok(None) };
        let i = self.require(f)?;
        crate::features::battery::read(&mut self.ch, f, i).map(Some)
    }

    /// The HeadsetControl model of this product id (see
    /// [`crate::features::headset`]), `None` for other devices.
    pub fn headset(&self) -> Option<&'static crate::features::headset::Model> {
        crate::features::headset::model(self.identity.pid)
    }

    /// Sets the sidetone of a [`Self::headset`] to `level` (device units,
    /// `0..=max`); returns the level the headset echoed.
    pub fn set_sidetone(&mut self, level: u8) -> Result<u8> {
        let s = self
            .headset()
            .and_then(|m| m.sidetone)
            .ok_or_else(|| Error::InvalidArgument("no published sidetone command for this device".into()))?;
        crate::features::headset::set_sidetone(&mut self.ch, s, level)
    }

    /// Whether the DPI-level LEDs stay lit (0x1300 NV config `AlwaysOn`)
    /// rather than lighting on a DPI change only. `None`: no such LEDs.
    pub fn dpi_leds_always_on(&mut self) -> Result<Option<bool>> {
        let i = self.require(ids::LED_SW_CONTROL)?;
        let Some(led) = crate::features::led_sw::dpi_led(&mut self.ch, i)? else { return Ok(None) };
        let mode = crate::features::led_sw::nv_config(&mut self.ch, i, led)?;
        Ok(Some(mode == crate::features::led_sw::nv::ALWAYS_ON))
    }

    /// Keeps the DPI-level LEDs lit (`true`) or lights them on a DPI
    /// change only, as G HUB's "DPI always on" does. Stored by the device.
    pub fn set_dpi_leds_always_on(&mut self, on: bool) -> Result<()> {
        use crate::features::led_sw::{self, nv};
        let i = self.require(ids::LED_SW_CONTROL)?;
        let led = led_sw::dpi_led(&mut self.ch, i)?.ok_or(Error::FeatureNotSupported(ids::LED_SW_CONTROL))?;
        led_sw::set_nv_config(&mut self.ch, i, led, if on { nv::ALWAYS_ON } else { nv::ON_THEN_OFF })
    }

    // ---- keyboard (0x40A0 / 0x40A2 / 0x40A3, 0x4521) ---------------------

    /// The Fn inversion feature of a keyboard (0x40A2 first), with its index.
    fn fn_inversion_feature(&self) -> Result<(fn_inversion::Variant, u8)> {
        let v = fn_inversion::variant_in(|id| self.has_feature(id))?;
        Ok((v, self.require(v.feature())?))
    }

    /// Host to address with 0x40A3 (its current host).
    fn fn_inversion_host(&mut self, v: fn_inversion::Variant) -> u8 {
        if v != fn_inversion::Variant::MultiHost {
            return fn_inversion::CURRENT_HOST;
        }
        let hosts = self.feature_index(ids::HOSTS_INFO);
        fn_inversion::current_host(&mut self.ch, hosts)
    }

    /// Fn inversion state (F-ASG-20).
    pub fn fn_inversion(&mut self) -> Result<fn_inversion::FnInversion> {
        let (v, i) = self.fn_inversion_feature()?;
        let host = self.fn_inversion_host(v);
        fn_inversion::get(&mut self.ch, i, v, host)
    }

    /// Sets the Fn inversion (F-ASG-20) and reads it back.
    pub fn set_fn_inversion(&mut self, inverted: bool) -> Result<fn_inversion::FnInversion> {
        let (v, i) = self.fn_inversion_feature()?;
        let host = self.fn_inversion_host(v);
        fn_inversion::set(&mut self.ch, i, v, host, inverted)?;
        fn_inversion::get(&mut self.ch, i, v, host)
    }

    /// `(disableable, disabled)` key bitmaps of 0x4521 (F-ASG-19).
    pub fn disabled_keys(&mut self) -> Result<(u8, u8)> {
        let i = self.require(ids::KEYBOARD_DISABLE_KEYS)?;
        let caps = disable_keys::capabilities(&mut self.ch, i)?;
        Ok((caps, disable_keys::disabled(&mut self.ch, i)?))
    }

    /// Disables exactly the keys of `mask` (0x4521, F-ASG-19); a key the
    /// keyboard cannot disable is refused before any write. Returns the
    /// bitmap read back.
    pub fn set_disabled_keys(&mut self, mask: u8) -> Result<u8> {
        let i = self.require(ids::KEYBOARD_DISABLE_KEYS)?;
        let caps = disable_keys::capabilities(&mut self.ch, i)?;
        if mask & !caps != 0 {
            return Err(Error::InvalidArgument(format!("keys 0x{:02X} cannot be disabled", mask & !caps)));
        }
        disable_keys::set_disabled(&mut self.ch, i, mask)?;
        disable_keys::disabled(&mut self.ch, i)
    }

    // ---- racing wheels (0x8123) ---------------------------------------------

    /// Effect slots, operating range and gain of a wheel (0x8123, F-WHL-01).
    pub fn force_feedback(&mut self) -> Result<force_feedback::State> {
        let i = self.require(ids::FORCE_FEEDBACK)?;
        force_feedback::probe(&mut self.ch, i)
    }

    /// Index of 0x8123 on a wheel the kernel drives with it
    /// ([`force_feedback::KERNEL_PIDS`]): nothing is written to another.
    fn require_wheel(&self) -> Result<u8> {
        let i = self.require(ids::FORCE_FEEDBACK)?;
        if !force_feedback::supported_pid(self.identity.pid) {
            return Err(Error::FeatureNotSupported(ids::FORCE_FEEDBACK));
        }
        Ok(i)
    }

    /// Sets the operating range (degrees, clamped to 180–900 as the Linux
    /// driver does); returns the range read back.
    pub fn set_wheel_range(&mut self, degrees: u16) -> Result<u16> {
        let i = self.require_wheel()?;
        force_feedback::set_range(&mut self.ch, i, degrees)
    }

    /// Sets the global force-feedback gain (`0xFFFF` = full).
    pub fn set_wheel_gain(&mut self, gain: u16) -> Result<()> {
        let i = self.require_wheel()?;
        force_feedback::set_gain(&mut self.ch, i, gain)
    }

    /// Sets the centering spring, reusing the slot of the previous one;
    /// `magnitude` 0 frees that slot (nothing is downloaded for no force).
    pub fn set_wheel_autocenter(&mut self, magnitude: u16) -> Result<()> {
        let i = self.require_wheel()?;
        if magnitude == 0 {
            return self.drop_wheel_autocenter(i);
        }
        self.autocenter_slot = force_feedback::set_autocenter(&mut self.ch, i, self.autocenter_slot, magnitude)?;
        Ok(())
    }

    /// Destroys the centering spring, if one is held. The slot is
    /// forgotten even when refused (a wheel reset since no longer has it).
    fn drop_wheel_autocenter(&mut self, i: u8) -> Result<()> {
        match std::mem::take(&mut self.autocenter_slot) {
            0 => Ok(()),
            slot => force_feedback::destroy_effect(&mut self.ch, i, slot),
        }
    }

    // ---- hosts (0x1814 / 0x1815) ------------------------------------------

    /// Host count, host in use and host slots of a multi-host device
    /// (F-PAI-05): 0x1815 HostsInfo, else 0x1814 ChangeHost (no slots).
    pub fn hosts(&mut self) -> Result<(hosts::Summary, Vec<hosts::Host>)> {
        if let Some(i) = self.feature_index(ids::HOSTS_INFO) {
            let s = hosts::summary(&mut self.ch, i)?;
            let names = s.capabilities & hosts::caps::NAMES != 0;
            let list = (0..s.count)
                .map(|h| hosts::host(&mut self.ch, i, h, names))
                .collect::<Result<Vec<_>>>()?;
            return Ok((s, list));
        }
        let i = self.require(ids::CHANGE_HOST)?;
        Ok((hosts::change_host_summary(&mut self.ch, i)?, Vec::new()))
    }

    /// 0x1815 capability mask ([`hosts::caps`]).
    pub fn host_capabilities(&mut self) -> Result<u8> {
        let i = self.require(ids::HOSTS_INFO)?;
        Ok(hosts::summary(&mut self.ch, i)?.capabilities)
    }

    /// Forgets the host paired in slot `host` (F-PAI-05). Refused before
    /// any write for the host in use, a slot out of range or a device that
    /// does not announce host removal ([`hosts::caps::DELETE`]).
    pub fn delete_host(&mut self, host: u8) -> Result<()> {
        let i = self.require(ids::HOSTS_INFO)?;
        let s = hosts::summary(&mut self.ch, i)?;
        if s.capabilities & hosts::caps::DELETE == 0 {
            return Err(Error::Unsafe("the device does not announce host removal".into()));
        }
        if host >= s.count {
            return Err(Error::InvalidArgument(format!("no host slot {host}")));
        }
        if host == s.current {
            return Err(Error::InvalidArgument("the host in use cannot be forgotten".into()));
        }
        hosts::delete(&mut self.ch, i, host)
    }

    /// LED zones with capabilities and current effect (see [`EffectSource`]).
    pub fn lighting_zones(&mut self) -> Result<Vec<LightingZone>> {
        let i = self.require(ids::COLOR_LED_EFFECTS)?;
        let (info, zones) = self.led_tables()?.clone();
        let mut onboard_leds: Option<Option<[LedEffect; 2]>> = None;
        let mut out = Vec::with_capacity(zones.len());
        for (zi, effects) in zones {
            let mut current = None;
            let mut current_raw = None;
            if self.zone_effect_readable != Some(false) {
                match color_led::get_zone_effect(&mut self.ch, i, zi.index) {
                    Ok((eidx, params)) => {
                        self.zone_effect_readable = Some(true);
                        if let Some(id) = effects
                            .get(usize::from(eidx))
                            .and_then(|e| u8::try_from(e.effect_id).ok())
                        {
                            current_raw = Some((id, params));
                            current = Some((LedEffect::decode(id, &params), EffectSource::Device));
                        }
                    }
                    Err(Error::Hidpp20 {
                        code: Hidpp20ErrorCode::InvalidFunctionId | Hidpp20ErrorCode::Unsupported,
                        ..
                    }) => self.zone_effect_readable = Some(false),
                    Err(e) => tracing::debug!(
                        "getZoneEffect({}) failed (advertised: {}): {e}",
                        zi.index,
                        info.can_read_effect()
                    ),
                }
            }
            if current.is_none() {
                current = self
                    .led_cache
                    .get(&zi.index)
                    .map(|e| (*e, EffectSource::SetByHost));
            }
            if current.is_none() {
                let leds = match onboard_leds {
                    Some(l) => l,
                    None => {
                        let l = self.active_onboard_leds();
                        onboard_leds = Some(l);
                        l
                    }
                };
                current = leds
                    .and_then(|l| l.get(usize::from(zi.index)).copied())
                    .map(|e| (e, EffectSource::OnboardProfile));
            }
            out.push(LightingZone {
                index: zi.index,
                location: zi.location,
                effects,
                current: current.map(|c| c.0),
                current_source: current.map(|c| c.1),
                current_raw,
            });
        }
        Ok(out)
    }

    /// LEDs of the active onboard profile when the device runs in onboard mode.
    fn active_onboard_leds(&mut self) -> Option<[LedEffect; 2]> {
        let i = self.feature_index(ids::ONBOARD_PROFILES)?;
        if onboard::get_mode(&mut self.ch, i).ok()? != OnboardMode::Onboard {
            return None;
        }
        let active = onboard::get_current_profile(&mut self.ch, i).ok()?;
        let desc = onboard::description(&mut self.ch, i).ok()?;
        let is_rom = active > onboard::ROM_BASE
            && active <= onboard::ROM_BASE + u16::from(desc.profile_count_oob);
        if !desc.is_user_profile_sector(active) && !is_rom {
            return None;
        }
        let data = onboard::read_sector(&mut self.ch, i, active, desc.sector_size).ok()?;
        let p = if is_rom {
            OnboardProfile::parse_unchecked(&data).ok()?
        } else {
            OnboardProfile::parse(&data).ok()?
        };
        Some(p.leds)
    }

    /// Applies an effect to a zone (`persist`: also store it in flash).
    pub fn set_zone_effect(&mut self, zone: u8, effect: &LedEffect, persist: bool) -> Result<()> {
        let i = self.require(ids::COLOR_LED_EFFECTS)?;
        let (_, zones) = self.led_tables()?;
        let (_, effects) = zones
            .iter()
            .find(|(z, _)| z.index == zone)
            .ok_or_else(|| Error::InvalidArgument(format!("no LED zone {zone}")))?;
        let want = u16::from(effect.effect_id());
        let eidx = effects
            .iter()
            .find(|e| e.effect_id == want)
            .map(|e| e.index)
            .ok_or_else(|| {
                Error::InvalidArgument(format!("effect 0x{want:02X} not supported by zone {zone}"))
            })?;
        color_led::set_zone_effect(&mut self.ch, i, zone, eidx, &effect.params(), persist)?;
        self.led_cache.insert(zone, *effect);
        Ok(())
    }

    /// Turns every LED zone off (not persisted) and returns what each zone
    /// showed (raw when the device reads it back, else the last effect
    /// written) for [`Self::restore_lights`] (F-LGT-14).
    pub fn lights_off(&mut self) -> Result<Vec<SavedZone>> {
        let saved = self.save_lights()?;
        for z in &saved {
            self.set_zone_effect(z.zone, &LedEffect::Off, false)?;
        }
        Ok(saved)
    }

    /// What every LED zone shows now, for [`Self::restore_lights`].
    pub fn save_lights(&mut self) -> Result<Vec<SavedZone>> {
        Ok(self
            .lighting_zones()?
            .iter()
            .map(|z| SavedZone { zone: z.index, raw: z.current_raw, effect: z.current })
            .collect())
    }

    /// Puts back the zone effects saved by [`Self::lights_off`].
    pub fn restore_lights(&mut self, saved: &[SavedZone]) -> Result<()> {
        for z in saved {
            match (z.raw, z.effect) {
                (Some((id, params)), _) => self.set_zone_effect_raw(z.zone, id, &params, false)?,
                (None, Some(effect)) => self.set_zone_effect(z.zone, &effect, false)?,
                (None, None) => {}
            }
        }
        Ok(())
    }

    /// Low-level variant: effect *id* + raw parameters (e.g. a Fixed colour
    /// with an explicit [`color_led::ramp`] byte, as G HUB sends).
    pub fn set_zone_effect_raw(
        &mut self,
        zone: u8,
        effect_id: u8,
        params: &[u8; 10],
        persist: bool,
    ) -> Result<()> {
        let i = self.require(ids::COLOR_LED_EFFECTS)?;
        let (_, zones) = self.led_tables()?;
        let eidx = zones
            .iter()
            .find(|(z, _)| z.index == zone)
            .and_then(|(_, effects)| effects.iter().find(|e| e.effect_id == u16::from(effect_id)))
            .map(|e| e.index)
            .ok_or_else(|| {
                Error::InvalidArgument(format!(
                    "effect 0x{effect_id:02X} not supported by zone {zone}"
                ))
            })?;
        color_led::set_zone_effect(&mut self.ch, i, zone, eidx, params, persist)?;
        self.led_cache
            .insert(zone, LedEffect::decode(effect_id, params));
        Ok(())
    }

    // ---- Onboard profiles (0x8100) ------------------------------------------

    /// Onboard memory description.
    pub fn onboard_description(&mut self) -> Result<OnboardDescription> {
        let i = self.require(ids::ONBOARD_PROFILES)?;
        onboard::description(&mut self.ch, i)
    }

    /// Onboard / host mode.
    pub fn onboard_mode(&mut self) -> Result<OnboardMode> {
        let i = self.require(ids::ONBOARD_PROFILES)?;
        onboard::get_mode(&mut self.ch, i)
    }

    /// Switches onboard / host mode.
    pub fn set_onboard_mode(&mut self, mode: OnboardMode) -> Result<()> {
        let i = self.require(ids::ONBOARD_PROFILES)?;
        onboard::set_mode(&mut self.ch, i, mode)
    }

    /// Active onboard profile id (`0x0001..` user, `0x0101..` ROM).
    pub fn current_profile(&mut self) -> Result<u16> {
        let i = self.require(ids::ONBOARD_PROFILES)?;
        onboard::get_current_profile(&mut self.ch, i)
    }

    /// Activates an onboard profile.
    pub fn set_current_profile(&mut self, profile: u16) -> Result<()> {
        let i = self.require(ids::ONBOARD_PROFILES)?;
        onboard::set_current_profile(&mut self.ch, i, profile)
    }

    /// Reads all onboard profiles (read-only).
    pub fn read_onboard_profiles(&mut self) -> Result<OnboardProfiles> {
        let i = self.require(ids::ONBOARD_PROFILES)?;
        onboard::read_all(&mut self.ch, i)
    }

    /// Writes a profile into a *user* sector (never sector 0 / ROM). The
    /// sector is serialized with a fresh CRC and validated before writing.
    pub fn write_onboard_profile(&mut self, sector: u16, profile: &OnboardProfile) -> Result<()> {
        let i = self.require(ids::ONBOARD_PROFILES)?;
        let desc = onboard::description(&mut self.ch, i)?;
        if !desc.is_supported_layout() {
            return Err(Error::Unsafe("unsupported onboard memory layout".into()));
        }
        if !desc.is_user_profile_sector(sector) {
            return Err(Error::Unsafe(format!(
                "sector 0x{sector:04X} is not a user profile sector"
            )));
        }
        let data = profile.to_sector(usize::from(desc.sector_size))?;
        onboard::write_sector(
            &mut self.ch,
            i,
            &desc,
            sector,
            &data,
            WriteOptions::default(),
        )
    }

    /// Factory reset of the onboard memory (F-DEV-06, G HUB's
    /// `/onboard_profiles/<id>/restore_defaults`): every user profile sector
    /// gets its ROM ("out of the box") profile back, the directory lists the
    /// user sectors enabled (as read from a G502 HERO out of the box), and
    /// profile 1 becomes current. Only ROM data that parses is written; each
    /// write goes through [`onboard::write_sector`]'s checks. Macro sectors
    /// are left alone (no profile points at them any more).
    pub fn restore_onboard_defaults(&mut self) -> Result<()> {
        let i = self.require(ids::ONBOARD_PROFILES)?;
        let desc = onboard::description(&mut self.ch, i)?;
        if !desc.is_supported_layout() {
            return Err(Error::Unsafe("unsupported onboard memory layout".into()));
        }
        let size = desc.sector_size;
        let rom_count = u16::from(desc.profile_count_oob.max(1));
        let sectors: Vec<u16> = (1..=u16::from(desc.profile_count)).filter(|s| desc.is_user_profile_sector(*s)).collect();
        if sectors.is_empty() {
            return Err(Error::Unsafe("no user profile sector".into()));
        }
        // Read every ROM profile first: nothing is written if one is unreadable.
        let mut images = Vec::with_capacity(sectors.len());
        for (n, sector) in sectors.iter().enumerate() {
            let n = u16::try_from(n).unwrap_or(0);
            let rom = onboard::ROM_BASE + 1 + n.min(rom_count - 1);
            let raw = onboard::read_sector(&mut self.ch, i, rom, size)?;
            let profile = OnboardProfile::parse_unchecked(&raw)?;
            images.push((*sector, profile.to_sector(usize::from(size))?));
        }
        for (sector, data) in &images {
            onboard::write_sector(&mut self.ch, i, &desc, *sector, data, WriteOptions::default())?;
        }
        let dir = ProfileDirectory {
            entries: sectors.iter().map(|s| onboard::DirectoryEntry { sector: *s, enabled: true }).collect(),
        };
        self.write_profile_directory(&dir)?;
        onboard::set_current_profile(&mut self.ch, i, 1)
    }

    /// Includes (`true`) or excludes onboard `slot` (1-based) from the
    /// profile cycle (F-ONB-05, G HUB's `enable_profile` /
    /// `disable_profile`): the directory's flag of that slot changes, the
    /// profiles are untouched. At least one slot stays enabled.
    pub fn set_onboard_slot_enabled(&mut self, slot: u8, enabled: bool) -> Result<()> {
        let all = self.read_onboard_profiles()?;
        if !all.directory_valid {
            return Err(Error::Unsafe("the profile directory is not valid".into()));
        }
        if !all.slots.iter().any(|s| s.slot == slot) {
            return Err(Error::InvalidArgument(format!("no onboard slot {slot}")));
        }
        let entries: Vec<onboard::DirectoryEntry> = all
            .slots
            .iter()
            .map(|s| onboard::DirectoryEntry { sector: s.sector, enabled: if s.slot == slot { enabled } else { s.enabled } })
            .collect();
        if !entries.iter().any(|e| e.enabled) {
            return Err(Error::InvalidArgument("at least one onboard slot stays enabled".into()));
        }
        self.write_profile_directory(&ProfileDirectory { entries })
    }

    /// Renames the profile of onboard `slot` (F-ONB-08): 1 to
    /// [`ONBOARD_NAME_MAX`] characters (the name area holds 24 UTF-16
    /// units); the rest of the profile is written back as read.
    pub fn rename_onboard_profile(&mut self, slot: u8, name: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() || name.encode_utf16().count() > ONBOARD_NAME_MAX {
            return Err(Error::InvalidArgument(format!("onboard profile names have 1 to {ONBOARD_NAME_MAX} characters")));
        }
        let all = self.read_onboard_profiles()?;
        let s = all
            .slots
            .iter()
            .find(|s| s.slot == slot)
            .ok_or_else(|| Error::InvalidArgument(format!("no onboard slot {slot}")))?;
        let mut profile = s.profile.clone();
        profile.name = Some(name.to_owned());
        self.write_onboard_profile(s.sector, &profile)
    }

    /// Puts the factory (ROM) profile back in onboard `slot` only (F-ONB-06,
    /// G HUB's `restore_default_profile`) and enables it; the other slots
    /// are untouched.
    pub fn restore_onboard_default_profile(&mut self, slot: u8) -> Result<()> {
        let i = self.require(ids::ONBOARD_PROFILES)?;
        let desc = onboard::description(&mut self.ch, i)?;
        if !desc.is_supported_layout() {
            return Err(Error::Unsafe("unsupported onboard memory layout".into()));
        }
        let all = self.read_onboard_profiles()?;
        let target = all
            .slots
            .iter()
            .find(|s| s.slot == slot)
            .ok_or_else(|| Error::InvalidArgument(format!("no onboard slot {slot}")))?;
        let rom_count = u16::from(desc.profile_count_oob.max(1));
        let rom = onboard::ROM_BASE + 1 + (u16::from(slot) - 1).min(rom_count - 1);
        let raw = onboard::read_sector(&mut self.ch, i, rom, desc.sector_size)?;
        let profile = OnboardProfile::parse_unchecked(&raw)?;
        self.write_onboard_profile(target.sector, &profile)?;
        if !target.enabled {
            self.set_onboard_slot_enabled(slot, true)?;
        }
        Ok(())
    }

    /// Rewrites the profile directory (sector 0). Explicit opt-in only.
    pub fn write_profile_directory(&mut self, dir: &ProfileDirectory) -> Result<()> {
        let i = self.require(ids::ONBOARD_PROFILES)?;
        let desc = onboard::description(&mut self.ch, i)?;
        let data = dir.to_sector(usize::from(desc.sector_size))?;
        onboard::write_sector(
            &mut self.ch,
            i,
            &desc,
            onboard::DIRECTORY_SECTOR,
            &data,
            WriteOptions {
                allow_directory: true,
                ..WriteOptions::default()
            },
        )
    }

    /// Defragments the profile area of the onboard memory (F-ONB-07, G HUB's
    /// `/onboard_profiles/<id>/defragment`), following
    /// [`onboard::defragment_plan`]: every profile the directory uses is
    /// copied, byte for byte, to contiguous sectors from sector 1, then the
    /// directory is rewritten and the current profile follows its sector.
    /// Every source sector is read and validated before the first write;
    /// each write goes through [`onboard::write_sector`]'s checks.
    /// `progress` receives 0 – 100 as steps complete.
    ///
    /// Not atomic: an interruption between the copies and the directory
    /// write leaves profiles where the old directory does not expect them.
    /// Callers only enable it on the simulator.
    pub fn defragment_onboard_memory(&mut self, progress: &mut dyn FnMut(u8)) -> Result<onboard::DefragReport> {
        let i = self.require(ids::ONBOARD_PROFILES)?;
        let desc = onboard::description(&mut self.ch, i)?;
        if !desc.is_supported_layout() {
            return Err(Error::Unsafe("unsupported onboard memory layout".into()));
        }
        progress(0);
        let raw = onboard::read_sector(&mut self.ch, i, onboard::DIRECTORY_SECTOR, desc.sector_size)?;
        let dir = ProfileDirectory::parse(&raw)
            .map_err(|_| Error::Unsafe("the profile directory is not valid".into()))?;
        let (moves, new_dir) = onboard::defragment_plan(&desc, &dir)?;
        if moves.is_empty() {
            progress(100);
            return Ok(onboard::DefragReport { moves, current: None });
        }
        let mut images = Vec::with_capacity(moves.len());
        for m in &moves {
            let data = onboard::read_sector(&mut self.ch, i, m.from, desc.sector_size)?;
            onboard::check_write(&desc, m.to, &data, WriteOptions::default())?;
            images.push(data);
        }
        // Copies, the directory, then the current profile.
        let steps = moves.len() + 2;
        let mut done = 0usize;
        let mut step = || {
            done += 1;
            progress(u8::try_from(done * 100 / steps).unwrap_or(100));
        };
        for (m, data) in moves.iter().zip(&images) {
            onboard::write_sector(&mut self.ch, i, &desc, m.to, data, WriteOptions::default())?;
            step();
        }
        self.write_profile_directory(&new_dir)?;
        step();
        // In host mode the device reports profile 0: nothing to follow.
        let before = onboard::get_current_profile(&mut self.ch, i)?;
        let after = dir
            .entries
            .iter()
            .position(|e| e.sector == before)
            .and_then(|n| u16::try_from(n + 1).ok());
        let current = match after {
            Some(after) if after != before => {
                onboard::set_current_profile(&mut self.ch, i, after)?;
                Some((before, after))
            }
            _ => None,
        };
        step();
        Ok(onboard::DefragReport { moves, current })
    }

    /// Reads and decodes an onboard macro (read-only).
    pub fn read_macro(
        &mut self,
        sector: u16,
        offset: u16,
    ) -> Result<Vec<onboard::macros::MacroItem>> {
        let i = self.require(ids::ONBOARD_PROFILES)?;
        let desc = onboard::description(&mut self.ch, i)?;
        onboard::macros::read_macro(&mut self.ch, i, desc.sector_size, sector, offset)
    }

    // ---- Button spy (0x8110) -----------------------------------------------

    /// Number of buttons reported by 0x8110.
    pub fn spy_button_count(&mut self) -> Result<u8> {
        let i = self.require(ids::MOUSE_BUTTON_SPY)?;
        button_spy::button_count(&mut self.ch, i)
    }

    /// Starts (`true`) or stops the 0x8110 button events.
    pub fn set_button_spy(&mut self, on: bool) -> Result<()> {
        let i = self.require(ids::MOUSE_BUTTON_SPY)?;
        if on {
            button_spy::start(&mut self.ch, i)
        } else {
            button_spy::stop(&mut self.ch, i)
        }
    }

    /// Current 0x8110 button mapping.
    pub fn button_mapping(&mut self) -> Result<ButtonMapping> {
        let i = self.require(ids::MOUSE_BUTTON_SPY)?;
        button_spy::get_mapping(&mut self.ch, i)
    }

    /// Writes the 0x8110 button mapping (volatile; effective in host mode).
    pub fn set_button_mapping(&mut self, mapping: &ButtonMapping) -> Result<()> {
        let i = self.require(ids::MOUSE_BUTTON_SPY)?;
        button_spy::set_mapping(&mut self.ch, i, mapping)
    }

    /// Opens a [`NotificationListener`] on a second handle of the device,
    /// to be moved to the thread that waits for events.
    pub fn notification_listener(&self) -> Result<NotificationListener> {
        Ok(NotificationListener::new(
            self.ch.open_listener()?,
            self.ch.device_index(),
            self.feature_index(ids::MOUSE_BUTTON_SPY),
        ))
    }

    // ---- Controls (0x1B04) -------------------------------------------------

    /// Enumerates reprogrammable controls (best effort).
    pub fn controls(&mut self) -> Result<Vec<ControlInfo>> {
        let i = self.require(ids::REPROG_CONTROLS_V4)?;
        reprog::all(&mut self.ch, i)
    }
}
