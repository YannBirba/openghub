//! Result codes carried by responses.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// `result.code` of a response.
///
/// Codes observed on the live agent or in the renderer code. Unknown codes are
/// preserved in [`ResultCode::Unknown`] so they survive a round trip.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub enum ResultCode {
    /// The request succeeded.
    #[default]
    Success,
    /// No handler is registered for the path.
    NoSuchPath,
    /// The payload is missing or invalid.
    InvalidArg,
    /// The addressed entity does not exist.
    NotFound,
    /// The device does not support the feature.
    NotSupported,
    /// The path exists but is not implemented.
    NotImplemented,
    /// The device is not connected.
    NotConnected,
    /// The operation timed out.
    Timeout,
    /// Internal failure.
    RuntimeError,
    /// Malformed message.
    SyntaxError,
    /// Any other code, kept verbatim.
    Unknown(String),
}

impl ResultCode {
    /// Wire representation of the code.
    pub fn as_str(&self) -> &str {
        match self {
            ResultCode::Success => "SUCCESS",
            ResultCode::NoSuchPath => "NO_SUCH_PATH",
            ResultCode::InvalidArg => "INVALID_ARG",
            ResultCode::NotFound => "NOT_FOUND",
            ResultCode::NotSupported => "NOT_SUPPORTED",
            ResultCode::NotImplemented => "NOT_IMPLEMENTED",
            ResultCode::NotConnected => "NOT_CONNECTED",
            ResultCode::Timeout => "TIMEOUT",
            ResultCode::RuntimeError => "RUNTIME_ERROR",
            ResultCode::SyntaxError => "SYNTAX_ERROR",
            ResultCode::Unknown(s) => s,
        }
    }

    /// Parses a wire code; never fails.
    pub fn parse(s: &str) -> Self {
        match s {
            "SUCCESS" => ResultCode::Success,
            "NO_SUCH_PATH" => ResultCode::NoSuchPath,
            "INVALID_ARG" => ResultCode::InvalidArg,
            "NOT_FOUND" => ResultCode::NotFound,
            "NOT_SUPPORTED" => ResultCode::NotSupported,
            "NOT_IMPLEMENTED" => ResultCode::NotImplemented,
            "NOT_CONNECTED" => ResultCode::NotConnected,
            "TIMEOUT" => ResultCode::Timeout,
            "RUNTIME_ERROR" => ResultCode::RuntimeError,
            "SYNTAX_ERROR" => ResultCode::SyntaxError,
            other => ResultCode::Unknown(other.to_owned()),
        }
    }

    /// `true` for [`ResultCode::Success`].
    pub fn is_success(&self) -> bool {
        matches!(self, ResultCode::Success)
    }
}

impl fmt::Display for ResultCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for ResultCode {
    type Err = std::convert::Infallible;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(ResultCode::parse(s))
    }
}

impl Serialize for ResultCode {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ResultCode {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Ok(ResultCode::parse(&s))
    }
}

/// The `result` object of a response: `{"code": "...", "what": "..."}`.
///
/// `what` is a free-form diagnostic; the live agent sends `""` on success and
/// e.g. `"message path '/x' not found."` for `NO_SUCH_PATH`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ResultStatus {
    /// Result code.
    #[serde(default)]
    pub code: ResultCode,
    /// Diagnostic message.
    #[serde(default)]
    pub what: String,
}

impl ResultStatus {
    /// A successful status with an empty `what`.
    pub fn success() -> Self {
        Self::default()
    }

    /// A status with the given code and diagnostic.
    pub fn new(code: ResultCode, what: impl Into<String>) -> Self {
        Self {
            code,
            what: what.into(),
        }
    }

    /// The status the live agent returns for an unknown path.
    pub fn no_such_path(path: &str) -> Self {
        Self::new(
            ResultCode::NoSuchPath,
            format!("message path '{path}' not found."),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_round_trip_and_unknown_preserved() {
        for s in [
            "SUCCESS",
            "NO_SUCH_PATH",
            "INVALID_ARG",
            "NOT_FOUND",
            "NOT_SUPPORTED",
            "NOT_IMPLEMENTED",
            "NOT_CONNECTED",
            "TIMEOUT",
            "RUNTIME_ERROR",
            "SYNTAX_ERROR",
            "SOMETHING_NEW",
        ] {
            let code = ResultCode::parse(s);
            assert_eq!(code.as_str(), s);
            let json = serde_json::to_string(&code).unwrap();
            assert_eq!(json, format!("\"{s}\""));
        }
        assert_eq!(
            ResultCode::parse("SOMETHING_NEW"),
            ResultCode::Unknown("SOMETHING_NEW".into())
        );
    }

    #[test]
    fn no_such_path_message_matches_agent() {
        let st = ResultStatus::no_such_path("/unified_profiles/activities");
        assert_eq!(
            st.what,
            "message path '/unified_profiles/activities' not found."
        );
        assert!(!st.code.is_success());
    }
}
