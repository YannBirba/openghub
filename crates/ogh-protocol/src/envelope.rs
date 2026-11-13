//! Request / response / broadcast envelopes.

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use crate::{AnyPayload, ResultCode, ResultStatus, Verb};

/// Value of `origin` set by the live agent on every message it emits.
pub const ORIGIN_BACKEND: &str = "backend";

/// Accepts a message id given either as a string or as a number.
///
/// The renderer sends a string counter (`"12"`); the Electron main process
/// omits the id entirely (hence the `default`).
fn de_msg_id<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    match Value::deserialize(deserializer)? {
        Value::String(s) => Ok(s),
        Value::Number(n) => Ok(n.to_string()),
        Value::Null => Ok(String::new()),
        other => Err(D::Error::custom(format!("invalid message id {other}"))),
    }
}

/// A client → agent request: `{"msg_id", "verb", "path", "payload"?}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Request {
    /// Correlation id echoed back as `msgId` in the response.
    #[serde(rename = "msg_id", default, deserialize_with = "de_msg_id")]
    pub msg_id: String,
    /// Verb.
    pub verb: Verb,
    /// Concrete path, e.g. `/mouse/dev00000000/info`.
    pub path: String,
    /// Optional payload.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload: Option<AnyPayload>,
}

impl Request {
    /// Builds a request without payload.
    pub fn new(msg_id: impl Into<String>, verb: Verb, path: impl Into<String>) -> Self {
        Self {
            msg_id: msg_id.into(),
            verb,
            path: path.into(),
            payload: None,
        }
    }

    /// Attaches a payload.
    pub fn with_payload(mut self, payload: AnyPayload) -> Self {
        self.payload = Some(payload);
        self
    }
}

/// An agent → client message: `{"msgId", "verb", "path", "origin"?, "result"?, "payload"?}`.
///
/// Used for responses (`verb` echoes the request), broadcasts (`BROADCAST`)
/// and the `OPTIONS` greeting (which carries neither result nor payload).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Response {
    /// Id of the request this answers (empty for broadcasts and greetings).
    #[serde(
        rename = "msgId",
        alias = "msg_id",
        default,
        deserialize_with = "de_msg_id"
    )]
    pub msg_id: String,
    /// Verb.
    pub verb: Verb,
    /// Path.
    pub path: String,
    /// Emitter (`"backend"` on the live agent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
    /// Outcome.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<ResultStatus>,
    /// Typed payload (absent on errors).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload: Option<AnyPayload>,
}

impl Response {
    /// Successful answer to `req` carrying `payload`.
    pub fn success(req: &Request, payload: Option<AnyPayload>) -> Self {
        Self {
            msg_id: req.msg_id.clone(),
            verb: req.verb.clone(),
            path: req.path.clone(),
            origin: Some(ORIGIN_BACKEND.into()),
            result: Some(ResultStatus::success()),
            payload,
        }
    }

    /// Failed answer to `req`.
    pub fn error(req: &Request, code: ResultCode, what: impl Into<String>) -> Self {
        Self {
            msg_id: req.msg_id.clone(),
            verb: req.verb.clone(),
            path: req.path.clone(),
            origin: Some(ORIGIN_BACKEND.into()),
            result: Some(ResultStatus::new(code, what)),
            payload: None,
        }
    }

    /// `NO_SUCH_PATH` answer with the agent's wording.
    pub fn no_such_path(req: &Request) -> Self {
        let mut r = Self::error(req, ResultCode::NoSuchPath, "");
        r.result = Some(ResultStatus::no_such_path(&req.path));
        r
    }

    /// The `OPTIONS /` greeting the agent sends on connection.
    pub fn options_greeting() -> Self {
        Self {
            msg_id: String::new(),
            verb: Verb::Options,
            path: "/".into(),
            origin: Some(ORIGIN_BACKEND.into()),
            result: None,
            payload: None,
        }
    }

    /// Result code, treating a missing `result` as success.
    pub fn code(&self) -> ResultCode {
        self.result
            .as_ref()
            .map(|r| r.code.clone())
            .unwrap_or_default()
    }
}

/// A server-initiated notification on `path`.
///
/// HYPOTHESIS: no broadcast was captured live; the renderer routes them by
/// `verb == "BROADCAST"` and `path`, so they are serialised with the same
/// envelope as a response, an empty `msgId`, `origin = "backend"` and a
/// `SUCCESS` result.
#[derive(Debug, Clone, PartialEq)]
pub struct Broadcast {
    /// Concrete path (e.g. `/devices/state/changed`).
    pub path: String,
    /// Payload.
    pub payload: Option<AnyPayload>,
}

