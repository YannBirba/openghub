//! Every feature exercised end-to-end against the G502 HERO emulator.

use std::time::Duration;

use ogh_hid::error::{Error, Hidpp20ErrorCode};
use ogh_hid::features::color_led::{LedEffect, Rgb, ZoneLocation};
use ogh_hid::features::device_name::DeviceKind;
use ogh_hid::features::onboard::{
    self, DirectoryEntry, OnboardMode, OnboardProfile, ProfileDirectory, WriteOptions,
};
use ogh_hid::features::{dpi, ids, root};
use ogh_hid::hidpp::{Channel, ProtocolVersion};
use ogh_hid::sim::{self, SimTransport};
use ogh_hid::{transport, Device};

fn open() -> (Device, ogh_hid::sim::SimHandle) {
    Device::open_simulated().expect("open simulated device")
}

#[test]
fn discovery_and_identity() {
    let (dev, _) = open();
    let info = dev.info();
    assert_eq!(info.protocol, ProtocolVersion { major: 4, minor: 2 });
    assert_eq!(info.name, "G502 HERO Gaming Mouse");
    assert_eq!(info.kind, Some(DeviceKind::Mouse));
    assert_eq!((info.vid, info.pid), (0x046D, 0xC08B));
    assert_eq!(info.features.len(), 12);
    assert_eq!(info.features[0].id, ids::ROOT);
    for id in [
        ids::FEATURE_SET,
        ids::DEVICE_FW_VERSION,
        ids::DEVICE_NAME,
        ids::REPROG_CONTROLS_V4,
        ids::ADJUSTABLE_DPI,
        ids::ADJUSTABLE_REPORT_RATE,
        ids::COLOR_LED_EFFECTS,
        ids::ONBOARD_PROFILES,
    ] {
        assert!(dev.has_feature(id), "missing 0x{id:04X}");
    }
    assert!(!dev.has_feature(ids::RGB_EFFECTS));
    assert!(info.features.iter().any(|f| f.flags.hidden()));
    assert_eq!(info.firmware.len(), 2);
    assert_eq!(info.firmware[0].version_string(), "U1 27.01.B0006");
    assert!(info.firmware[0].active);
    assert_eq!(info.unit_id.as_deref(), Some("12345678"));
}

#[test]
fn root_get_feature_and_missing() {
    let t = SimTransport::g502_hero();
    let mut ch = Channel::wired(Box::new(t));
    let f = root::get_feature(&mut ch, ids::ONBOARD_PROFILES)
        .unwrap()
        .unwrap();
    assert_eq!(f.index, 10);
    assert!(root::get_feature(&mut ch, 0x4521).unwrap().is_none());
    assert_eq!(root::protocol_version(&mut ch).unwrap().to_string(), "4.2");
}

#[test]
fn hidpp10_device_is_detected() {
    let t = SimTransport::g502_hero();
    t.handle().with(|d| d.hidpp10_only = true);
    let mut ch = Channel::wired(Box::new(t));
    assert_eq!(ch.ping(1).unwrap(), ProtocolVersion::V1_0);
}

#[test]
fn hidpp10_device_rejected_by_facade() {
    let t = SimTransport::g502_hero();
    t.handle().with(|d| d.hidpp10_only = true);
    let r = Device::from_transport(Box::new(t), &sim::sim_device_info());
    assert!(matches!(r, Err(Error::Protocol(_))));
}

#[test]
fn notifications_and_stale_replies_are_ignored() {
    let (mut dev, h) = open();
    h.with(|d| d.noisy = true);
    assert_eq!(dev.dpi().unwrap().current, 1600);
    assert_eq!(dev.report_rate().unwrap().current_hz, 1000);
}

#[test]
fn timeout_when_device_is_silent() {
    let t = SimTransport::g502_hero();
    t.handle().with(|d| d.silent = true);
    let mut ch = Channel::wired(Box::new(t));
    ch.set_timeout(Duration::from_millis(30));
    assert!(matches!(ch.ping(1), Err(Error::Timeout)));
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
    // the channel recovers
    assert!(dev.dpi().is_ok());
}

#[test]
fn long_only_transport_still_works() {
    let mut ch = Channel::wired(Box::new(SimTransport::g502_hero()));
    ch.set_long_reports_only(true);
    assert_eq!(ch.ping(3).unwrap().major, 4);
}

