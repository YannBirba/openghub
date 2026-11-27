//! Every feature exercised end-to-end against the G502 HERO emulator, whose
//! initial state mirrors the read-only probe of the real device
//! (`docs/evidence/g502-probe.md`).

use std::time::{Duration, Instant};

use ogh_hid::error::{Error, Hidpp20ErrorCode};
use ogh_hid::features::color_led::{LedEffect, Rgb, ZoneLocation};
use ogh_hid::features::device_name::DeviceKind;
use ogh_hid::features::onboard::macros::MacroItem;
use ogh_hid::features::onboard::{
    self, ButtonBinding, DirectoryEntry, OnboardMode, OnboardProfile, ProfileDirectory,
    WriteOptions,
};
use ogh_hid::features::{dpi, ids, root};
use ogh_hid::hidpp::{Channel, ProtocolVersion, Report, ReportKind};
use ogh_hid::sim::{self, SimHandle, SimTransport};
use ogh_hid::{transport, Device, EffectSource, Transport};

fn open() -> (Device, SimHandle) {
    Device::open_simulated().expect("open simulated device")
}

const CYAN: LedEffect = LedEffect::Fixed {
    color: Rgb::new(0x00, 0xFF, 0xFF),
};

#[test]
fn discovery_matches_real_device() {
    let (dev, _) = open();
    let info = dev.info();
    assert_eq!(info.protocol, ProtocolVersion { major: 4, minor: 2 });
    assert_eq!(info.name, "G502 HERO Gaming Mouse");
    assert_eq!(info.kind, Some(DeviceKind::Mouse));
    assert_eq!((info.vid, info.pid), (0x046D, 0xC08B));
    let table: Vec<(u16, u8)> = info.features.iter().map(|f| (f.id, f.version)).collect();
    assert_eq!(
        table,
        vec![
            (0x0000, 1),
            (0x0001, 1),
            (0x8070, 3),
            (0x0003, 2),
            (0x0005, 0),
            (0x1300, 0),
            (0x18A1, 0),
            (0x1E00, 0),
            (0x1E22, 0),
            (0x1EB0, 0),
            (0x2201, 1),
            (0x8060, 0),
            (0x8100, 0),
            (0x8110, 0),
            (0x00C2, 0),
            (0x1801, 0),
            (0x1802, 0),
            (0x1806, 5),
            (0x18B1, 0),
        ]
    );
    assert!(info.features[6].flags.hidden() && info.features[6].flags.engineering());
    assert!(info.features[7].flags.hidden() && !info.features[7].flags.engineering());
    assert!(!dev.has_feature(ids::REPROG_CONTROLS_V4));
    assert!(!dev.has_feature(ids::RGB_EFFECTS));
    let fw: Vec<String> = info.firmware.iter().map(|f| f.version_string()).collect();
    assert_eq!(fw, vec!["U1 27.03.B0010", "BOT 81.00.B0002"]);
    assert_eq!(
        (
            info.firmware[0].transport_pid,
            info.firmware[1].transport_pid
        ),
        (0xC08B, 0xAAE6)
    );
    assert_eq!(info.model_id.as_deref(), Some("C08B00000000"));
}

#[test]
fn root_get_feature_and_missing() {
    let mut ch = Channel::wired(Box::new(SimTransport::g502_hero()));
    let f = root::get_feature(&mut ch, ids::ONBOARD_PROFILES)
        .unwrap()
        .unwrap();
    assert_eq!((f.index, f.version), (12, 0));
    assert!(root::get_feature(&mut ch, 0x1B04).unwrap().is_none());
    assert_eq!(root::protocol_version(&mut ch).unwrap().to_string(), "4.2");
}

#[test]
fn hidpp10_device_is_detected_and_rejected() {
    let t = SimTransport::g502_hero();
    t.handle().with(|d| d.hidpp10_only = true);
    let mut ch = Channel::wired(Box::new(t));
    assert_eq!(ch.ping(1).unwrap(), ProtocolVersion::V1_0);

    let t = SimTransport::g502_hero();
    t.handle().with(|d| d.hidpp10_only = true);
    let r = Device::from_transport(Box::new(t), &sim::sim_device_info());
    assert!(matches!(r, Err(Error::Protocol(_))));
}

#[test]
fn notifications_and_stale_replies_are_ignored() {
    let (mut dev, h) = open();
    h.with(|d| d.noisy = true);
    assert_eq!(dev.dpi().unwrap().current, 800);
    assert_eq!(dev.report_rate().unwrap().current_hz, 1000);
}

#[test]
fn reads_block_until_input_arrives() {
    let mut t = SimTransport::g502_hero();
    let h = t.handle();
    let pusher = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(40));
        h.push_input(vec![
            0x11, 0xFF, 0x0C, 0x00, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16,
        ]);
    });
    let mut buf = [0u8; 64];
    let t0 = Instant::now();
    let n = t.read_timeout(&mut buf, Duration::from_secs(5)).unwrap();
    assert_eq!(n, 20);
    assert!(t0.elapsed() >= Duration::from_millis(30));
    assert!(t0.elapsed() < Duration::from_secs(2));
    pusher.join().unwrap();
}

#[test]
fn timeout_when_device_is_silent() {
    let t = SimTransport::g502_hero();
    let h = t.handle();
    h.with(|d| d.silent = true);
    let mut ch = Channel::wired(Box::new(t));
    ch.set_timeout(Duration::from_millis(50));
    let t0 = Instant::now();
    assert!(matches!(ch.ping(1), Err(Error::Timeout)));
    assert!(t0.elapsed() >= Duration::from_millis(50));
    // exactly one request went out: the wait did not re-send or spin
    assert_eq!(h.with(|d| d.request_count), 1);
}

#[test]
fn wrong_device_index_times_out() {
    let mut ch = Channel::new(Box::new(SimTransport::g502_hero()), 0x01);
    ch.set_timeout(Duration::from_millis(30));
    assert!(matches!(ch.request(0, 1, &[0, 0, 7]), Err(Error::Timeout)));
}

