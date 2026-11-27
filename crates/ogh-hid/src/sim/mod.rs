//! In-memory emulator of a Logitech G502 HERO (046d:c08b) speaking HID++ 2.0.
//!
//! Used by the tests and by the UI "demo mode" (open [`SIM_G502_PATH`]). The
//! emulator implements the same wire protocol as the real mouse for the
//! features handled by this crate, with realistic state (DPI, report rate,
//! LED zones, onboard memory with directory / user / ROM sectors, CRCs).
//!
//! **Provenance of the simulated values.** Protocol behaviour follows the
//! public HID++ 2.0 documents and libratbag/Solaar. The initial state mirrors
//! a read-only probe of the user's real G502 HERO (firmware U1 27.03.B0010,
//! see `docs/evidence/g502-probe.md`): feature table (19 entries, order,
//! versions, flags), protocol 4.2, firmware strings, DPI 800 / default 1000,
//! report rates, zone effect ids `[00, 01, 0A, 03]`, onboard memory geometry
//! (model 1, profile format 2, macro format 1, 5 + 5 ROM profiles, 11 buttons,
//! 16 × 256-byte sectors), host mode, and the decoded contents of user slots
//! 1–5, the two macros of sector 6, and the host-mode zone effect (Fixed
//! #2D7D99, ramp "no") returned by `getZoneEffect` — which the device answers
//! although its 0x8070 ext caps are 0. Still *invented*: bytes the probe does
//! not print (G-Shift layer, alternate LEDs, timeouts, profile colour, macro
//! padding) and the ROM profiles.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;
use std::time::Instant;

use crate::error::{Hidpp20ErrorCode, Result};
use crate::features::color_led::{effect_id, LedEffect, Rgb};
use crate::features::dpi::{DpiList, DpiListEntry};
use crate::features::dpi_ext::{self, DpiParameters, ExtDpiCapabilities, SensorDpiParameters};
use crate::features::ids;
use crate::features::onboard::profile::{special, ButtonBinding, OnboardProfile};
use crate::features::onboard::{
    DirectoryEntry, OnboardDescription, ProfileDirectory, DIRECTORY_SECTOR, ROM_BASE,
};
use crate::features::reprog::ControlInfo;
use crate::hidpp::report::{Report, ReportKind, DEVICE_INDEX_WIRED, FEATURE_INDEX_ERROR_V20};
use crate::transport::{DeviceInfo, Transport, HIDPP_USAGE_LONG, HIDPP_USAGE_PAGE, LOGITECH_VID};

/// Pseudo path opening a fresh simulated G502 HERO via [`crate::transport::open`].
pub const SIM_G502_PATH: &str = "sim:g502-hero";
/// USB product id of the G502 HERO.
pub const G502_HERO_PID: u16 = 0xC08B;
/// Product id of [`SimDevice::keyboard`]. Not a real product: no known
/// keyboard is described, the agent builds a generic description.
pub const SIM_KEYBOARD_PID: u16 = 0xC3FF;
/// USB product id of [`SimDevice::wheel`], the G920 Driving Force for
/// Xbox (`USB_DEVICE_ID_LOGITECH_G920_WHEEL` of the Linux kernel).
pub const SIM_WHEEL_PID: u16 = 0xC262;

/// Enumeration entry describing the simulated device.
pub fn sim_device_info() -> DeviceInfo {
    DeviceInfo {
        vid: LOGITECH_VID,
        pid: G502_HERO_PID,
        interface: 1,
        usage_page: HIDPP_USAGE_PAGE,
        usage: HIDPP_USAGE_LONG,
        path: SIM_G502_PATH.to_string(),
        product: Some("G502 HERO Gaming Mouse (simulated)".to_string()),
        serial: None,
        bluetooth: false,
    }
}

type HResult<T> = std::result::Result<T, Hidpp20ErrorCode>;

/// A LED zone of the emulator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimZone {
    pub location: u16,
    /// Effect ids, in index order.
    pub effects: Vec<u16>,
    pub effect_index: u8,
    pub params: [u8; 10],
    /// Last effect written with the persistence flag.
    pub persisted: Option<(u8, [u8; 10])>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct WriteSession {
    sector: u16,
    offset: u16,
    count: u16,
    buf: Vec<u8>,
}

/// 0x2202 part of the emulator (Y DPI, LOD, capabilities).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimDpiExt {
    pub capabilities: ExtDpiCapabilities,
    pub dpi_y: u16,
    pub default_y: u16,
    /// Wire value (0 low … 2 high).
    pub lod: u8,
}

/// 0x8123 ForceFeedback state of [`SimDevice::wheel`] (see
/// [`crate::features::force_feedback`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimWheel {
    /// Effect slots announced by `getInfo` (HYPOTHESIS: 16; the kernel
    /// reads the count, its value for the G920 is not published).
    pub slots: u8,
    /// Operating range in degrees.
    pub range: u16,
    pub gain: u16,
    pub boost: u16,
    /// Slots in use (bit *n* = slot *n* + 1).
    pub used: u32,
    /// Slot and magnitude of the autostarted spring (the centering force).
    pub autocenter: Option<(u8, u16)>,
}

impl Default for SimWheel {
    fn default() -> Self {
        Self { slots: 16, range: 900, gain: 0xFFFF, boost: 0, used: 0, autocenter: None }
    }
}

/// Emulated device state. Fields are public so tests / the demo UI can inspect
/// and tweak them through a [`SimHandle`].
#[derive(Debug, Clone)]
pub struct SimDevice {
    pub device_index: u8,
    pub protocol: (u8, u8),
    pub name: String,
    pub kind: u8,
    /// Feature table `(id, flags, version)`, index = position.
    pub features: Vec<(u16, u8, u8)>,
    pub dpi: u16,
    pub default_dpi: u16,
    pub dpi_list: DpiList,
    /// 0x2202 state ([`SimDevice::with_extended_dpi`]); X is [`SimDevice::dpi`]
    /// and both directions use [`SimDevice::dpi_list`].
    pub dpi_ext: Option<SimDpiExt>,
    pub report_period_ms: u8,
    pub report_bitmap: u8,
    /// 0x8061: rate masks `[wired, wireless]` (bit *n* = 125 Hz << *n*).
    pub ext_rate_masks: [u8; 2],
    /// 0x8061: rate code kept per connection `[wired, wireless]`.
    pub ext_rate_codes: [u8; 2],
    /// 0x8061: rates the receiver carries (mask), when it carries fewer
    /// than the device supports (a 1 kHz receiver with a 2 kHz mouse).
    pub receiver_rate_mask: Option<u8>,
    pub led_nv_caps: u16,
    pub led_ext_caps: u16,
    /// Whether `getZoneEffect` (0x8070 fn 14) answers.
    pub zone_effect_readable: bool,
    pub zones: Vec<SimZone>,
    /// 0x1300 LEDs: `(getLedInfo reply, state mode, NV config)`, as read
    /// on the real G502 HERO (LED 0: the DPI LEDs, NV caps 0x07, NV 0x04
    /// OnThenOff; LED 1: no NV config).
    pub sw_leds: Vec<([u8; 6], u8, u8)>,
    /// 0x1004 battery `(state of charge %, charging status)` of a wireless
    /// variant ([`SimDevice::with_unified_battery`]); `None`: wired.
    pub battery: Option<(u8, u8)>,
    /// Product id in the firmware entries (the wireless id when paired).
    pub transport_pid: u16,
    /// Reached over Bluetooth ([`SimDevice::over_bluetooth`]).
    pub bluetooth: bool,
    pub onboard: OnboardDescription,
    pub onboard_mode: u8,
    pub current_profile: u16,
    pub current_dpi_index: u8,
    /// Onboard memory, by sector.
    pub memory: BTreeMap<u16, Vec<u8>>,
    /// Sectors committed by `memoryWriteEnd`, in order.
    pub write_log: Vec<u16>,
    pub controls: Vec<ControlInfo>,
    /// Answer the next request with this HID++ 2.0 error.
    pub inject_error: Option<Hidpp20ErrorCode>,
    /// Emit an unrelated notification + a stale reply before each reply.
    pub noisy: bool,
    /// Behave like a HID++ 1.0 device (answer everything with `0x8F`).
    pub hidpp10_only: bool,
    /// Never answer.
    pub silent: bool,
    /// Number of requests received.
    pub request_count: u64,
    /// 0x8110: button events are being sent.
    pub spy_active: bool,
    /// 0x8110: mapping code of each physical button (`0` = no HID report).
    pub button_mapping: [u8; 16],
    /// Physical buttons currently held (bit *n* = button *n*).
    pub buttons: u16,
    /// USB product id announced on enumeration (`None`: the G502 HERO's).
    pub usb_pid: Option<u16>,
    /// 0x40A0 / 0x40A2 / 0x40A3: special functions without Fn.
    pub fn_inverted: bool,
    /// 0x40A2 / 0x40A3: factory Fn inversion.
    pub fn_inverted_default: bool,
    /// 0x1814 / 0x1815 / 0x40A3: host in use.
    pub host_index: u8,
    /// 0x1815 capability mask ([`crate::features::hosts::caps`]).
    pub host_caps: u8,
    /// 0x1815 host slots `(paired, bus type byte, name)`; empty: three
    /// unnamed slots ([`SimDevice::with_hosts`]).
    pub hosts: Vec<(bool, u8, String)>,
    /// 0x4521: keys that can be disabled (bitmap).
    pub disable_caps: u8,
    /// 0x4521: keys disabled now (bitmap).
    pub disabled_keys: u8,
    /// Headset sidetone level at the fixed index of
    /// [`crate::features::headset`] ([`SimDevice::g535`]); `None`: not a
    /// headset.
    pub headset_sidetone: Option<u8>,
    /// 0x8123 state ([`SimDevice::wheel`]).
    pub wheel: Option<SimWheel>,
    write: Option<WriteSession>,
    /// Input reports waiting to be read by the host.
    outbox: VecDeque<Vec<u8>>,
    /// Queues of the notification listeners (`None` = closed slot).
    listeners: Vec<Option<VecDeque<Vec<u8>>>>,
    /// The main transport was dropped (device "unplugged").
    closed: bool,
}

