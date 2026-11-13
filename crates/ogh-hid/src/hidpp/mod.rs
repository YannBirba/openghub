//! HID++ protocol: framing ([`report`]) and request/response ([`channel`]).

pub mod channel;
pub mod report;

pub use channel::{Channel, ProtocolVersion, DEFAULT_TIMEOUT};
pub use report::{ErrorReply, Report, ReportKind};
