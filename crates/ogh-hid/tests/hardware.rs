//! Real-hardware smoke test (read-only). Run on a machine where the G502 HERO
//! is visible (Windows host, or Linux with access to /dev/hidraw*):
//!
//! ```text
//! cargo test -p ogh-hid --test hardware -- --ignored --nocapture
//! ```

use ogh_hid::features::ids;
use ogh_hid::{transport, Device};

const G502_HERO_PID: u16 = 0xC08B;

#[test]
#[ignore = "needs a real Logitech G502 HERO"]
fn g502_hero_read_only_smoke() {
    let candidates = transport::enumerate_hidpp().expect("enumerate");
    let Some(info) = candidates.iter().find(|d| d.pid == G502_HERO_PID) else {
        eprintln!("no G502 HERO found among {candidates:#?}");
        return;
    };
    let mut dev = Device::open(info).expect("open G502 HERO");
    let id = dev.info().clone();
    eprintln!(
        "{} — HID++ {} — {} features",
        id.name,
        id.protocol,
        id.features.len()
    );
    assert!(id.protocol.is_hidpp20());
    for f in &id.features {
        eprintln!(
            "  [{:2}] 0x{:04X} v{} flags {:02X}",
            f.index, f.id, f.version, f.flags.0
        );
    }
    for fw in &id.firmware {
        eprintln!("  fw {:?} {}", fw.kind, fw.version_string());
    }
    if dev.has_feature(ids::ADJUSTABLE_DPI) {
        let d = dev.dpi().expect("dpi");
        eprintln!(
            "  dpi {} (default {}), {:?}",
            d.current, d.default, d.supported
        );
        assert!(d.supported.contains(d.current));
    }
    if dev.has_feature(ids::ADJUSTABLE_REPORT_RATE) {
        eprintln!("  rate {:?}", dev.report_rate().expect("rate"));
    }
    if dev.has_feature(ids::COLOR_LED_EFFECTS) {
        for z in dev.lighting_zones().expect("zones") {
            eprintln!(
                "  zone {} {:?} effects {:?} current {:?}",
                z.index,
                z.location,
                z.supported_effect_ids(),
                z.current
            );
        }
    }
    if dev.has_feature(ids::ONBOARD_PROFILES) {
        let p = dev.read_onboard_profiles().expect("onboard");
        eprintln!(
            "  onboard {:?} mode {:?} active {:#06x}",
            p.description, p.mode, p.active
        );
        for s in &p.slots {
            eprintln!(
                "   slot {} sector {:#06x} enabled {} rom {} name {:?} dpi {:?}",
                s.slot, s.sector, s.enabled, s.from_rom, s.profile.name, s.profile.dpi
            );
        }
    }
}