/// Reports a listener can queue before the oldest are dropped (the kernel
/// hidraw buffer holds 64).
const LISTENER_QUEUE: usize = 64;

/// "No action" special binding as stored by G HUB (`90 00 FF 00`).
const NA: ButtonBinding = ButtonBinding::Special {
    function: special::NO_ACTION,
    data: 0,
};

const fn sp(function: u8, data: u8) -> ButtonBinding {
    ButtonBinding::Special { function, data }
}

const fn mb(mask: u16) -> ButtonBinding {
    ButtonBinding::MouseButtons(mask)
}

/// Default G HUB layout seen in slots 4–5 of the real device.
const FACTORY_BUTTONS: [ButtonBinding; 11] = [
    mb(0x01),
    mb(0x02),
    mb(0x04),
    mb(0x08),
    mb(0x10),
    sp(special::SHIFT_DPI, 0xFF),
    sp(special::PREV_DPI, 0xFF),
    sp(special::NEXT_DPI, 0xFF),
    sp(special::CYCLE_PROFILE, 0xFF),
    sp(special::TILT_RIGHT, 0xFF),
    sp(special::TILT_LEFT, 0xFF),
];

fn observed_profile(
    name: Option<&str>,
    buttons: [ButtonBinding; 11],
    led: LedEffect,
) -> OnboardProfile {
    let mut p = OnboardProfile::blank();
    p.report_rate_ms = 1;
    p.default_dpi_index = 0;
    p.shift_dpi_index = 0;
    p.dpi = [800, 0, 0, 0, 0];
    p.color = Rgb::new(0x00, 0xFF, 0xFF);
    let mut b = buttons.to_vec();
    b.resize(16, ButtonBinding::Disabled);
    p.buttons = b;
    p.gshift_buttons = vec![ButtonBinding::Disabled; 16];
    p.name = name.map(str::to_owned);
    p.leds = [led, led];
    p.alt_leds = [led, led];
    p
}

/// Macro sector 6: the two macros decoded from the real device (offsets 0x00
/// and 0x42). Item bytes are re-encoded from the decoded items; the padding
/// between and after them is invented.
fn macro_sector(size: usize) -> Vec<u8> {
    use crate::features::onboard::macros::MacroItem as M;
    let enc = |items: &[M]| items.iter().flat_map(M::encode).collect::<Vec<u8>>();
    let key = |modifiers, key| (modifiers, key);
    let (ctrl, f5, two, one) = (key(0x01, 0xE0), key(0x00, 0x3E), key(0, 0x1F), key(0, 0x1E));
    let down = |(modifiers, key): (u8, u8)| M::KeyDown { modifiers, key };
    let up = |(modifiers, key): (u8, u8)| M::KeyUp { modifiers, key };
    let mut d = vec![0xFF; size];
    // "↓LCtrl 50 ms ↓F5 50 ms ↑F5 50 ms ↑LCtrl"
    let a = enc(&[
        down(ctrl),
        M::Delay(50),
        down(f5),
        M::Delay(50),
        up(f5),
        M::Delay(50),
        up(ctrl),
        M::End,
    ]);
    // "↓2 ↑2 155 ms ↓1 ↑1"
    let b = enc(&[
        down(two),
        up(two),
        M::Delay(155),
        down(one),
        up(one),
        M::End,
    ]);
    d[..a.len()].copy_from_slice(&a);
    d[0x42..0x42 + b.len()].copy_from_slice(&b);
    crate::crc::seal_sector(&mut d);
    d
}

