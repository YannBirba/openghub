//! F-INT-02: OBS Studio through obs-websocket v5 (built into OBS 28 and
//! later; public protocol: `obsproject/obs-websocket`, `docs/generated/
//! protocol.md`). Only `127.0.0.1` is reached.
//!
//! G HUB drives OBS through its own plugin (`logi_obs_plugin`, applet
//! `applet_obs`); its actions (`actionSdk.actions` of the integration
//! `ae67192054b1d99f`, conformance corpus) map to obs-websocket requests:
//! `obs_stream_*` → `StartStream` / `StopStream` / `ToggleStream`,
//! `obs_recording_*` → `…Record`, `obs_buffer_*` → `…ReplayBuffer` and
//! `SaveReplayBuffer`, `obs_desktop_*` / `obs_mic_*` → `SetInputMute` /
//! `ToggleInputMute` on OBS's first desktop / microphone input
//! (`GetSpecialInputs`: `desktop1`, `mic1`).
//!
//! Open G HUB adds scene switching and the mute of any audio source:
//! `obs_scene_activate {scene_name}` → `SetCurrentProgramScene` and
//! `obs_mixer_{mute, unmute, mute_toggle} {mixer_name}` → `SetInputMute` /
//! `ToggleInputMute`. HYPOTHESIS: the action ids follow the Streamlabs
//! applet's (`slobs_scene_activate`, `slobs_mixer_mute`…, corpus); the
//! names are G HUB's strings `APPLET_OBS_SCENE_ACTIVATE`,
//! `APPLET_OBS_MIXER_MUTE`… (its current OBS plugin no longer lists them).
//!
//! Connection (perf, RAM): no task while OBS is not used. A press of an
//! OBS action (or a list of the scenes for the action editor) starts one
//! connection, closed after [`IDLE`] without request; with the launch type
//! `ON_STARTUP` the connection is kept and retried with spaced delays
//! ([`BACKOFF`]). No event is subscribed (`eventSubscriptions: 0`), so OBS
//! sends nothing between requests.

use std::sync::Mutex;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Map, Value};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

use super::digest::obs_auth;

/// obs-websocket's default port.
pub(crate) const DEFAULT_PORT: u16 = 4455;
/// An on-demand connection is closed after this long without request.
pub(crate) const IDLE: Duration = Duration::from_secs(60);
/// Delays between connection attempts of a kept connection (the last one
/// repeats).
pub(crate) const BACKOFF: [Duration; 5] =
    [Duration::from_secs(2), Duration::from_secs(5), Duration::from_secs(15), Duration::from_secs(30), Duration::from_secs(60)];
/// Longest wait for the handshake or a response.
const TIMEOUT: Duration = Duration::from_secs(3);
/// obs-websocket RPC version spoken.
const RPC_VERSION: u64 = 1;

/// An input to mute: one of OBS's special inputs (`GetSpecialInputs` key)
/// or a source by name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Input {
    /// `desktop1`, `mic1`…
    Special(&'static str),
    /// `inputName`.
    Named(String),
}

/// What an OBS action asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ObsAction {
    /// A request without data (`StartStream`…).
    Plain(&'static str),
    /// `SetCurrentProgramScene {sceneName}`.
    Scene(String),
    /// `SetInputMute {inputName, inputMuted}` (`Some`), `ToggleInputMute
    /// {inputName}` (`None`).
    Mute { input: Input, muted: Option<bool> },
}

