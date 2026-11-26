//! Lists HID++ devices and prints what they expose. **Read-only**: only
//! "get"-type HID++ functions are sent (ping, getFeature, getCount, getFwInfo,
//! getSensorDpi, getReportRate, getZoneInfo/getZoneEffect, getProfilesDescription,
//! getOnboardMode, getCurrentProfile, memoryRead).
//!
//! ```text
//! cargo run -p ogh-hid --example probe              # Logitech HID++ interfaces
//! cargo run -p ogh-hid --example probe -- --all     # list every HID interface too
//! cargo run -p ogh-hid --example probe -- --sim     # the built-in G502 HERO emulator
//! cargo run -p ogh-hid --example probe -- --path <hid path>
//! ```

use ogh_hid::features::color_led::{self, effect_id, LedEffect};
use ogh_hid::features::onboard::macros;
use ogh_hid::features::onboard::profile::{special, ButtonBinding};
use ogh_hid::features::{feature_name, ids};
use ogh_hid::{sim, transport, Device, DeviceInfo};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let all = args.iter().any(|a| a == "--all");
    let use_sim = args.iter().any(|a| a == "--sim");
    let path = args
        .iter()
        .position(|a| a == "--path")
        .and_then(|i| args.get(i + 1).cloned());

    let targets: Vec<DeviceInfo> = if use_sim {
        vec![sim::sim_device_info()]
    } else {
        let list = match transport::enumerate() {
            Ok(l) => l,
            Err(e) => {
                eprintln!("enumeration failed: {e}");
                std::process::exit(1);
            }
        };
        if all {
            println!("All HID interfaces ({}):", list.len());
            for d in &list {
                println!(
                    "  {:04x}:{:04x} if={:<2} page={:04x} usage={:04x} {:<40} {}",
                    d.vid,
                    d.pid,
                    d.interface,
                    d.usage_page,
                    d.usage,
                    d.product.as_deref().unwrap_or("-"),
                    d.path
                );
            }
            println!();
        }
        match path {
            Some(p) => {
                let found = list.into_iter().find(|d| d.path == p);
                vec![found.unwrap_or(DeviceInfo {
                    vid: 0,
                    pid: 0,
                    interface: -1,
                    usage_page: 0,
                    usage: 0,
                    path: p,
                    product: None,
                    serial: None,
                    bluetooth: false,
                })]
            }
            None => list.into_iter().filter(DeviceInfo::is_hidpp).collect(),
        }
    };

    if targets.is_empty() {
        println!("No Logitech HID++ interface found (usage page 0xFF00, usage 0x0002).");
        println!("Tip: --all lists every HID interface, --sim probes the emulator.");
        return;
    }
    for t in &targets {
        println!("=== {:04x}:{:04x} {} ===", t.vid, t.pid, t.path);
        if let Err(e) = probe(t) {
            println!("  error: {e}");
        }
        println!();
    }
}