impl SimDevice {
    /// A G502 HERO in the state observed on the user's device.
    pub fn g502_hero() -> Self {
        let onboard = OnboardDescription {
            memory_model: 1,
            profile_format: 2,
            macro_format: 1,
            profile_count: 5,
            profile_count_oob: 5,
            button_count: 11,
            sector_count: 16,
            sector_size: 256,
            mechanical_layout: 0x0A,
            various_info: 0x01,
        };
        let size = usize::from(onboard.sector_size);
        let cyan = LedEffect::Fixed {
            color: Rgb::new(0x00, 0xFF, 0xFF),
        };
        let pname = Some("PROFILE_NAME_DEFAULT");
        let tr = sp(special::TILT_RIGHT, 0);
        let tl = sp(special::TILT_LEFT, 0);
        let profiles = [
            observed_profile(
                pname,
                [
                    mb(0x01),
                    mb(0x02),
                    mb(0x04),
                    NA,
                    mb(0x08),
                    ButtonBinding::Macro {
                        sector: 6,
                        offset: 0x00,
                    },
                    ButtonBinding::Key {
                        modifiers: 0x01,
                        key: 0x3E,
                    },
                    NA,
                    NA,
                    tr,
                    tl,
                ],
                cyan,
            ),
            observed_profile(
                pname,
                [
                    mb(0x01),
                    mb(0x02),
                    mb(0x04),
                    mb(0x08),
                    mb(0x10),
                    ButtonBinding::Key {
                        modifiers: 0,
                        key: 0x20,
                    },
                    NA,
                    NA,
                    ButtonBinding::Key {
                        modifiers: 0,
                        key: 0x0F,
                    },
                    tr,
                    tl,
                ],
                cyan,
            ),
            observed_profile(
                pname,
                [
                    mb(0x01),
                    mb(0x02),
                    mb(0x04),
                    NA,
                    NA,
                    ButtonBinding::Macro {
                        sector: 6,
                        offset: 0x42,
                    },
                    NA,
                    NA,
                    NA,
                    NA,
                    NA,
                ],
                LedEffect::Cycle {
                    period_ms: 8000,
                    intensity: 0,
                },
            ),
            observed_profile(
                None,
                FACTORY_BUTTONS,
                LedEffect::Fixed {
                    color: Rgb::new(0xFF, 0xDC, 0x00),
                },
            ),
            observed_profile(
                None,
                FACTORY_BUTTONS,
                LedEffect::Fixed {
                    color: Rgb::new(0x80, 0x00, 0xFF),
                },
            ),
        ];
        let mut memory = BTreeMap::new();
        for (i, p) in profiles.iter().enumerate() {
            if let Ok(s) = p.to_sector(size) {
                memory.insert(u16::try_from(i + 1).unwrap_or(1), s);
            }
        }
        memory.insert(6, macro_sector(size));
        let dir = ProfileDirectory {
            entries: (1..=5)
                .map(|s| DirectoryEntry {
                    sector: s,
                    enabled: true,
                })
                .collect(),
        };
        if let Ok(d) = dir.to_sector(size) {
            memory.insert(DIRECTORY_SECTOR, d);
        }
        // ROM profiles: not observed; modelled as the factory layout.
        for n in 1..=5u16 {
            if let Ok(rom) = observed_profile(None, FACTORY_BUTTONS, cyan).to_sector(size) {
                memory.insert(ROM_BASE + n, rom);
            }
        }
        let host_fixed = LedEffect::Fixed {
            color: Rgb::new(0x2D, 0x7D, 0x99),
        }
        .with_ramp(crate::features::color_led::ramp::NO);
        let zone = |location| SimZone {
            location,
            effects: vec![
                u16::from(effect_id::OFF),
                u16::from(effect_id::FIXED),
                u16::from(effect_id::BREATHING),
                u16::from(effect_id::CYCLE),
            ],
            effect_index: 1,
            // Host-mode colour set by G HUB, read back from the real device.
            params: host_fixed,
            persisted: None,
        };
        const HE: u8 = 0x60; // hidden + engineering
        let mut dev = Self {
            device_index: DEVICE_INDEX_WIRED,
            protocol: (4, 2),
            name: "G502 HERO Gaming Mouse".to_string(),
            kind: 3,
            features: vec![
                (ids::ROOT, 0, 1),
                (ids::FEATURE_SET, 0, 1),
                (ids::COLOR_LED_EFFECTS, 0, 3),
                (ids::DEVICE_FW_VERSION, 0, 2),
                (ids::DEVICE_NAME, 0, 0),
                (ids::LED_SW_CONTROL, 0, 0),
                (0x18A1, HE, 0),
                (ids::ENABLE_HIDDEN_FEATURES, 0x40, 0),
                (0x1E22, HE, 0),
                (0x1EB0, HE, 0),
                (ids::ADJUSTABLE_DPI, 0, 1),
                (ids::ADJUSTABLE_REPORT_RATE, 0, 0),
                (ids::ONBOARD_PROFILES, 0, 0),
                (ids::MOUSE_BUTTON_SPY, 0, 0),
                (ids::DFU_CONTROL_SIGNED, 0, 0),
                (0x1801, HE, 0),
                (0x1802, HE, 0),
                (0x1806, HE, 5),
                (0x18B1, HE, 0),
            ],
            battery: None,
            transport_pid: G502_HERO_PID,
            bluetooth: false,
            sw_leds: vec![([0, 2, 3, 0, 3, 7], 1, 4), ([1, 3, 3, 0, 3, 0], 1, 0)],
            dpi: 800,
            default_dpi: 1000,
            dpi_list: DpiList {
                entries: vec![DpiListEntry::Range {
                    min: 100,
                    max: 25600,
                    step: 50,
                }],
            },
            dpi_ext: None,
            report_period_ms: 1,
            report_bitmap: 0x8B,
            ext_rate_masks: [0, 0],
            ext_rate_codes: [3, 3],
            receiver_rate_mask: None,
            led_nv_caps: 0x0003,
            led_ext_caps: 0x0000,
            zone_effect_readable: true,
            zones: vec![zone(1), zone(2)],
            onboard,
            onboard_mode: 2,
            current_profile: 1,
            current_dpi_index: 0,
            memory,
            write_log: Vec::new(),
            controls: Vec::new(),
            inject_error: None,
            noisy: false,
            hidpp10_only: false,
            silent: false,
            request_count: 0,
            spy_active: false,
            button_mapping: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 0, 0, 0, 0, 0],
            buttons: 0,
            usb_pid: None,
            fn_inverted: false,
            fn_inverted_default: false,
            host_index: 0,
            host_caps: 0,
            hosts: Vec::new(),
            disable_caps: 0,
            disabled_keys: 0,
            headset_sidetone: None,
            wheel: None,
            write: None,
            outbox: VecDeque::new(),
            listeners: Vec::new(),
            closed: false,
        };
        dev.apply_profile(1);
        dev
    }

    fn feature_index(&self, id: u16) -> Option<u8> {
        self.features
            .iter()
            .position(|f| f.0 == id)
            .and_then(|i| u8::try_from(i).ok())
    }

    /// Loads DPI / report rate / LEDs of a profile into the live state.
    fn apply_profile(&mut self, sector: u16) {
        let Some(p) = self
            .memory
            .get(&sector)
            .and_then(|d| OnboardProfile::parse(d).ok())
        else {
            return;
        };
        let idx = usize::from(p.default_dpi_index).min(4);
        if p.dpi[idx] != 0 {
            self.dpi = p.dpi[idx];
        }
        self.current_dpi_index = u8::try_from(idx).unwrap_or(0);
        self.report_period_ms = p.report_rate_ms.max(1);
        if self.onboard_mode != 1 {
            return; // host mode: LEDs are driven by the host (0x8070)
        }
        for (zone, led) in self.zones.iter_mut().zip(p.leds.iter()) {
            let id = u16::from(led.effect_id());
            if let Some(i) = zone.effects.iter().position(|e| *e == id) {
                zone.effect_index = u8::try_from(i).unwrap_or(0);
                zone.params = led.params();
            }
        }
    }

    /// Processes one raw output report; returns the input reports to deliver.
    pub fn handle(&mut self, raw: &[u8]) -> Vec<Vec<u8>> {
        let Ok(req) = Report::decode(raw) else {
            return Vec::new();
        };
        self.request_count += 1;
        if self.silent || req.device_index != self.device_index {
            return Vec::new();
        }
        if self.hidpp10_only {
            return vec![vec![
                0x10,
                req.device_index,
                0x8F,
                req.sub_id,
                req.address,
                0x01,
                0x00,
            ]];
        }
        let mut out = Vec::new();
        if self.noisy {
            // Unsolicited notification (sw id 0) and a reply carrying another sw id.
            out.push(
                Report::new(
                    ReportKind::Long,
                    req.device_index,
                    req.sub_id,
                    req.address & 0xF0,
                    &[0xEE; 16],
                )
                .map(|r| r.encode())
                .unwrap_or_default(),
            );
            let other_sw = ((req.sw_id() % 15) + 1) & 0x0F;
            out.push(
                Report::new(
                    ReportKind::Long,
                    req.device_index,
                    req.sub_id,
                    (req.address & 0xF0) | other_sw,
                    &[0xDD; 16],
                )
                .map(|r| r.encode())
                .unwrap_or_default(),
            );
            out.push(vec![0x02, 0x00, 0x01, 0x00, 0x00]); // a plain mouse report
        }
        let result = match self.inject_error.take() {
            Some(e) => Err(e),
            None => self.dispatch(&req),
        };
        let reply = match result {
            Ok(params) => {
                let kind = if req.kind() == ReportKind::Short && params.len() <= 3 {
                    ReportKind::Short
                } else if params.len() <= 16 {
                    ReportKind::Long
                } else {
                    ReportKind::VeryLong
                };
                Report::new(kind, req.device_index, req.sub_id, req.address, &params)
            }
            Err(code) => Report::new(
                ReportKind::Long,
                req.device_index,
                FEATURE_INDEX_ERROR_V20,
                req.sub_id,
                &[req.address, code.into()],
            ),
        };
        if let Ok(r) = reply {
            out.push(r.encode());
        }
        out
    }

    fn dispatch(&mut self, req: &Report) -> HResult<Vec<u8>> {
        if self.headset_sidetone.is_some() && req.feature_index() != 0 {
            return self.headset(req);
        }
        let (id, _, _) = *self
            .features
            .get(usize::from(req.feature_index()))
            .ok_or(Hidpp20ErrorCode::InvalidFeatureIndex)?;
        let f = req.function();
        // Pad so handlers can index freely whatever the request size was.
        let mut padded = req.params().to_vec();
        padded.resize(64, 0);
        let p = padded.as_slice();
        match id {
            ids::ROOT => self.root(f, p),
            ids::FEATURE_SET => self.feature_set(f, p),
            ids::DEVICE_FW_VERSION => self.fw(f, p),
            ids::DEVICE_NAME => self.device_name(f, p),
            ids::ADJUSTABLE_DPI => self.adjustable_dpi(f, p),
            ids::EXTENDED_ADJUSTABLE_DPI => self.extended_dpi(f, p),
            ids::ADJUSTABLE_REPORT_RATE => self.report_rate(f, p),
            ids::EXTENDED_REPORT_RATE => self.ext_report_rate(f, p),
            ids::COLOR_LED_EFFECTS => self.color_led(f, p),
            ids::ONBOARD_PROFILES => self.onboard_profiles(f, p),
            ids::REPROG_CONTROLS_V4 => self.reprog(f, p),
            ids::MOUSE_BUTTON_SPY => self.button_spy(f, p),
            ids::LED_SW_CONTROL => self.led_sw(f, p),
            ids::UNIFIED_BATTERY => self.unified_battery(f),
            ids::FN_INVERSION | ids::NEW_FN_INVERSION | ids::MULTI_HOST_FN_INVERSION => self.fn_inversion(id, f, p),
            ids::CHANGE_HOST => self.change_host(f),
            ids::HOSTS_INFO => self.hosts_info(f, p),
            ids::KEYBOARD_DISABLE_KEYS => self.disable_keys(f, p),
            ids::FORCE_FEEDBACK => self.force_feedback(f, p),
            _ => Err(Hidpp20ErrorCode::InvalidFunctionId),
        }
    }

    fn root(&mut self, f: u8, p: &[u8]) -> HResult<Vec<u8>> {
        match f {
            0 => {
                let id = u16::from_be_bytes([p[0], p[1]]);
                Ok(match self.feature_index(id) {
                    Some(i) => {
                        let (_, flags, ver) = self.features[usize::from(i)];
                        vec![i, flags, ver]
                    }
                    None => vec![0, 0, 0],
                })
            }
            1 => Ok(vec![self.protocol.0, self.protocol.1, p[2]]),
            _ => Err(Hidpp20ErrorCode::InvalidFunctionId),
        }
    }

    fn feature_set(&mut self, f: u8, p: &[u8]) -> HResult<Vec<u8>> {
        match f {
            0 => Ok(vec![u8::try_from(self.features.len() - 1).unwrap_or(0)]),
            1 => {
                let (id, flags, ver) = *self
                    .features
                    .get(usize::from(p[0]))
                    .ok_or(Hidpp20ErrorCode::InvalidArgument)?;
                let [h, l] = id.to_be_bytes();
                Ok(vec![h, l, flags, ver])
            }
            _ => Err(Hidpp20ErrorCode::InvalidFunctionId),
        }
    }

    fn fw(&mut self, f: u8, p: &[u8]) -> HResult<Vec<u8>> {
        match f {
            0 => {
                let [h, l] = self.transport_pid.to_be_bytes();
                Ok(vec![2, 0, 0, 0, 0, 0x00, 0x01, h, l, 0, 0, 0, 0])
            }
            1 => match p[0] {
                0 => {
                    let [h, l] = self.transport_pid.to_be_bytes();
                    Ok(vec![0x00, b'U', b'1', b' ', 0x27, 0x03, 0x00, 0x10, 0x01, h, l])
                }
                1 => Ok(vec![
                    0x01, b'B', b'O', b'T', 0x81, 0x00, 0x00, 0x02, 0x00, 0xAA, 0xE6,
                ]),
                _ => Err(Hidpp20ErrorCode::InvalidArgument),
            },
            _ => Err(Hidpp20ErrorCode::InvalidFunctionId),
        }
    }

    fn device_name(&mut self, f: u8, p: &[u8]) -> HResult<Vec<u8>> {
        let bytes = self.name.as_bytes();
        match f {
            0 => Ok(vec![u8::try_from(bytes.len()).unwrap_or(u8::MAX)]),
            1 => {
                let off = usize::from(p[0]);
                if off > bytes.len() {
                    return Err(Hidpp20ErrorCode::InvalidArgument);
                }
                let mut chunk = bytes[off..].iter().take(16).copied().collect::<Vec<_>>();
                chunk.resize(16, 0);
                Ok(chunk)
            }
            2 => Ok(vec![self.kind]),
            _ => Err(Hidpp20ErrorCode::InvalidFunctionId),
        }
    }

    fn adjustable_dpi(&mut self, f: u8, p: &[u8]) -> HResult<Vec<u8>> {
        if f != 0 && p[0] != 0 {
            return Err(Hidpp20ErrorCode::InvalidArgument);
        }
        match f {
            0 => Ok(vec![1]),
            1 => {
                let mut v = vec![0];
                v.extend(self.dpi_list.encode());
                Ok(v)
            }
            2 => {
                let [a, b] = self.dpi.to_be_bytes();
                let [c, d] = self.default_dpi.to_be_bytes();
                Ok(vec![0, a, b, c, d])
            }
            3 => {
                let dpi = u16::from_be_bytes([p[1], p[2]]);
                if !self.dpi_list.contains(dpi) {
                    return Err(Hidpp20ErrorCode::InvalidArgument);
                }
                self.dpi = dpi;
                Ok(vec![0, p[1], p[2]])
            }
            _ => Err(Hidpp20ErrorCode::InvalidFunctionId),
        }
    }

    /// 0x2202 ExtendedAdjustableDPI (see [`dpi_ext`] for the HYPOTHESIS
    /// on its layout). List pages carry 12 bytes each.
    fn extended_dpi(&mut self, f: u8, p: &[u8]) -> HResult<Vec<u8>> {
        const PAGE: usize = 12;
        let ext = self.dpi_ext.clone().ok_or(Hidpp20ErrorCode::InvalidFeatureIndex)?;
        if f != 0 && p[0] != 0 {
            return Err(Hidpp20ErrorCode::InvalidArgument);
        }
        match f {
            0 => Ok(vec![1]),
            1 => Ok(ext.capabilities.encode(0)),
            2 => {
                let (direction, page) = (p[1], usize::from(p[2]));
                if direction > dpi_ext::DIRECTION_Y || (direction == dpi_ext::DIRECTION_Y && !ext.capabilities.separate_y) {
                    return Err(Hidpp20ErrorCode::InvalidArgument);
                }
                let list = self.dpi_list.encode();
                let chunk = list.get(page * PAGE..).ok_or(Hidpp20ErrorCode::InvalidArgument)?;
                let mut v = vec![0, direction, p[2]];
                v.extend_from_slice(&chunk[..chunk.len().min(PAGE)]);
                Ok(v)
            }
            5 => Ok(SensorDpiParameters {
                current: DpiParameters { x: self.dpi, y: ext.dpi_y, lod: ext.lod },
                default_x: self.default_dpi,
                default_y: ext.default_y,
            }
            .encode(0)),
            6 => {
                let want = dpi_ext::decode_set(p).map_err(|_| Hidpp20ErrorCode::InvalidArgument)?;
                let ok = self.dpi_list.contains(want.x)
                    && self.dpi_list.contains(want.y)
                    && (ext.capabilities.separate_y || want.x == want.y)
                    && want.lod <= dpi_ext::LOD_MAX
                    && (ext.capabilities.lod || want.lod == ext.lod);
                if !ok {
                    return Err(Hidpp20ErrorCode::InvalidArgument);
                }
                self.dpi = want.x;
                if let Some(e) = self.dpi_ext.as_mut() {
                    e.dpi_y = want.y;
                    e.lod = want.lod;
                }
                Ok(dpi_ext::encode_set(0, want))
            }
            _ => Err(Hidpp20ErrorCode::InvalidFunctionId),
        }
    }

    /// Adds 0x2202 ExtendedAdjustableDPI with separate Y and LOD (the real
    /// G502 HERO only has 0x2201). Y starts equal to X, LOD medium.
    #[must_use]
    pub fn with_extended_dpi(mut self) -> Self {
        self.features.push((ids::EXTENDED_ADJUSTABLE_DPI, 0, 0));
        self.dpi_ext = Some(SimDpiExt {
            capabilities: ExtDpiCapabilities { dpi_levels: 5, separate_y: true, lod: true },
            dpi_y: self.dpi,
            default_y: self.default_dpi,
            lod: 1,
        });
        self
    }

    /// The device paired at `index` of a receiver, with its wireless
    /// product id (e.g. G502 LIGHTSPEED 0x407F).
    #[must_use]
    pub fn paired(mut self, index: u8, wireless_pid: u16) -> Self {
        self.device_index = index;
        self.transport_pid = wireless_pid;
        self
    }

    /// The device connected over Bluetooth, with its Bluetooth product id.
    #[must_use]
    pub fn over_bluetooth(mut self, pid: u16) -> Self {
        self.bluetooth = true;
        self.transport_pid = pid;
        self
    }

    /// Adds a 0x1004 UnifiedBattery (wireless variant): `percent`, charging
    /// status (0 discharging, 1 charging, 3 complete).
    #[must_use]
    pub fn with_unified_battery(mut self, percent: u8, status: u8) -> Self {
        self.features.push((ids::UNIFIED_BATTERY, 0, 0));
        self.battery = Some((percent, status));
        self
    }

    /// Announces 0x2230 AngleSnapping in the feature table (models that
    /// have it). HYPOTHESIS: its functions are not known, so only the
    /// announcement is emulated; calls to it are answered with an error.
    #[must_use]
    pub fn with_angle_snapping(mut self) -> Self {
        self.features.push((ids::ANGLE_SNAPPING, 0, 0));
        self
    }

    /// Announces 0x8071 RgbEffects in the feature table (devices with
    /// effect slots in their memory). Only the announcement is emulated;
    /// calls to it are answered with an error.
    #[must_use]
    pub fn with_rgb_effects(mut self) -> Self {
        self.features.push((ids::RGB_EFFECTS, 0, 0));
        self
    }

    /// Announces 0x8061 ExtendedAdjustableReportRate with the rate masks
    /// of the wired and wireless connections (bit *n* = 125 Hz << *n*;
    /// 0x0F = 125–1000 Hz, 0x1F = up to 2 kHz, 0x7F = up to 8 kHz). Both
    /// connections start at 1000 Hz.
    #[must_use]
    pub fn with_extended_report_rate(mut self, wired: u8, wireless: u8) -> Self {
        self.features.push((ids::EXTENDED_REPORT_RATE, 0, 0));
        self.ext_rate_masks = [wired, wireless];
        self
    }

    /// The receiver carries only the rates of `mask` (e.g. 0x0F: an older
    /// receiver that stops at 1 kHz). HYPOTHESIS: the device then answers
    /// 0x8061 fn 1 without the rates the receiver cannot carry.
    #[must_use]
    pub fn with_receiver_rate_limit(mut self, mask: u8) -> Self {
        self.receiver_rate_mask = Some(mask);
        self
    }

    /// A keyboard without lighting, DPI or onboard memory (kind 0): the
    /// base of the keyboard features below. Name and product id are
    /// invented ([`SIM_KEYBOARD_PID`]).
    #[must_use]
    pub fn keyboard() -> Self {
        let mut dev = Self::g502_hero();
        dev.name = "Gaming Keyboard".to_string();
        dev.kind = 0;
        dev.usb_pid = Some(SIM_KEYBOARD_PID);
        dev.transport_pid = SIM_KEYBOARD_PID;
        dev.features = vec![
            (ids::ROOT, 0, 1),
            (ids::FEATURE_SET, 0, 1),
            (ids::DEVICE_FW_VERSION, 0, 2),
            (ids::DEVICE_NAME, 0, 0),
        ];
        dev.zones.clear();
        dev.sw_leds.clear();
        dev
    }

    /// A Logitech G535 headset as HeadsetControl drives it (see
    /// [`crate::features::headset`]): the root feature only (HYPOTHESIS:
    /// its other features are not published, so the feature set is
    /// absent; protocol version kept from the G502) and the sidetone at
    /// fixed index 4, off.
    #[must_use]
    pub fn g535() -> Self {
        use crate::features::headset::{model, G535_PID};
        let mut dev = Self::g502_hero();
        dev.name = model(G535_PID).map_or("G535", |m| m.name).to_string();
        dev.kind = 0;
        dev.usb_pid = Some(G535_PID);
        dev.transport_pid = G535_PID;
        dev.features = vec![(ids::ROOT, 0, 1)];
        dev.zones.clear();
        dev.sw_leds.clear();
        dev.controls.clear();
        dev.headset_sidetone = Some(0);
        dev
    }

    /// The fixed-index commands of [`SimDevice::g535`]: function 1 of index
    /// 4 sets the sidetone (0–100) and echoes it, like HeadsetControl
    /// checks. HYPOTHESIS: other indexes or functions, and levels above
    /// 100, answer the usual HID++ 2.0 errors.
    fn headset(&mut self, req: &Report) -> HResult<Vec<u8>> {
        let s = crate::features::headset::model(crate::features::headset::G535_PID)
            .and_then(|m| m.sidetone)
            .ok_or(Hidpp20ErrorCode::InvalidFeatureIndex)?;
        if req.feature_index() != s.index {
            return Err(Hidpp20ErrorCode::InvalidFeatureIndex);
        }
        if req.function() != s.function {
            return Err(Hidpp20ErrorCode::InvalidFunctionId);
        }
        let level = req.params().first().copied().unwrap_or(0);
        if level > s.max {
            return Err(Hidpp20ErrorCode::InvalidArgument);
        }
        self.headset_sidetone = Some(level);
        Ok(vec![level])
    }

    /// Adds Fn inversion as `feature` (0x40A0, 0x40A2 or 0x40A3; the
    /// latter with 0x1815 HostsInfo, current host 0), not inverted.
    #[must_use]
    pub fn with_fn_inversion(mut self, feature: u16) -> Self {
        self.features.push((feature, 0, 0));
        if feature == ids::MULTI_HOST_FN_INVERSION {
            self.features.push((ids::HOSTS_INFO, 0, 1));
        }
        self
    }

    /// Adds 0x4521 KeyboardDisableKeys able to disable the keys of `caps`
    /// (bitmap, see [`crate::features::disable_keys::KEYS`]), none disabled.
    #[must_use]
    pub fn with_disable_keys(mut self, caps: u8) -> Self {
        self.features.push((ids::KEYBOARD_DISABLE_KEYS, 0, 0));
        self.disable_caps = caps;
        self
    }

    /// Announces a feature whose functions are not emulated (0x4522,
    /// 0x4523, 0x80E0, 0x1B08…): calls to it are answered with an error.
    #[must_use]
    pub fn announcing(mut self, feature: u16) -> Self {
        self.features.push((feature, 0, 0));
        self
    }

    /// 0x40A0 / 0x40A2 / 0x40A3 (see [`crate::features::fn_inversion`]).
    fn fn_inversion(&mut self, id: u16, f: u8, p: &[u8]) -> HResult<Vec<u8>> {
        let multi = id == ids::MULTI_HOST_FN_INVERSION;
        if multi && p[0] != self.host_index && p[0] != 0xFF {
            return Err(Hidpp20ErrorCode::InvalidArgument);
        }
        let (state, default) = (u8::from(self.fn_inverted), u8::from(self.fn_inverted_default));
        match f {
            0 if multi => Ok(vec![self.host_index, state, default]),
            0 if id == ids::NEW_FN_INVERSION => Ok(vec![state, default]),
            0 => Ok(vec![state]),
            1 => {
                let v = if multi { p[1] } else { p[0] };
                if v > 1 {
                    return Err(Hidpp20ErrorCode::InvalidArgument);
                }
                self.fn_inverted = v == 1;
                Ok(Vec::new())
            }
            _ => Err(Hidpp20ErrorCode::InvalidFunctionId),
        }
    }

    /// Makes the device multi-host (0x1814 ChangeHost and 0x1815
    /// HostsInfo, names readable and writable, hosts removable): `hosts`
    /// are the slots `(paired, bus type byte, name)`, `current` the one in
    /// use.
    #[must_use]
    pub fn with_hosts(mut self, current: u8, hosts: &[(bool, u8, &str)]) -> Self {
        use crate::features::hosts::caps;
        for id in [ids::CHANGE_HOST, ids::HOSTS_INFO] {
            if self.feature_index(id).is_none() {
                self.features.push((id, 0, 1));
            }
        }
        self.host_caps = caps::NAMES | caps::SET_NAME | caps::DELETE;
        self.host_index = current;
        self.hosts = hosts.iter().map(|(paired, bus, name)| (*paired, *bus, (*name).to_owned())).collect();
        self
    }

    fn host_count(&self) -> u8 {
        if self.hosts.is_empty() {
            3
        } else {
            u8::try_from(self.hosts.len()).unwrap_or(u8::MAX)
        }
    }

    /// 0x1814 ChangeHost fn 0 (`host count, current host, flags`).
    fn change_host(&mut self, f: u8) -> HResult<Vec<u8>> {
        match f {
            0 => Ok(vec![self.host_count(), self.host_index, 0]),
            _ => Err(Hidpp20ErrorCode::InvalidFunctionId),
        }
    }

    /// 0x1815 HostsInfo (see [`crate::features::hosts`]): fn 0 feature
    /// info, fn 1 host info, fn 3 friendly name, fn 6 delete host.
    fn hosts_info(&mut self, f: u8, p: &[u8]) -> HResult<Vec<u8>> {
        use crate::features::hosts::{caps, FN_DELETE_HOST, NAME_CHUNK};
        if f == 0 {
            return Ok(vec![self.host_caps, 0x00, self.host_count(), self.host_index]);
        }
        let host = p[0];
        if host >= self.host_count() {
            return Err(Hidpp20ErrorCode::InvalidArgument);
        }
        let slot = self.hosts.get_mut(usize::from(host));
        match (f, slot) {
            (1, None) => Ok(vec![host, 0, 0, 0, 0, 0]),
            (1, Some((paired, bus, name))) => {
                let len = u8::try_from(name.len()).unwrap_or(u8::MAX);
                Ok(vec![host, u8::from(*paired), *bus, 1, len, 24])
            }
            (3, Some((_, _, name))) => {
                let from = usize::from(p[1]).min(name.len());
                let to = (from + usize::from(NAME_CHUNK)).min(name.len());
                let mut out = vec![host, p[1]];
                out.extend_from_slice(&name.as_bytes()[from..to]);
                out.resize(2 + usize::from(NAME_CHUNK), 0);
                Ok(out)
            }
            (FN_DELETE_HOST, _) if self.host_caps & caps::DELETE == 0 => Err(Hidpp20ErrorCode::InvalidFunctionId),
            (FN_DELETE_HOST, _) if host == self.host_index => Err(Hidpp20ErrorCode::InvalidArgument),
            (FN_DELETE_HOST, Some(slot)) => {
                *slot = (false, 0, String::new());
                Ok(Vec::new())
            }
            (FN_DELETE_HOST, None) => Ok(Vec::new()),
            _ => Err(Hidpp20ErrorCode::InvalidFunctionId),
        }
    }

    /// A racing wheel (kind 10, `SteeringWheel`) with 0x8123 ForceFeedback
    /// as the Linux kernel drives the G920: 900°, full gain, no centering
    /// spring. No lighting, DPI, buttons nor onboard memory are emulated,
    /// nor the wheel's joystick input.
    #[must_use]
    pub fn wheel() -> Self {
        let mut dev = Self::g502_hero();
        dev.name = "G920 Driving Force Racing Wheel".to_string();
        dev.kind = 10;
        dev.usb_pid = Some(SIM_WHEEL_PID);
        dev.transport_pid = SIM_WHEEL_PID;
        dev.features = vec![
            (ids::ROOT, 0, 1),
            (ids::FEATURE_SET, 0, 1),
            (ids::DEVICE_FW_VERSION, 0, 2),
            (ids::DEVICE_NAME, 0, 0),
            (ids::FORCE_FEEDBACK, 0, 0),
        ];
        dev.zones.clear();
        dev.sw_leds.clear();
        dev.wheel = Some(SimWheel::default());
        dev
    }

    /// 0x8123 ForceFeedback (see [`crate::features::force_feedback`]).
    fn force_feedback(&mut self, f: u8, p: &[u8]) -> HResult<Vec<u8>> {
        use crate::features::force_feedback::{
            autocenter_magnitude, function as ff, EFFECT_AUTOSTART, EFFECT_SPRING, MAX_RANGE, MIN_RANGE,
        };
        let w = self.wheel.as_mut().ok_or(Hidpp20ErrorCode::InvalidFeatureIndex)?;
        let be = |i: usize| u16::from_be_bytes([p[i], p[i + 1]]);
        match f {
            ff::GET_INFO => Ok(vec![w.slots]),
            ff::RESET_ALL => {
                w.used = 0;
                w.autocenter = None;
                Ok(Vec::new())
            }
            ff::DOWNLOAD_EFFECT => {
                let slot = match p[0] {
                    0 => (1..w.slots).find(|s| w.used & (1 << (s - 1)) == 0).ok_or(Hidpp20ErrorCode::OutOfRange)?,
                    s if s < w.slots && w.used & (1 << (s - 1)) != 0 => s,
                    _ => return Err(Hidpp20ErrorCode::InvalidArgument),
                };
                w.used |= 1 << (slot - 1);
                if p[1] == EFFECT_SPRING | EFFECT_AUTOSTART {
                    let m = autocenter_magnitude(p).map_err(|_| Hidpp20ErrorCode::InvalidArgument)?;
                    w.autocenter = Some((slot, m));
                }
                Ok(vec![slot])
            }
            ff::DESTROY_EFFECT => {
                let slot = p[0];
                if slot == 0 || slot >= w.slots {
                    return Err(Hidpp20ErrorCode::InvalidArgument);
                }
                w.used &= !(1 << (slot - 1));
                if w.autocenter.is_some_and(|(s, _)| s == slot) {
                    w.autocenter = None;
                }
                Ok(Vec::new())
            }
            ff::GET_APERTURE => Ok(w.range.to_be_bytes().to_vec()),
            ff::SET_APERTURE => {
                let range = be(0);
                // HYPOTHESIS: the wheel refuses what the kernel never sends.
                if !(MIN_RANGE..=MAX_RANGE).contains(&range) {
                    return Err(Hidpp20ErrorCode::InvalidArgument);
                }
                w.range = range;
                Ok(Vec::new())
            }
            ff::GET_GLOBAL_GAINS => {
                let [g0, g1] = w.gain.to_be_bytes();
                let [b0, b1] = w.boost.to_be_bytes();
                Ok(vec![g0, g1, b0, b1])
            }
            ff::SET_GLOBAL_GAINS => {
                (w.gain, w.boost) = (be(0), be(2));
                Ok(Vec::new())
            }
            _ => Err(Hidpp20ErrorCode::InvalidFunctionId),
        }
    }

    /// 0x4521 KeyboardDisableKeys (see [`crate::features::disable_keys`]).
    fn disable_keys(&mut self, f: u8, p: &[u8]) -> HResult<Vec<u8>> {
        match f {
            0 => Ok(vec![self.disable_caps]),
            1 => Ok(vec![self.disabled_keys]),
            2 if p[0] & !self.disable_caps != 0 => Err(Hidpp20ErrorCode::InvalidArgument),
            2 => {
                self.disabled_keys = p[0];
                Ok(Vec::new())
            }
            _ => Err(Hidpp20ErrorCode::InvalidFunctionId),
        }
    }

    fn unified_battery(&mut self, f: u8) -> HResult<Vec<u8>> {
        let (soc, status) = self.battery.ok_or(Hidpp20ErrorCode::InvalidFeatureIndex)?;
        let level = match soc {
            0..=5 => 0x01,
            6..=20 => 0x02,
            21..=80 => 0x04,
            _ => 0x08,
        };
        match f {
            // All four levels, state of charge in % supported.
            0 => Ok(vec![0x0F, 0x02]),
            1 => Ok(vec![soc, level, status, u8::from(status != 0)]),
            _ => Err(Hidpp20ErrorCode::InvalidFunctionId),
        }
    }

    /// 0x1300 LedSwControl (functions confirmed in lghub_agent.exe).
    fn led_sw(&mut self, f: u8, p: &[u8]) -> HResult<Vec<u8>> {
        if f == 0 {
            return Ok(vec![u8::try_from(self.sw_leds.len()).unwrap_or(0)]);
        }
        if f == 2 {
            return Ok(vec![0]);
        }
        let led = self.sw_leds.get_mut(usize::from(p[0])).ok_or(Hidpp20ErrorCode::InvalidArgument)?;
        match f {
            1 => Ok(led.0.to_vec()),
            4 => Ok(vec![p[0], led.1]),
            6 => Ok(vec![p[0], led.2]),
            7 => {
                let (info, _, nv) = led;
                // Only one supported NV mode at a time.
                if p[1].count_ones() != 1 || info[5] & p[1] == 0 {
                    return Err(Hidpp20ErrorCode::InvalidArgument);
                }
                *nv = p[1];
                Ok(vec![p[0], p[1]])
            }
            _ => Err(Hidpp20ErrorCode::InvalidFunctionId),
        }
    }

    fn report_rate(&mut self, f: u8, p: &[u8]) -> HResult<Vec<u8>> {
        match f {
            0 => Ok(vec![self.report_bitmap]),
            1 => Ok(vec![self.report_period_ms]),
            2 => {
                let ms = p[0];
                if !(1..=8).contains(&ms) || self.report_bitmap & (1 << (ms - 1)) == 0 {
                    return Err(Hidpp20ErrorCode::InvalidArgument);
                }
                self.report_period_ms = ms;
                Ok(vec![])
            }
            _ => Err(Hidpp20ErrorCode::InvalidFunctionId),
        }
    }

    /// Connection in use for 0x8061: 1 (gaming wireless) on a receiver
    /// slot, 0 (wired) otherwise.
    fn ext_connection(&self) -> usize {
        usize::from(!self.bluetooth && (1..=6).contains(&self.device_index))
    }

    /// 0x8061 mask usable on the connection in use now.
    fn ext_actual_mask(&self) -> u8 {
        let conn = self.ext_connection();
        let mask = self.ext_rate_masks[conn];
        match self.receiver_rate_mask {
            Some(limit) if conn == 1 => mask & limit,
            _ => mask,
        }
    }

    fn ext_report_rate(&mut self, f: u8, p: &[u8]) -> HResult<Vec<u8>> {
        let conn = |b: u8| match b {
            0 | 1 => Ok(usize::from(b)),
            _ => Err(Hidpp20ErrorCode::InvalidArgument),
        };
        match f {
            0 => Ok(vec![0, self.ext_rate_masks[conn(p[0])?]]),
            1 => Ok(vec![0, self.ext_actual_mask()]),
            2 => Ok(vec![self.ext_rate_codes[conn(p[0])?]]),
            3 => {
                let code = p[0];
                if code > 6 || self.ext_actual_mask() & (1 << code) == 0 {
                    return Err(Hidpp20ErrorCode::InvalidArgument);
                }
                self.ext_rate_codes[self.ext_connection()] = code;
                Ok(vec![])
            }
            _ => Err(Hidpp20ErrorCode::InvalidFunctionId),
        }
    }

    fn color_led(&mut self, f: u8, p: &[u8]) -> HResult<Vec<u8>> {
        let zone_count = u8::try_from(self.zones.len()).unwrap_or(0);
        match f {
            0 => {
                let [eh, el] = self.led_ext_caps.to_be_bytes();
                let [nh, nl] = self.led_nv_caps.to_be_bytes();
                Ok(vec![zone_count, nh, nl, eh, el])
            }
            1 => {
                let z = self
                    .zones
                    .get(usize::from(p[0]))
                    .ok_or(Hidpp20ErrorCode::InvalidArgument)?;
                let [lh, ll] = z.location.to_be_bytes();
                Ok(vec![
                    p[0],
                    lh,
                    ll,
                    u8::try_from(z.effects.len()).unwrap_or(0),
                    0x03,
                ])
            }
            2 => {
                let z = self
                    .zones
                    .get(usize::from(p[0]))
                    .ok_or(Hidpp20ErrorCode::InvalidArgument)?;
                let id = *z
                    .effects
                    .get(usize::from(p[1]))
                    .ok_or(Hidpp20ErrorCode::InvalidArgument)?;
                let [ih, il] = id.to_be_bytes();
                let period: u16 = match u8::try_from(id).unwrap_or(0) {
                    effect_id::CYCLE => 10_000,
                    effect_id::BREATHING => 4_000,
                    _ => 0,
                };
                let [ph, pl] = period.to_be_bytes();
                Ok(vec![p[0], p[1], ih, il, 0, 0, ph, pl])
            }
            3 => {
                let z = self
                    .zones
                    .get_mut(usize::from(p[0]))
                    .ok_or(Hidpp20ErrorCode::InvalidArgument)?;
                if usize::from(p[1]) >= z.effects.len() {
                    return Err(Hidpp20ErrorCode::InvalidArgument);
                }
                let mut params = [0u8; 10];
                params.copy_from_slice(&p[2..12]);
                z.effect_index = p[1];
                z.params = params;
                if p[12] != 0 {
                    z.persisted = Some((p[1], params));
                }
                Ok(vec![p[0]])
            }
            14 => {
                // The real G502 HERO answers fn 14 although ext caps bit 0 is clear.
                if !self.zone_effect_readable {
                    return Err(Hidpp20ErrorCode::InvalidFunctionId);
                }
                let z = self
                    .zones
                    .get(usize::from(p[0]))
                    .ok_or(Hidpp20ErrorCode::InvalidArgument)?;
                let mut v = vec![p[0], z.effect_index];
                v.extend_from_slice(&z.params);
                Ok(v)
            }
            _ => Err(Hidpp20ErrorCode::InvalidFunctionId),
        }
    }

    fn onboard_profiles(&mut self, f: u8, p: &[u8]) -> HResult<Vec<u8>> {
        let size = self.onboard.sector_size;
        match f {
            0 => Ok(self.onboard.encode()),
            1 => match p[0] {
                1 | 2 => {
                    self.onboard_mode = p[0];
                    if p[0] == 1 {
                        self.apply_profile(self.current_profile);
                    }
                    Ok(vec![])
                }
                0 => Ok(vec![]),
                _ => Err(Hidpp20ErrorCode::InvalidArgument),
            },
            2 => Ok(vec![self.onboard_mode]),
            3 => {
                let prof = u16::from_be_bytes([p[0], p[1]]);
                let valid = self
                    .memory
                    .get(&prof)
                    .is_some_and(|d| OnboardProfile::parse(d).is_ok());
                if !valid || prof == DIRECTORY_SECTOR {
                    return Err(Hidpp20ErrorCode::InvalidArgument);
                }
                self.current_profile = prof;
                self.apply_profile(prof);
                Ok(vec![])
            }
            // In host mode the real device reports profile 0x0000.
            4 => {
                let active = if self.onboard_mode == 2 {
                    0
                } else {
                    self.current_profile
                };
                Ok(active.to_be_bytes().to_vec())
            }
            5 => {
                let sector = u16::from_be_bytes([p[0], p[1]]);
                let off = usize::from(u16::from_be_bytes([p[2], p[3]]));
                let data = self
                    .memory
                    .get(&sector)
                    .ok_or(Hidpp20ErrorCode::InvalidArgument)?;
                if off + 16 > usize::from(size) {
                    return Err(Hidpp20ErrorCode::InvalidArgument);
                }
                Ok(data[off..off + 16].to_vec())
            }
            6 => {
                let sector = u16::from_be_bytes([p[0], p[1]]);
                let offset = u16::from_be_bytes([p[2], p[3]]);
                let count = u16::from_be_bytes([p[4], p[5]]);
                if sector >= ROM_BASE
                    || sector >= u16::from(self.onboard.sector_count)
                    || u32::from(offset) + u32::from(count) > u32::from(size)
                    || count == 0
                {
                    return Err(Hidpp20ErrorCode::InvalidArgument);
                }
                self.write = Some(WriteSession {
                    sector,
                    offset,
                    count,
                    buf: Vec::new(),
                });
                Ok(vec![])
            }
            7 => {
                let w = self.write.as_mut().ok_or(Hidpp20ErrorCode::Busy)?;
                if w.buf.len() >= usize::from(w.count) {
                    return Err(Hidpp20ErrorCode::OutOfRange);
                }
                w.buf.extend_from_slice(&p[..16]);
                Ok(vec![])
            }
            8 => {
                let w = self.write.take().ok_or(Hidpp20ErrorCode::Busy)?;
                if w.buf.len() < usize::from(w.count) {
                    return Err(Hidpp20ErrorCode::InvalidArgument);
                }
                let sector = self
                    .memory
                    .entry(w.sector)
                    .or_insert_with(|| vec![0xFF; usize::from(size)]);
                let o = usize::from(w.offset);
                let n = usize::from(w.count);
                sector[o..o + n].copy_from_slice(&w.buf[..n]);
                self.write_log.push(w.sector);
                Ok(vec![])
            }
            11 => Ok(vec![self.current_dpi_index]),
            12 => {
                if p[0] > 4 {
                    return Err(Hidpp20ErrorCode::InvalidArgument);
                }
                self.current_dpi_index = p[0];
                if let Some(prof) = self
                    .memory
                    .get(&self.current_profile)
                    .and_then(|d| OnboardProfile::parse(d).ok())
                {
                    let v = prof.dpi[usize::from(p[0])];
                    if v != 0 {
                        self.dpi = v;
                    }
                }
                Ok(vec![])
            }
            _ => Err(Hidpp20ErrorCode::InvalidFunctionId),
        }
    }

    /// 0x8110 MouseButtonSpy (see [`crate::features::button_spy`]).
    fn button_spy(&mut self, f: u8, p: &[u8]) -> HResult<Vec<u8>> {
        use crate::features::button_spy::func;
        match f {
            func::GET_BUTTON_COUNT => Ok(vec![self.onboard.button_count]),
            func::START_SPY => {
                self.spy_active = true;
                Ok(vec![])
            }
            func::STOP_SPY => {
                self.spy_active = false;
                Ok(vec![])
            }
            func::GET_MAPPING => Ok(self.button_mapping.to_vec()),
            func::SET_MAPPING => {
                if p[..16].iter().any(|c| *c > 16) {
                    return Err(Hidpp20ErrorCode::InvalidArgument);
                }
                self.button_mapping.copy_from_slice(&p[..16]);
                Ok(vec![])
            }
            _ => Err(Hidpp20ErrorCode::InvalidFunctionId),
        }
    }

    /// Physical buttons change (the user presses / releases): returns the
    /// 0x8110 event to deliver when the spy is running.
    pub fn set_buttons(&mut self, mask: u16) -> Vec<Vec<u8>> {
        if mask == self.buttons {
            return Vec::new();
        }
        self.buttons = mask;
        match self.feature_index(ids::MOUSE_BUTTON_SPY) {
            Some(idx) if self.spy_active => {
                use crate::features::button_spy::{event_report, ButtonMask};
                vec![event_report(self.device_index, idx, ButtonMask(mask)).encode()]
            }
            _ => Vec::new(),
        }
    }

    /// HID mouse buttons the OS sees for the held physical buttons (bit *n*
    /// = HID button *n + 1*). The 0x8110 mapping only applies in host mode;
    /// in onboard mode the identity is assumed (DPI / profile buttons do
    /// not produce HID buttons in reality, which is not modelled).
    pub fn native_buttons(&self) -> u16 {
        let host = self.onboard_mode == 2;
        (0..16u8)
            .filter(|i| self.buttons & (1 << i) != 0)
            .filter_map(|i| {
                let code = if host {
                    self.button_mapping[usize::from(i)]
                } else {
                    i + 1
                };
                (1..=16).contains(&code).then(|| 1u16 << (code - 1))
            })
            .fold(0, |acc, b| acc | b)
    }

    /// Queues input reports for the main handle and every listener.
    fn deliver(&mut self, reports: Vec<Vec<u8>>) {
        for q in self.listeners.iter_mut().flatten() {
            for r in &reports {
                if q.len() >= LISTENER_QUEUE {
                    q.pop_front();
                }
                q.push_back(r.clone());
            }
        }
        self.outbox.extend(reports);
    }

    fn reprog(&mut self, f: u8, p: &[u8]) -> HResult<Vec<u8>> {
        match f {
            0 => Ok(vec![u8::try_from(self.controls.len()).unwrap_or(0)]),
            1 => {
                let c = self
                    .controls
                    .get(usize::from(p[0]))
                    .ok_or(Hidpp20ErrorCode::InvalidArgument)?;
                let [ch, cl] = c.cid.to_be_bytes();
                let [th, tl] = c.tid.to_be_bytes();
                Ok(vec![
                    ch,
                    cl,
                    th,
                    tl,
                    c.flags,
                    c.position,
                    c.group,
                    c.group_mask,
                    c.additional_flags,
                ])
            }
            _ => Err(Hidpp20ErrorCode::InvalidFunctionId),
        }
    }
}

