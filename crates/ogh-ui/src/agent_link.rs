//! Connection to the Open G HUB agent.
//!
//! [`AgentClient`] hides two transports behind the same request / subscribe
//! API:
//!
//! * **WebSocket** to an agent process on `127.0.0.1` (port
//!   [`ogh_agent::DEFAULT_PORT`] or `OGH_AGENT_PORT`). This is the normal
//!   mode: the agent keeps running in the background when the window closes.
//!   If none is listening, the `ogh-agent` binary next to the UI (or on
//!   `PATH`) is started detached, then connected to.
//! * **In-process** [`ogh_agent::AgentHandle`], used for `OGH_DEMO=1` /
//!   `--demo` (simulated agent, in-memory store) and as a last resort when no
//!   agent process can be started.
//!
//! Requests are blocking calls meant for GPUI's background executor;
//! subscriptions deliver broadcasts on a channel the UI awaits. Neither
//! transport polls: the WebSocket client parks on its socket and the
//! in-process bus is event-driven.

use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use ogh_agent::{Agent, AgentConfig, AgentHandle};
use ogh_protocol::{AnyPayload, Broadcast, PathTemplate, Request, Response, ResultCode, ServerMessage, Verb};
use serde_json::Value;
use tokio::sync::{mpsc, oneshot};

/// How the UI reaches the agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkKind {
    /// Simulated in-process agent (`OGH_DEMO=1`).
    Demo,
    /// WebSocket to an agent that was already running.
    Attached,
    /// WebSocket to an agent this UI started (detached).
    Spawned,
    /// In-process fallback (no agent binary available).
    InProcess,
}

/// Receiver of broadcasts for one subscription.
pub type BroadcastRx = mpsc::UnboundedReceiver<Broadcast>;

enum Transport {
    InProcess(AgentHandle),
    Ws(WsClient),
}

/// A cheap, cloneable connection to the agent.
#[derive(Clone)]
pub struct AgentClient {
    transport: Arc<Transport>,
    pub kind: LinkKind,
    next_id: Arc<AtomicU64>,
}

/// `OGH_DEMO=1` or `--demo` on the command line.
pub fn demo_requested() -> bool {
    std::env::var("OGH_DEMO").is_ok_and(|v| v != "0") || std::env::args().any(|a| a == "--demo")
}

pub fn agent_port() -> u16 {
    ogh_agent::config::port_from_env().unwrap_or(ogh_agent::DEFAULT_PORT)
}