impl Broadcast {
    /// Creates a broadcast.
    pub fn new(path: impl Into<String>, payload: Option<AnyPayload>) -> Self {
        Self {
            path: path.into(),
            payload,
        }
    }

    /// Wire envelope of this broadcast.
    pub fn to_response(&self) -> Response {
        Response {
            msg_id: String::new(),
            verb: Verb::Broadcast,
            path: self.path.clone(),
            origin: Some(ORIGIN_BACKEND.into()),
            result: Some(ResultStatus::success()),
            payload: self.payload.clone(),
        }
    }
}

impl Serialize for Broadcast {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.to_response().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Broadcast {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let r = Response::deserialize(deserializer)?;
        if r.verb != Verb::Broadcast {
            return Err(D::Error::custom(format!(
                "expected BROADCAST, got {}",
                r.verb
            )));
        }
        Ok(Self {
            path: r.path,
            payload: r.payload,
        })
    }
}

/// Classification of a message received by a client.
#[derive(Debug, Clone, PartialEq)]
pub enum ServerMessage {
    /// `OPTIONS /` greeting.
    Options(Response),
    /// Server push.
    Broadcast(Broadcast),
    /// Answer to a request (correlate with `msg_id`).
    Response(Response),
}

impl ServerMessage {
    /// Parses a text frame received from the agent.
    pub fn from_json(text: &str) -> Result<Self, serde_json::Error> {
        let r: Response = serde_json::from_str(text)?;
        Ok(Self::from(r))
    }
}

impl From<Response> for ServerMessage {
    fn from(r: Response) -> Self {
        match r.verb {
            Verb::Options => ServerMessage::Options(r),
            Verb::Broadcast => ServerMessage::Broadcast(Broadcast {
                path: r.path,
                payload: r.payload,
            }),
            _ => ServerMessage::Response(r),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn request_uses_snake_case_msg_id() {
        let req = Request::new("7", Verb::Get, "/profiles");
        let v = serde_json::to_value(&req).unwrap();
        assert_eq!(
            v,
            json!({"msg_id": "7", "verb": "GET", "path": "/profiles"})
        );
        let back: Request = serde_json::from_value(v).unwrap();
        assert_eq!(back, req);
    }

    #[test]
    fn request_accepts_numeric_or_missing_id() {
        let r: Request = serde_json::from_str(r#"{"msg_id":12,"verb":"SET","path":"/x"}"#).unwrap();
        assert_eq!(r.msg_id, "12");
        let r: Request = serde_json::from_str(r#"{"verb":"SUBSCRIBE","path":"/x"}"#).unwrap();
        assert_eq!(r.msg_id, "");
        assert!(
            serde_json::from_str::<Request>(r#"{"msg_id":[1],"verb":"GET","path":"/"}"#).is_err()
        );
    }

    #[test]
    fn response_uses_camel_case_msg_id() {
        let req = Request::new("3", Verb::Get, "/nope");
        let resp = Response::no_such_path(&req);
        let v = serde_json::to_value(&resp).unwrap();
        assert_eq!(
            v,
            json!({"msgId": "3", "verb": "GET", "path": "/nope", "origin": "backend",
                   "result": {"code": "NO_SUCH_PATH", "what": "message path '/nope' not found."}})
        );
    }

    #[test]
    fn broadcast_envelope() {
        let b = Broadcast::new("/profile/active", None);
        let v = serde_json::to_value(&b).unwrap();
        assert_eq!(v["verb"], "BROADCAST");
        assert_eq!(v["msgId"], "");
        let back: Broadcast = serde_json::from_value(v.clone()).unwrap();
        assert_eq!(back, b);
        match ServerMessage::from_json(&v.to_string()).unwrap() {
            ServerMessage::Broadcast(x) => assert_eq!(x.path, "/profile/active"),
            other => panic!("unexpected {other:?}"),
        }
        let not_b = json!({"msgId": "1", "verb": "GET", "path": "/"});
        assert!(serde_json::from_value::<Broadcast>(not_b).is_err());
    }

    #[test]
    fn options_greeting_matches_capture() {
        let v = serde_json::to_value(Response::options_greeting()).unwrap();
        assert_eq!(
            v,
            json!({"msgId": "", "verb": "OPTIONS", "path": "/", "origin": "backend"})
        );
        assert!(matches!(
            ServerMessage::from(Response::options_greeting()),
            ServerMessage::Options(_)
        ));
        assert_eq!(Response::options_greeting().code(), ResultCode::Success);
    }
}