/// Actions of G HUB's OBS integration, `(actionId, name)`, then Open G
/// HUB's (with a parameter).
pub(crate) const ACTIONS: &[(&str, &str)] = &[
    ("obs_stream_start", "APPLET_OBS_START_STREAM"),
    ("obs_stream_stop", "APPLET_OBS_STOP_STREAM"),
    ("obs_stream_toggle", "APPLET_OBS_TOGGLE_STREAM"),
    ("obs_recording_start", "APPLET_OBS_START_RECORDING"),
    ("obs_recording_stop", "APPLET_OBS_STOP_RECORDING"),
    ("obs_recording_toggle", "APPLET_OBS_TOGGLE_RECORDING"),
    ("obs_buffer_start", "APPLET_OBS_START_BUFFER"),
    ("obs_buffer_stop", "APPLET_OBS_STOP_BUFFER"),
    ("obs_buffer_toggle", "APPLET_OBS_TOGGLE_BUFFER"),
    ("obs_buffer_save", "APPLET_OBS_SAVE_BUFFER"),
    ("obs_desktop_mute", "APPLET_OBS_DESKTOP_MUTE"),
    ("obs_desktop_unmute", "APPLET_OBS_DESKTOP_UNMUTE"),
    ("obs_desktop_mute_toggle", "APPLET_OBS_DESKTOP_MUTE_TOGGLE"),
    ("obs_mic_mute", "APPLET_OBS_MIC_MUTE"),
    ("obs_mic_unmute", "APPLET_OBS_MIC_UNMUTE"),
    ("obs_mic_mute_toggle", "APPLET_OBS_MIC_MUTE_TOGGLE"),
    ("obs_scene_activate", "APPLET_OBS_SCENE_ACTIVATE"),
    ("obs_mixer_mute", "APPLET_OBS_MIXER_MUTE"),
    ("obs_mixer_unmute", "APPLET_OBS_MIXER_UNMUTE"),
    ("obs_mixer_mute_toggle", "APPLET_OBS_MIXER_MUTE_TOGGLE"),
];

/// Parameter of `obs_scene_activate`.
pub(crate) const SCENE_PARAM: &str = "scene_name";
/// Parameter of `obs_mixer_*`.
pub(crate) const MIXER_PARAM: &str = "mixer_name";

/// The string value of parameter `key` (`"x"` or `{value: "x"}`).
fn param<'a>(params: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    let v = params.get(key)?;
    v.as_str().or_else(|| v.get("value").and_then(Value::as_str)).filter(|s| !s.is_empty())
}

/// The request(s) of action `action_id`; `None`: not an OBS action, or a
/// parameter is missing.
pub(crate) fn action(action_id: &str, params: &Map<String, Value>) -> Option<ObsAction> {
    let special = |name: &'static str, muted: Option<bool>| ObsAction::Mute { input: Input::Special(name), muted };
    let named = |muted: Option<bool>| {
        param(params, MIXER_PARAM).map(|n| ObsAction::Mute { input: Input::Named(n.to_owned()), muted })
    };
    Some(match action_id {
        "obs_stream_start" => ObsAction::Plain("StartStream"),
        "obs_stream_stop" => ObsAction::Plain("StopStream"),
        "obs_stream_toggle" => ObsAction::Plain("ToggleStream"),
        "obs_recording_start" => ObsAction::Plain("StartRecord"),
        "obs_recording_stop" => ObsAction::Plain("StopRecord"),
        "obs_recording_toggle" => ObsAction::Plain("ToggleRecord"),
        "obs_buffer_start" => ObsAction::Plain("StartReplayBuffer"),
        "obs_buffer_stop" => ObsAction::Plain("StopReplayBuffer"),
        "obs_buffer_toggle" => ObsAction::Plain("ToggleReplayBuffer"),
        "obs_buffer_save" => ObsAction::Plain("SaveReplayBuffer"),
        "obs_desktop_mute" => special("desktop1", Some(true)),
        "obs_desktop_unmute" => special("desktop1", Some(false)),
        "obs_desktop_mute_toggle" => special("desktop1", None),
        "obs_mic_mute" => special("mic1", Some(true)),
        "obs_mic_unmute" => special("mic1", Some(false)),
        "obs_mic_mute_toggle" => special("mic1", None),
        "obs_scene_activate" => ObsAction::Scene(param(params, SCENE_PARAM)?.to_owned()),
        "obs_mixer_mute" => named(Some(true))?,
        "obs_mixer_unmute" => named(Some(false))?,
        "obs_mixer_mute_toggle" => named(None)?,
        _ => return None,
    })
}