fn probe(t: &DeviceInfo) -> ogh_hid::Result<()> {
    let mut dev = Device::open(t)?;
    let id = dev.info().clone();
    println!("  name      : {}", id.name);
    println!("  kind      : {:?}", id.kind);
    println!(
        "  protocol  : HID++ {} (device index 0x{:02X})",
        id.protocol, id.device_index
    );
    if let (Some(u), Some(m)) = (&id.unit_id, &id.model_id) {
        println!("  unit/model: {u} / {m}");
    }
    for fw in &id.firmware {
        println!(
            "  firmware  : {:?} {} (active {}, pid {:04x})",
            fw.kind,
            fw.version_string(),
            fw.active,
            fw.transport_pid
        );
    }
    println!("  features  :");
    for f in &id.features {
        let mut flags = Vec::new();
        if f.flags.hidden() {
            flags.push("hidden");
        }
        if f.flags.obsolete() {
            flags.push("obsolete");
        }
        if f.flags.engineering() {
            flags.push("eng");
        }
        println!(
            "    [{:2}] 0x{:04X} v{:<2} {:<22} {}",
            f.index,
            f.id,
            f.version,
            feature_name(f.id),
            flags.join(",")
        );
    }

    if dev.has_feature(ids::ADJUSTABLE_DPI) {
        match dev.dpi() {
            Ok(d) => println!(
                "  dpi       : {} (default {}), range {:?}..{:?} step {:?}",
                d.current,
                d.default,
                d.supported.min(),
                d.supported.max(),
                d.supported.step()
            ),
            Err(e) => println!("  dpi       : error {e}"),
        }
    }
    if dev.has_feature(ids::ADJUSTABLE_REPORT_RATE) {
        match dev.report_rate() {
            Ok(r) => println!(
                "  rate      : {} Hz, supported {:?}",
                r.current_hz, r.supported_hz
            ),
            Err(e) => println!("  rate      : error {e}"),
        }
    }
    if let Some(li) = dev.feature_index(ids::COLOR_LED_EFFECTS) {
        if let Ok(info) = color_led::info(dev.channel(), li) {
            println!(
                "  leds      : {} zones, nvCaps 0x{:04X}, extCaps 0x{:04X} (getZoneEffect {})",
                info.zone_count,
                info.nv_caps,
                info.ext_caps,
                if info.can_read_effect() {
                    "advertised"
                } else {
                    "not advertised"
                }
            );
        }
        match dev.lighting_zones() {
            Ok(zones) => {
                for z in zones {
                    println!(
                        "  led zone {}: {:?}, effects {}",
                        z.index,
                        z.location,
                        z.effects
                            .iter()
                            .map(|e| format!("{}={:02X}", effect_label(e.effect_id), e.effect_id))
                            .collect::<Vec<_>>()
                            .join(" "),
                    );
                    let current = match (z.current, z.current_source) {
                        (Some(e), Some(src)) => format!("{} ({src:?})", fmt_led(e)),
                        _ => "unknown (not readable, host mode)".into(),
                    };
                    match z.current_raw {
                        Some((id, p)) => println!(
                            "              current {current}, raw id {id:02X} params {p:02X?}{}",
                            if id == effect_id::FIXED {
                                format!(" (ramp {})", p[3])
                            } else {
                                String::new()
                            }
                        ),
                        None => println!("              current {current}"),
                    }
                }
            }
            Err(e) => println!("  leds      : error {e}"),
        }
    }
    if let Some(li) = dev.feature_index(ids::LED_SW_CONTROL) {
        match ogh_hid::features::led_sw::probe(dev.channel(), li) {
            Ok(p) => {
                println!("  led sw    : count {:02X?}, swControl {:02X?}", p.count, p.sw_control);
                for (i, (info, state, nv)) in p.leds.iter().enumerate() {
                    println!("    led {i}: info {info:02X?} state {state:02X?} nv {nv:02X?}");
                }
            }
            Err(e) => println!("  led sw    : error {e}"),
        }
    }
    if dev.has_feature(ids::RGB_EFFECTS) {
        println!("  note      : device exposes 0x8071 RgbEffects (not driven by this crate yet)");
    }
    if dev.has_feature(ids::REPROG_CONTROLS_V4) {
        match dev.controls() {
            Ok(c) => {
                let s: Vec<String> = c
                    .iter()
                    .map(|c| format!("{:04X}/{:02X}", c.cid, c.flags))
                    .collect();
                println!("  controls  : {} [cid/flags] {}", c.len(), s.join(" "));
            }
            Err(e) => println!("  controls  : error {e}"),
        }
    }
    if dev.has_feature(ids::ONBOARD_PROFILES) {
        let macros_to_read = match dev.read_onboard_profiles() {
            Ok(p) => {
                let mut seen_macros = std::collections::BTreeSet::new();
                let mut macros_to_read = Vec::new();
                let d = p.description;
                println!(
                    "  onboard   : mode {:?}, active 0x{:04X}, memory model {}, profile format {}, macro format {}",
                    p.mode, p.active, d.memory_model, d.profile_format, d.macro_format
                );
                println!(
                    "              {} profiles (+{} ROM), {} buttons, {} sectors x {} bytes, layout 0x{:02X}, info 0x{:02X}, directory {}",
                    d.profile_count,
                    d.profile_count_oob,
                    d.button_count,
                    d.sector_count,
                    d.sector_size,
                    d.mechanical_layout,
                    d.various_info,
                    if p.directory_valid { "valid" } else { "INVALID" }
                );
                for s in &p.slots {
                    let pr = &s.profile;
                    println!(
                        "    slot {} sector 0x{:04X}{} {} name {:?} rate {} Hz dpi {:?} (default #{}, shift #{}) leds [{}, {}]",
                        s.slot,
                        s.source_sector,
                        if s.from_rom { " (ROM)" } else { "" },
                        if s.enabled { "on " } else { "off" },
                        pr.name.as_deref().unwrap_or(""),
                        pr.report_rate_hz(),
                        pr.dpi,
                        pr.default_dpi_index,
                        pr.shift_dpi_index,
                        fmt_led(pr.leds[0]),
                        fmt_led(pr.leds[1]),
                    );
                    let n = usize::from(d.button_count).min(pr.buttons.len());
                    let b: Vec<String> = pr.buttons[..n]
                        .iter()
                        .map(ButtonBinding::describe)
                        .collect();
                    println!("      buttons: {}", b.join(" | "));
                    let raw: Vec<String> = pr.buttons[..n].iter().map(fmt_button).collect();
                    println!("      raw    : {}", raw.join(" | "));
                    for b in &pr.buttons[..n] {
                        if let ButtonBinding::Macro { sector, offset } = *b {
                            if seen_macros.insert((sector, offset)) {
                                macros_to_read.push((sector, offset));
                            }
                        }
                    }
                }
                macros_to_read
            }
            Err(e) => {
                println!("  onboard   : error {e}");
                Vec::new()
            }
        };
        for (sector, offset) in macros_to_read {
            match dev.read_macro(sector, offset) {
                Ok(items) => println!(
                    "    macro @{sector}:0x{offset:02X}: {}",
                    macros::describe(&items)
                ),
                Err(e) => println!("    macro @{sector}:0x{offset:02X}: error {e}"),
            }
        }
    }
    Ok(())
}

