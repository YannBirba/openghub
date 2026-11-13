//! HID++ report framing.
//!
//! Wire layout (all HID++ versions):
//!
//! ```text
//! byte 0   report id     0x10 short (7 bytes) | 0x11 long (20 bytes) | 0x12 very long (64 bytes)
//! byte 1   device index  0xFF = wired device / receiver itself, 0x01..=0x06 = receiver slot
//! byte 2   sub id        HID++ 1.0 sub id, or HID++ 2.0 feature index
//! byte 3   address       HID++ 1.0 register, or HID++ 2.0 `function << 4 | software id`
//! byte 4.. parameters    3 / 16 / 60 bytes
//! ```
//!
//! Error replies:
//! * HID++ 1.0: `[0x10, dev, 0x8F, orig sub id, orig address, code, 0]`.
//! * HID++ 2.0: `[0x11, dev, 0xFF, orig feature index, orig fn|sw, code, …]`.
//!
//! Sources: Logitech "HID++ 2.0 draft specification" (public), libratbag
//! `hidpp-generic.h` (`REPORT_ID_SHORT/LONG/VERY_LONG`), Solaar `base.py`.

use crate::error::{Error, Hidpp10ErrorCode, Hidpp20ErrorCode, Result};

/// Report id of a short HID++ report.
pub const REPORT_ID_SHORT: u8 = 0x10;
/// Report id of a long HID++ report.
pub const REPORT_ID_LONG: u8 = 0x11;
/// Report id of a very long HID++ report.
pub const REPORT_ID_VERY_LONG: u8 = 0x12;

/// Total length (report id included) of a short report.
pub const SHORT_LEN: usize = 7;
/// Total length (report id included) of a long report.
pub const LONG_LEN: usize = 20;
/// Total length (report id included) of a very long report.
pub const VERY_LONG_LEN: usize = 64;

/// Device index used to talk to a corded device directly (or to a receiver).
pub const DEVICE_INDEX_WIRED: u8 = 0xFF;

/// HID++ 1.0 error sub id.
pub const SUB_ID_ERROR_V10: u8 = 0x8F;
/// HID++ 2.0 error "feature index".
pub const FEATURE_INDEX_ERROR_V20: u8 = 0xFF;

/// The three HID++ report sizes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReportKind {
    Short,
    Long,
    VeryLong,
}

impl ReportKind {
    /// HID report id of this kind.
    pub const fn report_id(self) -> u8 {
        match self {
            Self::Short => REPORT_ID_SHORT,
            Self::Long => REPORT_ID_LONG,
            Self::VeryLong => REPORT_ID_VERY_LONG,
        }
    }

    /// Total report length, report id included.
    #[allow(clippy::len_without_is_empty)]
    pub const fn len(self) -> usize {
        match self {
            Self::Short => SHORT_LEN,
            Self::Long => LONG_LEN,
            Self::VeryLong => VERY_LONG_LEN,
        }
    }

    /// Number of parameter bytes.
    pub const fn params_len(self) -> usize {
        self.len() - 4
    }

    /// Kind from a HID report id.
    pub const fn from_report_id(id: u8) -> Option<Self> {
        match id {
            REPORT_ID_SHORT => Some(Self::Short),
            REPORT_ID_LONG => Some(Self::Long),
            REPORT_ID_VERY_LONG => Some(Self::VeryLong),
            _ => None,
        }
    }

    /// Smallest kind able to carry `n` parameter bytes.
    pub fn smallest_for(n: usize) -> Option<Self> {
        [Self::Short, Self::Long, Self::VeryLong]
            .into_iter()
            .find(|k| k.params_len() >= n)
    }
}

/// Maximum number of parameter bytes (very long report).
pub const MAX_PARAMS: usize = VERY_LONG_LEN - 4;

/// A decoded HID++ report. Fixed-size and `Copy`: building, encoding and
/// decoding never allocate. Dereferences to its parameter bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Report {
    kind: ReportKind,
    /// Device index (`0xFF` for a corded device).
    pub device_index: u8,
    /// HID++ 1.0 sub id / HID++ 2.0 feature index.
    pub sub_id: u8,
    /// HID++ 1.0 address / HID++ 2.0 `function << 4 | sw_id`.
    pub address: u8,
    params: [u8; MAX_PARAMS],
}

/// An error reply decoded from a report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorReply {
    /// HID++ 1.0 `0x8F` error.
    V10 {
        sub_id: u8,
        address: u8,
        code: Hidpp10ErrorCode,
    },
    /// HID++ 2.0 `0xFF` error.
    V20 {
        feature_index: u8,
        address: u8,
        code: Hidpp20ErrorCode,
    },
}