/// `Identify` (op 1) answering `Hello` (op 0 `d`): with the authentication
/// string when OBS asks for one.
pub(crate) fn identify(hello: &Value, password: &str) -> Result<String, String> {
    let mut d = json!({ "rpcVersion": RPC_VERSION, "eventSubscriptions": 0 });
    if let Some(auth) = hello.get("authentication") {
        let (Some(challenge), Some(salt)) = (auth["challenge"].as_str(), auth["salt"].as_str()) else {
            return Err("malformed authentication challenge".into());
        };
        if password.is_empty() {
            return Err("OBS asks for a password".into());
        }
        d["authentication"] = Value::String(obs_auth(password, salt, challenge));
    }
    Ok(json!({ "op": 1, "d": d }).to_string())
}

/// `Request` (op 6).
pub(crate) fn request(kind: &str, id: u32, data: Option<Value>) -> String {
    let mut d = json!({ "requestType": kind, "requestId": id.to_string() });
    if let Some(data) = data {
        d["requestData"] = data;
    }
    json!({ "op": 6, "d": d }).to_string()
}

/// `RequestResponse` (op 7) to request `id` in `msg`: `Some(Ok(data))` on
/// success, `Some(Err(comment))` on failure, `None` for another message.
pub(crate) fn response(msg: &Value, id: u32) -> Option<Result<Value, String>> {
    if msg["op"] != 7 {
        return None;
    }
    let d = &msg["d"];
    if d["requestId"].as_str()? != id.to_string() {
        return None;
    }
    let status = &d["requestStatus"];
    Some(if status["result"] == true {
        Ok(d.get("responseData").cloned().unwrap_or(Value::Null))
    } else {
        Err(format!(
            "{} failed ({}): {}",
            d["requestType"].as_str().unwrap_or_default(),
            status["code"],
            status["comment"].as_str().unwrap_or_default()
        ))
    })
}

/// Names under `list[].field` of a response (`scenes[].sceneName`…).
pub(crate) fn names(data: &Value, list: &str, field: &str) -> Vec<String> {
    data[list].as_array().into_iter().flatten().filter_map(|e| e[field].as_str().map(str::to_owned)).collect()
}

/// Where and how to connect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Settings {
    pub port: u16,
    pub password: String,
    /// Kept connection (launch type `ON_STARTUP`), else on demand.
    pub keep: bool,
}

/// Scenes and inputs of OBS, for the action editor.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Lists {
    pub scenes: Vec<String>,
    pub inputs: Vec<String>,
}

enum Cmd {
    Run(ObsAction, Option<oneshot::Sender<Result<(), String>>>),
    Lists(oneshot::Sender<Lists>),
}

/// The connection to OBS: a task while it is used, nothing otherwise.
#[derive(Default)]
pub(crate) struct ObsLink {
    task: Mutex<Option<(Settings, mpsc::Sender<Cmd>)>>,
}

impl ObsLink {
    /// The command channel of a task with `settings`, started if needed.
    fn sender(&self, settings: &Settings) -> mpsc::Sender<Cmd> {
        let mut task = crate::db::lock(&self.task);
        if let Some((s, tx)) = task.as_ref() {
            if s == settings && !tx.is_closed() {
                return tx.clone();
            }
        }
        let (tx, rx) = mpsc::channel(8);
        tokio::spawn(run(settings.clone(), rx));
        *task = Some((settings.clone(), tx.clone()));
        tx
    }

    /// Runs `action` (connects first if needed) without waiting.
    pub(crate) fn run(&self, settings: &Settings, action: ObsAction) {
        if self.sender(settings).try_send(Cmd::Run(action, None)).is_err() {
            tracing::debug!("OBS busy: action dropped");
        }
    }

