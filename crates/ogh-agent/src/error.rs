//! Error types of the agent.

use ogh_protocol::{AnyPayload, Request, Response, ResultCode};

/// Error returned by an API handler; becomes the `result` of the response.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
#[error("{code}: {what}")]
pub struct ApiError {
    /// Result code sent to the client.
    pub code: ResultCode,
    /// Diagnostic (`result.what`).
    pub what: String,
    /// The payload could not be parsed as the route's message (a known
    /// field has the wrong type): G HUB rejects the whole frame with
    /// `INVALID_MESSAGE_RECEIVED` on the WebSocket.
    pub(crate) invalid_message: bool,
    /// Payload sent with the error (G HUB echoes some requests).
    pub(crate) payload: Option<Box<AnyPayload>>,
}

impl ApiError {
    /// Error with an arbitrary code.
    pub fn new(code: ResultCode, what: impl Into<String>) -> Self {
        Self {
            code,
            what: what.into(),
            invalid_message: false,
            payload: None,
        }
    }

    /// A payload that does not parse as the route's message (wrong JSON
    /// type for a known field). Unknown fields are ignored, like G HUB.
    pub fn invalid_message() -> Self {
        Self {
            invalid_message: true,
            ..Self::wrong_payload()
        }
    }

    /// Attaches a payload to the error response.
    pub fn with_payload(mut self, payload: AnyPayload) -> Self {
        self.payload = Some(Box::new(payload));
        self
    }

    /// `INVALID_ARG`.
    pub fn invalid_arg(what: impl Into<String>) -> Self {
        Self::new(ResultCode::InvalidArg, what)
    }

    /// `INVALID_ARG` with the live agent's wording for unparsable payloads.
    pub fn wrong_payload() -> Self {
        Self::invalid_arg("Wrong payload format!")
    }

    /// `NOT_FOUND`.
    pub fn not_found(what: impl Into<String>) -> Self {
        Self::new(ResultCode::NotFound, what)
    }

    /// `NOT_CONNECTED`.
    pub fn not_connected(device: &str) -> Self {
        Self::new(
            ResultCode::NotConnected,
            format!("device '{device}' is not connected"),
        )
    }

    /// `NOT_SUPPORTED`.
    pub fn not_supported(what: impl Into<String>) -> Self {
        Self::new(ResultCode::NotSupported, what)
    }

    /// `NO_SUCH_PATH` (the `what` is filled by [`ApiError::into_response`]).
    pub fn no_such_path() -> Self {
        Self::new(ResultCode::NoSuchPath, "")
    }

    /// `RUNTIME_ERROR`.
    pub fn runtime(what: impl Into<String>) -> Self {
        Self::new(ResultCode::RuntimeError, what)
    }

    /// `TIMEOUT`.
    pub fn timeout(what: impl Into<String>) -> Self {
        Self::new(ResultCode::Timeout, what)
    }

    /// The error response answering `req` (kept in [`recent_errors`]).
    pub fn into_response(self, req: &Request) -> Response {
        if self.code != ResultCode::NoSuchPath {
            record_error(req, self.code.as_str(), &self.what);
        }
        if self.code == ResultCode::NoSuchPath {
            Response::no_such_path(req)
        } else {
            let mut r = Response::error(req, self.code, self.what);
            r.payload = self.payload.map(|p| *p);
            r
        }
    }
}

impl From<ogh_store::StoreError> for ApiError {
    fn from(e: ogh_store::StoreError) -> Self {
        match e {
            ogh_store::StoreError::NotFound { kind, id } => {
                Self::not_found(format!("{kind} '{id}' not found"))
            }
            other => Self::runtime(format!("store: {other}")),
        }
    }
}

impl From<ogh_hid::Error> for ApiError {
    fn from(e: ogh_hid::Error) -> Self {
        use ogh_hid::Error as E;
        match e {
            E::Timeout => Self::timeout("device did not answer"),
            E::FeatureNotSupported(f) => {
                Self::not_supported(format!("feature 0x{f:04X} not supported by the device"))
            }
            E::InvalidArgument(s) => Self::invalid_arg(s),
            E::NotFound(s) => Self::new(ResultCode::NotConnected, s),
            E::Io(io) => Self::new(ResultCode::NotConnected, format!("I/O: {io}")),
            other => Self::runtime(other.to_string()),
        }
    }
}

impl From<ogh_model::RuleError> for ApiError {
    fn from(e: ogh_model::RuleError) -> Self {
        Self::invalid_arg(e.to_string())
    }
}

impl From<ogh_protocol::ProtocolError> for ApiError {
    fn from(e: ogh_protocol::ProtocolError) -> Self {
        Self::runtime(e.to_string())
    }
}

/// Errors raised while starting the agent.
#[derive(Debug, thiserror::Error)]
pub enum AgentError {
    /// Persistence failure.
    #[error("store: {0}")]
    Store(#[from] ogh_store::StoreError),
    /// I/O failure (data directory, socket…).
    #[error("I/O: {0}")]
    Io(#[from] std::io::Error),
    /// Invalid configuration.
    #[error("configuration: {0}")]
    Config(String),
}

/// Result alias of handlers.
pub type ApiResult<T> = Result<T, ApiError>;

/// Last refused requests (verb, path, code, reason, time), for diagnostic
/// reports: what failed, without asking the user to reproduce it.
static RECENT: std::sync::Mutex<std::collections::VecDeque<String>> =
    std::sync::Mutex::new(std::collections::VecDeque::new());
const RECENT_MAX: usize = 200;

fn record_error(req: &Request, code: &str, what: &str) {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let line = format!("{secs} {:?} {} {code} {what}", req.verb, req.path);
    tracing::warn!(verb = ?req.verb, path = %req.path, code, what, "request refused");
    if let Ok(mut q) = RECENT.lock() {
        if q.len() == RECENT_MAX {
            q.pop_front();
        }
        q.push_back(line);
    }
}

/// The refused requests kept since the agent started, oldest first.
pub fn recent_errors() -> Vec<String> {
    RECENT.lock().map(|q| q.iter().cloned().collect()).unwrap_or_default()
}
