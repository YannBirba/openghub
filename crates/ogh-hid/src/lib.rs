//! # ogh-hid — Logitech HID++ device drivers for Open G HUB
//!
//! Independent, clean-room implementation of the HID++ 1.0/2.0 protocol
//! written from public material only: Logitech's published "HID++ 2.0 draft
//! specification" feature documents and the behaviour documented by the free
//! software projects libratbag/piper and Solaar (cited per item in the doc
//! comments). No Logitech code or binary was used.
//!
//! Layers:
//! * [`transport`] — raw HID report pipes: Linux hidraw (pure std), Windows
//!   hidapi, and the [`sim`] G502 HERO emulator.
//! * [`hidpp`] — report framing and request/response matching.
//! * [`features`] — typed APIs for HID++ 2.0 features.
//! * [`device`] — the high-level [`Device`] facade used by the agent.
//! * [`notify`] — unsolicited notifications (0x8110 button events) read on
//!   a second handle, without polling.

pub mod crc;
pub mod device;
pub mod error;
pub mod features;
pub mod hidpp;
pub mod names;
pub mod notify;
pub mod receiver;
pub mod sim;
pub mod transport;

pub use device::{Device, DeviceIdentity, DpiExtState, DpiState, EffectSource, LightingZone, ReportRateState};
pub use error::{Error, Result};
pub use notify::{Notification, NotificationListener};
pub use transport::{DeviceInfo, Transport};
