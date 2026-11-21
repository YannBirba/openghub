//! WebSocket server speaking G HUB's wire protocol.
//!
//! * sub-protocol `json` is accepted (and echoed when requested);
//! * on connection the server sends the `OPTIONS /` greeting;
//! * requests `{"msg_id", "verb", "path", "payload"}` are answered with
//!   `{"msgId", "verb", "path", "origin", "result", "payload"}`;
//! * `SUBSCRIBE` / `UNSUBSCRIBE` are tracked per connection and never
//!   answered (observed on G HUB, whatever the path); matching events are
//!   pushed as `BROADCAST` messages;
//! * unreadable frames get the `INVALID_MESSAGE_RECEIVED` reply, frames
//!   without `msg_id` no reply at all (observed).

use std::sync::Arc;

use futures_util::{SinkExt, StreamExt};
use ogh_protocol::{Request, Response, ResultCode, ResultStatus, SubscriptionRegistry, Verb};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{broadcast, watch};
use tokio_tungstenite::tungstenite::handshake::server::{
    Request as HsRequest, Response as HsResponse,
};
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::Message;

use crate::agent::Inner;
use crate::api::InvalidPayload;

/// Sub-protocol used by G HUB.
pub const SUBPROTOCOL: &str = "json";

pub(crate) async fn serve(
    listener: TcpListener,
    inner: Arc<Inner>,
    mut stop: watch::Receiver<bool>,
) {
    loop {
        tokio::select! {
            r = listener.accept() => match r {
                Ok((stream, peer)) => {
                    if !peer.ip().is_loopback() {
                        tracing::warn!(%peer, "non-local connection refused");
                        continue;
                    }
                    let (inner, stop) = (inner.clone(), stop.clone());
                    tokio::spawn(async move {
                        connection(stream, inner.clone(), stop).await;
                        // The UI closed (it is closed most of the time): the
                        // memory its session used goes back to the system.
                        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                        inner.trim_and_warm();
                    });
                }
                Err(e) => tracing::warn!("accept failed: {e}"),
            },
            _ = stop.changed() => break,
        }
    }
}

fn wants_json(req: &HsRequest) -> bool {
    req.headers()
        .get_all("Sec-WebSocket-Protocol")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .any(|p| p.trim() == SUBPROTOCOL)
}

fn to_text(r: &Response) -> Option<Message> {
    match serde_json::to_string(r) {
        Ok(s) => Some(Message::text(s)),
        Err(e) => {
            tracing::error!("cannot serialise response: {e}");
            None
        }
    }
}

/// Reply of G HUB to a frame it cannot read (observed): `OPTIONS` on the
/// pseudo path `INVALID_MESSAGE_RECEIVED`, empty `msgId` and `origin`,
/// `INVALID_ARG` with the received text in `what`.
pub(crate) fn invalid_message(text: &str) -> Response {
    Response {
        msg_id: String::new(),
        verb: Verb::Options,
        path: "INVALID_MESSAGE_RECEIVED".into(),
        origin: Some(String::new()),
        result: Some(ResultStatus::new(ResultCode::InvalidArg, text)),
        payload: None,
    }
}

/// Outcome of reading one text frame.
enum Frame {
    /// A well-formed request.
    Request(Request),
    /// Readable but without `msg_id`: G HUB ignores it (no reply).
    Ignored,
    /// Unreadable: answered with [`invalid_message`].
    Invalid,
}

/// Envelope validation as observed on G HUB: the frame must be a JSON
/// object whose `msg_id`, `verb` and `path` are strings and whose `payload`,
/// when present, is an object (`null` included is rejected).
fn read_frame(text: &str) -> Frame {
    let Ok(serde_json::Value::Object(obj)) = serde_json::from_str::<serde_json::Value>(text) else {
        return Frame::Invalid;
    };
    let is_str = |k: &str| obj.get(k).is_none_or(|v| v.is_string());
    if !is_str("msg_id") || !is_str("verb") || !is_str("path") {
        return Frame::Invalid;
    }
    if obj.get("payload").is_some_and(|p| !p.is_object()) {
        return Frame::Invalid;
    }
    if !obj.contains_key("msg_id") {
        return Frame::Ignored;
    }
    match serde_json::from_value::<Request>(serde_json::Value::Object(obj)) {
        Ok(r) => Frame::Request(r),
        Err(_) => Frame::Invalid,
    }
}

// The handshake callback's error type is tungstenite's (large) HTTP response.
#[allow(clippy::result_large_err)]
async fn connection(stream: TcpStream, inner: Arc<Inner>, mut stop: watch::Receiver<bool>) {
    let callback = |req: &HsRequest, mut resp: HsResponse| {
        if wants_json(req) {
            resp.headers_mut().insert(
                "Sec-WebSocket-Protocol",
                HeaderValue::from_static(SUBPROTOCOL),
            );
        }
        Ok(resp)
    };
    let ws = match tokio_tungstenite::accept_hdr_async(stream, callback).await {
        Ok(ws) => ws,
        Err(e) => {
            tracing::debug!("WebSocket handshake failed: {e}");
            return;
        }
    };
    let (mut sink, mut source) = ws.split();
    if let Some(m) = to_text(&Response::options_greeting()) {
        if sink.send(m).await.is_err() {
            return;
        }
    }
    let mut subs: SubscriptionRegistry<u8> = SubscriptionRegistry::new();
    let mut bus = inner.bus.receiver();
    loop {
        let out: Option<Message> = tokio::select! {
            msg = source.next() => match msg {
                Some(Ok(Message::Text(t))) => match read_frame(t.as_str()) {
                    Frame::Request(req) => handle(&inner, &mut subs, req, t.as_str())
                        .await
                        .as_ref()
                        .and_then(to_text),
                    Frame::Ignored => None,
                    Frame::Invalid => to_text(&invalid_message(t.as_str())),
                },
                Some(Ok(Message::Close(_))) | None => break,
                Some(Ok(_)) => None,
                Some(Err(e)) => {
                    tracing::debug!("WebSocket read failed: {e}");
                    break;
                }
            },
            b = bus.recv() => match b {
                Ok(b) if !subs.subscribers(&b.path).is_empty() => to_text(&b.to_response()),
                Ok(_) => None,
                Err(broadcast::error::RecvError::Lagged(n)) => {
                    tracing::warn!("client lagged, {n} broadcasts dropped");
                    None
                }
                Err(broadcast::error::RecvError::Closed) => break,
            },
            _ = stop.changed() => break,
        };
        if let Some(m) = out {
            if sink.send(m).await.is_err() {
                break;
            }
        }
    }
    let _ = sink.close().await;
}

/// Handles one request; `None` when G HUB would not answer.
async fn handle(
    inner: &Inner,
    subs: &mut SubscriptionRegistry<u8>,
    req: Request,
    text: &str,
) -> Option<Response> {
    match req.verb {
        // G HUB never answers (UN)SUBSCRIBE, whatever the path: the
        // subscription is recorded and broadcasts follow.
        Verb::Subscribe => {
            subs.subscribe(&req.path, 0);
            None
        }
        Verb::Unsubscribe => {
            subs.unsubscribe(&req.path, &0);
            None
        }
        _ => match inner.dispatch_checked(&req).await {
            Ok(resp) => Some(resp),
            Err(InvalidPayload) => Some(invalid_message(text)),
        },
    }
}