#[test]
fn hidpp20_errors_are_reported() {
    let mut ch = Channel::wired(Box::new(SimTransport::g502_hero()));
    match ch.request(0x40, 0, &[]) {
        Err(Error::Hidpp20 {
            feature_index: 0x40,
            function: 0,
            code: Hidpp20ErrorCode::InvalidFeatureIndex,
        }) => {}
        other => panic!("unexpected {other:?}"),
    }
    match ch.request(7, 9, &[]) {
        Err(Error::Hidpp20 {
            code: Hidpp20ErrorCode::InvalidFunctionId,
            ..
        }) => {}
        other => panic!("unexpected {other:?}"),
    }
    let (mut dev, h) = open();
    h.with(|d| d.inject_error = Some(Hidpp20ErrorCode::Busy));
    assert!(matches!(
        dev.dpi(),
        Err(Error::Hidpp20 {
            code: Hidpp20ErrorCode::Busy,
            ..
        })
    ));
    assert!(dev.dpi().is_ok());
}

#[test]
fn long_only_and_short_for_long_functions() {
    let mut ch = Channel::wired(Box::new(SimTransport::g502_hero()));
    ch.set_long_reports_only(true);
    assert_eq!(ch.ping(3).unwrap().major, 4);
    // setZoneEffect (0x8070 fn 3) squeezed into a short report must not crash the emulator
    let req = Report::hidpp20(ReportKind::Short, 0xFF, 2, 3, 1, &[0, 0, 0]).unwrap();
    assert!(ch.transact(&req).is_ok());
}

#[test]
fn dpi_get_set() {
    let (mut dev, h) = open();
    let s = dev.dpi().unwrap();
    assert_eq!((s.current, s.default), (800, 1000));
    assert_eq!(
        (s.supported.min(), s.supported.max(), s.supported.step()),
        (Some(100), Some(25600), Some(50))
    );
    assert_eq!(dev.set_dpi(3200).unwrap(), 3200);
    assert_eq!(h.with(|d| d.dpi), 3200);
    assert!(matches!(dev.set_dpi(3225), Err(Error::InvalidArgument(_))));
    assert!(matches!(dev.set_dpi(25650), Err(Error::InvalidArgument(_))));
    let i = dev.feature_index(ids::ADJUSTABLE_DPI).unwrap();
    assert!(matches!(
        dpi::set_dpi(dev.channel(), i, 0, 3225),
        Err(Error::Hidpp20 {
            code: Hidpp20ErrorCode::InvalidArgument,
            ..
        })
    ));
}

/// 0x8061 (F-DPI-11): wireless rates read on a corded device, set only
/// through a receiver, within the rates the receiver carries.
#[test]
fn extended_report_rate_wireless() {
    use ogh_hid::sim::{SimDevice, SimReceiver};
    let (mut corded, _) = Device::open_simulated_device(SimDevice::g502_hero().with_extended_report_rate(0x7F, 0x1F))
        .expect("open");
    assert!(!corded.info().wireless_link());
    let r = corded.wireless_report_rate().unwrap().unwrap();
    assert_eq!((r.current_hz, r.supported_hz.clone()), (1000, vec![2000, 1000, 500, 250, 125]));
    assert_eq!(corded.actual_report_rates().unwrap(), vec![8000, 4000, 2000, 1000, 500, 250, 125]);
    assert!(corded.set_wireless_report_rate(500).is_err(), "applies only on the wireless link");
    // No 0x8061 at all.
    let (mut plain, _) = open();
    assert!(matches!(plain.wireless_report_rate(), Err(Error::FeatureNotSupported(0x8061))));

    let rx = SimReceiver::new(vec![
        SimDevice::g502_hero().paired(1, 0x407F).with_extended_report_rate(0x7F, 0x1F),
        SimDevice::g502_hero().paired(2, 0x4079).with_extended_report_rate(0x7F, 0x1F).with_receiver_rate_limit(0x0F),
    ]);
    let mut found = ogh_hid::Device::open_all_paired(&SimReceiver::info(), || Ok(Box::new(rx.open())));
    assert_eq!(found.len(), 2);
    let (_, fast) = &mut found[0];
    assert!(fast.info().wireless_link());
    fast.set_wireless_report_rate(2000).unwrap();
    assert_eq!(fast.wireless_report_rate().unwrap().unwrap().current_hz, 2000);
    assert!(fast.set_wireless_report_rate(4000).is_err(), "not a wireless rate");
    assert!(fast.set_wireless_report_rate(300).is_err());
    let (_, limited) = &mut found[1];
    assert_eq!(limited.actual_report_rates().unwrap(), vec![1000, 500, 250, 125]);
    assert!(limited.set_wireless_report_rate(2000).is_err(), "the receiver stops at 1 kHz");
    limited.set_wireless_report_rate(250).unwrap();
    assert_eq!(limited.wireless_report_rate().unwrap().unwrap().current_hz, 250);
    assert_eq!(rx.device(2).unwrap().lock().ext_rate_codes, [3, 1]);
}

#[test]
fn report_rate_get_set() {
    let (mut dev, h) = open();
    let r = dev.report_rate().unwrap();
    assert_eq!(r.current_hz, 1000);
    assert_eq!(r.supported_hz, vec![1000, 500, 250, 125]);
    dev.set_report_rate(500).unwrap();
    assert_eq!(h.with(|d| d.report_period_ms), 2);
    assert!(dev.set_report_rate(333).is_err());
    assert!(dev.set_report_rate(200).is_err());
}

