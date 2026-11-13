//! 0x8110 MouseButtonSpy against the G502 HERO emulator: mapping, events,
//! and the notification listener (second handle, no polling).

use std::time::{Duration, Instant};

use ogh_hid::features::button_spy::{ButtonMapping, ButtonMask};
use ogh_hid::features::onboard::OnboardMode;
use ogh_hid::{Device, Notification};

#[test]
fn count_and_identity_mapping() {
    let (mut dev, _) = Device::open_simulated().unwrap();
    assert_eq!(dev.spy_button_count().unwrap(), 11);
    assert_eq!(dev.button_mapping().unwrap(), ButtonMapping::identity(11));
}

#[test]
fn mapping_disables_buttons_in_host_mode_only() {
    let (mut dev, sim) = Device::open_simulated().unwrap();
    let mut m = ButtonMapping::identity(11);
    m.set(3, 0); // G4 back
    dev.set_button_mapping(&m).unwrap();
    assert_eq!(dev.button_mapping().unwrap(), m);
    sim.set_buttons(0b1001); // left + back
    assert_eq!(sim.lock().native_buttons(), 0b0001, "back suppressed");
    dev.set_onboard_mode(OnboardMode::Onboard).unwrap();
    assert_eq!(
        sim.lock().native_buttons(),
        0b1001,
        "mapping ignored onboard"
    );
    let mut bad = m;
    bad.set(0, 17);
    assert!(dev.set_button_mapping(&bad).is_err());
}

#[test]
fn listener_receives_events_only_while_spying() {
    let (mut dev, sim) = Device::open_simulated().unwrap();
    let mut l = dev.notification_listener().unwrap();
    // Spy stopped: a press produces nothing.
    sim.press_button(5);
    sim.release_button(5);
    dev.set_button_spy(true).unwrap();
    // The reply to startSpy reaches the listener too (as `Other`).
    let mut got = Vec::new();
    let pressing = std::thread::spawn({
        let sim = sim.clone();
        move || {
            std::thread::sleep(Duration::from_millis(20));
            sim.press_button(5);
            sim.press_button(0);
            sim.release_button(5);
        }
    });
    let deadline = Instant::now() + Duration::from_secs(2);
    while got.len() < 3 && Instant::now() < deadline {
        if let Some(Notification::Buttons(m)) = l.next(Duration::from_millis(500)).unwrap() {
            got.push(m);
        }
    }
    pressing.join().unwrap();
    assert_eq!(
        got,
        vec![ButtonMask(0x20), ButtonMask(0x21), ButtonMask(0x01)]
    );
    dev.set_button_spy(false).unwrap();
    sim.release_button(0);
    // Only the stopSpy reply (if any) is left; no button event.
    while let Some(n) = l.next(Duration::from_millis(30)).unwrap() {
        assert!(matches!(n, Notification::Other(_)), "{n:?}");
    }
}

#[test]
fn listener_times_out_and_fails_when_unplugged() {
    let (dev, _sim) = Device::open_simulated().unwrap();
    let mut l = dev.notification_listener().unwrap();
    assert!(l.next(Duration::from_millis(20)).unwrap().is_none());
    drop(dev);
    assert!(l.next(Duration::from_secs(5)).is_err());
}

#[test]
fn requests_still_work_while_events_flow() {
    let (mut dev, sim) = Device::open_simulated().unwrap();
    let _l = dev.notification_listener().unwrap();
    dev.set_button_spy(true).unwrap();
    for i in 0..20u8 {
        sim.press_button(i % 11);
        sim.release_button(i % 11);
    }
    // Pending events on the main handle are skipped by the request path.
    assert_eq!(dev.dpi().unwrap().current, 800);
}