impl AgentClient {
    /// Connects following the policy above. Blocking (up to ~2.5 s when an
    /// agent has to be started): call it from a background task.
    pub fn connect() -> Result<Self, String> {
        if demo_requested() {
            return Self::demo();
        }
        let port = agent_port();
        if let Ok(ws) = WsClient::connect(port) {
            return Ok(Self::ws(ws, LinkKind::Attached));
        }
        match spawn_agent(port) {
            Ok(()) => {
                let deadline = Instant::now() + AGENT_START_WAIT;
                while Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(120));
                    if let Ok(ws) = WsClient::connect(port) {
                        return Ok(Self::ws(ws, LinkKind::Spawned));
                    }
                }
                tracing::warn!("ogh-agent started but not reachable on port {port}");
            }
            Err(e) => tracing::info!("no agent binary to start ({e}); running the agent in-process"),
        }
        Self::in_process(AgentConfig::default(), LinkKind::InProcess)
    }

    /// A simulated in-process agent (demo mode, tests).
    pub fn demo() -> Result<Self, String> {
        // `OGH_DEMO_BLOCKED=MISSING_DRIVER`: also list a blocked device.
        let blocked = std::env::var("OGH_DEMO_BLOCKED").ok().and_then(|b| {
            ["REQUIRES_REBOOT", "MISSING_DRIVER", "MISSING_APO", "DISABLED_APO", "DEVICE_DISABLED", "DEVICE_QUARANTINED"]
                .into_iter()
                .find(|k| *k == b)
        });
        // `OGH_DEMO_RECEIVER=1`: also a LIGHTSPEED receiver (F-PAI-01).
        let receiver = std::env::var("OGH_DEMO_RECEIVER").is_ok_and(|v| v != "0");
        Self::in_process(
            AgentConfig {
                simulate_blocked: blocked,
                simulate_receiver: receiver,
                // Demo log archives stay out of the desktop.
                logs_dir: Some(std::env::temp_dir().join("OpenGHUB-demo")),
                ..AgentConfig::simulated()
            },
            LinkKind::Demo,
        )
    }

    /// Attaches to an agent that is already running, without starting one
    /// (F-TRY-04: the UI relaunches the agent only after a long absence).
    pub fn attach_ws() -> Result<Self, String> {
        Self::attach_ws_on(agent_port())
    }

    fn attach_ws_on(port: u16) -> Result<Self, String> {
        WsClient::connect(port).map(|ws| Self::ws(ws, LinkKind::Attached))
    }

    /// Reconnects to an agent process (WebSocket only).
    pub fn reconnect_ws() -> Result<Self, String> {
        let port = agent_port();
        if let Ok(ws) = WsClient::connect(port) {
            return Ok(Self::ws(ws, LinkKind::Attached));
        }
        spawn_agent(port)?;
        let deadline = Instant::now() + AGENT_START_WAIT;
        while Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(120));
            if let Ok(ws) = WsClient::connect(port) {
                return Ok(Self::ws(ws, LinkKind::Spawned));
            }
        }
        Err("agent unreachable".into())
    }

    fn in_process(config: AgentConfig, kind: LinkKind) -> Result<Self, String> {
        let handle = Agent::start_in_background(config).map_err(|e| e.to_string())?;
        Ok(Self { transport: Arc::new(Transport::InProcess(handle)), kind, next_id: Arc::default() })
    }

    fn ws(ws: WsClient, kind: LinkKind) -> Self {
        Self { transport: Arc::new(Transport::Ws(ws)), kind, next_id: Arc::default() }
    }

    /// Sends a request and waits for its response (blocking).
    pub fn request(&self, verb: Verb, path: &str, payload: Option<Value>) -> Response {
        let id = format!("ui{}", self.next_id.fetch_add(1, Ordering::Relaxed));
        let mut req = Request::new(id, verb, path);
        if let Some(Value::Object(fields)) = payload {
            req = req.with_payload(AnyPayload::new(String::new(), fields));
        }
        let started = std::time::Instant::now();
        let resp = match &*self.transport {
            Transport::InProcess(h) => h.request_blocking(req),
            Transport::Ws(ws) => ws.request(req),
        };
        let ms = started.elapsed().as_millis() as u64;
        if ms > 50 {
            tracing::warn!(path, ms, "slow agent request");
        }
        resp
    }

    pub fn get(&self, path: &str) -> Response {
        self.request(Verb::Get, path, None)
    }

    /// Subscribes to a path (or `%(id)s` template). `None` if the agent
    /// refuses it or the link is down.
    pub fn subscribe(&self, path: &str) -> Option<BroadcastRx> {
        match &*self.transport {
            Transport::InProcess(h) => {
                let mut sub = h.subscribe(path).ok()?;
                let (tx, rx) = mpsc::unbounded_channel();
                // The bus is a tokio broadcast channel: awaiting it does not
                // need a runtime, so a plain thread parks on it.
                std::thread::Builder::new()
                    .name("ogh-ui-sub".into())
                    .spawn(move || {
                        let rt = tokio::runtime::Builder::new_current_thread().build();
                        let Ok(rt) = rt else { return };
                        rt.block_on(async move {
                            while let Some(b) = sub.recv().await {
                                if tx.send(b).is_err() {
                                    break;
                                }
                            }
                        });
                    })
                    .ok()?;
                Some(rx)
            }
            Transport::Ws(ws) => {
                // Like G HUB, the agent never answers (UN)SUBSCRIBE.
                let rx = ws.listen(path);
                let id = format!("ui{}", self.next_id.fetch_add(1, Ordering::Relaxed));
                let text = serde_json::to_string(&Request::new(id, Verb::Subscribe, path)).ok()?;
                ws.out.send(text).ok()?;
                Some(rx)
            }
        }
    }

    /// Resolves when the link drops (never for in-process agents).
    pub fn closed(&self) -> Option<oneshot::Receiver<()>> {
        match &*self.transport {
            Transport::InProcess(_) => None,
            Transport::Ws(ws) => {
                let (tx, rx) = oneshot::channel();
                if !ws.alive.load(Ordering::Relaxed) {
                    let _ = tx.send(());
                } else if let Ok(mut w) = ws.shared.lock() {
                    w.on_close.push(tx);
                }
                Some(rx)
            }
        }
    }
}

