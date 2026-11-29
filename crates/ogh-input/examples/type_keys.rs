//! Types `ogh` with the platform's synthetic input (CGEvent on macOS,
//! SendInput on Windows, uinput on Linux) into the focused window; used by
//! scripts/macos-smoke.sh to check that injected keys reach an application.

use std::time::Duration;

use ogh_input::{platform_synth, InputEvent};

fn main() {
    let mut synth = platform_synth();
    let mut send = |usage: u16, down: bool| {
        if let Err(e) = synth.send(InputEvent::key(usage, down)) {
            eprintln!("input refused: {e}");
            std::process::exit(1);
        }
        std::thread::sleep(Duration::from_millis(30));
    };
    // HID usages of o, g, h.
    for usage in [0x12u16, 0x0A, 0x0B] {
        send(usage, true);
        send(usage, false);
    }
    // `copy`: select all and copy with the platform's shortcut modifier
    // (Command on macOS, Control elsewhere), so the typed text can be read
    // back from the clipboard without scripting the application.
    if std::env::args().any(|a| a == "copy") {
        let modifier = if cfg!(target_os = "macos") { 0xE3 } else { 0xE0 };
        for usage in [0x04u16, 0x06] {
            send(modifier, true);
            send(usage, true);
            send(usage, false);
            send(modifier, false);
        }
    }
}