    /// Runs `action` and waits for OBS's answer.
    #[cfg(test)]
    pub(crate) async fn run_wait(&self, settings: &Settings, action: ObsAction) -> Result<(), String> {
        let (tx, rx) = oneshot::channel();
        self.sender(settings).send(Cmd::Run(action, Some(tx))).await.map_err(|_| "OBS link closed".to_owned())?;
        rx.await.unwrap_or_else(|_| Err("OBS not reached".into()))
    }

    /// OBS's scenes and inputs (empty when OBS is not reached in `wait`).
    pub(crate) async fn lists(&self, settings: &Settings, wait: Duration) -> Lists {
        let (tx, rx) = oneshot::channel();
        if self.sender(settings).try_send(Cmd::Lists(tx)).is_err() {
            return Lists::default();
        }
        tokio::time::timeout(wait, rx).await.ok().and_then(Result::ok).unwrap_or_default()
    }

    /// Starts the kept connection (`ON_STARTUP`), or stops a running one
    /// with other settings.
    pub(crate) fn keep(&self, settings: &Settings) {
        let _ = self.sender(settings);
    }

    /// Ends the connection.
    pub(crate) fn stop(&self) {
        crate::db::lock(&self.task).take();
    }

    /// Whether a connection task runs (tests).
    #[cfg(test)]
    pub(crate) fn running(&self) -> bool {
        crate::db::lock(&self.task).as_ref().is_some_and(|(_, tx)| !tx.is_closed())
    }
}

type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// Why a connection ended.
enum End {
    /// The link was dropped (integration stopped, settings changed).
    Dropped,
    /// No request for [`IDLE`] (on-demand connection).
    Idle,
    /// OBS closed the connection or stopped answering.
    Lost,
}

async fn run(settings: Settings, mut rx: mpsc::Receiver<Cmd>) {
    let mut attempt = 0usize;
    loop {
        match tokio::time::timeout(TIMEOUT, connect(&settings)).await.unwrap_or_else(|_| Err("timeout".into())) {
            Ok(mut ws) => {
                tracing::info!(port = settings.port, "connected to OBS");
                attempt = 0;
                let end = serve(&mut ws, &mut rx, settings.keep).await;
                let _ = ws.close(None).await;
                match end {
                    End::Dropped => return,
                    End::Idle => {
                        tracing::debug!("OBS connection idle: closed");
                        return;
                    }
                    End::Lost => tracing::info!("OBS connection lost"),
                }
            }
            Err(e) => {
                tracing::debug!(port = settings.port, "OBS not reached: {e}");
                // Pending requests fail now rather than wait for OBS.
                while let Ok(cmd) = rx.try_recv() {
                    fail(cmd, &e);
                }
            }
        }
        if !settings.keep {
            return;
        }
        let delay = BACKOFF[attempt.min(BACKOFF.len() - 1)];
        attempt += 1;
        let sleep = tokio::time::sleep(delay);
        tokio::pin!(sleep);
        loop {
            tokio::select! {
                _ = &mut sleep => break,
                cmd = rx.recv() => match cmd {
                    None => return,
                    Some(cmd) => fail(cmd, "OBS not connected"),
                },
            }
        }
    }
}

fn fail(cmd: Cmd, why: &str) {
    match cmd {
        Cmd::Run(action, reply) => {
            tracing::info!(?action, "OBS action not run: {why}");
            if let Some(r) = reply {
                let _ = r.send(Err(why.to_owned()));
            }
        }
        Cmd::Lists(reply) => {
            let _ = reply.send(Lists::default());
        }
    }
}

/// Connects and identifies.
async fn connect(settings: &Settings) -> Result<Ws, String> {
    let url = format!("ws://127.0.0.1:{}", settings.port);
    let (mut ws, _) = tokio_tungstenite::connect_async(url).await.map_err(|e| e.to_string())?;
    let hello = next_json(&mut ws).await?;
    if hello["op"] != 0 {
        return Err("no Hello from OBS".into());
    }
    let identify = identify(&hello["d"], &settings.password)?;
    ws.send(Message::text(identify)).await.map_err(|e| e.to_string())?;
    let identified = next_json(&mut ws).await?;
    if identified["op"] != 2 {
        return Err("authentication refused".into());
    }
    Ok(ws)
}