/// Intensity byte: 1..=100 %, 0 = device default (100 %).
fn pct(i: u8) -> String {
    if i == 0 {
        "100% (default)".into()
    } else {
        format!("{i}%")
    }
}

/// Effect names per libratbag `HIDPP20_COLOR_LED_ZONE_EFFECT_*` / Solaar `LEDEffects`.
fn effect_label(id: u16) -> &'static str {
    match u8::try_from(id).unwrap_or(0xFF) {
        effect_id::OFF => "Off",
        effect_id::FIXED => "Fixed",
        effect_id::CYCLE => "Cycle",
        effect_id::BREATHING => "Breathing",
        effect_id::STARLIGHT => "Starlight",
        effect_id::RIPPLE => "Ripple",
        _ => "Other",
    }
}

fn fmt_led(e: LedEffect) -> String {
    match e {
        LedEffect::Off => "off".into(),
        LedEffect::Fixed { color } => format!("fixed {}", color.to_hex()),
        LedEffect::Cycle {
            period_ms,
            intensity,
        } => format!("cycle {period_ms}ms {}", pct(intensity)),
        LedEffect::Breathing {
            color,
            period_ms,
            intensity,
            ..
        } => format!(
            "breathing {} {period_ms}ms {}",
            color.to_hex(),
            pct(intensity)
        ),
        LedEffect::Raw { effect_id, params } => format!("raw {effect_id:02X} {params:02X?}"),
    }
}

fn fmt_button(b: &ButtonBinding) -> String {
    match *b {
        ButtonBinding::Disabled => "disabled".into(),
        ButtonBinding::MouseButtons(m) => format!("mouse {m:#06x}"),
        ButtonBinding::Key { modifiers, key } => format!("key {modifiers:02X}+{key:02X}"),
        ButtonBinding::Consumer(u) => format!("consumer {u:04X}"),
        ButtonBinding::Special { function, data } => {
            format!("{}({data})", special::name(function))
        }
        ButtonBinding::Macro { sector, offset } => format!("macro {sector:#x}:{offset:#x}"),
        ButtonBinding::Raw(r) => format!("raw {r:02X?}"),
    }
}