struct Shared {
    dev: Mutex<SimDevice>,
    ready: Condvar,
}

/// Shared handle on the emulator state.
#[derive(Clone)]
pub struct SimHandle(Arc<Shared>);

impl SimHandle {
    fn new(dev: SimDevice) -> Self {
        Self(Arc::new(Shared {
            dev: Mutex::new(dev),
            ready: Condvar::new(),
        }))
    }

    /// Locks the state (recovers from a poisoned lock).
    pub fn lock(&self) -> MutexGuard<'_, SimDevice> {
        self.0.dev.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Runs `f` with the state locked.
    pub fn with<R>(&self, f: impl FnOnce(&mut SimDevice) -> R) -> R {
        f(&mut self.lock())
    }

    /// Queues an unsolicited input report (e.g. a notification) and wakes a
    /// reader blocked in [`Transport::read_timeout`]. Usable from any thread.
    pub fn push_input(&self, report: Vec<u8>) {
        self.lock().deliver(vec![report]);
        self.0.ready.notify_all();
    }

    /// Sets the held physical buttons (bit *n* = button *n*); emits the
    /// 0x8110 event when the spy runs.
    pub fn set_buttons(&self, mask: u16) {
        let mut d = self.lock();
        let reports = d.set_buttons(mask);
        if !reports.is_empty() {
            d.deliver(reports);
            drop(d);
            self.0.ready.notify_all();
        }
    }

