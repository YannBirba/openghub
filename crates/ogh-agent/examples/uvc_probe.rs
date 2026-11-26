//! Probe of a webcam's UVC power line frequency (F-CAM-07): reads it,
//! writes 60 Hz, reads it back, then puts the first value back.

use ogh_agent::webcam::{enumerate, read_controls, set_control, SetControl};

fn value(path: &str) -> Option<i32> {
    match read_controls(path) {
        Ok(c) => c.iter().find(|c| c.name == "powerLineFrequency").map(|c| c.value),
        Err(e) => {
            println!("read error: {e}");
            None
        }
    }
}

fn main() {
    for cam in enumerate() {
        println!("camera {:?} {}", cam.name, cam.path);
        let before = value(&cam.path);
        println!("power line before: {before:?}");
        let want = if before == Some(2) { 1 } else { 2 };
        let r = set_control(&cam.path, &SetControl { name: "powerLineFrequency".into(), value: want, auto: None });
        println!("set {want}: {r:?}");
        println!("after: {:?}", value(&cam.path));
        if let Some(b) = before {
            let r = set_control(&cam.path, &SetControl { name: "powerLineFrequency".into(), value: b, auto: None });
            println!("restore {b}: {r:?} -> {:?}", value(&cam.path));
        }
    }
}