#[test]
fn lighting_zones_host_mode() {
    let (mut dev, h) = open();
    let zones = dev.lighting_zones().unwrap();
    assert_eq!(zones.len(), 2);
    assert_eq!(zones[0].location, ZoneLocation::Primary);
    assert_eq!(zones[1].location, ZoneLocation::Logo);
    // ids as reported by the real device: Off, Fixed, Breathing (0x0A), Cycle (0x03)
    assert_eq!(
        zones[0].supported_effect_ids(),
        vec![0x00, 0x01, 0x0A, 0x03]
    );
    // read back with getZoneEffect, as on the real device (ext caps 0 notwithstanding)
    let host = LedEffect::Fixed {
        color: Rgb::new(0x2D, 0x7D, 0x99),
    };
    assert_eq!(zones[0].current, Some(host));
    assert_eq!(zones[0].current_source, Some(EffectSource::Device));
    assert_eq!(
        zones[0].current_raw,
        Some((0x01, [0x2D, 0x7D, 0x99, 0x02, 0, 0, 0, 0, 0, 0]))
    );

    let red = LedEffect::Fixed {
        color: Rgb::new(0xFF, 0, 0),
    };
    dev.set_zone_effect(1, &red, true).unwrap();
    let z = h.with(|d| d.zones[1].clone());
    assert_eq!(z.effect_index, 1);
    assert_eq!(&z.params[..4], &[0xFF, 0, 0, 0]);
    assert_eq!(z.persisted.map(|p| p.0), Some(1));
    assert_eq!(dev.lighting_zones().unwrap()[1].current, Some(red));

    // Breathing is effect id 0x0A = index 2, Cycle is 0x03 = index 3 on this device
    let breathe = LedEffect::Breathing {
        color: Rgb::new(0, 0, 0xFF),
        period_ms: 2500,
        waveform: 0,
        intensity: 80,
    };
    dev.set_zone_effect(0, &breathe, false).unwrap();
    assert_eq!(h.with(|d| d.zones[0].effect_index), 2);
    assert_eq!(dev.lighting_zones().unwrap()[0].current, Some(breathe));
    let cycle = LedEffect::Cycle {
        period_ms: 8000,
        intensity: 0,
    };
    dev.set_zone_effect(0, &cycle, false).unwrap();
    assert_eq!(h.with(|d| d.zones[0].effect_index), 3);
    assert_eq!(&h.with(|d| d.zones[0].params)[5..8], &[0x1F, 0x40, 0x00]);

    // explicit ramp, like G HUB
    let p = red.with_ramp(ogh_hid::features::color_led::ramp::NO);
    dev.set_zone_effect_raw(0, 0x01, &p, false).unwrap();
    assert_eq!(
        dev.lighting_zones().unwrap()[0].current_raw,
        Some((0x01, p))
    );

    let ripple = LedEffect::Raw {
        effect_id: 0x0B,
        params: [0; 10],
    };
    assert!(matches!(
        dev.set_zone_effect(0, &ripple, false),
        Err(Error::InvalidArgument(_))
    ));
    assert!(dev.set_zone_effect(5, &red, false).is_err());
}

#[test]
fn lighting_fallbacks_when_not_readable() {
    let t = SimTransport::g502_hero();
    let h = t.handle();
    h.with(|d| d.zone_effect_readable = false);
    let mut dev = Device::from_transport(Box::new(t), &sim::sim_device_info()).unwrap();
    // host mode, unreadable, nothing set yet
    let z = dev.lighting_zones().unwrap();
    assert_eq!((z[0].current, z[0].current_source), (None, None));
    // set by this host
    let red = LedEffect::Fixed {
        color: Rgb::new(0xFF, 0, 0),
    };
    dev.set_zone_effect(1, &red, false).unwrap();
    let z = dev.lighting_zones().unwrap();
    assert_eq!(z[1].current, Some(red));
    assert_eq!(z[1].current_source, Some(EffectSource::SetByHost));
    // onboard mode: LEDs of the active profile
    dev.set_onboard_mode(OnboardMode::Onboard).unwrap();
    let z = dev.lighting_zones().unwrap();
    assert_eq!(z[0].current, Some(CYAN));
    assert_eq!(z[0].current_source, Some(EffectSource::OnboardProfile));
    dev.set_current_profile(3).unwrap();
    assert_eq!(
        dev.lighting_zones().unwrap()[0].current,
        Some(LedEffect::Cycle {
            period_ms: 8000,
            intensity: 0
        })
    );
}

#[test]
fn onboard_mode_and_profile_switch() {
    let (mut dev, h) = open();
    assert_eq!(dev.onboard_mode().unwrap(), OnboardMode::Host);
    assert_eq!(
        dev.current_profile().unwrap(),
        0,
        "host mode reports profile 0"
    );
    dev.set_onboard_mode(OnboardMode::Onboard).unwrap();
    assert_eq!(h.with(|d| d.onboard_mode), 1);
    assert_eq!(dev.current_profile().unwrap(), 1);
    dev.set_current_profile(3).unwrap();
    assert_eq!(dev.current_profile().unwrap(), 3);
    assert_eq!(dev.dpi().unwrap().current, 800);
    assert!(dev.set_current_profile(7).is_err());

    let i = dev.feature_index(ids::ONBOARD_PROFILES).unwrap();
    onboard::set_current_dpi_index(dev.channel(), i, 4).unwrap();
    assert_eq!(onboard::get_current_dpi_index(dev.channel(), i).unwrap(), 4);
    assert_eq!(
        dev.dpi().unwrap().current,
        800,
        "unused DPI level (0) is ignored"
    );
    assert!(onboard::set_current_dpi_index(dev.channel(), i, 5).is_err());
}