    /// Presses physical button `index` (0-based: 0 = left … 5 = G6 DPI
    /// shift … 10 = tilt left on the G502 HERO).
    pub fn press_button(&self, index: u8) {
        let mask = self.lock().buttons | (1u16 << (index & 0x0F));
        self.set_buttons(mask);
    }

    /// Releases physical button `index`.
    pub fn release_button(&self, index: u8) {
        let mask = self.lock().buttons & !(1u16 << (index & 0x0F));
        self.set_buttons(mask);
    }
}

/// [`Transport`] backed by a [`SimDevice`]. Reads block on a condition
/// variable until a report is queued or the timeout expires (no polling).
pub struct SimTransport {
    dev: SimHandle,
}

impl SimTransport {
    /// Wraps a device.
    pub fn new(dev: SimDevice) -> Self {
        Self {
            dev: SimHandle::new(dev),
        }
    }

    /// A fresh simulated G502 HERO.
    pub fn g502_hero() -> Self {
        Self::new(SimDevice::g502_hero())
    }

    /// Handle to inspect / modify the emulator while the transport is in use.
    pub fn handle(&self) -> SimHandle {
        self.dev.clone()
    }
}

impl Drop for SimTransport {
    /// Dropping the main handle "unplugs" the device: listeners fail.
    fn drop(&mut self) {
        self.dev.lock().closed = true;
        self.dev.0.ready.notify_all();
    }
}

