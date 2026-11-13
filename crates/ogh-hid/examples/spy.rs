//! Manual hardware check of 0x8110 MouseButtonSpy (see
//! `docs/hidpp-buttons.md`, "Procédure de test matériel").
//!
//! ```text
//! spy                      # read only: button count, mapping, onboard mode
//! spy --listen [SECS]      # + startSpy, print events for SECS (default 20), stopSpy
//! spy --divert 3,5 [SECS]  # + host mode, mapping 0 for buttons 3 and 5 (0-based),
//!                          #   listen, then restore the identity mapping and the
//!                          #   original onboard mode
//! spy --sim ...            # the same against the built-in emulator
//! ```
//!
//! Everything written is volatile (RAM of the mouse): the mapping and the
//! spy state are lost at power-off, and the tool restores them before
//! exiting (Ctrl-C included is *not* handled: unplug / replug the mouse to
//! reset it if the tool is killed).

use std::time::{Duration, Instant};

use ogh_hid::features::button_spy::{ButtonMapping, ButtonMask};
use ogh_hid::features::ids;
use ogh_hid::features::onboard::OnboardMode;
use ogh_hid::{transport, Device, Notification};

fn main() {
    if let Err(e) = run() {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |f: &str| args.iter().position(|a| a == f);
    let secs = |i: usize| {
        args.get(i)
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(20)
    };
    let (mut dev, sim) = if flag("--sim").is_some() {
        let (d, s) = Device::open_simulated()?;
        (d, Some(s))
    } else {
        let info = transport::enumerate_hidpp()?
            .into_iter()
            .next()
            .ok_or("no Logitech HID++ interface found")?;
        println!("opening {}", info.path);
        (Device::open(&info)?, None)
    };
    if !dev.has_feature(ids::MOUSE_BUTTON_SPY) {
        return Err("the device has no 0x8110 MouseButtonSpy".into());
    }
    let count = dev.spy_button_count()?;
    let mapping = dev.button_mapping()?;
    let mode = dev.onboard_mode().ok();
    println!("{} — 0x8110: {count} buttons", dev.info().name);
    println!("mapping      : {:?}", &mapping.0[..usize::from(count)]);
    println!("onboard mode : {mode:?}");

    let divert: Option<Vec<u8>> = flag("--divert").map(|i| {
        args.get(i + 1)
            .map(|s| s.split(',').filter_map(|v| v.trim().parse().ok()).collect())
            .unwrap_or_default()
    });
    let listen = flag("--listen")
        .map(|i| secs(i + 1))
        .or_else(|| flag("--divert").map(|i| secs(i + 2)));
    let Some(seconds) = listen else {
        return Ok(());
    };

    if let Some(buttons) = &divert {
        dev.set_onboard_mode(OnboardMode::Host)?;
        let mut m = ButtonMapping::identity(count);
        for b in buttons {
            m.set(*b, 0);
        }
        dev.set_button_mapping(&m)?;
        println!("host mode, mapping now {:?}", &m.0[..usize::from(count)]);
    }
    let mut listener = dev.notification_listener()?;
    dev.set_button_spy(true)?;
    println!("spy started: press buttons for {seconds} s");
    if let Some(s) = &sim {
        // Demo input for --sim.
        let s = s.clone();
        std::thread::spawn(move || {
            for i in [0u8, 5, 7] {
                std::thread::sleep(Duration::from_millis(200));
                s.press_button(i);
                std::thread::sleep(Duration::from_millis(100));
                s.release_button(i);
            }
        });
    }
    let deadline = Instant::now() + Duration::from_secs(seconds);
    let mut prev = ButtonMask::NONE;
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        match listener.next(left)? {
            Some(Notification::Buttons(mask)) => {
                for (i, down) in mask.changes_since(prev) {
                    println!(
                        "  bit {i:2} (slot g{}) {}   raw 0x{:04X}",
                        i + 1,
                        if down { "down" } else { "up  " },
                        mask.0
                    );
                }
                prev = mask;
            }
            // Replies to our own requests (sw id != 0) are not interesting.
            Some(Notification::Other(r)) if r.sw_id() == 0 => println!(
                "  other notification: feature 0x{:02X} event {}",
                r.feature_index(),
                r.function()
            ),
            Some(Notification::Other(_)) => {}
            None => break,
        }
    }
    dev.set_button_spy(false)?;
    println!("spy stopped");
    if divert.is_some() {
        dev.set_button_mapping(&mapping)?;
        if let Some(m) = mode {
            dev.set_onboard_mode(m)?;
        }
        println!("mapping and onboard mode restored");
    }
    Ok(())
}
