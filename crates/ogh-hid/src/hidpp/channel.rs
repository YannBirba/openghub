//! Request/response channel on top of a [`Transport`].
//!
//! A request is matched to its reply by `(device index, feature index,
//! function | software id)`. Every request uses a fresh non-zero software id
//! (1..=15) so that unsolicited notifications (software id 0) and stale
//! replies are ignored. Error replies (HID++ 1.0 `0x8F`, HID++ 2.0 `0xFF`) are
//! matched the same way using the echoed sub id / address.
//!
//! Sources: HID++ 2.0 draft spec §"Software ID"; libratbag
//! `hidpp20_request_command`, Solaar `base.request`.

use std::time::{Duration, Instant};

use super::report::{Report, ReportKind, DEVICE_INDEX_WIRED, VERY_LONG_LEN};
use crate::error::{Error, Hidpp10ErrorCode, Result};
use crate::transport::Transport;

/// Default time to wait for a reply.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_millis(1000);

/// HID++ protocol version as answered by the root ping.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub struct ProtocolVersion {
    pub major: u8,
    pub minor: u8,
}

impl ProtocolVersion {
    /// HID++ 1.0 (device rejected the 2.0 ping with `InvalidSubId`).
    pub const V1_0: Self = Self { major: 1, minor: 0 };

    /// `true` for HID++ 2.0 and later.
    pub fn is_hidpp20(self) -> bool {
        self.major >= 2
    }
}

impl std::fmt::Display for ProtocolVersion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}", self.major, self.minor)
    }
}

/// A HID++ conversation with one device (one device index on one transport).
pub struct Channel {
    transport: Box<dyn Transport + Send>,
    device_index: u8,
    sw_id: u8,
    timeout: Duration,
    long_only: bool,
}

impl Channel {
    /// Creates a channel; `device_index` is `0xFF` for corded devices.
    pub fn new(transport: Box<dyn Transport + Send>, device_index: u8) -> Self {
        let long_only = transport.long_reports_only();
        Self {
            transport,
            device_index,
            sw_id: 0,
            timeout: DEFAULT_TIMEOUT,
            long_only,
        }
    }

    /// Channel to a corded device (`device index 0xFF`).
    pub fn wired(transport: Box<dyn Transport + Send>) -> Self {
        Self::new(transport, DEVICE_INDEX_WIRED)
    }

    /// Device index used for requests.
    pub fn device_index(&self) -> u8 {
        self.device_index
    }

    /// Changes the device index (e.g. when probing 0xFF then 0x00).
    pub fn set_device_index(&mut self, idx: u8) {
        self.device_index = idx;
    }

    /// Reply timeout.
    pub fn set_timeout(&mut self, t: Duration) {
        self.timeout = t;
    }

    /// Current reply timeout.
    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    /// Opens a second, read-only handle on the device for notifications
    /// (see [`Transport::open_listener`]).
    pub fn open_listener(&self) -> Result<Box<dyn Transport + Send>> {
        self.transport.open_listener()
    }

    /// Forces every request to be sent as a long report.
    pub fn set_long_reports_only(&mut self, v: bool) {
        self.long_only = v;
    }

    fn next_sw_id(&mut self) -> u8 {
        self.sw_id = if self.sw_id >= 0x0F {
            1
        } else {
            self.sw_id + 1
        };
        self.sw_id
    }

    /// Sends a HID++ 2.0 request and returns the reply parameters.
    ///
    /// The report size is the smallest that fits `params` (always at least
    /// long when [`Transport::long_reports_only`]).
    /// The returned [`Report`] dereferences to the reply parameters.
    pub fn request(&mut self, feature_index: u8, function: u8, params: &[u8]) -> Result<Report> {
        let mut kind = ReportKind::smallest_for(params.len()).ok_or_else(|| {
            Error::InvalidArgument(format!("{} parameter bytes is too many", params.len()))
        })?;
        if self.long_only && kind == ReportKind::Short {
            kind = ReportKind::Long;
        }
        let sw = self.next_sw_id();
        let req = Report::hidpp20(kind, self.device_index, feature_index, function, sw, params)?;
        self.transact(&req)
    }

    /// Writes `req` and waits for its reply (or matching error reply),
    /// ignoring unrelated reports.
    pub fn transact(&mut self, req: &Report) -> Result<Report> {
        // Fixed stack buffers: no allocation on the request/response path.
        let mut out = [0u8; VERY_LONG_LEN];
        let raw = req.encode_into(&mut out);
        tracing::trace!(target: "ogh_hid::wire", "-> {}", Hex(raw));
        self.transport.write(raw)?;
        let deadline = Instant::now() + self.timeout;
        let mut buf = [0u8; VERY_LONG_LEN + 8];
        loop {
            let now = Instant::now();
            if now >= deadline {
                return Err(Error::Timeout);
            }
            let n = self.transport.read_timeout(&mut buf, deadline - now)?;
            if n == 0 {
                continue;
            }
            tracing::trace!(target: "ogh_hid::wire", "<- {}", Hex(&buf[..n]));
            let Ok(rep) = Report::decode(&buf[..n]) else {
                continue; // non HID++ input report (mouse movement...)
            };
            if let Some(err) = rep.is_error_for(req) {
                return Err(err.into_error());
            }
            if rep.is_reply_to(req) {
                return Ok(rep);
            }
            tracing::debug!(
                target: "ogh_hid::wire",
                "ignoring unrelated report sub_id=0x{:02X} addr=0x{:02X}",
                rep.sub_id,
                rep.address
            );
        }
    }

    /// Root feature ping (feature index 0, function 1) → protocol version.
    ///
    /// A HID++ 1.0 device answers with a `0x8F` error `InvalidSubId`, which is
    /// mapped to version 1.0 (behaviour documented in the HID++ 2.0 spec and
    /// implemented the same way by Solaar `base.ping` and libratbag).
    pub fn ping(&mut self, data: u8) -> Result<ProtocolVersion> {
        match self.request(0x00, 0x01, &[0x00, 0x00, data]) {
            Ok(p) => {
                if p.get(2).copied() != Some(data) {
                    return Err(Error::Protocol("ping data not echoed".into()));
                }
                Ok(ProtocolVersion {
                    major: p[0],
                    minor: p[1],
                })
            }
            Err(Error::Hidpp10 {
                code: Hidpp10ErrorCode::InvalidSubId,
                ..
            }) => Ok(ProtocolVersion::V1_0),
            Err(e) => Err(e),
        }
    }
}

/// Lazy hex formatter (only evaluated when the trace level is enabled).
struct Hex<'a>(&'a [u8]);

impl std::fmt::Display for Hex<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (i, b) in self.0.iter().enumerate() {
            if i > 0 {
                f.write_str(" ")?;
            }
            write!(f, "{b:02X}")?;
        }
        Ok(())
    }
}