impl Transport for SimTransport {
    fn open_listener(&self) -> Result<Box<dyn Transport + Send>> {
        let mut d = self.dev.lock();
        let slot = match d.listeners.iter().position(Option::is_none) {
            Some(i) => {
                d.listeners[i] = Some(VecDeque::new());
                i
            }
            None => {
                d.listeners.push(Some(VecDeque::new()));
                d.listeners.len() - 1
            }
        };
        Ok(Box::new(SimListener {
            dev: self.dev.clone(),
            slot,
        }))
    }

    fn write(&mut self, report: &[u8]) -> Result<()> {
        let mut d = self.dev.lock();
        let replies = d.handle(report);
        let any = !replies.is_empty();
        d.deliver(replies);
        drop(d);
        if any {
            self.dev.0.ready.notify_all();
        }
        Ok(())
    }

    fn read_timeout(&mut self, buf: &mut [u8], timeout: Duration) -> Result<usize> {
        let deadline = Instant::now() + timeout;
        let mut d = self.dev.lock();
        loop {
            if let Some(r) = d.outbox.pop_front() {
                let n = r.len().min(buf.len());
                buf[..n].copy_from_slice(&r[..n]);
                return Ok(n);
            }
            let now = Instant::now();
            if now >= deadline {
                return Ok(0);
            }
            d = self
                .dev
                .0
                .ready
                .wait_timeout(d, deadline - now)
                .map(|(g, _)| g)
                .unwrap_or_else(|e| e.into_inner().0);
        }
    }
}

