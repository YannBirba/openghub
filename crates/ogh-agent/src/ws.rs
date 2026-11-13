//! WebSocket server speaking G HUB's wire protocol.
//!
//! * sub-protocol `json` is accepted (and echoed when requested);
//! * on connection the server sends the `OPTIONS /` greeting;
//! * requests `{"msg_id", "verb", "path", "payload"}` are answered with
//!   `{"msgId", "verb", "path", "origin", "result", "payload"}`;
//! * `SUBSCRIBE` / `UNSUBSCRIBE` are tracked per connection and matching
//!   events are pushed as `BROADCAST` messages.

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
use crate::api;
use crate::error::ApiError;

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
                    tokio::spawn(connection(stream, inner.clone(), stop.clone()));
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

/// Answer to a frame that is not a valid request.
fn syntax_error(text: &str) -> Response {
    let v: serde_json::Value = serde_json::from_str(text).unwrap_or_default();
    let field = |k: &str| {
        v.get(k)
            .and_then(|x| x.as_str())
            .unwrap_or_default()
            .to_owned()
    };
    Response {
        msg_id: field("msg_id"),
        verb: Verb::parse(&field("verb")),
        path: field("path"),
        origin: Some("backend".into()),
        result: Some(ResultStatus::new(
            ResultCode::SyntaxError,
            "Wrong message format!",
        )),
        payload: None,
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
                Some(Ok(Message::Text(t))) => {
                    let resp = match serde_json::from_str::<Request>(t.as_str()) {
                        Ok(req) => handle(&inner, &mut subs, req).await,
                        Err(_) => syntax_error(t.as_str()),
                    };
                    to_text(&resp)
                }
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

async fn handle(inner: &Inner, subs: &mut SubscriptionRegistry<u8>, req: Request) -> Response {
    match req.verb {
        Verb::Subscribe | Verb::Unsubscribe => {
            if !api::is_subscribable(&req.path) {
                return ApiError::no_such_path().into_response(&req);
            }
            let resp = inner.dispatch(&req).await;
            if resp.code().is_success() {
                if req.verb == Verb::Subscribe {
                    subs.subscribe(&req.path, 0);
                } else {
                    subs.unsubscribe(&req.path, &0);
                }
            }
            resp
        }
        _ => inner.dispatch(&req).await,
    }
}