/// The next JSON text message.
async fn next_json(ws: &mut Ws) -> Result<Value, String> {
    loop {
        match ws.next().await {
            Some(Ok(Message::Text(t))) => return serde_json::from_str(t.as_str()).map_err(|e| e.to_string()),
            Some(Ok(Message::Close(c))) => {
                return Err(c.map(|c| format!("closed by OBS ({}: {})", c.code, c.reason)).unwrap_or_else(|| "closed by OBS".into()))
            }
            Some(Ok(_)) => continue,
            Some(Err(e)) => return Err(e.to_string()),
            None => return Err("closed by OBS".into()),
        }
    }
}

async fn serve(ws: &mut Ws, rx: &mut mpsc::Receiver<Cmd>, keep: bool) -> End {
    let mut id = 0u32;
    loop {
        let idle = tokio::time::sleep(IDLE);
        tokio::select! {
            cmd = rx.recv() => {
                let Some(cmd) = cmd else { return End::Dropped };
                let ok = match cmd {
                    Cmd::Run(action, reply) => {
                        let r = execute(ws, &mut id, &action).await;
                        match &r {
                            Ok(()) => tracing::info!(?action, "OBS action run"),
                            Err(e) => tracing::warn!(?action, "OBS action failed: {e}"),
                        }
                        let lost = r.as_ref().is_err_and(|e| e.starts_with(LOST));
                        if let Some(reply) = reply {
                            let _ = reply.send(r);
                        }
                        !lost
                    }
                    Cmd::Lists(reply) => {
                        let r = lists(ws, &mut id).await;
                        let ok = r.is_ok();
                        let _ = reply.send(r.unwrap_or_default());
                        ok
                    }
                };
                if !ok {
                    return End::Lost;
                }
            }
            msg = ws.next() => match msg {
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => return End::Lost,
                // Pings are answered by tungstenite; events are not
                // subscribed.
                Some(Ok(_)) => {}
            },
            _ = idle, if !keep => return End::Idle,
        }
    }
}

/// Prefix of the errors after which the connection is unusable.
const LOST: &str = "connection: ";

/// Sends request `kind` and waits for its response.
async fn call(ws: &mut Ws, id: &mut u32, kind: &str, data: Option<Value>) -> Result<Value, String> {
    *id = id.wrapping_add(1);
    let me = *id;
    ws.send(Message::text(request(kind, me, data))).await.map_err(|e| format!("{LOST}{e}"))?;
    let wait = async {
        loop {
            let msg = next_json(ws).await.map_err(|e| format!("{LOST}{e}"))?;
            if let Some(r) = response(&msg, me) {
                return r;
            }
        }
    };
    tokio::time::timeout(TIMEOUT, wait).await.unwrap_or_else(|_| Err(format!("{LOST}no answer to {kind}")))
}

async fn execute(ws: &mut Ws, id: &mut u32, action: &ObsAction) -> Result<(), String> {
    match action {
        ObsAction::Plain(kind) => call(ws, id, kind, None).await.map(drop),
        ObsAction::Scene(name) => call(ws, id, "SetCurrentProgramScene", Some(json!({ "sceneName": name }))).await.map(drop),
        ObsAction::Mute { input, muted } => {
            let name = match input {
                Input::Named(n) => n.clone(),
                Input::Special(key) => {
                    let specials = call(ws, id, "GetSpecialInputs", None).await?;
                    specials[*key].as_str().ok_or_else(|| format!("OBS has no {key} input"))?.to_owned()
                }
            };
            match muted {
                Some(m) => call(ws, id, "SetInputMute", Some(json!({ "inputName": name, "inputMuted": m }))).await,
                None => call(ws, id, "ToggleInputMute", Some(json!({ "inputName": name }))).await,
            }
            .map(drop)
        }
    }
}

