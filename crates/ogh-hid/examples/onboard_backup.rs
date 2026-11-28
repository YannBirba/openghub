//! Raw backup and restore of a mouse's onboard memory (HID++ 0x8100), to try
//! an onboard write on a real device and put its sectors back exactly.
//!
//! ```text
//! cargo run -p ogh-hid --example onboard_backup -- backup  /dev/hidrawN DIR
//! cargo run -p ogh-hid --example onboard_backup -- restore /dev/hidrawN DIR SECTOR
//! cargo run -p ogh-hid --example onboard_backup -- compare /dev/hidrawN DIR
//! ```
//!
//! `backup` saves the directory (sector 0) and every user profile sector as
//! `sector-XXXX.bin`. `restore` writes one saved user profile sector back
//! (same safety checks as the agent: no directory, ROM or macro sector) and
//! reads it again to check every byte. `compare` reads the device and says
//! which saved sectors differ.

use std::path::{Path, PathBuf};

use ogh_hid::features::ids;
use ogh_hid::features::onboard::{self, WriteOptions};
use ogh_hid::Device;

fn file(dir: &Path, sector: u16) -> PathBuf {
    dir.join(format!("sector-{sector:04X}.bin"))
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (cmd, path, dir) = match args.as_slice() {
        [c, p, d, ..] => (c.as_str(), p.as_str(), Path::new(d)),
        _ => return Err("usage: backup|restore|compare /dev/hidrawN DIR [SECTOR]".into()),
    };
    let mut dev = Device::open_path(path).map_err(|e| format!("open {path}: {e}"))?;
    let idx = dev.feature_index(ids::ONBOARD_PROFILES).ok_or("no onboard profiles (0x8100)")?;
    let desc = onboard::description(dev.channel(), idx).map_err(|e| e.to_string())?;
    let profiles = dev.read_onboard_profiles().map_err(|e| e.to_string())?;
    let sectors: Vec<u16> =
        std::iter::once(0).chain(profiles.slots.iter().map(|s| s.sector).filter(|s| desc.is_user_profile_sector(*s))).collect();
    let mut read = |dev: &mut Device, s: u16| onboard::read_sector(dev.channel(), idx, s, desc.sector_size).map_err(|e| e.to_string());
    match cmd {
        "backup" => {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            for s in sectors {
                let data = read(&mut dev, s)?;
                std::fs::write(file(dir, s), &data).map_err(|e| e.to_string())?;
                println!("saved sector 0x{s:04X} ({} bytes)", data.len());
            }
        }
        "compare" => {
            for s in sectors {
                let saved = std::fs::read(file(dir, s)).map_err(|e| format!("sector 0x{s:04X}: {e}"))?;
                let now = read(&mut dev, s)?;
                println!("sector 0x{s:04X}: {}", if now == saved { "identical" } else { "DIFFERENT" });
            }
        }
        "restore" => {
            let s = args
                .get(3)
                .and_then(|v| u16::from_str_radix(v.trim_start_matches("0x"), 16).ok())
                .ok_or("restore needs a sector (hex)")?;
            if !desc.is_user_profile_sector(s) {
                return Err(format!("0x{s:04X} is not a user profile sector"));
            }
            let saved = std::fs::read(file(dir, s)).map_err(|e| e.to_string())?;
            let started = std::time::Instant::now();
            onboard::write_sector(dev.channel(), idx, &desc, s, &saved, WriteOptions::default())
                .map_err(|e| e.to_string())?;
            let ms = started.elapsed().as_millis();
            let now = read(&mut dev, s)?;
            if now != saved {
                return Err(format!("sector 0x{s:04X} written in {ms} ms but reads back different"));
            }
            println!("sector 0x{s:04X} restored in {ms} ms, identical to the backup");
        }
        other => return Err(format!("unknown command {other}")),
    }
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}
