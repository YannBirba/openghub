//! Linux backend: `/dev/hidraw*` + sysfs, pure std (+ `libc::poll`), no libudev.
//!
//! Enumeration reads `/sys/class/hidraw/hidrawN/device/uevent`
//! (`HID_ID=bus:vvvvvvvv:pppppppp`, `HID_NAME`, `HID_UNIQ`, `HID_PHYS=…/inputN`)
//! and `…/device/report_descriptor` (see the kernel's
//! `Documentation/hid/hidraw.rst`).

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::path::Path;
use std::time::Duration;

use super::descriptor::{parse_top_level_collections, TopLevelCollection};
use super::{DeviceInfo, HIDPP_USAGE_LONG, HIDPP_USAGE_PAGE};
use crate::error::{Error, Result};
use crate::hidpp::report::REPORT_ID_SHORT;

const SYSFS_HIDRAW: &str = "/sys/class/hidraw";

/// Parsed subset of a HID device `uevent` file.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Uevent {
    pub bus: u16,
    pub vid: u16,
    pub pid: u16,
    pub name: Option<String>,
    pub phys: Option<String>,
    pub uniq: Option<String>,
}

/// Parses the content of a HID `uevent` file.
pub fn parse_uevent(text: &str) -> Option<Uevent> {
    let mut ev = Uevent::default();
    let mut has_id = false;
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let v = v.trim();
        match k {
            "HID_ID" => {
                let mut it = v.split(':');
                let bus = u32::from_str_radix(it.next()?, 16).ok()?;
                let vid = u32::from_str_radix(it.next()?, 16).ok()?;
                let pid = u32::from_str_radix(it.next()?, 16).ok()?;
                ev.bus = (bus & 0xFFFF) as u16;
                ev.vid = (vid & 0xFFFF) as u16;
                ev.pid = (pid & 0xFFFF) as u16;
                has_id = true;
            }
            "HID_NAME" if !v.is_empty() => ev.name = Some(v.to_string()),
            "HID_PHYS" if !v.is_empty() => ev.phys = Some(v.to_string()),
            "HID_UNIQ" if !v.is_empty() => ev.uniq = Some(v.to_string()),
            _ => {}
        }
    }
    has_id.then_some(ev)
}