/// Second handle on a simulated device ([`Transport::open_listener`]): it
/// receives a copy of every input report, like a second OS handle.
pub struct SimListener {
    dev: SimHandle,
    slot: usize,
}

impl Drop for SimListener {
    fn drop(&mut self) {
        if let Some(q) = self.dev.lock().listeners.get_mut(self.slot) {
            *q = None;
        }
    }
}

impl Transport for SimListener {
    /// Listeners only read; writes are refused.
    fn write(&mut self, _report: &[u8]) -> Result<()> {
        Err(crate::error::Error::Backend(
            "notification listeners are read-only".into(),
        ))
    }

    fn read_timeout(&mut self, buf: &mut [u8], timeout: Duration) -> Result<usize> {
        let deadline = Instant::now() + timeout;
        let mut d = self.dev.lock();
        loop {
            if let Some(r) = d
                .listeners
                .get_mut(self.slot)
                .and_then(Option::as_mut)
                .and_then(VecDeque::pop_front)
            {
                let n = r.len().min(buf.len());
                buf[..n].copy_from_slice(&r[..n]);
                return Ok(n);
            }
            if d.closed {
                return Err(crate::error::Error::Io(std::io::Error::new(
                    std::io::ErrorKind::BrokenPipe,
                    "simulated device disconnected",
                )));
            }
            let now = Instant::now();
            if now >= deadline {
                return Ok(0);
            }
            d = self
                .dev
                .0
                .ready
                .wait_timeout(d, deadline - now)
                .map(|(g, _)| g)
                .unwrap_or_else(|e| e.into_inner().0);
        }
    }
}


/// Pseudo path of the simulated receiver (agent previews and tests).
pub const SIM_RECEIVER_PATH: &str = "sim:receiver";

