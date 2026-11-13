//! Error type of the protocol crate.

/// Errors raised while building, parsing or dispatching protocol messages.
#[derive(Debug, thiserror::Error)]
pub enum ProtocolError {
    /// A path template could not be parsed.
    #[error("invalid path template `{template}`: {reason}")]
    InvalidTemplate {
        /// The offending template.
        template: String,
        /// Human readable reason.
        reason: String,
    },
    /// A placeholder had no value when rendering a template.
    #[error("missing value for path parameter `{0}`")]
    MissingParam(String),
    /// The payload `@type` did not match the expected message type.
    #[error("payload type mismatch: expected `{expected}`, found `{found}`")]
    TypeMismatch {
        /// Expected type URL.
        expected: String,
        /// Type URL actually present.
        found: String,
    },
    /// JSON (de)serialisation failure.
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}