async fn lists(ws: &mut Ws, id: &mut u32) -> Result<Lists, String> {
    let scenes = call(ws, id, "GetSceneList", None).await?;
    let inputs = call(ws, id, "GetInputList", None).await?;
    Ok(Lists { scenes: names(&scenes, "scenes", "sceneName"), inputs: names(&inputs, "inputs", "inputName") })
}

#[cfg(test)]
mod tests {
    use super::{action, identify, names, request, response, Input, ObsAction, ObsLink, Settings, ACTIONS};
    use futures_util::{SinkExt, StreamExt};
    use serde_json::{json, Map, Value};
    use tokio_tungstenite::tungstenite::Message;

    #[test]
    fn actions_map_to_requests() {
        let none = Map::new();
        assert_eq!(action("obs_stream_toggle", &none), Some(ObsAction::Plain("ToggleStream")));
        assert_eq!(action("obs_recording_stop", &none), Some(ObsAction::Plain("StopRecord")));
        assert_eq!(action("obs_buffer_save", &none), Some(ObsAction::Plain("SaveReplayBuffer")));
        assert_eq!(
            action("obs_mic_mute_toggle", &none),
            Some(ObsAction::Mute { input: Input::Special("mic1"), muted: None })
        );
        assert_eq!(action("obs_scene_activate", &none), None, "a scene is needed");
        let p = json!({"scene_name": "Game", "mixer_name": {"value": "Mic/Aux"}});
        let p = p.as_object().unwrap();
        assert_eq!(action("obs_scene_activate", p), Some(ObsAction::Scene("Game".into())));
        assert_eq!(
            action("obs_mixer_mute", p),
            Some(ObsAction::Mute { input: Input::Named("Mic/Aux".into()), muted: Some(true) })
        );
        assert_eq!(action("slobs_stream_toggle", &none), None);
        // Every listed action is understood (with its parameters).
        for (id, _) in ACTIONS {
            assert!(action(id, p).is_some(), "{id}");
        }
    }

    #[test]
    fn protocol_messages() {
        let no_auth: Value = serde_json::from_str(&identify(&json!({"rpcVersion": 1}), "").unwrap()).unwrap();
        assert_eq!(no_auth, json!({"op": 1, "d": {"rpcVersion": 1, "eventSubscriptions": 0}}));
        let hello = json!({"rpcVersion": 1, "authentication": {
            "challenge": "+IxH4CnCiqpX1rM9scsNynZzbOe4KhDeYcTNS3PDaeY=",
            "salt": "lM1GncleQOaCu9lT1yeUZhFYnqhsLLP1G5lAGo3ixaI="}});
        let auth: Value = serde_json::from_str(&identify(&hello, "supersecretpassword").unwrap()).unwrap();
        assert_eq!(auth["d"]["authentication"], "1Ct943GAT+6YQUUX47Ia/ncufilbe6+oD6lY+5kaCu4=");
        assert!(identify(&hello, "").is_err(), "a password is needed");

        let r: Value = serde_json::from_str(&request("SetCurrentProgramScene", 7, Some(json!({"sceneName": "A"})))).unwrap();
        assert_eq!(r, json!({"op": 6, "d": {"requestType": "SetCurrentProgramScene", "requestId": "7", "requestData": {"sceneName": "A"}}}));
        let ok = json!({"op": 7, "d": {"requestType": "GetSceneList", "requestId": "7",
            "requestStatus": {"result": true, "code": 100}, "responseData": {"scenes": [{"sceneName": "A"}, {"sceneName": "B"}]}}});
        assert_eq!(response(&ok, 8), None, "another request");
        assert_eq!(names(&response(&ok, 7).unwrap().unwrap(), "scenes", "sceneName"), ["A", "B"]);
        let ko = json!({"op": 7, "d": {"requestType": "StartStream", "requestId": "3",
            "requestStatus": {"result": false, "code": 500, "comment": "already active"}}});
        assert!(response(&ko, 3).unwrap().unwrap_err().contains("already active"));
        assert_eq!(response(&json!({"op": 5, "d": {}}), 3), None, "events are not responses");
    }

