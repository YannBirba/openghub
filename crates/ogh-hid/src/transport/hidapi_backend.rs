//! Windows and macOS backend over the `hidapi` crate.
//!
//! * Windows: `windows-native` feature (hid.dll / SetupAPI, no C toolchain).
//!   Each HID top-level collection is a distinct device path; Logitech exposes
//!   HID++ as two vendor collections on usage page `0xFF00`: usage `0x0001`
//!   (short, report 0x10) and `0x0002` (long, report 0x11). We open the long
//!   one and send every request as a long report.
//! * macOS: hidapi's IOKit backend, opened non-exclusively
//!   (`macos-shared-device`); hidapi lists one entry per top-level usage, so
//!   the same long-collection filter applies. Long reports only as well.
//!
//! Reads block in the OS (overlapped I/O on Windows, a run-loop condition on
//! macOS) until a report arrives or the timeout expires — no polling.

use std::ffi::CString;
use std::time::Duration;

use hidapi::{HidApi, HidDevice};

use super::DeviceInfo;
use crate::error::{Error, Result};

fn backend(e: hidapi::HidError) -> Error {
    Error::Backend(e.to_string())
}

/// Lists all HID collections.
pub fn enumerate() -> Result<Vec<DeviceInfo>> {
    let api = HidApi::new().map_err(backend)?;
    Ok(api
        .device_list()
        .map(|d| DeviceInfo {
            vid: d.vendor_id(),
            pid: d.product_id(),
            interface: d.interface_number(),
            usage_page: d.usage_page(),
            usage: d.usage(),
            path: d.path().to_string_lossy().into_owned(),
            product: d.product_string().map(str::to_owned),
            serial: d
                .serial_number()
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
            bluetooth: matches!(d.bus_type(), hidapi::BusType::Bluetooth),
        })
        .collect())
}

/// A hidapi device handle.
pub struct HidapiTransport {
    dev: HidDevice,
    path: String,
}

impl HidapiTransport {
    /// Opens a HID collection by its Windows device path.
    pub fn open(path: &str) -> Result<Self> {
        let api = HidApi::new().map_err(backend)?;
        let c = CString::new(path).map_err(|e| Error::InvalidArgument(e.to_string()))?;
        let dev = api.open_path(&c).map_err(backend)?;
        Ok(Self {
            dev,
            path: path.to_owned(),
        })
    }
}

impl super::Transport for HidapiTransport {
    fn write(&mut self, report: &[u8]) -> Result<()> {
        self.dev.write(report).map_err(backend)?;
        Ok(())
    }

    fn read_timeout(&mut self, buf: &mut [u8], timeout: Duration) -> Result<usize> {
        let ms = i32::try_from(timeout.as_millis()).unwrap_or(i32::MAX);
        self.dev.read_timeout(buf, ms).map_err(backend)
    }

    fn long_reports_only(&self) -> bool {
        true
    }

    /// A second handle on the collection: Windows opens HID collections
    /// shared and queues every input report on each handle; macOS hidapi
    /// opens non-exclusively with one input queue per handle.
    fn open_listener(&self) -> Result<Box<dyn super::Transport + Send>> {
        Ok(Box::new(Self::open(&self.path)?))
    }
}