#[test]
fn dpi_get_set() {
    let (mut dev, h) = open();
    let s = dev.dpi().unwrap();
    assert_eq!((s.current, s.default), (1600, 1000));
    assert_eq!(
        (s.supported.min(), s.supported.max(), s.supported.step()),
        (Some(100), Some(25600), Some(50))
    );
    assert_eq!(dev.set_dpi(3200).unwrap(), 3200);
    assert_eq!(h.with(|d| d.dpi), 3200);
    assert_eq!(dev.dpi().unwrap().current, 3200);
    assert!(matches!(dev.set_dpi(3225), Err(Error::InvalidArgument(_))));
    assert!(matches!(dev.set_dpi(25650), Err(Error::InvalidArgument(_))));
    // the device itself also refuses (bypassing the facade check)
    let i = dev.feature_index(ids::ADJUSTABLE_DPI).unwrap();
    assert!(matches!(
        dpi::set_dpi(dev.channel(), i, 0, 3225),
        Err(Error::Hidpp20 {
            code: Hidpp20ErrorCode::InvalidArgument,
            ..
        })
    ));
}

#[test]
fn report_rate_get_set() {
    let (mut dev, h) = open();
    let r = dev.report_rate().unwrap();
    assert_eq!(r.current_hz, 1000);
    assert_eq!(r.supported_hz, vec![1000, 500, 250, 125]);
    dev.set_report_rate(500).unwrap();
    assert_eq!(h.with(|d| d.report_period_ms), 2);
    assert_eq!(dev.report_rate().unwrap().current_hz, 500);
    assert!(dev.set_report_rate(333).is_err());
    assert!(dev.set_report_rate(200).is_err());
}

