//! In-memory emulator of a Logitech G502 HERO (046d:c08b) speaking HID++ 2.0.
//!
//! Used by the tests and by the UI "demo mode" (open [`SIM_G502_PATH`]). The
//! emulator implements the same wire protocol as the real mouse for the
//! features handled by this crate, with realistic state (DPI, report rate,
//! LED zones, onboard memory with directory / user / ROM sectors, CRCs).
//!
//! **Provenance of the simulated values.** Protocol behaviour follows the
//! public HID++ 2.0 documents and libratbag/Solaar. Device constants that are
//! documented elsewhere in this repo (`docs/data-model.md`: DPI 100–25600 step
//! 50, report rates 1000/500/250/125, 5 onboard slots, zones PRIMARY/LOGO,
//! effects OFF/FIXED/CYCLE/BREATHING, 11 buttons) are honoured. Everything
//! else (feature table order and versions, firmware strings, profile format id
//! 2, sector size 255 / count 16, ROM profile content, button order, control
//! ids) is a *plausible hypothesis* to be checked against `examples/probe.rs`
//! output on the real device.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use crate::error::{Hidpp20ErrorCode, Result};
use crate::features::color_led::{effect_id, LedEffect, Rgb};
use crate::features::dpi::{DpiList, DpiListEntry};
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
    pub report_period_ms: u8,
    pub report_bitmap: u8,
    pub led_ext_caps: u16,
    pub zones: Vec<SimZone>,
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
    write: Option<WriteSession>,
}

fn default_buttons() -> Vec<ButtonBinding> {
    // Hypothetical slot order; mirrors the physical G502 HERO controls.
    let mut b = vec![
        ButtonBinding::mouse_button(1), // left
        ButtonBinding::mouse_button(2), // right
        ButtonBinding::mouse_button(3), // middle
        ButtonBinding::mouse_button(4), // back (G4)
        ButtonBinding::mouse_button(5), // forward (G5)
        ButtonBinding::Special {
            function: special::SHIFT_DPI,
            data: 0,
        }, // sniper (G6)
        ButtonBinding::Special {
            function: special::PREV_DPI,
            data: 0,
        }, // G7
        ButtonBinding::Special {
            function: special::NEXT_DPI,
            data: 0,
        }, // G8
        ButtonBinding::Special {
            function: special::CYCLE_PROFILE,
            data: 0,
        }, // G9
        ButtonBinding::Special {
            function: special::TILT_LEFT,
            data: 0,
        },
        ButtonBinding::Special {
            function: special::TILT_RIGHT,
            data: 0,
        },
    ];
    b.resize(16, ButtonBinding::Disabled);
    b
}

fn make_profile(
    name: Option<&str>,
    dpi: [u16; 5],
    default_idx: u8,
    led: LedEffect,
) -> OnboardProfile {
    let mut p = OnboardProfile::blank();
    p.report_rate_ms = 1;
    p.default_dpi_index = default_idx;
    p.shift_dpi_index = 0;
    p.dpi = dpi;
    p.color = Rgb::new(0x00, 0xA0, 0xFF);
    p.buttons = default_buttons();
    let mut g = default_buttons();
    g[5] = ButtonBinding::Disabled;
    p.gshift_buttons = g;
    p.name = name.map(str::to_owned);
    p.leds = [led, led];
    p.alt_leds = [led, led];
    p
}

