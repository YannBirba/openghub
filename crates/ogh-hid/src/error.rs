//! Error types for the HID / HID++ layer.

use std::fmt;

/// HID++ 2.0 error codes, returned in an error report whose feature index is
/// `0xFF` (`[report, dev, 0xFF, feat_idx, fn|sw, code, ...]`).
///
/// Source: Logitech "HID++ 2.0 draft specification" (public PDF), section
/// "Error messages"; same values are used by libratbag (`hidpp20.h`) and
/// Solaar (`hidpp20_constants.py`, `ErrorCode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Hidpp20ErrorCode {
    NoError,
    Unknown,
    InvalidArgument,
    OutOfRange,
    HardwareError,
    LogitechInternal,
    InvalidFeatureIndex,
    InvalidFunctionId,
    Busy,
    Unsupported,
    Other(u8),
}

impl From<u8> for Hidpp20ErrorCode {
    fn from(v: u8) -> Self {
        match v {
            0x00 => Self::NoError,
            0x01 => Self::Unknown,
            0x02 => Self::InvalidArgument,
            0x03 => Self::OutOfRange,
            0x04 => Self::HardwareError,
            0x05 => Self::LogitechInternal,
            0x06 => Self::InvalidFeatureIndex,
            0x07 => Self::InvalidFunctionId,
            0x08 => Self::Busy,
            0x09 => Self::Unsupported,
            other => Self::Other(other),
        }
    }
}

impl From<Hidpp20ErrorCode> for u8 {
    fn from(c: Hidpp20ErrorCode) -> u8 {
        match c {
            Hidpp20ErrorCode::NoError => 0x00,
            Hidpp20ErrorCode::Unknown => 0x01,
            Hidpp20ErrorCode::InvalidArgument => 0x02,
            Hidpp20ErrorCode::OutOfRange => 0x03,
            Hidpp20ErrorCode::HardwareError => 0x04,
            Hidpp20ErrorCode::LogitechInternal => 0x05,
            Hidpp20ErrorCode::InvalidFeatureIndex => 0x06,
            Hidpp20ErrorCode::InvalidFunctionId => 0x07,
            Hidpp20ErrorCode::Busy => 0x08,
            Hidpp20ErrorCode::Unsupported => 0x09,
            Hidpp20ErrorCode::Other(v) => v,
        }
    }
}

/// HID++ 1.0 error codes, returned in a `0x8F` error report
/// (`[0x10, dev, 0x8F, sub_id, address, code, 0]`).
///
/// Source: Logitech HID++ 1.0 public documentation (Unifying receiver
/// register spec), libratbag `hidpp10.h`, Solaar `hidpp10_constants.py`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Hidpp10ErrorCode {
    Success,
    InvalidSubId,
    InvalidAddress,
    InvalidValue,
    ConnectFail,
    TooManyDevices,
    AlreadyExists,
    Busy,
    UnknownDevice,
    ResourceError,
    RequestUnavailable,
    InvalidParamValue,
    WrongPinCode,
    Other(u8),
}

impl From<u8> for Hidpp10ErrorCode {
    fn from(v: u8) -> Self {
        match v {
            0x00 => Self::Success,
            0x01 => Self::InvalidSubId,
            0x02 => Self::InvalidAddress,
            0x03 => Self::InvalidValue,
            0x04 => Self::ConnectFail,
            0x05 => Self::TooManyDevices,
            0x06 => Self::AlreadyExists,
            0x07 => Self::Busy,
            0x08 => Self::UnknownDevice,
            0x09 => Self::ResourceError,
            0x0A => Self::RequestUnavailable,
            0x0B => Self::InvalidParamValue,
            0x0C => Self::WrongPinCode,
            other => Self::Other(other),
        }
    }
}

impl From<Hidpp10ErrorCode> for u8 {
    fn from(c: Hidpp10ErrorCode) -> u8 {
        match c {
            Hidpp10ErrorCode::Success => 0x00,
            Hidpp10ErrorCode::InvalidSubId => 0x01,
            Hidpp10ErrorCode::InvalidAddress => 0x02,
            Hidpp10ErrorCode::InvalidValue => 0x03,
            Hidpp10ErrorCode::ConnectFail => 0x04,
            Hidpp10ErrorCode::TooManyDevices => 0x05,
            Hidpp10ErrorCode::AlreadyExists => 0x06,
            Hidpp10ErrorCode::Busy => 0x07,
            Hidpp10ErrorCode::UnknownDevice => 0x08,
            Hidpp10ErrorCode::ResourceError => 0x09,
            Hidpp10ErrorCode::RequestUnavailable => 0x0A,
            Hidpp10ErrorCode::InvalidParamValue => 0x0B,
            Hidpp10ErrorCode::WrongPinCode => 0x0C,
            Hidpp10ErrorCode::Other(v) => v,
        }
    }
}

impl fmt::Display for Hidpp20ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?} (0x{:02X})", u8::from(*self))
    }
}

impl fmt::Display for Hidpp10ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?} (0x{:02X})", u8::from(*self))
    }
}

/// Errors produced by this crate.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// OS-level I/O error (open/read/write on the HID device).
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// Error reported by the platform HID backend (hidapi on Windows).
    #[error("HID backend error: {0}")]
    Backend(String),

    /// No matching reply arrived before the deadline.
    #[error("timed out waiting for a HID++ reply")]
    Timeout,

    /// The device answered with a HID++ 2.0 error report.
    #[error("HID++ 2.0 error {code} (feature index 0x{feature_index:02X}, function {function})")]
    Hidpp20 {
        feature_index: u8,
        function: u8,
        code: Hidpp20ErrorCode,
    },

    /// The device answered with a HID++ 1.0 error report (`0x8F`).
    #[error("HID++ 1.0 error {code} (sub id 0x{sub_id:02X}, address 0x{address:02X})")]
    Hidpp10 {
        sub_id: u8,
        address: u8,
        code: Hidpp10ErrorCode,
    },

    /// Malformed / unexpected data on the wire.
    #[error("protocol error: {0}")]
    Protocol(String),

    /// The device does not expose the requested HID++ 2.0 feature.
    #[error("feature 0x{0:04X} not supported by device")]
    FeatureNotSupported(u16),

    /// Caller supplied an invalid value (checked before talking to the device).
    #[error("invalid argument: {0}")]
    InvalidArgument(String),

    /// A memory sector failed its CRC-CCITT check.
    #[error("CRC mismatch: stored 0x{stored:04X}, computed 0x{computed:04X}")]
    Crc { stored: u16, computed: u16 },

    /// A write was refused by the safety checks of this crate.
    #[error("refused unsafe operation: {0}")]
    Unsafe(String),

    /// Device or path not found.
    #[error("device not found: {0}")]
    NotFound(String),

    /// The data does not fit in the onboard memory (refused before any
    /// write, nothing is stored partially).
    #[error("does not fit in the onboard memory: {0}")]
    TooLarge(String),
}

/// Convenience alias.
pub type Result<T, E = Error> = std::result::Result<T, E>;