impl ErrorReply {
    /// Converts into the crate error type.
    pub fn into_error(self) -> Error {
        match self {
            ErrorReply::V10 {
                sub_id,
                address,
                code,
            } => Error::Hidpp10 {
                sub_id,
                address,
                code,
            },
            ErrorReply::V20 {
                feature_index,
                address,
                code,
            } => Error::Hidpp20 {
                feature_index,
                function: address >> 4,
                code,
            },
        }
    }
}

impl Report {
    /// Builds a report; `params` is zero-padded to the size of `kind`.
    pub fn new(
        kind: ReportKind,
        device_index: u8,
        sub_id: u8,
        address: u8,
        params: &[u8],
    ) -> Result<Self> {
        if params.len() > kind.params_len() {
            return Err(Error::InvalidArgument(format!(
                "{} parameter bytes do not fit in a {:?} report",
                params.len(),
                kind
            )));
        }
        let mut p = [0u8; MAX_PARAMS];
        p[..params.len()].copy_from_slice(params);
        Ok(Self {
            kind,
            device_index,
            sub_id,
            address,
            params: p,
        })
    }

    /// Builds a HID++ 2.0 request: `address = function << 4 | sw_id`.
    pub fn hidpp20(
        kind: ReportKind,
        device_index: u8,
        feature_index: u8,
        function: u8,
        sw_id: u8,
        params: &[u8],
    ) -> Result<Self> {
        if function > 0x0F || sw_id > 0x0F {
            return Err(Error::InvalidArgument(format!(
                "function {function} / sw id {sw_id} must fit in a nibble"
            )));
        }
        Self::new(
            kind,
            device_index,
            feature_index,
            (function << 4) | sw_id,
            params,
        )
    }

    /// Report size.
    pub fn kind(&self) -> ReportKind {
        self.kind
    }

    /// Parameter bytes (always the full, padded length of the report kind).
    pub fn params(&self) -> &[u8] {
        &self.params[..self.kind.params_len()]
    }

    /// HID++ 2.0 feature index (alias of `sub_id`).
    pub fn feature_index(&self) -> u8 {
        self.sub_id
    }

    /// HID++ 2.0 function id (high nibble of `address`).
    pub fn function(&self) -> u8 {
        self.address >> 4
    }

    /// HID++ 2.0 software id (low nibble of `address`). `0` = notification.
    pub fn sw_id(&self) -> u8 {
        self.address & 0x0F
    }

    /// Serializes to raw bytes (report id first), as written to the HID device.
    pub fn encode(&self) -> Vec<u8> {
        let mut buf = [0u8; VERY_LONG_LEN];
        self.encode_into(&mut buf).to_vec()
    }

    /// Serializes into `buf` without allocating; returns the written slice.
    pub fn encode_into<'a>(&self, buf: &'a mut [u8; VERY_LONG_LEN]) -> &'a [u8] {
        let n = self.kind.len();
        buf[0] = self.kind.report_id();
        buf[1] = self.device_index;
        buf[2] = self.sub_id;
        buf[3] = self.address;
        buf[4..n].copy_from_slice(self.params());
        &buf[..n]
    }

    /// Parses raw bytes as read from the HID device (report id first).
    ///
    /// Trailing bytes beyond the nominal size are ignored (some backends
    /// return the maximum input report size).
    pub fn decode(buf: &[u8]) -> Result<Self> {
        let first = *buf
            .first()
            .ok_or_else(|| Error::Protocol("empty report".into()))?;
        let kind = ReportKind::from_report_id(first)
            .ok_or_else(|| Error::Protocol(format!("not a HID++ report id: 0x{first:02X}")))?;
        if buf.len() < kind.len() {
            return Err(Error::Protocol(format!(
                "truncated {:?} report: {} bytes, expected {}",
                kind,
                buf.len(),
                kind.len()
            )));
        }
        Ok(Self {
            kind,
            device_index: buf[1],
            sub_id: buf[2],
            address: buf[3],
            params: {
                let mut p = [0u8; MAX_PARAMS];
                p[..kind.params_len()].copy_from_slice(&buf[4..kind.len()]);
                p
            },
        })
    }

    /// If this report is an error reply (1.0 or 2.0), decodes it.
    pub fn as_error(&self) -> Option<ErrorReply> {
        match self.sub_id {
            // [0x10, dev, 0x8F, orig sub id, orig address, code, 0]
            SUB_ID_ERROR_V10 if self.kind == ReportKind::Short => Some(ErrorReply::V10 {
                sub_id: self.address,
                address: self.params[0],
                code: self.params[1].into(),
            }),
            // [0x1x, dev, 0xFF, orig feature index, orig fn|sw, code, ...]
            FEATURE_INDEX_ERROR_V20 => Some(ErrorReply::V20 {
                feature_index: self.address,
                address: self.params[0],
                code: self.params[1].into(),
            }),
            _ => None,
        }
    }

    /// Whether `self` is the (successful) reply to `request`.
    pub fn is_reply_to(&self, request: &Report) -> bool {
        self.device_index == request.device_index
            && self.sub_id == request.sub_id
            && self.address == request.address
    }

    /// Whether `self` is an error reply to `request`.
    pub fn is_error_for(&self, request: &Report) -> Option<ErrorReply> {
        if self.device_index != request.device_index {
            return None;
        }
        let err = self.as_error()?;
        let (sub, addr) = match err {
            ErrorReply::V10 {
                sub_id, address, ..
            } => (sub_id, address),
            ErrorReply::V20 {
                feature_index,
                address,
                ..
            } => (feature_index, address),
        };
        (sub == request.sub_id && addr == request.address).then_some(err)
    }
}