    /// A fake obs-websocket server on an ephemeral port: the client
    /// authenticates, then mutes the microphone through the special inputs.
    #[tokio::test]
    async fn talks_to_a_local_obs_websocket() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (seen_tx, mut seen_rx) = tokio::sync::mpsc::unbounded_channel::<Value>();
        tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
            let hello = json!({"op": 0, "d": {"obsWebSocketVersion": "5.0.0", "rpcVersion": 1, "authentication": {
                "challenge": "+IxH4CnCiqpX1rM9scsNynZzbOe4KhDeYcTNS3PDaeY=",
                "salt": "lM1GncleQOaCu9lT1yeUZhFYnqhsLLP1G5lAGo3ixaI="}}});
            ws.send(Message::text(hello.to_string())).await.unwrap();
            while let Some(Ok(Message::Text(t))) = ws.next().await {
                let m: Value = serde_json::from_str(t.as_str()).unwrap();
                seen_tx.send(m.clone()).unwrap();
                let reply = match m["op"].as_u64() {
                    Some(1) if m["d"]["authentication"] == "1Ct943GAT+6YQUUX47Ia/ncufilbe6+oD6lY+5kaCu4=" => {
                        json!({"op": 2, "d": {"negotiatedRpcVersion": 1}})
                    }
                    Some(1) => break,
                    Some(6) => {
                        let d = &m["d"];
                        let data = match d["requestType"].as_str() {
                            Some("GetSpecialInputs") => json!({"desktop1": "Desktop Audio", "mic1": "Mic/Aux"}),
                            Some("GetSceneList") => json!({"scenes": [{"sceneName": "Game"}]}),
                            Some("GetInputList") => json!({"inputs": [{"inputName": "Mic/Aux"}]}),
                            _ => json!({}),
                        };
                        json!({"op": 7, "d": {"requestType": d["requestType"], "requestId": d["requestId"],
                            "requestStatus": {"result": true, "code": 100}, "responseData": data}})
                    }
                    _ => continue,
                };
                ws.send(Message::text(reply.to_string())).await.unwrap();
            }
        });
        let link = ObsLink::default();
        let settings = Settings { port, password: "supersecretpassword".into(), keep: false };
        link.run_wait(&settings, ObsAction::Mute { input: Input::Special("mic1"), muted: Some(true) }).await.unwrap();
        let lists = link.lists(&settings, std::time::Duration::from_secs(2)).await;
        assert_eq!(lists.scenes, ["Game"]);
        assert_eq!(lists.inputs, ["Mic/Aux"]);
        let mut kinds = Vec::new();
        while let Ok(m) = seen_rx.try_recv() {
            kinds.push(m["d"]["requestType"].as_str().map(str::to_owned).unwrap_or_else(|| format!("op{}", m["op"])));
            if m["d"]["requestType"] == "SetInputMute" {
                assert_eq!(m["d"]["requestData"], json!({"inputName": "Mic/Aux", "inputMuted": true}));
            }
        }
        assert_eq!(kinds, ["op1", "GetSpecialInputs", "SetInputMute", "GetSceneList", "GetInputList"]);
        assert!(link.running());
        link.stop();
        assert!(!link.running());
    }

    /// Without OBS the action fails at once (nothing kept running).
    #[tokio::test]
    async fn obs_absent() {
        let port = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        let link = ObsLink::default();
        let settings = Settings { port, password: String::new(), keep: false };
        assert!(link.run_wait(&settings, ObsAction::Plain("StartStream")).await.is_err());
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert!(!link.running(), "the on-demand task ended");
    }
}