impl SimDevice {
    /// A G502 HERO in its factory-like state.
    pub fn g502_hero() -> Self {
        let onboard = OnboardDescription {
            memory_model: 1,
            profile_format: 2,
            macro_format: 1,
            profile_count: 5,
            profile_count_oob: 1,
            button_count: 11,
            sector_count: 16,
            sector_size: 255,
            mechanical_layout: 0x0A,
            various_info: 0x01,
        };
        let size = usize::from(onboard.sector_size);
        let cycle = LedEffect::Cycle {
            period_ms: 10_000,
            intensity: 100,
        };
        let mut memory = BTreeMap::new();
        let profiles = [
            make_profile(Some("Profil 1"), [400, 800, 1600, 2400, 3200], 2, cycle),
            make_profile(
                Some("FPS"),
                [400, 800, 1200, 1600, 3200],
                1,
                LedEffect::Fixed {
                    color: Rgb::new(0xFF, 0x20, 0x00),
                },
            ),
            make_profile(
                Some("Bureau"),
                [800, 1000, 1600, 3200, 6400],
                1,
                LedEffect::Breathing {
                    color: Rgb::new(0x00, 0xFF, 0x60),
                    period_ms: 4000,
                    waveform: 0,
                    intensity: 100,
                },
            ),
        ];
        for (i, p) in profiles.iter().enumerate() {
            if let Ok(s) = p.to_sector(size) {
                memory.insert(u16::try_from(i + 1).unwrap_or(1), s);
            }
        }
        // Slots 4 and 5 were never written: blank flash, invalid CRC.
        memory.insert(4, vec![0xFF; size]);
        memory.insert(5, vec![0xFF; size]);
        let dir = ProfileDirectory {
            entries: (1..=5)
                .map(|s| DirectoryEntry {
                    sector: s,
                    enabled: s <= 3,
                })
                .collect(),
        };
        if let Ok(d) = dir.to_sector(size) {
            memory.insert(DIRECTORY_SECTOR, d);
        }
        if let Ok(rom) = make_profile(None, [400, 800, 1600, 2400, 3200], 2, cycle).to_sector(size)
        {
            memory.insert(ROM_BASE + 1, rom);
        }
        let controls = [
            0x0050u16, 0x0051, 0x0052, 0x0053, 0x0056, 0x00FD, 0x00ED, 0x00EC, 0x00C4, 0x005B,
            0x005D,
        ]
        .iter()
        .enumerate()
        .map(|(i, cid)| ControlInfo {
            index: u8::try_from(i).unwrap_or(0),
            cid: *cid,
            tid: *cid,
            flags: if i < 5 { 0x31 } else { 0x30 },
            position: 0,
            group: if i < 5 { 1 } else { 2 },
            group_mask: 0x03,
            additional_flags: 0,
        })
        .collect();
        let zone = |location| SimZone {
            location,
            effects: vec![
                u16::from(effect_id::OFF),
                u16::from(effect_id::FIXED),
                u16::from(effect_id::CYCLE),
                u16::from(effect_id::BREATHING),
            ],
            effect_index: 2,
            params: cycle.params(),
            persisted: None,
        };
        let mut dev = Self {
            device_index: DEVICE_INDEX_WIRED,
            protocol: (4, 2),
            name: "G502 HERO Gaming Mouse".to_string(),
            kind: 3,
            features: vec![
                (ids::ROOT, 0, 0),
                (ids::FEATURE_SET, 0, 0),
                (ids::DEVICE_FW_VERSION, 0, 2),
                (ids::DEVICE_NAME, 0, 0),
                (ids::RESET, 0, 0),
                (ids::DFU_CONTROL_SIGNED, 0, 0),
                (ids::REPROG_CONTROLS_V4, 0, 4),
                (ids::ADJUSTABLE_DPI, 0, 0),
                (ids::ADJUSTABLE_REPORT_RATE, 0, 0),
                (ids::COLOR_LED_EFFECTS, 0, 4),
                (ids::ONBOARD_PROFILES, 0, 0),
                (ids::ENABLE_HIDDEN_FEATURES, 0x40, 0),
            ],
            dpi: 1600,
            default_dpi: 1000,
            dpi_list: DpiList {
                entries: vec![DpiListEntry::Range {
                    min: 100,
                    max: 25600,
                    step: 50,
                }],
            },
            report_period_ms: 1,
            report_bitmap: 0x8B,
            led_ext_caps: 0x0001,
            zones: vec![zone(1), zone(2)],
            onboard,
            onboard_mode: 1,
            current_profile: 1,
            current_dpi_index: 2,
            memory,
            write_log: Vec::new(),
            controls,
            inject_error: None,
            noisy: false,
            hidpp10_only: false,
            silent: false,
            request_count: 0,
            write: None,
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
            ids::ADJUSTABLE_REPORT_RATE => self.report_rate(f, p),
            ids::COLOR_LED_EFFECTS => self.color_led(f, p),
            ids::ONBOARD_PROFILES => self.onboard_profiles(f, p),
            ids::REPROG_CONTROLS_V4 => self.reprog(f, p),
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
            0 => Ok(vec![
                2, 0x12, 0x34, 0x56, 0x78, 0x00, 0x01, 0xC0, 0x8B, 0, 0, 0, 0,
            ]),
            1 => match p[0] {
                0 => Ok(vec![
                    0x00, b'U', b'1', b' ', 0x27, 0x01, 0x00, 0x06, 0x01, 0xC0, 0x8B,
                ]),
                1 => Ok(vec![
                    0x01, b'B', b'L', b'1', 0x14, 0x00, 0x00, 0x03, 0x00, 0xAA, 0xCE,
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

    fn color_led(&mut self, f: u8, p: &[u8]) -> HResult<Vec<u8>> {
        let zone_count = u8::try_from(self.zones.len()).unwrap_or(0);
        match f {
            0 => {
                let [eh, el] = self.led_ext_caps.to_be_bytes();
                Ok(vec![zone_count, 0x00, 0x00, eh, el])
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
                if self.led_ext_caps & 1 == 0 {
                    return Err(Hidpp20ErrorCode::Unsupported);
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
            4 => Ok(self.current_profile.to_be_bytes().to_vec()),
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

/// Shared handle on the emulator state.
#[derive(Clone)]
pub struct SimHandle(Arc<Mutex<SimDevice>>);

impl SimHandle {
    /// Locks the state (recovers from a poisoned lock).
    pub fn lock(&self) -> MutexGuard<'_, SimDevice> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Runs `f` with the state locked.
    pub fn with<R>(&self, f: impl FnOnce(&mut SimDevice) -> R) -> R {
        f(&mut self.lock())
    }
}

/// [`Transport`] backed by a [`SimDevice`].
pub struct SimTransport {
    dev: SimHandle,
    inbox: VecDeque<Vec<u8>>,
}

impl SimTransport {
    /// Wraps a device.
    pub fn new(dev: SimDevice) -> Self {
        Self {
            dev: SimHandle(Arc::new(Mutex::new(dev))),
            inbox: VecDeque::new(),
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

impl Transport for SimTransport {
    fn write(&mut self, report: &[u8]) -> Result<()> {
        let replies = self.dev.lock().handle(report);
        self.inbox.extend(replies);
        Ok(())
    }

    fn read_timeout(&mut self, buf: &mut [u8], timeout: Duration) -> Result<usize> {
        match self.inbox.pop_front() {
            Some(r) => {
                let n = r.len().min(buf.len());
                buf[..n].copy_from_slice(&r[..n]);
                Ok(n)
            }
            None => {
                std::thread::sleep(timeout.min(Duration::from_millis(2)));
                Ok(0)
            }
        }
    }
}