#[test]
fn read_onboard_profiles_as_observed() {
    let (mut dev, _) = open();
    let all = dev.read_onboard_profiles().unwrap();
    let d = all.description;
    assert_eq!(
        (d.memory_model, d.profile_format, d.macro_format),
        (1, 2, 1)
    );
    assert_eq!(
        (
            d.profile_count,
            d.profile_count_oob,
            d.button_count,
            d.sector_count,
            d.sector_size
        ),
        (5, 5, 11, 16, 256)
    );
    assert!(d.has_gshift() && d.corded());
    assert!(all.directory_valid);
    assert_eq!(all.mode, OnboardMode::Host);
    assert_eq!(all.active, 0);
    assert_eq!(all.slots.len(), 5);
    assert!(all.slots.iter().all(|s| s.enabled && !s.from_rom));
    let names: Vec<_> = all.slots.iter().map(|s| s.profile.name.clone()).collect();
    let def = Some("PROFILE_NAME_DEFAULT".to_string());
    assert_eq!(names, vec![def.clone(), def.clone(), def, None, None]);
    for s in &all.slots {
        assert_eq!(s.profile.dpi, [800, 0, 0, 0, 0]);
        assert_eq!(s.profile.report_rate_hz(), 1000);
    }
    let desc: Vec<String> = all.slots[0].profile.buttons[..11]
        .iter()
        .map(ButtonBinding::describe)
        .collect();
    assert_eq!(
        desc,
        vec![
            "Left Click",
            "Right Click",
            "Middle Click",
            "Disabled",
            "Back",
            "Macro @6:0x00",
            "Key Ctrl+F5",
            "Disabled",
            "Disabled",
            "Scroll Right",
            "Scroll Left"
        ]
    );
    let desc4: Vec<String> = all.slots[3].profile.buttons[5..11]
        .iter()
        .map(ButtonBinding::describe)
        .collect();
    assert_eq!(
        desc4,
        vec![
            "DPI Shift",
            "DPI Down",
            "DPI Up",
            "Profile Cycle",
            "Scroll Right",
            "Scroll Left"
        ]
    );
    assert_eq!(all.slots[0].profile.leds[0], CYAN);
    assert_eq!(
        all.slots[4].profile.leds[1],
        LedEffect::Fixed {
            color: Rgb::new(0x80, 0x00, 0xFF)
        }
    );
}

#[test]
fn rom_fallback_for_corrupted_slot() {
    let (mut dev, h) = open();
    h.with(|d| {
        if let Some(s) = d.memory.get_mut(&5) {
            s[10] ^= 0x55;
        }
    });
    let all = dev.read_onboard_profiles().unwrap();
    assert!(all.slots[4].from_rom);
    assert_eq!(all.slots[4].source_sector, 0x0105);
    assert!(!all.slots[3].from_rom);
}

#[test]
fn macros_are_decoded() {
    let (mut dev, _) = open();
    let m = dev.read_macro(6, 0).unwrap();
    assert_eq!(m.len(), 8);
    assert_eq!(
        m[0],
        MacroItem::KeyDown {
            modifiers: 0x01,
            key: 0xE0
        }
    );
    // the descriptions printed by the probe on the real device
    assert_eq!(
        onboard::macros::describe(&m),
        "↓LCtrl 50 ms ↓F5 50 ms ↑F5 50 ms ↑LCtrl"
    );
    assert_eq!(
        onboard::macros::describe(&dev.read_macro(6, 0x42).unwrap()),
        "↓2 ↑2 155 ms ↓1 ↑1"
    );
}

#[test]
fn raw_sector_roundtrip_with_crc() {
    let (mut dev, h) = open();
    let i = dev.feature_index(ids::ONBOARD_PROFILES).unwrap();
    for sector in [0u16, 1, 2, 3, 4, 5, 6, 0x0101, 0x0105] {
        let raw = onboard::read_sector(dev.channel(), i, sector, 256).unwrap();
        assert_eq!(
            raw,
            h.with(|d| d.memory[&sector].clone()),
            "sector {sector}"
        );
        match sector {
            0 => assert_eq!(
                ProfileDirectory::parse(&raw)
                    .unwrap()
                    .to_sector(256)
                    .unwrap(),
                raw
            ),
            6 => assert!(ogh_hid::crc::check_sector(&raw).is_ok()),
            _ => assert_eq!(
                OnboardProfile::parse(&raw).unwrap().to_sector(256).unwrap(),
                raw
            ),
        }
    }
    assert!(onboard::read_sector(dev.channel(), i, 0x0106, 256).is_err());
}

#[test]
fn write_profile_safely() {
    let (mut dev, h) = open();
    let mut p = dev.read_onboard_profiles().unwrap().slots[1]
        .profile
        .clone();
    p.name = Some("Ranked".into());
    p.dpi = [500, 1000, 1500, 2000, 2500];
    p.report_rate_ms = 2;
    p.buttons[5] = ButtonBinding::Key {
        modifiers: 0x01,
        key: 0x06,
    };
    p.leds[1] = LedEffect::Off;
    dev.write_onboard_profile(2, &p).unwrap();
    assert_eq!(h.with(|d| d.write_log.clone()), vec![2]);
    let again = dev.read_onboard_profiles().unwrap();
    assert_eq!(again.slots[1].profile, p);

    // directory, ROM, macro area, out of range: refused before any I/O
    for sector in [0u16, 0x0101, 6, 15, 16, 0x8000] {
        assert!(
            matches!(dev.write_onboard_profile(sector, &p), Err(Error::Unsafe(_))),
            "sector {sector:#x}"
        );
    }
    assert_eq!(h.with(|d| d.write_log.len()), 1);

    let i = dev.feature_index(ids::ONBOARD_PROFILES).unwrap();
    let desc = dev.onboard_description().unwrap();
    let mut bad = p.to_sector(256).unwrap();
    bad[1] ^= 1;
    assert!(matches!(
        onboard::write_sector(dev.channel(), i, &desc, 3, &bad, WriteOptions::default()),
        Err(Error::Crc { .. })
    ));
    assert_eq!(h.with(|d| d.write_log.len()), 1);
}

#[test]
fn write_directory_explicitly() {
    let (mut dev, h) = open();
    dev.write_onboard_profile(4, &OnboardProfile::blank())
        .unwrap();
    let dir = ProfileDirectory {
        entries: (1..=5)
            .map(|s| DirectoryEntry {
                sector: s,
                enabled: s != 5,
            })
            .collect(),
    };
    dev.write_profile_directory(&dir).unwrap();
    assert_eq!(h.with(|d| d.write_log.clone()), vec![4, 0]);
    let all = dev.read_onboard_profiles().unwrap();
    assert!(all.slots[3].enabled && !all.slots[4].enabled);
    assert_eq!(all.slots[3].profile, OnboardProfile::blank());
    let evil = ProfileDirectory {
        entries: vec![DirectoryEntry {
            sector: 6,
            enabled: true,
        }],
    };
    assert!(matches!(
        dev.write_profile_directory(&evil),
        Err(Error::Unsafe(_))
    ));
}

