//! Unsolicited device notifications, read on a dedicated handle.
//!
//! Requests and their replies go through the device's [`crate::Channel`],
//! owned by the agent's per-device I/O thread, which sleeps on its job queue
//! between requests. Notifications (HID++ reports with software id 0, such
//! as the 0x8110 button events) are read on a *second* handle opened on the
//! same device ([`crate::Transport::open_listener`]): the reader blocks in
//! the OS until a report arrives — no polling — and the request path is not
//! disturbed (it already ignores reports that are not its reply).

use std::time::{Duration, Instant};

use crate::error::Result;
use crate::features::button_spy::{self, ButtonMask};
use crate::hidpp::report::VERY_LONG_LEN;
use crate::hidpp::Report;
use crate::transport::Transport;

/// A report read by a [`NotificationListener`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Notification {
    /// 0x8110 button event: state of the physical buttons.
    Buttons(ButtonMask),
    /// Any other HID++ report of the device (other notifications, and the
    /// replies to requests sent on the main handle, which every handle
    /// receives).
    Other(Report),
}

/// Reader of the notifications of one device.
pub struct NotificationListener {
    transport: Box<dyn Transport + Send>,
    device_index: u8,
    spy_index: Option<u8>,
}

impl std::fmt::Debug for NotificationListener {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NotificationListener")
            .field("device_index", &self.device_index)
            .field("spy_index", &self.spy_index)
            .finish()
    }
}

impl NotificationListener {
    /// Wraps a listener handle of the device at `device_index`;
    /// `spy_index` is the feature index of 0x8110, when present.
    pub fn new(
        transport: Box<dyn Transport + Send>,
        device_index: u8,
        spy_index: Option<u8>,
    ) -> Self {
        Self {
            transport,
            device_index,
            spy_index,
        }
    }

    /// Waits up to `timeout` for the next HID++ report of the device.
    /// `Ok(None)` on timeout; an error when the device went away.
    ///
    /// Non HID++ input (keyboard / mouse reports sharing the interface) is
    /// skipped.
    pub fn next(&mut self, timeout: Duration) -> Result<Option<Notification>> {
        let deadline = Instant::now() + timeout;
        let mut buf = [0u8; VERY_LONG_LEN + 8];
        loop {
            let now = Instant::now();
            if now >= deadline {
                return Ok(None);
            }
            let n = self.transport.read_timeout(&mut buf, deadline - now)?;
            if n == 0 {
                continue;
            }
            let Ok(rep) = Report::decode(&buf[..n]) else {
                continue;
            };
            if rep.device_index != self.device_index {
                continue;
            }
            if let Some(mask) = self
                .spy_index
                .and_then(|idx| button_spy::parse_event(&rep, idx))
            {
                return Ok(Some(Notification::Buttons(mask)));
            }
            return Ok(Some(Notification::Other(rep)));
        }
    }
}