/// How long a freshly started agent may take to open its API: it scans
/// HID devices and webcams first (~3 s measured on Windows). The splash
/// stays up meanwhile, instead of a "connection lost" state.
const AGENT_START_WAIT: Duration = Duration::from_secs(8);

/// Starts the `ogh-agent` executable detached from this process, so it
/// outlives the window.
fn spawn_agent(port: u16) -> Result<(), String> {
    let exe = format!("ogh-agent{}", std::env::consts::EXE_SUFFIX);
    let beside = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(&exe)))
        .filter(|p| p.exists());
    let program = beside.unwrap_or_else(|| exe.clone().into());
    let mut cmd = std::process::Command::new(&program);
    cmd.arg("--port")
        .arg(port.to_string())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
        // The GPU stack opens descriptors without O_CLOEXEC (render node,
        // udmabuf, memfd, seen in the agent on Linux): the long-lived agent
        // must not keep them. Everything above stderr is closed in the child.
        // SAFETY: only async-signal-safe calls (close_range / close).
        #[cfg(target_os = "linux")]
        unsafe {
            cmd.pre_exec(|| {
                if libc::syscall(libc::SYS_close_range, 3u32, u32::MAX, 0u32) != 0 {
                    for fd in 3..4096 {
                        libc::close(fd);
                    }
                }
                Ok(())
            });
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
    let mut child = cmd.spawn().map_err(|e| format!("{}: {e}", program.display()))?;
    // Reaped if it quits while the window is open (no zombie agent).
    let _ = std::thread::Builder::new().name("ogh-agent-reaper".into()).stack_size(64 * 1024).spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

// ── WebSocket client ─────────────────────────────────────────────────────

#[derive(Default)]
struct WsShared {
    pending: HashMap<String, std::sync::mpsc::Sender<Response>>,
    listeners: Vec<(PathTemplate, String, mpsc::UnboundedSender<Broadcast>)>,
    on_close: Vec<oneshot::Sender<()>>,
}

struct WsClient {
    out: mpsc::UnboundedSender<String>,
    shared: Arc<Mutex<WsShared>>,
    alive: Arc<AtomicBool>,
}

const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);

impl WsClient {
    fn connect(port: u16) -> Result<Self, String> {
        let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        // Cheap probe first: avoids building a runtime when nothing listens.
        TcpStream::connect_timeout(&addr, Duration::from_millis(150)).map_err(|e| e.to_string())?;
        let (out, mut out_rx) = mpsc::unbounded_channel::<String>();
        let shared = Arc::new(Mutex::new(WsShared::default()));
        let alive = Arc::new(AtomicBool::new(false));
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(), String>>();
        let (shared2, alive2) = (shared.clone(), alive.clone());
        std::thread::Builder::new()
            .name("ogh-ui-ws".into())
            .spawn(move || {
                let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                    Ok(rt) => rt,
                    Err(e) => {
                        let _ = ready_tx.send(Err(e.to_string()));
                        return;
                    }
                };
                rt.block_on(async move {
                    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
                    let mut req = match format!("ws://127.0.0.1:{port}/").into_client_request() {
                        Ok(r) => r,
                        Err(e) => {
                            let _ = ready_tx.send(Err(e.to_string()));
                            return;
                        }
                    };
                    req.headers_mut()
                        .insert("Sec-WebSocket-Protocol", ogh_agent::SUBPROTOCOL.parse().expect("static header"));
                    let ws = match tokio_tungstenite::connect_async(req).await {
                        Ok((ws, _)) => ws,
                        Err(e) => {
                            let _ = ready_tx.send(Err(e.to_string()));
                            return;
                        }
                    };
                    alive2.store(true, Ordering::Relaxed);
                    let _ = ready_tx.send(Ok(()));
                    let (mut sink, mut stream) = ws.split();
                    use tokio_tungstenite::tungstenite::Message;
                    loop {
                        tokio::select! {
                            msg = out_rx.recv() => match msg {
                                Some(text) => {
                                    if sink.send(Message::text(text)).await.is_err() {
                                        break;
                                    }
                                }
                                None => break,
                            },
                            frame = stream.next() => match frame {
                                Some(Ok(Message::Text(text))) => dispatch(&shared2, text.as_str()),
                                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                                Some(Ok(_)) => {}
                            },
                        }
                    }
                    alive2.store(false, Ordering::Relaxed);
                    if let Ok(mut s) = shared2.lock() {
                        s.pending.clear();
                        s.listeners.clear();
                        for tx in s.on_close.drain(..) {
                            let _ = tx.send(());
                        }
                    }
                });
            })
            .map_err(|e| e.to_string())?;
        ready_rx
            .recv_timeout(Duration::from_secs(2))
            .map_err(|e| e.to_string())??;
        Ok(Self { out, shared, alive })
    }

    fn request(&self, req: Request) -> Response {
        let (tx, rx) = std::sync::mpsc::channel();
        let Ok(text) = serde_json::to_string(&req) else {
            return Response::error(&req, ResultCode::InvalidArg, "unserialisable request");
        };
        if let Ok(mut s) = self.shared.lock() {
            s.pending.insert(req.msg_id.clone(), tx);
        }
        if self.out.send(text).is_err() {
            return Response::error(&req, ResultCode::NotConnected, "agent link closed");
        }
        rx.recv_timeout(REQUEST_TIMEOUT)
            .unwrap_or_else(|_| Response::error(&req, ResultCode::Timeout, "no answer from the agent"))
    }

    fn listen(&self, path: &str) -> BroadcastRx {
        let (tx, rx) = mpsc::unbounded_channel();
        if let (Ok(t), Ok(mut s)) = (PathTemplate::parse(path), self.shared.lock()) {
            s.listeners.push((t, path.to_string(), tx));
        }
        rx
    }
}