impl std::ops::Deref for Report {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        self.params()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_roundtrip() {
        let r = Report::hidpp20(ReportKind::Short, 0xFF, 0x00, 1, 0xA, &[0, 0, 0x5A]).unwrap();
        let raw = r.encode();
        assert_eq!(raw, vec![0x10, 0xFF, 0x00, 0x1A, 0x00, 0x00, 0x5A]);
        let d = Report::decode(&raw).unwrap();
        assert_eq!(d, r);
        assert_eq!(d.function(), 1);
        assert_eq!(d.sw_id(), 0xA);
    }

    #[test]
    fn long_and_very_long_padding() {
        let r = Report::new(ReportKind::Long, 1, 5, 0x21, &[1, 2, 3]).unwrap();
        let raw = r.encode();
        assert_eq!(raw.len(), LONG_LEN);
        assert_eq!(&raw[..7], &[0x11, 1, 5, 0x21, 1, 2, 3]);
        assert!(raw[7..].iter().all(|b| *b == 0));
        let v = Report::new(ReportKind::VeryLong, 1, 5, 0x21, &[9; 60]).unwrap();
        assert_eq!(v.encode().len(), VERY_LONG_LEN);
        assert!(Report::new(ReportKind::Short, 1, 5, 0x21, &[0; 4]).is_err());
    }

    #[test]
    fn decode_rejects_garbage() {
        assert!(Report::decode(&[]).is_err());
        assert!(Report::decode(&[0x01, 2, 3]).is_err());
        assert!(Report::decode(&[0x11, 0xFF, 0, 0]).is_err());
        // trailing bytes tolerated
        let mut raw = vec![0x10, 0xFF, 1, 2, 3, 4, 5];
        raw.extend_from_slice(&[0xAA; 13]);
        assert_eq!(Report::decode(&raw).unwrap().params(), &[3, 4, 5]);
    }

    #[test]
    fn error_v20() {
        let req = Report::hidpp20(ReportKind::Long, 0xFF, 0x07, 3, 2, &[]).unwrap();
        let raw = [
            0x11, 0xFF, 0xFF, 0x07, 0x32, 0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ];
        let rep = Report::decode(&raw).unwrap();
        let e = rep.is_error_for(&req).unwrap();
        assert_eq!(
            e,
            ErrorReply::V20 {
                feature_index: 7,
                address: 0x32,
                code: Hidpp20ErrorCode::InvalidArgument
            }
        );
        assert!(matches!(
            e.into_error(),
            Error::Hidpp20 {
                function: 3,
                code: Hidpp20ErrorCode::InvalidArgument,
                ..
            }
        ));
    }

    #[test]
    fn error_v10() {
        let req = Report::hidpp20(ReportKind::Short, 0xFF, 0x00, 1, 4, &[]).unwrap();
        let rep = Report::decode(&[0x10, 0xFF, 0x8F, 0x00, 0x14, 0x01, 0x00]).unwrap();
        assert_eq!(
            rep.is_error_for(&req),
            Some(ErrorReply::V10 {
                sub_id: 0,
                address: 0x14,
                code: Hidpp10ErrorCode::InvalidSubId
            })
        );
        // other device index => not ours
        let other = Report::decode(&[0x10, 0x01, 0x8F, 0x00, 0x14, 0x01, 0x00]).unwrap();
        assert_eq!(other.is_error_for(&req), None);
    }

    #[test]
    fn smallest_kind() {
        assert_eq!(ReportKind::smallest_for(0), Some(ReportKind::Short));
        assert_eq!(ReportKind::smallest_for(3), Some(ReportKind::Short));
        assert_eq!(ReportKind::smallest_for(4), Some(ReportKind::Long));
        assert_eq!(ReportKind::smallest_for(17), Some(ReportKind::VeryLong));
        assert_eq!(ReportKind::smallest_for(61), None);
    }
}
