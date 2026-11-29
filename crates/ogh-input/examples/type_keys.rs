//! Types `ogh` with the platform's synthetic input (CGEvent on macOS,
//! SendInput on Windows, uinput on Linux) into the focused window; used by
//! scripts/macos-smoke.sh to check that injected keys reach an application.

use std::time::Duration;

use ogh_input::{platform_synth, InputEvent};

fn main() {
    let mut synth = platform_synth();
    // HID usages of o, g, h.
    for usage in [0x12u16, 0x0A, 0x0B] {
        for down in [true, false] {
            if let Err(e) = synth.send(InputEvent::key(usage, down)) {
                eprintln!("input refused: {e}");
                std::process::exit(1);
            }
            std::thread::sleep(Duration::from_millis(30));
        }
    }
}