#[test]
fn reprog_controls_absent_on_g502_hero() {
    let (mut dev, _) = open();
    assert!(matches!(
        dev.controls(),
        Err(Error::FeatureNotSupported(0x1B04))
    ));
}

#[test]
fn open_simulator_through_transport_path() {
    let t = transport::open(sim::SIM_G502_PATH).unwrap();
    let mut ch = Channel::wired(t);
    assert_eq!(ch.ping(9).unwrap().major, 4);
    let dev = Device::open_path(sim::SIM_G502_PATH).unwrap();
    assert_eq!(dev.info().path, sim::SIM_G502_PATH);
    assert!(sim::sim_device_info().is_hidpp());
}

#[test]
fn serde_snapshot_is_serializable() {
    let (mut dev, _) = open();
    let all = dev.read_onboard_profiles().unwrap();
    let json = serde_json::to_string(&all).unwrap();
    assert!(json.contains("PROFILE_NAME_DEFAULT"));
    let back: onboard::OnboardProfiles = serde_json::from_str(&json).unwrap();
    assert_eq!(back, all);
}

/// F-DPI-08/09: the DPI LEDs (0x1300 LED 0, NV caps 0x07, as on the real
/// G502 HERO) light on a change only by default and can stay lit.
#[test]
fn dpi_leds_always_on_uses_the_nv_config() {
    let (mut dev, _sim) = ogh_hid::Device::open_simulated().unwrap();
    assert_eq!(dev.dpi_leds_always_on().unwrap(), Some(false));
    dev.set_dpi_leds_always_on(true).unwrap();
    assert_eq!(dev.dpi_leds_always_on().unwrap(), Some(true));
    dev.set_dpi_leds_always_on(false).unwrap();
    assert_eq!(dev.dpi_leds_always_on().unwrap(), Some(false));
}


/// F-BAT-01: a wireless device's battery (0x1004) is read in percent with
/// its charging state; a wired G502 has none.
#[test]
fn battery_of_a_wireless_variant() {
    use ogh_hid::features::battery::{Battery, Charge};
    use ogh_hid::sim::SimDevice;
    let (mut wired, _s) = ogh_hid::Device::open_simulated().unwrap();
    assert_eq!(wired.battery_feature(), None);
    assert_eq!(wired.battery().unwrap(), None);
    let (mut dev, sim) = ogh_hid::Device::open_simulated_device(SimDevice::g502_hero().with_unified_battery(64, 0)).unwrap();
    assert_eq!(dev.battery().unwrap(), Some(Battery { percent: Some(64), critical: false, charge: Charge::Discharging }));
    sim.lock().battery = Some((4, 1));
    assert_eq!(dev.battery().unwrap(), Some(Battery { percent: Some(4), critical: true, charge: Charge::Charging }));
}

/// F-PAI-02/08: the devices paired to a receiver are found at their index
/// (empty slots answer UnknownDevice at once), each on its own handle,
/// with its wireless product id; DPI and battery work through it.
#[test]
fn devices_behind_a_receiver() {
    use ogh_hid::sim::{SimDevice, SimReceiver};
    let rx = SimReceiver::new(vec![
        SimDevice::g502_hero().paired(1, 0x407F).with_unified_battery(80, 0),
        SimDevice::g502_hero().paired(3, 0x4079),
    ]);
    let started = Instant::now();
    let found = ogh_hid::Device::open_all_paired(&SimReceiver::info(), || Ok(Box::new(rx.open())));
    assert!(started.elapsed() < Duration::from_secs(2), "empty slots answer quickly: {:?}", started.elapsed());
    let idx: Vec<u8> = found.iter().map(|(i, _)| *i).collect();
    assert_eq!(idx, [1, 3]);
    let (_, mut first) = found.into_iter().next().unwrap();
    assert_eq!(first.info().pid, 0x407F, "wireless product id, not the receiver's");
    assert_eq!(first.info().device_index, 1);
    assert_eq!(first.battery().unwrap().and_then(|b| b.percent), Some(80));
    first.set_dpi(1600).unwrap();
    assert_eq!(rx.device(1).unwrap().lock().dpi, 1600);
    assert_eq!(rx.device(3).unwrap().lock().dpi, 800, "the other device is untouched");
    assert!(SimReceiver::info().is_receiver());
}

/// F-ONB-05/06/08: a slot leaves and rejoins the profile cycle (not the
/// last one), a profile is renamed, and one slot gets its factory profile
/// back while the others keep theirs.
#[test]
fn onboard_slot_enable_rename_and_restore_one() {
    let (mut dev, _sim) = Device::open_simulated().unwrap();
    let before = dev.read_onboard_profiles().unwrap();
    let n = before.slots.len() as u8;
    assert!(n >= 2);

    dev.set_onboard_slot_enabled(2, false).unwrap();
    let after = dev.read_onboard_profiles().unwrap();
    assert!(!after.slots[1].enabled && after.slots[0].enabled);
    assert_eq!(after.slots[1].profile, before.slots[1].profile, "only the directory changes");
    for s in 1..=n {
        if s != 1 {
            let _ = dev.set_onboard_slot_enabled(s, false);
        }
    }
    assert!(dev.set_onboard_slot_enabled(1, false).is_err(), "the last enabled slot stays");
    dev.set_onboard_slot_enabled(2, true).unwrap();
    assert!(dev.read_onboard_profiles().unwrap().slots[1].enabled);

    dev.rename_onboard_profile(3, "  Aim  ").unwrap();
    let renamed = dev.read_onboard_profiles().unwrap();
    assert_eq!(renamed.slots[2].profile.name.as_deref(), Some("Aim"));
    assert_eq!(renamed.slots[2].profile.dpi, before.slots[2].profile.dpi, "rest of the profile kept");
    assert!(dev.rename_onboard_profile(3, "   ").is_err());
    assert!(dev.rename_onboard_profile(3, &"x".repeat(25)).is_err());
    assert!(dev.rename_onboard_profile(3, &"é".repeat(24)).is_ok());
    assert!(dev.rename_onboard_profile(9, "x").is_err());

    // Slot 3 back to its ROM profile; slot 2 (disabled earlier, renamed?) untouched.
    dev.set_onboard_slot_enabled(3, false).unwrap();
    dev.restore_onboard_default_profile(3).unwrap();
    let restored = dev.read_onboard_profiles().unwrap();
    assert!(restored.slots[2].enabled, "restored slot enabled again");
    assert_ne!(restored.slots[2].profile.name.as_deref(), Some(&*"é".repeat(24)));
    assert_eq!(restored.slots[1].profile, renamed.slots[1].profile);
}