/// A simulated wireless receiver: devices paired at indexes 1–6 answer
/// their own requests; empty slots answer HID++ 1.0 `UnknownDevice` like
/// a real receiver. Devices can connect / disconnect later
/// ([`SimReceiver::connect`]): every open handle then gets the HID++ 1.0
/// `0x41` notification, once wireless notifications were enabled
/// (register 0x00).
#[derive(Clone)]
pub struct SimReceiver {
    state: Arc<Mutex<ReceiverState>>,
}

#[derive(Default)]
struct ReceiverState {
    slots: Vec<SimHandle>,
    notifications: bool,
    /// Pairing lock open (register 0xB2).
    lock_open: bool,
    /// A device switched on in pairing mode, waiting for an open lock.
    offered: Option<SimDevice>,
    inboxes: Vec<std::sync::Weak<Mutex<VecDeque<Vec<u8>>>>>,
    /// Product id announced instead of [`SimReceiver::info`]'s.
    pid: Option<u16>,
}

impl std::fmt::Debug for SimReceiver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SimReceiver").field("paired", &self.lock().slots.len()).finish()
    }
}

impl SimReceiver {
    /// A receiver with `devices` (each made with [`SimDevice::paired`]).
    pub fn new(devices: Vec<SimDevice>) -> Self {
        let state = ReceiverState { slots: devices.into_iter().map(SimHandle::new).collect(), ..Default::default() };
        Self { state: Arc::new(Mutex::new(state)) }
    }

    fn lock(&self) -> MutexGuard<'_, ReceiverState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The device paired at `index`.
    pub fn device(&self, index: u8) -> Option<SimHandle> {
        self.lock().slots.iter().find(|h| h.lock().device_index == index).cloned()
    }

    /// Whether wireless notifications were turned on.
    pub fn notifications_enabled(&self) -> bool {
        self.lock().notifications
    }

    fn announce(st: &mut ReceiverState, index: u8, connected: bool, wpid: u16) {
        let [lo, hi] = wpid.to_le_bytes();
        Self::notify(st, vec![0x10, index, 0x41, 0x0C, if connected { 0x00 } else { 0x40 }, lo, hi]);
    }

    fn notify(st: &mut ReceiverState, report: Vec<u8>) {
        if !st.notifications {
            return;
        }
        st.inboxes.retain(|w| w.strong_count() > 0);
        for inbox in st.inboxes.iter().filter_map(std::sync::Weak::upgrade) {
            inbox.lock().unwrap_or_else(|e| e.into_inner()).push_back(report.clone());
        }
    }

    /// `dev` (made with [`SimDevice::paired`]) connects: switched on or
    /// woken up.
    pub fn connect(&self, dev: SimDevice) {
        let (index, wpid) = (dev.device_index, dev.transport_pid);
        let mut st = self.lock();
        st.slots.retain(|h| h.lock().device_index != index);
        st.slots.push(SimHandle::new(dev));
        Self::announce(&mut st, index, true, wpid);
    }

    /// Whether the pairing lock is open.
    pub fn pairing_open(&self) -> bool {
        self.lock().lock_open
    }

    /// `dev` is switched on in pairing mode: it pairs at the first free
    /// index once the lock is open (now or later).
    pub fn offer(&self, dev: SimDevice) {
        let mut st = self.lock();
        st.offered = Some(dev);
        Self::try_pair(&mut st);
    }

    /// The pairing window ends without a device (lock error 1: timeout).
    pub fn pairing_times_out(&self) {
        let mut st = self.lock();
        if st.lock_open {
            st.lock_open = false;
            Self::notify(&mut st, vec![0x10, 0xFF, 0x4A, 0x00, 0x01, 0x00, 0x00]);
        }
    }

    fn try_pair(st: &mut ReceiverState) {
        if !st.lock_open {
            return;
        }
        let Some(dev) = st.offered.take() else { return };
        let Some(index) = (1..=6u8).find(|i| !st.slots.iter().any(|h| h.lock().device_index == *i)) else {
            st.lock_open = false;
            Self::notify(st, vec![0x10, 0xFF, 0x4A, 0x00, 0x03, 0x00, 0x00]);
            return;
        };
        let pid = dev.transport_pid;
        let dev = dev.paired(index, pid);
        let wpid = dev.transport_pid;
        st.slots.push(SimHandle::new(dev));
        Self::announce(st, index, true, wpid);
        st.lock_open = false;
        Self::notify(st, vec![0x10, 0xFF, 0x4A, 0x00, 0x00, 0x00, 0x00]);
    }

    /// The device at `index` disconnects (switched off, asleep, out of range).
    pub fn disconnect(&self, index: u8) {
        let mut st = self.lock();
        let wpid = st.slots.iter().find(|h| h.lock().device_index == index).map(|h| h.lock().transport_pid);
        st.slots.retain(|h| h.lock().device_index != index);
        if let Some(wpid) = wpid {
            Self::announce(&mut st, index, false, wpid);
        }
    }

    /// A new handle on the receiver, as the OS gives one per open.
    pub fn open(&self) -> SimReceiverTransport {
        let inbox = Arc::new(Mutex::new(VecDeque::new()));
        self.lock().inboxes.push(Arc::downgrade(&inbox));
        SimReceiverTransport { rx: self.clone(), inbox }
    }

    /// The receiver announces product id `pid` instead (e.g. 0xC53A, the
    /// POWERPLAY pad).
    #[must_use]
    pub fn with_pid(self, pid: u16) -> Self {
        self.lock().pid = Some(pid);
        self
    }

    /// Enumeration entry of this receiver ([`SimReceiver::info`] with its
    /// own product id).
    pub fn hid_info(&self) -> DeviceInfo {
        let mut info = Self::info();
        if let Some(pid) = self.lock().pid {
            info.pid = pid;
        }
        info
    }

    /// [`DeviceInfo`] of the receiver (a LIGHTSPEED one).
    pub fn info() -> DeviceInfo {
        DeviceInfo {
            vid: crate::transport::LOGITECH_VID,
            pid: 0xC539,
            usage_page: crate::transport::HIDPP_USAGE_PAGE,
            usage: crate::transport::HIDPP_USAGE_LONG,
            path: SIM_RECEIVER_PATH.into(),
            interface: 2,
            product: Some("USB Receiver".into()),
            serial: None,
            bluetooth: false,
        }
    }
}

/// One handle on a [`SimReceiver`].
pub struct SimReceiverTransport {
    rx: SimReceiver,
    inbox: Arc<Mutex<VecDeque<Vec<u8>>>>,
}

impl SimReceiverTransport {
    fn push(&self, r: Vec<u8>) {
        self.inbox.lock().unwrap_or_else(|e| e.into_inner()).push_back(r);
    }
}

impl Transport for SimReceiverTransport {
    fn write(&mut self, report: &[u8]) -> Result<()> {
        let idx = report.get(1).copied().unwrap_or(0);
        if idx == 0xFF && report.get(2) == Some(&0x80) && report.get(3) == Some(&0x00) {
            // SET_REGISTER 0x00: notification flags (wireless: 0x000100).
            self.rx.lock().notifications = report.get(5).is_some_and(|b| b & 0x01 != 0);
            self.push(vec![0x10, 0xFF, 0x80, 0x00, 0x00, 0x00, 0x00]);
            return Ok(());
        }
        if idx == 0xFF && report.get(2) == Some(&0x80) && report.get(3) == Some(&0xB2) {
            // SET_REGISTER 0xB2: pairing lock / unpair.
            let (action, device) = (report.get(4).copied().unwrap_or(0), report.get(5).copied().unwrap_or(0));
            let st = self.rx.lock();
            let known = st.slots.iter().any(|h| h.lock().device_index == device);
            if action == 0x03 && !known {
                drop(st);
                // ERR_INVALID_VALUE.
                self.push(vec![0x10, 0xFF, 0x8F, 0x80, 0xB2, 0x03, 0x00]);
                return Ok(());
            }
            drop(st);
            self.push(vec![0x10, 0xFF, 0x80, 0xB2, 0x00, 0x00, 0x00]);
            let mut st = self.rx.lock();
            match action {
                0x01 => {
                    st.lock_open = true;
                    SimReceiver::notify(&mut st, vec![0x10, 0xFF, 0x4A, 0x01, 0x00, 0x00, 0x00]);
                    SimReceiver::try_pair(&mut st);
                }
                0x02 if st.lock_open => {
                    st.lock_open = false;
                    SimReceiver::notify(&mut st, vec![0x10, 0xFF, 0x4A, 0x00, 0x00, 0x00, 0x00]);
                }
                0x03 => {
                    st.slots.retain(|h| h.lock().device_index != device);
                    SimReceiver::notify(&mut st, vec![0x10, device, 0x40, 0x02, 0x00, 0x00, 0x00]);
                }
                _ => {}
            }
            return Ok(());
        }
        match self.rx.device(idx) {
            Some(h) => {
                let replies = h.lock().handle(report);
                for r in replies {
                    self.push(r);
                }
            }
            // HID++ 1.0 error 0x08 ERR_UNKNOWN_DEVICE.
            None => self.push(vec![
                0x10,
                idx,
                0x8F,
                report.get(2).copied().unwrap_or(0),
                report.get(3).copied().unwrap_or(0),
                0x08,
                0x00,
            ]),
        }
        Ok(())
    }

    fn read_timeout(&mut self, buf: &mut [u8], timeout: Duration) -> Result<usize> {
        let next = self.inbox.lock().unwrap_or_else(|e| e.into_inner()).pop_front();
        match next {
            Some(r) => {
                let n = r.len().min(buf.len());
                buf[..n].copy_from_slice(&r[..n]);
                Ok(n)
            }
            None => {
                std::thread::sleep(timeout.min(Duration::from_millis(5)));
                Ok(0)
            }
        }
    }
}
