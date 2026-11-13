//! Error type of the input crate.

/// Errors raised while synthesising input or watching the foreground window.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InputError {
    /// No platform mapping exists for this keyboard HID usage.
    #[error("no key mapping for HID usage 0x{0:02X}")]
    UnmappedUsage(u16),
    /// The operation is not supported on this platform / by this synthesiser.
    #[error("not supported: {0}")]
    Unsupported(String),
    /// The operating system rejected the request.
    #[error("OS error: {0}")]
    Os(String),
    /// The macro cannot be played (missing body, unknown kind…).
    #[error("invalid macro: {0}")]
    InvalidMacro(String),
}