/// F-ONB-07: the profiles of a fragmented directory end up in sectors 1..n,
/// unchanged and in the same order; the current profile follows its sector.
#[test]
fn onboard_defragmentation_keeps_the_profiles() {
    let (mut dev, h) = open();
    for slot in 1..=5u8 {
        dev.rename_onboard_profile(slot, &format!("P{slot}")).unwrap();
    }
    let e = |sector, enabled| DirectoryEntry { sector, enabled };
    dev.write_profile_directory(&ProfileDirectory { entries: vec![e(4, true), e(2, false), e(5, true)] })
        .unwrap();
    dev.set_onboard_mode(OnboardMode::Onboard).unwrap();
    dev.set_current_profile(5).unwrap();
    let before = dev.read_onboard_profiles().unwrap();
    h.with(|d| d.write_log.clear());

    let mut steps = Vec::new();
    let report = dev.defragment_onboard_memory(&mut |p| steps.push(p)).unwrap();
    assert_eq!(
        report.moves,
        vec![onboard::DefragMove { from: 4, to: 1 }, onboard::DefragMove { from: 5, to: 3 }]
    );
    assert_eq!(report.current, Some((5, 3)));
    assert_eq!(h.with(|d| d.write_log.clone()), vec![1, 3, 0], "copies, then the directory");
    assert_eq!(steps.first(), Some(&0));
    assert_eq!(steps.last(), Some(&100));
    assert!(steps.windows(2).all(|w| w[0] <= w[1]), "{steps:?}");

    let after = dev.read_onboard_profiles().unwrap();
    assert!(after.directory_valid);
    let sectors: Vec<u16> = after.slots.iter().map(|s| s.sector).collect();
    assert_eq!(sectors, vec![1, 2, 3]);
    for (a, b) in after.slots.iter().zip(&before.slots) {
        assert_eq!(a.enabled, b.enabled);
        assert!(!a.from_rom);
        assert_eq!(a.profile, b.profile, "slot {} kept its profile", a.slot);
    }
    assert_eq!(after.slots[0].profile.name.as_deref(), Some("P4"));
    assert_eq!(dev.current_profile().unwrap(), 3);

    // Already contiguous: nothing is written.
    h.with(|d| d.write_log.clear());
    let again = dev.defragment_onboard_memory(&mut |_| {}).unwrap();
    assert!(again.moves.is_empty() && again.current.is_none());
    assert!(h.with(|d| d.write_log.is_empty()));
}

/// F-LGT-14: every zone goes off, then gets back exactly what it showed.
#[test]
fn lights_off_and_back() {
    use ogh_hid::features::color_led::LedEffect;
    let (mut dev, _sim) = Device::open_simulated().unwrap();
    let before: Vec<_> = dev.lighting_zones().unwrap().into_iter().map(|z| (z.index, z.current)).collect();
    assert!(!before.is_empty());
    let saved = dev.lights_off().unwrap();
    assert!(dev.lighting_zones().unwrap().iter().all(|z| z.current == Some(LedEffect::Off)));
    dev.restore_lights(&saved).unwrap();
    let after: Vec<_> = dev.lighting_zones().unwrap().into_iter().map(|z| (z.index, z.current)).collect();
    assert_eq!(after, before);
}

/// F-DPI-12: 0x2202 on a simulated mouse that announces it: X / Y ranges,
/// separate values and LOD written and read back; refusals off the grid.
#[test]
fn extended_dpi_xy_and_lod() {
    use ogh_hid::features::dpi_ext::{self, DpiParameters};
    use ogh_hid::sim::SimDevice;
    let (mut plain, _) = open();
    assert!(!plain.has_feature(ids::EXTENDED_ADJUSTABLE_DPI), "the real G502 HERO only has 0x2201");
    assert!(matches!(plain.dpi_ext(), Err(Error::FeatureNotSupported(0x2202))));

    let (mut dev, h) = Device::open_simulated_device(SimDevice::g502_hero().with_extended_dpi()).unwrap();
    let st = dev.dpi_ext().unwrap();
    assert!(st.capabilities.separate_y && st.capabilities.lod);
    assert_eq!((st.ranges_x.min(), st.ranges_x.max(), st.ranges_x.step()), (Some(100), Some(25600), Some(50)));
    assert_eq!(st.ranges_y.as_ref().and_then(|l| l.max()), Some(25600));
    assert_eq!(st.parameters.current, DpiParameters { x: 800, y: 800, lod: 1 });
    assert_eq!((st.parameters.default_x, st.parameters.default_y), (1000, 1000));

    let want = DpiParameters { x: 1600, y: 800, lod: 2 };
    assert_eq!(dev.set_dpi_xy(want).unwrap(), want);
    assert_eq!(h.with(|d| (d.dpi, d.dpi_ext.as_ref().map(|e| (e.dpi_y, e.lod)))), (1600, Some((800, 2))));
    assert_eq!(dev.dpi_ext().unwrap().parameters.current, want);
    assert_eq!(dev.dpi().unwrap().current, 1600, "0x2201 sees the X value");
    assert!(matches!(dev.set_dpi_xy(DpiParameters { x: 1625, y: 800, lod: 0 }), Err(Error::InvalidArgument(_))));
    assert!(matches!(dev.set_dpi_xy(DpiParameters { x: 800, y: 800, lod: 3 }), Err(Error::InvalidArgument(_))));
    let i = dev.feature_index(ids::EXTENDED_ADJUSTABLE_DPI).unwrap();
    assert!(matches!(
        dpi_ext::set_parameters(dev.channel(), i, 0, DpiParameters { x: 800, y: 30000, lod: 0 }),
        Err(Error::Hidpp20 { code: Hidpp20ErrorCode::InvalidArgument, .. })
    ));
}

