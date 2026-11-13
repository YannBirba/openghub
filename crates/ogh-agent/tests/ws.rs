//! WebSocket round trip on an ephemeral port, G HUB wire format.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use ogh_agent::{Agent, AgentConfig};
use serde_json::{json, Value};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message;

type Ws =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn recv(ws: &mut Ws) -> Value {
    loop {
        let m = tokio::time::timeout(Duration::from_secs(5), ws.next())
            .await
            .expect("message expected")
            .expect("stream open")
            .expect("valid frame");
        if let Message::Text(t) = m {
            return serde_json::from_str(t.as_str()).unwrap();
        }
    }
}

async fn send(ws: &mut Ws, v: Value) {
    ws.send(Message::text(v.to_string())).await.unwrap();
}

#[tokio::test]
async fn websocket_round_trip() {
    let agent = Agent::start(AgentConfig::simulated().with_port(0))
        .await
        .unwrap();
    let addr = agent.ws_addr().unwrap();
    let mut req = format!("ws://{addr}").into_client_request().unwrap();
    req.headers_mut()
        .insert("Sec-WebSocket-Protocol", "json".parse().unwrap());
    let (mut ws, resp) = tokio_tungstenite::connect_async(req).await.unwrap();
    assert_eq!(
        resp.headers()
            .get("Sec-WebSocket-Protocol")
            .and_then(|v| v.to_str().ok()),
        Some("json")
    );

    // Greeting, exactly as captured.
    assert_eq!(
        recv(&mut ws).await,
        json!({"msgId": "", "verb": "OPTIONS", "path": "/", "origin": "backend"})
    );

    // Request uses msg_id, response msgId.
    send(
        &mut ws,
        json!({"msg_id": "1", "verb": "GET", "path": "/devices/list"}),
    )
    .await;
    let r = recv(&mut ws).await;
    assert_eq!(r["msgId"], "1");
    assert_eq!(r["verb"], "GET");
    assert_eq!(r["origin"], "backend");
    assert_eq!(r["result"], json!({"code": "SUCCESS", "what": ""}));
    assert_eq!(
        r["payload"]["@type"],
        "type.googleapis.com/logi.protocol.devices.Device.Info.List"
    );
    assert_eq!(r["payload"]["deviceInfos"][0]["id"], "dev00000000");

    // Errors.
    send(
        &mut ws,
        json!({"msg_id": "2", "verb": "GET", "path": "/nope"}),
    )
    .await;
    let r = recv(&mut ws).await;
    assert_eq!(r["result"]["code"], "NO_SUCH_PATH");
    assert_eq!(r["msgId"], "2");
    assert!(r.get("payload").is_none());
    // Unreadable frames (observed reply), and no reply without msg_id.
    for bad in [
        r#"{"msg_id":"9","verb":"GET""#,
        r#"{"msg_id":9,"verb":"GET","path":"/feature_flags"}"#,
        r#"{"msg_id":"9","verb":"GET","path":"/cards","payload":null}"#,
        r#"{"msg_id":"9","verb":"GET","path":"/devices/resources","payload":{"id":2}}"#,
    ] {
        ws.send(Message::text(bad)).await.unwrap();
        assert_eq!(
            recv(&mut ws).await,
            json!({"msgId": "", "verb": "OPTIONS", "path": "INVALID_MESSAGE_RECEIVED",
                   "origin": "", "result": {"code": "INVALID_ARG", "what": bad}})
        );
    }
    send(&mut ws, json!({"verb": "GET", "path": "/feature_flags"})).await;

    // Subscriptions are never answered (like G HUB); broadcasts follow.
    send(
        &mut ws,
        json!({"msg_id": "3", "verb": "SUBSCRIBE", "path": "/profile/active"}),
    )
    .await;
    send(
        &mut ws,
        json!({"msg_id": "4", "verb": "SUBSCRIBE", "path": "/nope"}),
    )
    .await;

    send(
        &mut ws,
        json!({"msg_id": "5", "verb": "SET", "path": "/application",
                         "payload": {"name": "Game", "userPaths": ["C:\\g\\game.exe"]}}),
    )
    .await;
    let r = recv(&mut ws).await;
    assert_eq!(r["msgId"], "5");
    let game = r["payload"]["applicationId"].as_str().unwrap().to_owned();

    send(
        &mut ws,
        json!({"msg_id": "6", "verb": "SET", "path": "/profile/active",
                         "payload": {"id": game}}),
    )
    .await;
    // Broadcast and response may come in either order.
    let (a, b) = (recv(&mut ws).await, recv(&mut ws).await);
    let (bc, resp) = if a["verb"] == "BROADCAST" {
        (a, b)
    } else {
        (b, a)
    };
    assert_eq!(bc["verb"], "BROADCAST");
    assert_eq!(bc["path"], "/profile/active");
    assert_eq!(bc["msgId"], "");
    assert_eq!(bc["payload"]["id"], game.as_str());
    assert_eq!(resp["msgId"], "6");

    // Unsubscribe: no more broadcasts.
    send(
        &mut ws,
        json!({"msg_id": "7", "verb": "UNSUBSCRIBE", "path": "/profile/active"}),
    )
    .await;

    agent.set_foreground_executable(Some("C:\\other.exe")).await;
    send(
        &mut ws,
        json!({"msg_id": "8", "verb": "GET", "path": "/updates/status"}),
    )
    .await;
    let r = recv(&mut ws).await;
    assert_eq!(r["msgId"], "8", "no broadcast after UNSUBSCRIBE: {r}");

    agent.shutdown().await;
}
