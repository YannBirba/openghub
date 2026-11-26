//! Raw HID transports (OS backends + simulator) and device enumeration.
//!
//! * Linux: pure-std `/dev/hidraw*` + sysfs parsing ([`hidraw`]), no libudev.
//! * Windows: the `hidapi` crate (`windows-native` backend → hid.dll).
//! * macOS: the `hidapi` crate (IOKit backend), see [`hidapi_backend`].
//! * Everywhere: an in-memory G502 HERO emulator ([`crate::sim`]), reachable via
//!   the pseudo path [`crate::sim::SIM_G502_PATH`].

use std::time::Duration;

use crate::error::Result;

pub mod descriptor;
#[cfg(any(windows, target_os = "macos"))]
pub mod hidapi_backend;
#[cfg(target_os = "linux")]
pub mod hidraw;

/// Logitech USB vendor id.
pub const LOGITECH_VID: u16 = 0x046D;
/// Vendor-defined usage page used by Logitech for HID++ collections.
pub const HIDPP_USAGE_PAGE: u16 = 0xFF00;
/// Usage of the HID++ *short* report collection (report id 0x10).
pub const HIDPP_USAGE_SHORT: u16 = 0x0001;
/// Usage of the HID++ *long* report collection (report id 0x11).
pub const HIDPP_USAGE_LONG: u16 = 0x0002;
/// HID++ over Bluetooth Low Energy: usage page / usage of the collection
/// (long reports only), as in Solaar and the kernel's hid-logitech-hidpp.
pub const HIDPP_BLE_USAGE_PAGE: u16 = 0xFF43;
pub const HIDPP_BLE_USAGE: u16 = 0x0202;

/// A raw, synchronous HID report pipe.
///
/// Reports are exchanged *with* their report id as first byte. Implementations
/// are blocking; async callers should run them on a blocking thread.
pub trait Transport {
    /// Writes one output report (first byte = report id).
    fn write(&mut self, report: &[u8]) -> Result<()>;

    /// Reads one input report into `buf`, waiting at most `timeout`.
    /// Returns `Ok(0)` on timeout.
    fn read_timeout(&mut self, buf: &mut [u8], timeout: Duration) -> Result<usize>;

    /// `true` when only long (0x11) reports can be written on this handle.
    ///
    /// On Windows every top-level collection is a separate handle and the
    /// HID++ long collection only accepts 20-byte reports, so the channel
    /// sends every request as a long report (HID++ 2.0 devices accept that).
    /// The hidapi backend (Windows, macOS) always answers `true`.
    fn long_reports_only(&self) -> bool {
        false
    }

    /// Opens a second handle on the same device, used only to *read*
    /// notifications while requests keep going through `self`.
    ///
    /// The OS HID stacks (hidraw, hid.dll, IOHIDDevice) deliver every input
    /// report to every open handle, so the listener sees notifications,
    /// and also the replies to requests sent on `self` (which it ignores).
    fn open_listener(&self) -> Result<Box<dyn Transport + Send>> {
        Err(crate::error::Error::Backend(
            "this transport cannot open a notification listener".into(),
        ))
    }
}

impl<T: Transport + ?Sized> Transport for Box<T> {
    fn write(&mut self, report: &[u8]) -> Result<()> {
        (**self).write(report)
    }
    fn read_timeout(&mut self, buf: &mut [u8], timeout: Duration) -> Result<usize> {
        (**self).read_timeout(buf, timeout)
    }
    fn long_reports_only(&self) -> bool {
        (**self).long_reports_only()
    }
    fn open_listener(&self) -> Result<Box<dyn Transport + Send>> {
        (**self).open_listener()
    }
}

/// Description of an enumerated HID interface / collection.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DeviceInfo {
    pub vid: u16,
    pub pid: u16,
    /// USB interface number, `-1` when unknown.
    pub interface: i32,
    /// Usage page of the (HID++ if any, else first) top-level collection.
    pub usage_page: u16,
    /// Usage of that collection.
    pub usage: u16,
    /// Path to pass to [`open`].
    pub path: String,
    pub product: Option<String>,
    pub serial: Option<String>,
    /// Connected over Bluetooth.
    pub bluetooth: bool,
}

/// USB product ids of Logitech wireless receivers: Unifying (C52B, C532),
/// Nano (C534), LIGHTSPEED (C539, C53A, C53D, C53F, C541, C545, C547,
/// C54D), Bolt (C548). Their HID++ devices sit at device index 1–6.
pub const RECEIVER_PIDS: &[u16] =
    &[0xC52B, 0xC532, 0xC534, 0xC539, 0xC53A, 0xC53D, 0xC53F, 0xC541, 0xC545, 0xC547, 0xC548, 0xC54D];

/// Device indexes behind a receiver.
pub const RECEIVER_SLOTS: std::ops::RangeInclusive<u8> = 1..=6;

impl DeviceInfo {
    /// A wireless receiver (devices are reached through it, at index 1–6).
    pub fn is_receiver(&self) -> bool {
        self.vid == LOGITECH_VID && RECEIVER_PIDS.contains(&self.pid)
    }

    /// Heuristic: a Logitech HID++ *long* collection we can open and talk to.
    pub fn is_hidpp(&self) -> bool {
        self.vid == LOGITECH_VID
            && ((self.usage_page == HIDPP_USAGE_PAGE && self.usage == HIDPP_USAGE_LONG)
                || (self.usage_page == HIDPP_BLE_USAGE_PAGE && self.usage == HIDPP_BLE_USAGE))
    }
}

/// Lists all HID interfaces visible to this process (real hardware only).
pub fn enumerate() -> Result<Vec<DeviceInfo>> {
    #[cfg(target_os = "linux")]
    {
        hidraw::enumerate()
    }
    #[cfg(any(windows, target_os = "macos"))]
    {
        hidapi_backend::enumerate()
    }
    #[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
    {
        Ok(Vec::new())
    }
}

/// Lists HID++ capable Logitech interfaces (see [`DeviceInfo::is_hidpp`]).
pub fn enumerate_hidpp() -> Result<Vec<DeviceInfo>> {
    Ok(enumerate()?
        .into_iter()
        .filter(DeviceInfo::is_hidpp)
        .collect())
}

/// Opens a transport by path. The pseudo path [`crate::sim::SIM_G502_PATH`]
/// opens a fresh simulated G502 HERO.
pub fn open(path: &str) -> Result<Box<dyn Transport + Send>> {
    if path == crate::sim::SIM_G502_PATH {
        return Ok(Box::new(crate::sim::SimTransport::g502_hero()));
    }
    #[cfg(target_os = "linux")]
    {
        Ok(Box::new(hidraw::HidrawTransport::open(path)?))
    }
    #[cfg(any(windows, target_os = "macos"))]
    {
        Ok(Box::new(hidapi_backend::HidapiTransport::open(path)?))
    }
    #[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
    {
        Err(crate::error::Error::NotFound(format!(
            "no HID backend on this OS for {path}"
        )))
    }
}