/// F-LGT-19: LED effects written into a user profile are read back from
/// the onboard memory and shown by the mouse in onboard mode.
#[test]
fn onboard_lighting_read_back_from_memory() {
    let (mut dev, h) = Device::open_simulated().unwrap();
    let all = dev.read_onboard_profiles().unwrap();
    let slot = all.slots.iter().find(|s| !s.from_rom).unwrap();
    let (sector, mut profile) = (slot.sector, slot.profile.clone());
    let red = LedEffect::Fixed { color: Rgb::new(255, 0, 0) };
    let pulse = LedEffect::Breathing { color: Rgb::new(0, 0, 255), period_ms: 2500, waveform: 0, intensity: 80 };
    profile.set_led(0, red).unwrap();
    profile.set_led(1, pulse).unwrap();
    dev.write_onboard_profile(sector, &profile).unwrap();

    let back = dev.read_onboard_profiles().unwrap();
    let stored = back.slots.iter().find(|s| s.sector == sector).unwrap();
    assert_eq!(stored.profile.leds, [red, pulse]);

    dev.set_onboard_mode(OnboardMode::Onboard).unwrap();
    dev.set_current_profile(sector).unwrap();
    let shown: Vec<_> = dev.lighting_zones().unwrap().into_iter().map(|z| z.current).collect();
    assert_eq!(shown, [Some(red), Some(pulse)]);
    assert!(h.with(|d| d.onboard_mode == 1));
}

/// F-ASG-20: the simulated keyboard with each Fn inversion variant; the
/// state written is read back, 0x40A3 addresses the current host.
#[test]
fn keyboard_fn_inversion_variants() {
    use ogh_hid::sim::SimDevice;
    for feature in [ids::FN_INVERSION, ids::NEW_FN_INVERSION, ids::MULTI_HOST_FN_INVERSION] {
        let (mut dev, h) = Device::open_simulated_device(SimDevice::keyboard().with_fn_inversion(feature)).unwrap();
        assert_eq!(dev.info().kind, Some(DeviceKind::Keyboard));
        assert_eq!(dev.info().pid, sim::SIM_KEYBOARD_PID);
        h.with(|d| d.host_index = 1);
        let s = dev.fn_inversion().unwrap();
        assert!(!s.inverted, "{feature:04X}");
        assert_eq!(s.host, (feature == ids::MULTI_HOST_FN_INVERSION).then_some(1));
        assert_eq!(s.default_inverted.is_some(), feature != ids::FN_INVERSION);
        assert!(dev.set_fn_inversion(true).unwrap().inverted);
        assert!(h.with(|d| d.fn_inverted), "{feature:04X}: written to the device");
        assert!(!dev.set_fn_inversion(false).unwrap().inverted);
    }
    let (mut dev, _) = Device::open_simulated_device(SimDevice::keyboard()).unwrap();
    assert!(matches!(dev.fn_inversion(), Err(Error::FeatureNotSupported(_))));
}

/// F-ASG-19: 0x4521 disables the keys it announces and refuses others
/// before writing.
#[test]
fn keyboard_disable_keys() {
    use ogh_hid::sim::SimDevice;
    let (mut dev, h) = Device::open_simulated_device(SimDevice::keyboard().with_disable_keys(0x11)).unwrap();
    assert_eq!(dev.disabled_keys().unwrap(), (0x11, 0));
    assert_eq!(dev.set_disabled_keys(0x10).unwrap(), 0x10);
    assert_eq!(h.with(|d| d.disabled_keys), 0x10);
    let before = h.with(|d| d.request_count);
    assert!(matches!(dev.set_disabled_keys(0x02), Err(Error::InvalidArgument(_))));
    assert_eq!(h.with(|d| d.disabled_keys), 0x10, "nothing written");
    assert_eq!(h.with(|d| d.request_count), before + 1, "only the capabilities were read");
    assert_eq!(dev.set_disabled_keys(0).unwrap(), 0);
    let (mut mouse, _) = open();
    assert!(matches!(mouse.disabled_keys(), Err(Error::FeatureNotSupported(_))));
}

/// F-PAI-05: a multi-host mouse lists its host slots with their bus type
/// and name (names longer than one 14-byte chunk), forgets a paired host
/// and refuses the host in use before writing.
#[test]
fn multi_host_slots_and_removal() {
    use ogh_hid::features::hosts::{caps, Bus};
    use ogh_hid::sim::SimDevice;
    let mouse = SimDevice::g502_hero().with_hosts(0, &[(true, 1, ""), (true, 4, "Living-room laptop"), (false, 0, "")]);
    let (mut dev, h) = Device::open_simulated_device(mouse).unwrap();
    let (summary, list) = dev.hosts().unwrap();
    assert_eq!((summary.count, summary.current), (3, 0));
    assert_ne!(summary.capabilities & caps::DELETE, 0);
    assert_eq!(list.len(), 3);
    assert_eq!((list[0].bus, list[0].paired), (Bus::Equad, true));
    assert_eq!((list[1].bus, list[1].name.as_str()), (Bus::Ble, "Living-room laptop"));
    assert!(!list[2].paired);

    let before = h.with(|d| d.request_count);
    assert!(matches!(dev.delete_host(0), Err(Error::InvalidArgument(_))), "host in use");
    assert!(matches!(dev.delete_host(7), Err(Error::InvalidArgument(_))), "no such slot");
    assert_eq!(h.with(|d| d.request_count), before + 2, "only the summary was read");
    dev.delete_host(1).unwrap();
    assert!(!h.with(|d| d.hosts[1].0), "forgotten on the device");
    assert!(!dev.hosts().unwrap().1[1].paired);

    let (mut plain, _) = open();
    assert!(matches!(plain.hosts(), Err(Error::FeatureNotSupported(_))));
}