/// Extracts the interface number from `HID_PHYS` (`usb-0000:00:14.0-2/input1`).
pub fn interface_from_phys(phys: &str) -> Option<i32> {
    let idx = phys.rfind("input")?;
    phys[idx + 5..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect::<String>()
        .parse()
        .ok()
}

/// Picks the collection to advertise: the HID++ long collection when present,
/// else any vendor HID++ collection, else the first one.
fn pick_collection(c: &[TopLevelCollection]) -> Option<&TopLevelCollection> {
    c.iter()
        .find(|c| {
            (c.usage_page == HIDPP_USAGE_PAGE && c.usage == HIDPP_USAGE_LONG)
                || (c.usage_page == super::HIDPP_BLE_USAGE_PAGE && c.usage == super::HIDPP_BLE_USAGE)
        })
        .or_else(|| c.iter().find(|c| c.usage_page == HIDPP_USAGE_PAGE))
        .or_else(|| c.first())
}

fn info_for(node: &str) -> Option<DeviceInfo> {
    let dev_dir = Path::new(SYSFS_HIDRAW).join(node).join("device");
    let ev = parse_uevent(&fs::read_to_string(dev_dir.join("uevent")).ok()?)?;
    let desc = fs::read(dev_dir.join("report_descriptor")).unwrap_or_default();
    let cols = parse_top_level_collections(&desc);
    let (usage_page, usage) = pick_collection(&cols)
        .map(|c| (c.usage_page, c.usage))
        .unwrap_or((0, 0));
    Some(DeviceInfo {
        vid: ev.vid,
        pid: ev.pid,
        interface: ev
            .phys
            .as_deref()
            .and_then(interface_from_phys)
            .unwrap_or(-1),
        usage_page,
        usage,
        path: format!("/dev/{node}"),
        product: ev.name,
        serial: ev.uniq,
        // BUS_BLUETOOTH (linux/input.h).
        bluetooth: ev.bus == 0x0005,
    })
}

/// Enumerates `/dev/hidraw*` nodes through sysfs.
pub fn enumerate() -> Result<Vec<DeviceInfo>> {
    let rd = match fs::read_dir(SYSFS_HIDRAW) {
        Ok(rd) => rd,
        // No hidraw class at all (e.g. WSL without USB passthrough).
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    let mut out: Vec<DeviceInfo> = rd
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.starts_with("hidraw"))
        .filter_map(|n| info_for(&n))
        .collect();
    out.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

/// A `/dev/hidrawN` handle.
pub struct HidrawTransport {
    file: File,
    long_only: bool,
    path: String,
}

impl HidrawTransport {
    /// Opens `/dev/hidrawN` read/write.
    pub fn open(path: &str) -> Result<Self> {
        let file = OpenOptions::new().read(true).write(true).open(path)?;
        // If the descriptor does not declare the short report id, only send long ones.
        let node = Path::new(path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_string();
        let desc = fs::read(
            Path::new(SYSFS_HIDRAW)
                .join(&node)
                .join("device/report_descriptor"),
        )
        .unwrap_or_default();
        let cols = parse_top_level_collections(&desc);
        let has_short = cols.iter().any(|c| c.report_ids.contains(&REPORT_ID_SHORT));
        Ok(Self {
            file,
            long_only: !cols.is_empty() && !has_short,
            path: path.to_owned(),
        })
    }
}

impl super::Transport for HidrawTransport {
    fn write(&mut self, report: &[u8]) -> Result<()> {
        let n = self.file.write(report)?;
        if n != report.len() {
            return Err(Error::Protocol(format!(
                "short write: {n} of {} bytes",
                report.len()
            )));
        }
        Ok(())
    }

    fn read_timeout(&mut self, buf: &mut [u8], timeout: Duration) -> Result<usize> {
        let mut pfd = libc::pollfd {
            fd: self.file.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        let ms = i32::try_from(timeout.as_millis()).unwrap_or(i32::MAX);
        // SAFETY: `pfd` is a valid pollfd for the duration of the call, nfds = 1.
        let rc = unsafe { libc::poll(&mut pfd, 1, ms) };
        if rc < 0 {
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::Interrupted {
                return Ok(0);
            }
            return Err(err.into());
        }
        if rc == 0 {
            return Ok(0);
        }
        if pfd.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 {
            return Err(Error::Io(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                "hidraw device disconnected",
            )));
        }
        Ok(self.file.read(buf)?)
    }

    fn long_reports_only(&self) -> bool {
        self.long_only
    }

    /// Every open `/dev/hidrawN` file gets its own copy of each input
    /// report (kernel `hidraw_report_event`), so a second open is a
    /// notification listener.
    fn open_listener(&self) -> Result<Box<dyn super::Transport + Send>> {
        Ok(Box::new(Self::open(&self.path)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uevent_parsing() {
        let t = "DRIVER=hid-generic\nHID_ID=0003:0000046D:0000C08B\nHID_NAME=Logitech G502 HERO Gaming Mouse\nHID_PHYS=usb-0000:00:14.0-2/input1\nHID_UNIQ=\nMODALIAS=hid:b0003g0001v0000046Dp0000C08B\n";
        let ev = parse_uevent(t).unwrap();
        assert_eq!((ev.bus, ev.vid, ev.pid), (3, 0x046D, 0xC08B));
        assert_eq!(ev.name.as_deref(), Some("Logitech G502 HERO Gaming Mouse"));
        assert_eq!(ev.uniq, None);
        assert_eq!(interface_from_phys(ev.phys.as_deref().unwrap()), Some(1));
        assert!(parse_uevent("HID_NAME=x").is_none());
    }

    /// A Bluetooth (BLE) Logitech mouse: HID++ on collection 0xFF43 /
    /// 0x0202 with long reports only, on bus 0x0005.
    #[test]
    fn bluetooth_hidpp_collection() {
        let ev = parse_uevent("HID_ID=0005:0000046D:0000B01A\nHID_NAME=G PRO X\n").unwrap();
        assert_eq!(ev.bus, 0x0005);
        let desc = [
            0x05, 0x01, 0x09, 0x02, 0xA1, 0x01, 0x85, 0x02, 0xC0, // mouse
            0x06, 0x43, 0xFF, 0x0A, 0x02, 0x02, 0xA1, 0x01, 0x85, 0x11, 0x95, 0x13, 0x75, 0x08, 0x09, 0x02, 0x81, 0x00, 0xC0,
        ];
        let cols = parse_top_level_collections(&desc);
        let c = pick_collection(&cols).unwrap();
        assert_eq!((c.usage_page, c.usage), (super::super::HIDPP_BLE_USAGE_PAGE, super::super::HIDPP_BLE_USAGE));
        assert!(!c.report_ids.contains(&REPORT_ID_SHORT), "long reports only");
        let info = DeviceInfo {
            vid: ev.vid,
            pid: ev.pid,
            interface: -1,
            usage_page: c.usage_page,
            usage: c.usage,
            path: "/dev/hidraw9".into(),
            product: ev.name,
            serial: None,
            bluetooth: ev.bus == 0x0005,
        };
        assert!(info.is_hidpp() && info.bluetooth && !info.is_receiver());
    }

    #[test]
    fn enumerate_does_not_fail_without_devices() {
        // On CI / WSL there may be no hidraw node at all.
        assert!(enumerate().is_ok());
    }
}