#[test]
fn lighting_zones_and_effects() {
    let (mut dev, h) = open();
    let zones = dev.lighting_zones().unwrap();
    assert_eq!(zones.len(), 2);
    assert_eq!(zones[0].location, ZoneLocation::Primary);
    assert_eq!(zones[1].location, ZoneLocation::Logo);
    assert_eq!(
        zones[0].supported_effect_ids(),
        vec![0x00, 0x01, 0x03, 0x0A]
    );
    assert_eq!(
        zones[0].current,
        Some(LedEffect::Cycle {
            period_ms: 10_000,
            intensity: 100
        })
    );

    let red = LedEffect::Fixed {
        color: Rgb::new(0xFF, 0, 0),
    };
    dev.set_zone_effect(1, &red, true).unwrap();
    let z = h.with(|d| d.zones[1].clone());
    assert_eq!(z.effect_index, 1);
    assert_eq!(&z.params[..3], &[0xFF, 0, 0]);
    assert_eq!(z.persisted.map(|p| p.0), Some(1));
    assert_eq!(dev.lighting_zones().unwrap()[1].current, Some(red));

    let breathe = LedEffect::Breathing {
        color: Rgb::new(0, 0, 0xFF),
        period_ms: 2500,
        waveform: 0,
        intensity: 80,
    };
    dev.set_zone_effect(0, &breathe, false).unwrap();
    assert_eq!(dev.lighting_zones().unwrap()[0].current, Some(breathe));
    assert!(h.with(|d| d.zones[0].persisted.is_none()));

    dev.set_zone_effect(0, &LedEffect::Off, false).unwrap();
    assert_eq!(
        dev.lighting_zones().unwrap()[0].current,
        Some(LedEffect::Off)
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
fn onboard_mode_and_profile_switch() {
    let (mut dev, h) = open();
    assert_eq!(dev.onboard_mode().unwrap(), OnboardMode::Onboard);
    dev.set_onboard_mode(OnboardMode::Host).unwrap();
    assert_eq!(h.with(|d| d.onboard_mode), 2);
    assert_eq!(dev.onboard_mode().unwrap(), OnboardMode::Host);
    dev.set_onboard_mode(OnboardMode::Onboard).unwrap();

    assert_eq!(dev.current_profile().unwrap(), 1);
    dev.set_current_profile(3).unwrap();
    assert_eq!(dev.current_profile().unwrap(), 3);
    // profile 3 ("Bureau") default DPI index 1 = 1000
    assert_eq!(dev.dpi().unwrap().current, 1000);
    // slot 4 is blank flash: refused by the device
    assert!(dev.set_current_profile(4).is_err());

    let i = dev.feature_index(ids::ONBOARD_PROFILES).unwrap();
    onboard::set_current_dpi_index(dev.channel(), i, 4).unwrap();
    assert_eq!(onboard::get_current_dpi_index(dev.channel(), i).unwrap(), 4);
    assert_eq!(dev.dpi().unwrap().current, 6400);
    assert!(onboard::set_current_dpi_index(dev.channel(), i, 5).is_err());
}

#[test]
fn read_onboard_profiles_with_rom_fallback() {
    let (mut dev, _) = open();
    let all = dev.read_onboard_profiles().unwrap();
    let d = all.description;
    assert_eq!(
        (d.profile_count, d.button_count, d.sector_size),
        (5, 11, 255)
    );
    assert!(d.has_gshift() && d.corded());
    assert!(all.directory_valid);
    assert_eq!(all.mode, OnboardMode::Onboard);
    assert_eq!(all.active, 1);
    assert_eq!(all.slots.len(), 5);
    let names: Vec<_> = all.slots.iter().map(|s| s.profile.name.clone()).collect();
    assert_eq!(
        names,
        vec![
            Some("Profil 1".into()),
            Some("FPS".into()),
            Some("Bureau".into()),
            None,
            None
        ]
    );
    for s in &all.slots[..3] {
        assert!(s.enabled && !s.from_rom && s.source_sector == s.sector);
    }
    for s in &all.slots[3..] {
        assert!(!s.enabled && s.from_rom && s.source_sector == 0x0101);
    }
    let p1 = &all.slots[0].profile;
    assert_eq!(p1.dpi, [400, 800, 1600, 2400, 3200]);
    assert_eq!(p1.default_dpi_index, 2);
    assert_eq!(p1.report_rate_hz(), 1000);
    assert_eq!(p1.buttons[0], onboard::ButtonBinding::MouseButtons(0x0001));
    assert_eq!(
        all.slots[1].profile.leds[0],
        LedEffect::Fixed {
            color: Rgb::new(0xFF, 0x20, 0x00)
        }
    );
}

#[test]
fn raw_sector_roundtrip_with_crc() {
    let (mut dev, h) = open();
    let i = dev.feature_index(ids::ONBOARD_PROFILES).unwrap();
    for sector in [0u16, 1, 2, 3, 0x0101] {
        let raw = onboard::read_sector(dev.channel(), i, sector, 255).unwrap();
        assert_eq!(
            raw,
            h.with(|d| d.memory[&sector].clone()),
            "sector {sector}"
        );
        if sector == 0 {
            let dir = ProfileDirectory::parse(&raw).unwrap();
            assert_eq!(dir.to_sector(255).unwrap(), raw);
        } else {
            let p = OnboardProfile::parse(&raw).unwrap();
            assert_eq!(p.to_sector(255).unwrap(), raw, "sector {sector}");
        }
    }
    // ROM sector and unknown sectors are read-protected by the device logic
    assert!(onboard::read_sector(dev.channel(), i, 0x0105, 255).is_err());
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
    p.buttons[5] = onboard::ButtonBinding::Key {
        modifiers: 0x01,
        key: 0x06,
    };
    p.leds[1] = LedEffect::Off;
    dev.write_onboard_profile(2, &p).unwrap();
    assert_eq!(h.with(|d| d.write_log.clone()), vec![2]);

    let again = dev.read_onboard_profiles().unwrap();
    assert_eq!(again.slots[1].profile, p);
    assert!(!again.slots[1].from_rom);

    // Refused before any I/O
    for sector in [0u16, 0x0101, 16, 0x8000] {
        assert!(
            matches!(dev.write_onboard_profile(sector, &p), Err(Error::Unsafe(_))),
            "sector {sector:#x}"
        );
    }
    assert_eq!(h.with(|d| d.write_log.len()), 1);

    // Low-level write with a corrupted CRC is refused
    let i = dev.feature_index(ids::ONBOARD_PROFILES).unwrap();
    let desc = dev.onboard_description().unwrap();
    let mut bad = p.to_sector(255).unwrap();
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
    // enable slot 4 after writing a profile into it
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
    assert!(all.slots[3].enabled && !all.slots[3].from_rom);
    assert_eq!(all.slots[3].profile, OnboardProfile::blank());
    // A directory pointing at ROM is refused
    let evil = ProfileDirectory {
        entries: vec![DirectoryEntry {
            sector: 0x0101,
            enabled: true,
        }],
    };
    assert!(matches!(
        dev.write_profile_directory(&evil),
        Err(Error::Unsafe(_))
    ));
}

#[test]
fn reprog_controls() {
    let (mut dev, _) = open();
    let c = dev.controls().unwrap();
    assert_eq!(c.len(), 11);
    assert_eq!(c[0].cid, 0x0050);
    assert!(c[0].is_mouse_button() && c[0].is_reprogrammable());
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
    assert!(json.contains("\"Bureau\""));
    let back: ogh_hid::features::onboard::OnboardProfiles = serde_json::from_str(&json).unwrap();
    assert_eq!(back, all);
}

#[test]
fn short_requests_for_long_functions_do_not_crash_the_emulator() {
    use ogh_hid::hidpp::{Report, ReportKind};
    let mut ch = Channel::wired(Box::new(SimTransport::g502_hero()));
    // setZoneEffect (0x8070 fn 3) squeezed into a short report: zone 0, effect 0
    let req = Report::hidpp20(ReportKind::Short, 0xFF, 9, 3, 1, &[0, 0, 0]).unwrap();
    assert!(ch.transact(&req).is_ok());
}