/// F-AUD-04: the simulated G535 (HeadsetControl's fixed-index commands)
/// opens with the root feature only, takes its sidetone level, echoes it
/// and refuses a level above 100; a mouse has no sidetone command.
#[test]
fn headset_sidetone_at_its_fixed_index() {
    use ogh_hid::features::headset::G535_PID;
    use ogh_hid::sim::SimDevice;
    let (mut dev, sim) = Device::open_simulated_device(SimDevice::g535()).unwrap();
    assert_eq!(dev.info().pid, G535_PID);
    assert!(dev.info().features.is_empty(), "no feature set: nothing announced");
    assert_eq!(dev.headset().map(|m| m.model_id), Some("g535"));
    assert_eq!(sim.lock().headset_sidetone, Some(0));
    assert_eq!(dev.set_sidetone(42).unwrap(), 42);
    assert_eq!(sim.lock().headset_sidetone, Some(42));
    assert_eq!(dev.set_sidetone(0).unwrap(), 0);
    assert!(matches!(dev.set_sidetone(101), Err(Error::InvalidArgument(_))), "checked before sending");
    // A level the device refuses comes back as its HID++ error.
    let s = dev.headset().and_then(|m| m.sidetone).unwrap();
    let r = dev.channel().request(s.index, s.function, &[150]);
    assert!(matches!(r, Err(Error::Hidpp20 { code: Hidpp20ErrorCode::InvalidArgument, .. })), "{r:?}");
    assert!(dev.channel().request(0x07, 1, &[1]).is_err(), "no other index");
    assert_eq!(sim.lock().headset_sidetone, Some(0));

    let (mut mouse, _) = open();
    assert!(mouse.headset().is_none());
    assert!(mouse.set_sidetone(10).is_err());
}

/// F-WHL-01: the simulated G920 answers 0x8123 as the Linux kernel drives
/// it: operating range, gain and the autocenter spring kept in one slot.
#[test]
fn wheel_force_feedback() {
    use ogh_hid::sim::SimDevice;
    let (mut dev, h) = Device::open_simulated_device(SimDevice::wheel()).unwrap();
    assert_eq!(dev.info().kind, Some(DeviceKind::SteeringWheel));
    let s = dev.force_feedback().unwrap();
    assert_eq!((s.slots, s.range, s.gain), (16, 900, 0xFFFF));
    assert_eq!(dev.set_wheel_range(540).unwrap(), 540);
    assert_eq!(dev.set_wheel_range(2000).unwrap(), 900, "clamped like the kernel");
    assert_eq!(dev.set_wheel_range(90).unwrap(), 180);
    dev.set_wheel_gain(0x8000).unwrap();
    assert_eq!(h.with(|d| d.wheel.as_ref().map(|w| w.gain)), Some(0x8000));
    dev.set_wheel_autocenter(0x4000).unwrap();
    let first = h.with(|d| d.wheel.as_ref().and_then(|w| w.autocenter));
    assert_eq!(first, Some((1, 0x4000)));
    dev.set_wheel_autocenter(0x2000).unwrap();
    assert_eq!(h.with(|d| d.wheel.as_ref().and_then(|w| w.autocenter)), Some((1, 0x2000)), "same slot reused");
    dev.set_wheel_autocenter(0).unwrap();
    let w = h.with(|d| d.wheel.clone()).unwrap();
    assert_eq!((w.autocenter, w.used), (None, 0), "no force: the spring is destroyed");
    let (mut mouse, _) = open();
    assert!(matches!(mouse.force_feedback(), Err(Error::FeatureNotSupported(_))));
}

/// F-WHL-01: the centering spring holds one slot however often it is
/// set, none at force 0, and gives it back when the device is closed.
#[test]
fn wheel_autocenter_does_not_leak_slots() {
    use ogh_hid::sim::SimDevice;
    let (mut dev, h) = Device::open_simulated_device(SimDevice::wheel()).unwrap();
    let used = || h.with(|d| d.wheel.as_ref().map(|w| w.used)).unwrap();
    for _ in 0..40 {
        dev.set_wheel_autocenter(0).unwrap();
    }
    assert_eq!(used(), 0, "nothing downloaded at force 0");
    for n in 1..=40u16 {
        dev.set_wheel_autocenter(n * 1000).unwrap();
        assert_eq!(used().count_ones(), 1, "one slot after {n} applications");
        if n % 3 == 0 {
            dev.set_wheel_autocenter(0).unwrap();
            assert_eq!(used(), 0);
        }
    }
    drop(dev);
    let w = h.with(|d| d.wheel.clone()).unwrap();
    assert_eq!((w.autocenter, w.used), (None, 0), "spring destroyed at close");
}

/// F-WHL-01: 0x8123 is written only to the wheels the Linux kernel drives
/// with it (G920, G923 for Xbox).
#[test]
fn wheel_writes_need_a_kernel_wheel() {
    use ogh_hid::sim::SimDevice;
    let mut other = SimDevice::wheel();
    other.usb_pid = Some(0xC266);
    other.transport_pid = 0xC266;
    let (mut dev, h) = Device::open_simulated_device(other).unwrap();
    assert!(dev.force_feedback().is_ok(), "reading is harmless");
    assert!(matches!(dev.set_wheel_range(540), Err(Error::FeatureNotSupported(_))));
    assert!(matches!(dev.set_wheel_gain(0), Err(Error::FeatureNotSupported(_))));
    assert!(matches!(dev.set_wheel_autocenter(0x4000), Err(Error::FeatureNotSupported(_))));
    assert_eq!(h.with(|d| d.wheel.clone()).unwrap(), ogh_hid::sim::SimWheel::default(), "nothing written");
}