fn dispatch(shared: &Mutex<WsShared>, text: &str) {
    let Ok(msg) = ServerMessage::from_json(text) else {
        return;
    };
    let Ok(mut s) = shared.lock() else {
        return;
    };
    match msg {
        ServerMessage::Options(_) => {}
        ServerMessage::Response(resp) => {
            if let Some(tx) = s.pending.remove(&resp.msg_id) {
                let _ = tx.send(resp);
            }
        }
        ServerMessage::Broadcast(b) => {
            s.listeners.retain(|(t, raw, tx)| {
                let hit = raw == &b.path || t.matches(&b.path).is_some();
                !hit || tx.send(b.clone()).is_ok()
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{AgentClient, LinkKind, WsClient};
    use ogh_agent::{Agent, AgentConfig};
    use ogh_protocol::Verb;

    /// The WebSocket transport speaks the agent's protocol: requests are
    /// answered and subscriptions receive broadcasts.
    #[test]
    fn websocket_transport_round_trip() {
        let agent = Agent::start_in_background(AgentConfig::simulated().with_port(0)).expect("agent");
        let port = agent.ws_addr().expect("ws listening").port();
        let client = AgentClient::ws(WsClient::connect(port).expect("connect"), LinkKind::Attached);
        let r = client.get("/devices/list");
        assert!(r.code().is_success(), "{:?}", r.result);
        let mut rx = client.subscribe("/profiles/update").expect("subscribed");
        let profiles = client.get("/profiles");
        let id = profiles.payload.as_ref().unwrap().fields["profiles"][0]["id"].as_str().unwrap().to_string();
        let set = client.request(Verb::Set, "/profile/active", Some(serde_json::json!({ "id": id })));
        assert!(set.code().is_success());
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let got = rt.block_on(async { tokio::time::timeout(std::time::Duration::from_secs(3), rx.recv()).await });
        assert!(matches!(got, Ok(Some(_))), "broadcast received");
        let missing = client.get("/no/such/path");
        assert!(!missing.code().is_success());
    }

    /// A macro drafted in the editor reaches the agent as a `MACRO_PLAYBACK`
    /// card, can be assigned to a button, and reads back unchanged.
    #[test]
    fn macro_card_is_stored_and_assigned_by_the_agent() {
        use crate::macro_card;
        use crate::macros::{Lane, MacroDef, RepeatMode, Step};
        let agent = Agent::start_in_background(AgentConfig::simulated().with_port(0)).expect("agent");
        let port = agent.ws_addr().expect("ws listening").port();
        let client = AgentClient::ws(WsClient::connect(port).expect("connect"), LinkKind::Attached);
        let mut def = MacroDef::new("macro-copy-1".into(), "desktop".into());
        def.name = "Copier".into();
        def.mode = RepeatMode::NoRepeat;
        def.steps = vec![
            (Lane::Press, Step::KeyDown("Ctrl".into())),
            (Lane::Press, Step::KeyDown("c".into())),
            (Lane::Press, Step::KeyUp("c".into())),
            (Lane::Press, Step::KeyUp("Ctrl".into())),
        ];
        let card = serde_json::to_value(macro_card::card(&def).expect("convertible")).unwrap();
        let set = client.request(Verb::Set, "/card", Some(card));
        assert!(set.code().is_success(), "{:?}", set.result);
        let profile = client.get("/profiles").payload.unwrap().fields["profiles"][0]["id"]
            .as_str()
            .unwrap()
            .to_string();
        let slot = "g502hero_g4_m1";
        let assigned = client.request(
            Verb::Set,
            "/assignment",
            Some(serde_json::json!({"profileId": profile, "slotId": slot, "cardId": "macro-copy-1"})),
        );
        assert!(assigned.code().is_success(), "{:?}", assigned.result);
        let cards = client.request(Verb::Get, "/cards", Some(serde_json::json!({})));
        let stored = cards.payload.unwrap().fields["cards"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == "macro-copy-1")
            .cloned()
            .expect("macro card stored");
        assert_eq!(stored["attribute"], "MACRO_PLAYBACK");
        assert_eq!(stored["macro"]["type"], "SEQUENCE");
        assert_eq!(stored["macro"]["sequence"]["simpleSequence"]["components"].as_array().unwrap().len(), 4);
    }

    /// Onboard memory set from the UI (mode and active slot) is read back by
    /// the snapshot the UI refreshes from.
    #[test]
    fn onboard_mode_and_active_slot_round_trip_through_the_snapshot() {
        let agent = Agent::start_in_background(AgentConfig::simulated().with_port(0)).expect("agent");
        let port = agent.ws_addr().expect("ws listening").port();
        let client = AgentClient::ws(WsClient::connect(port).expect("connect"), LinkKind::Attached);
        let dev = "dev00000000";
        let mode = client.request(
            Verb::Set,
            &format!("/onboard_profiles/{dev}/onboard_mode"),
            Some(serde_json::json!({"onboardMode": true})),
        );
        assert!(mode.code().is_success(), "{:?}", mode.result);
        let slot = client.request(
            Verb::Set,
            &format!("/onboard_profiles/{dev}/active_profile"),
            Some(serde_json::json!({"onboardSlotId": "PROFILE_3"})),
        );
        assert!(slot.code().is_success(), "{:?}", slot.result);
        let snap = crate::agent_sync::fetch(&client).expect("snapshot");
        assert_eq!(snap.onboard_active.get(dev), Some(&2), "PROFILE_3 is slot index 2");
        let info = snap.devices.iter().find(|d| d.id == dev).expect("device listed");
        assert!(info.onboard_mode, "onboard mode read back");
    }

    /// The slots overlay gets one entry per slot, with its occupancy and
    /// enabled state, from the agent's overview path.
    #[test]
    fn onboard_slot_overview_reaches_the_snapshot() {
        let agent = Agent::start_in_background(AgentConfig::simulated().with_port(0)).expect("agent");
        let port = agent.ws_addr().expect("ws listening").port();
        let client = AgentClient::ws(WsClient::connect(port).expect("connect"), LinkKind::Attached);
        // The first snapshot never waits for the slot read: it reports it
        // pending, and a later one has the list.
        let mut snap = crate::agent_sync::fetch(&client).expect("snapshot");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while snap.onboard_pending {
            assert!(std::time::Instant::now() < deadline, "slot list never arrived");
            std::thread::sleep(std::time::Duration::from_millis(20));
            snap = crate::agent_sync::fetch(&client).expect("snapshot");
        }
        let (storage, slots) = snap.onboard_slots.get("dev00000000").expect("overview read");
        assert!((1..=100).contains(storage), "memory {storage}%");
        assert_eq!(slots.len(), 5, "G502 HERO has 5 slots");
        assert!(slots.iter().all(|s| s.used_percent <= 100));
        assert!(slots.iter().any(|s| s.enabled), "at least one slot enabled");
    }

    /// F-TRY-04: attaching never starts an agent. With nothing listening it
    /// fails at once, where a start would wait for one to come up.
    #[test]
    fn attach_does_not_start_an_agent() {
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let started = std::time::Instant::now();
        assert!(AgentClient::attach_ws_on(port).is_err());
        assert!(started.elapsed() < std::time::Duration::from_secs(1), "no agent start");
    }
}
