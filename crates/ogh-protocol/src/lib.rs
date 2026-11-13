//! Wire protocol shared by the Open G HUB agent and its clients.
//!
//! The format reproduces the JSON-over-WebSocket protocol observed between the
//! G HUB renderer and its agent (`ws://localhost:9010`, sub-protocol `json`):
//!
//! * request: `{"msg_id": "<counter>", "verb": "GET", "path": "/…", "payload": {…}}`
//! * response: `{"msgId": "…", "verb": "…", "path": "…", "origin": "backend",
//!   "result": {"code": "SUCCESS", "what": ""}, "payload": {"@type": "type.googleapis.com/logi.protocol.<pkg>.<Msg>", …}}`
//! * broadcast: same envelope as a response with `verb = "BROADCAST"`, routed by path.
//!
//! Note the asymmetry: requests use `msg_id`, responses use `msgId`.
//!
//! This crate contains no networking: only the message types, the
//! [`PathTemplate`]/[`Router`] used to dispatch `%(id)s`-style paths, and a
//! [`SubscriptionRegistry`] keeping track of who listens to which path.

#![warn(missing_docs)]

mod any;
mod envelope;
mod error;
mod path;
mod result;
mod subscription;
mod verb;

pub use any::{AnyPayload, TypeUrl, LOGI_PROTOCOL_PREFIX, TYPE_URL_PREFIX};
pub use envelope::{Broadcast, Request, Response, ServerMessage};
pub use error::ProtocolError;
pub use path::{PathParams, PathTemplate, RouteMatch, Router, Segment};
pub use result::{ResultCode, ResultStatus};
pub use subscription::SubscriptionRegistry;
pub use verb::Verb;

/// Convenience alias for results of this crate.
pub type Result<T, E = ProtocolError> = std::result::Result<T, E>;
