//! Agents the corpus is replayed against.
//!
//! * [`WsTarget`]: any agent speaking G HUB's WebSocket protocol (Open G HUB's
//!   `ogh-agent`, or G HUB itself when run natively on Windows).
//! * [`PowerShellTarget`]: the real G HUB agent seen from WSL, which can only
//!   reach `ws://localhost:9010` through `powershell.exe`.
//!
//! Every target refuses verbs other than `GET`, `SUBSCRIBE` and
//! `UNSUBSCRIBE`: the suite never modifies an agent.

use std::io::ErrorKind;
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{bail, Context};
use serde_json::Value;
use tungstenite::client::IntoClientRequest;
use tungstenite::http::HeaderValue;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

use crate::corpus::READ_ONLY_VERBS;

/// One request ready to be sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireRequest {
    /// Exact text.
    pub text: String,
    /// Message id carried by the request, if any.
    pub msg_id: Option<String>,
    /// Whether the answer must carry `msg_id` in `msgId`. Otherwise an
    /// answer with an empty `msgId` (or with `msg_id`) is accepted, as G HUB
    /// answers unparsable envelopes with `OPTIONS INVALID_MESSAGE_RECEIVED`.
    pub correlated: bool,
    /// Verb (checked against [`READ_ONLY_VERBS`]).
    pub verb: String,
    /// How long to wait for the answer.
    pub timeout: Duration,
}

impl WireRequest {
    fn check_read_only(&self) -> anyhow::Result<()> {
        if !READ_ONLY_VERBS.contains(&self.verb.as_str()) {
            bail!("refusing to send verb {} (read-only suite)", self.verb);
        }
        // Defence in depth: the text itself must carry exactly one allowed verb.
        let verbs: Vec<&str> = self
            .text
            .match_indices("\"verb\"")
            .map(|(i, _)| &self.text[i..])
            .collect();
        let ok = verbs.len() == 1
            && READ_ONLY_VERBS
                .iter()
                .any(|v| verbs[0].starts_with(&format!("\"verb\":\"{v}\"")));
        if !ok {
            bail!("refusing to send {}", self.text);
        }
        Ok(())
    }
}

/// Something that answers requests.
pub trait Target {
    /// Human-readable name.
    fn name(&self) -> String;
    /// Sends `requests` in order and returns the answer to each (`None` when
    /// none arrived in time). Broadcasts and the greeting are dropped.
    fn exchange(&mut self, requests: &[WireRequest]) -> anyhow::Result<Vec<Option<Value>>>;
}

/// Path of G HUB's answer to a frame it cannot parse as a request
/// (`OPTIONS`, empty `msgId`, `result.what` = the received text).
pub const INVALID_MESSAGE_PATH: &str = "INVALID_MESSAGE_RECEIVED";

/// Whether `msg` answers `req`.
fn answers(req: &WireRequest, msg: &Value) -> bool {
    let verb = msg.get("verb").and_then(Value::as_str).unwrap_or("");
    let path = msg.get("path").and_then(Value::as_str).unwrap_or("");
    if verb == "BROADCAST" || (verb == "OPTIONS" && path == "/") {
        return false;
    }
    // Unreadable frames are answered without msgId, echoing the text.
    if path == INVALID_MESSAGE_PATH {
        return msg.pointer("/result/what").and_then(Value::as_str) == Some(req.text.as_str());
    }
    let id = match msg.get("msgId") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    };
    if req.correlated {
        req.msg_id.as_deref() == Some(id.as_str())
    } else {
        id.is_empty() || req.msg_id.as_deref() == Some(id.as_str())
    }
}

// ---------------------------------------------------------------------------
// WebSocket
// ---------------------------------------------------------------------------

/// A WebSocket connection with sub-protocol `json`.
///
/// By default requests are pipelined: everything is sent at once, answers
/// are matched as they come, and requests still unanswered once every
/// correlated one is answered and the connection stayed quiet for
/// [`WsTarget::silence`] get `None`. [`WsTarget::sequential`] sends one
/// request at a time and waits up to each request's own timeout (gentler,
/// for a real G HUB agent).
pub struct WsTarget {
    url: String,
    socket: WebSocket<MaybeTlsStream<TcpStream>>,
    pipelined: bool,
    silence: Duration,
}

impl WsTarget {
    /// Connects and consumes the `OPTIONS` greeting, if any.
    pub fn connect(url: &str) -> anyhow::Result<Self> {
        let mut request = url.into_client_request().context("bad WebSocket URL")?;
        request
            .headers_mut()
            .insert("Sec-WebSocket-Protocol", HeaderValue::from_static("json"));
        let (socket, _) =
            tungstenite::connect(request).with_context(|| format!("connecting to {url}"))?;
        let mut t = Self {
            url: url.to_string(),
            socket,
            pipelined: true,
            silence: Duration::from_millis(300),
        };
        let deadline = Instant::now() + Duration::from_millis(1500);
        while let Some(msg) = t.read_until(deadline)? {
            if msg.get("verb").and_then(Value::as_str) == Some("OPTIONS") {
                break;
            }
        }
        Ok(t)
    }

    /// One request at a time (each waits up to its own timeout).
    pub fn sequential(mut self) -> Self {
        self.pipelined = false;
        self
    }

    /// Quiet period after which pipelined requests without answer are
    /// considered unanswered.
    pub fn silence(mut self, d: Duration) -> Self {
        self.silence = d;
        self
    }

    fn exchange_sequential(
        &mut self,
        requests: &[WireRequest],
    ) -> anyhow::Result<Vec<Option<Value>>> {
        let mut out = Vec::with_capacity(requests.len());
        for req in requests {
            self.socket.send(Message::text(req.text.clone()))?;
            let deadline = Instant::now() + req.timeout;
            let mut answer = None;
            while let Some(msg) = self.read_until(deadline)? {
                if answers(req, &msg) {
                    answer = Some(msg);
                    break;
                }
            }
            out.push(answer);
        }
        Ok(out)
    }

    fn exchange_pipelined(
        &mut self,
        requests: &[WireRequest],
    ) -> anyhow::Result<Vec<Option<Value>>> {
        let mut out: Vec<Option<Value>> = vec![None; requests.len()];
        let assign = |out: &mut Vec<Option<Value>>, msg: Value| {
            // First unanswered request this message answers, in send order.
            if let Some(i) =
                (0..requests.len()).find(|&i| out[i].is_none() && answers(&requests[i], &msg))
            {
                out[i] = Some(msg);
            }
        };
        for (n, req) in requests.iter().enumerate() {
            self.socket.send(Message::text(req.text.clone()))?;
            // Keep reading while sending so that neither side blocks on a
            // full socket buffer.
            if n % 16 == 15 {
                while let Some(msg) = self.read_until(Instant::now() + Duration::from_millis(1))? {
                    assign(&mut out, msg);
                }
            }
        }
        let longest = requests.iter().map(|r| r.timeout).max().unwrap_or_default();
        let deadline = Instant::now() + longest + Duration::from_millis(20 * requests.len() as u64);
        let mut last = Instant::now();
        loop {
            // Only correlated GETs are always answered; (UN)SUBSCRIBE never
            // are by G HUB, so they only get the silence window.
            let correlated_left = requests
                .iter()
                .zip(&out)
                .any(|(r, a)| r.correlated && r.verb == "GET" && a.is_none());
            let until = if correlated_left {
                deadline
            } else {
                (last + self.silence).min(deadline)
            };
            let Some(msg) = self.read_until(until)? else {
                break;
            };
            last = Instant::now();
            assign(&mut out, msg);
        }
        Ok(out)
    }

    fn set_timeout(&mut self, d: Duration) -> anyhow::Result<()> {
        if let MaybeTlsStream::Plain(s) = self.socket.get_mut() {
            s.set_read_timeout(Some(d.max(Duration::from_millis(1))))?;
        }
        Ok(())
    }

    /// Next JSON text message before `deadline`.
    fn read_until(&mut self, deadline: Instant) -> anyhow::Result<Option<Value>> {
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(None);
            }
            self.set_timeout(left)?;
            match self.socket.read() {
                Ok(Message::Text(t)) => match serde_json::from_str(t.as_str()) {
                    Ok(v) => return Ok(Some(v)),
                    Err(_) => continue,
                },
                Ok(Message::Close(_)) => bail!("{} closed the connection", self.url),
                Ok(_) => continue,
                Err(tungstenite::Error::Io(e))
                    if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
                {
                    continue
                }
                Err(e) => return Err(e).context("reading from agent"),
            }
        }
    }
}

impl Target for WsTarget {
    fn name(&self) -> String {
        self.url.clone()
    }

    fn exchange(&mut self, requests: &[WireRequest]) -> anyhow::Result<Vec<Option<Value>>> {
        requests.iter().try_for_each(WireRequest::check_read_only)?;
        if self.pipelined {
            self.exchange_pipelined(requests)
        } else {
            self.exchange_sequential(requests)
        }
    }
}

// ---------------------------------------------------------------------------
// PowerShell bridge to the real G HUB agent
// ---------------------------------------------------------------------------

/// The sender script (also used by `tools/record_ghub_corpus.py`).
pub const SENDER_PS1: &str = include_str!("../assets/ghub_sender.ps1");

/// G HUB's agent reached through `powershell.exe` from WSL.
#[derive(Debug, Clone)]
pub struct PowerShellTarget {
    /// Exchange directory, as seen from WSL (`/mnt/c/…`).
    pub dir: PathBuf,
    /// The same directory as a Windows path.
    pub dir_windows: String,
    /// Agent URL on the Windows side.
    pub url: String,
    /// Overall timeout of one batch.
    pub timeout: Duration,
}

impl PowerShellTarget {
    /// Uses `%TEMP%\ogh` of the Windows user (found through `cmd.exe`).
    pub fn new() -> anyhow::Result<Self> {
        let out = Command::new("cmd.exe")
            .args(["/C", "echo %TEMP%"])
            .stdin(Stdio::null())
            .output()
            .context("cmd.exe not found: --ghub-via-powershell needs WSL")?;
        let temp = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let dir_windows = format!(r"{temp}\ogh");
        let out = Command::new("wslpath")
            .arg("-u")
            .arg(&dir_windows)
            .stdin(Stdio::null())
            .output()
            .context("wslpath")?;
        let dir = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
        Ok(Self {
            dir,
            dir_windows,
            url: "ws://localhost:9010".into(),
            timeout: Duration::from_secs(1200),
        })
    }
}

impl Target for PowerShellTarget {
    fn name(&self) -> String {
        format!("G HUB {} (via powershell.exe)", self.url)
    }

    fn exchange(&mut self, requests: &[WireRequest]) -> anyhow::Result<Vec<Option<Value>>> {
        requests.iter().try_for_each(WireRequest::check_read_only)?;
        std::fs::create_dir_all(&self.dir)?;
        let lines: String = requests
            .iter()
            .enumerate()
            .map(|(i, r)| format!("{}\t{}\t{}\n", line_id(i, r), r.timeout.as_millis(), r.text))
            .collect();
        std::fs::write(self.dir.join("conformance_sender.ps1"), SENDER_PS1)?;
        std::fs::write(self.dir.join("conformance_requests.txt"), lines)?;
        let out_file = self.dir.join("conformance_raw.txt");
        let _ = std::fs::remove_file(&out_file);
        let w = |f: &str| format!(r"{}\{f}", self.dir_windows);
        let mut child = Command::new("powershell.exe")
            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(w("conformance_sender.ps1"))
            .arg("-RequestsFile")
            .arg(w("conformance_requests.txt"))
            .arg("-OutFile")
            .arg(w("conformance_raw.txt"))
            .arg("-Url")
            .arg(&self.url)
            .current_dir(&self.dir)
            // powershell.exe blocks on an inherited stdin under WSL.
            .stdin(Stdio::null())
            .spawn()
            .context("starting powershell.exe")?;
        let start = Instant::now();
        loop {
            if let Some(status) = child.try_wait()? {
                if !status.success() {
                    bail!("PowerShell sender failed ({status})");
                }
                break;
            }
            if start.elapsed() > self.timeout {
                let _ = child.kill();
                bail!("PowerShell sender timed out");
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        let raw = std::fs::read_to_string(&out_file)?;
        let sections = parse_sender_output(&raw);
        Ok(requests
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let id = line_id(i, r);
                // Correlated answers may arrive late, in a later section.
                let found = match r.correlated {
                    true => sections.iter().flat_map(|(_, m)| m).find(|m| answers(r, m)),
                    false => sections
                        .iter()
                        .find(|(s, _)| *s == format!("ogh-req {id}"))
                        .and_then(|(_, m)| m.iter().find(|m| answers(r, m))),
                };
                found.cloned()
            })
            .collect())
    }
}

fn line_id(i: usize, r: &WireRequest) -> String {
    r.msg_id.clone().unwrap_or_else(|| format!("line{}", i + 1))
}

/// Splits the sender output into `(section, messages)` pairs.
pub fn parse_sender_output(raw: &str) -> Vec<(String, Vec<Value>)> {
    let mut sections: Vec<(String, String)> = vec![(String::new(), String::new())];
    for line in raw.trim_start_matches('\u{feff}').lines() {
        if let Some(name) = line.strip_prefix("####") {
            sections.push((name.trim().to_string(), String::new()));
        } else if let Some(last) = sections.last_mut() {
            last.1.push_str(line);
            last.1.push('\n');
        }
    }
    sections
        .into_iter()
        .map(|(name, body)| {
            let msgs = serde_json::Deserializer::from_str(&body)
                .into_iter::<Value>()
                .map_while(Result::ok)
                .collect();
            (name, msgs)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn req(text: &str, verb: &str, id: Option<&str>) -> WireRequest {
        WireRequest {
            text: text.into(),
            msg_id: id.map(Into::into),
            correlated: id.is_some(),
            verb: verb.into(),
            timeout: Duration::from_millis(10),
        }
    }

    #[test]
    fn only_read_only_verbs_are_sent() {
        assert!(req(
            r#"{"msg_id":"1","verb":"GET","path":"/x"}"#,
            "GET",
            Some("1")
        )
        .check_read_only()
        .is_ok());
        assert!(
            req(r#"{"verb":"SUBSCRIBE","path":"/x"}"#, "SUBSCRIBE", None)
                .check_read_only()
                .is_ok()
        );
        assert!(req(r#"{"verb":"SET","path":"/x"}"#, "SET", None)
            .check_read_only()
            .is_err());
        // A lying `verb` field or a smuggled second verb are refused too.
        assert!(req(r#"{"verb":"SET","path":"/x"}"#, "GET", None)
            .check_read_only()
            .is_err());
        assert!(req(r#"{"verb":"GET","verb":"SET"}"#, "GET", None)
            .check_read_only()
            .is_err());
    }

    #[test]
    fn correlation() {
        let r = req("", "GET", Some("4"));
        assert!(answers(&r, &json!({"msgId": "4", "verb": "GET"})));
        assert!(answers(&r, &json!({"msgId": 4, "verb": "GET"})));
        assert!(!answers(&r, &json!({"msgId": "5", "verb": "GET"})));
        assert!(!answers(&r, &json!({"msgId": "4", "verb": "BROADCAST"})));
        let r = req("", "GET", None);
        assert!(answers(&r, &json!({"msgId": "", "verb": "GET"})));
        assert!(!answers(
            &r,
            &json!({"msgId": "", "verb": "OPTIONS", "path": "/"})
        ));
        // Unreadable frames: matched by the echoed text, whatever the correlation.
        let bad = r#"{"msg_id":"3","verb":"GET","path":"/cards","payload":42}"#;
        let invalid = |what: &str| {
            json!({"msgId": "", "verb": "OPTIONS", "path": "INVALID_MESSAGE_RECEIVED",
                   "result": {"code": "INVALID_ARG", "what": what}})
        };
        assert!(answers(&req(bad, "GET", Some("3")), &invalid(bad)));
        assert!(!answers(&req(bad, "GET", Some("3")), &invalid("other")));
        assert!(!answers(&r, &invalid(bad)));
        let mut r = req("", "GET", Some("9"));
        r.correlated = false;
        assert!(answers(&r, &json!({"msgId": "9", "verb": "GET"})));
        assert!(answers(&r, &json!({"msgId": "", "verb": "GET"})));
    }

    #[test]
    fn sender_output_parsing() {
        let raw = "\u{feff}#### ogh-greeting\n{\n \"verb\": \"OPTIONS\"\n}\n#### ogh-req 1\n{\"msgId\":\"1\"}\n{\"msgId\":\"\",\n\"verb\":\"BROADCAST\"}\n#### ogh-req 2\n#### ogh-drain\n";
        let s = parse_sender_output(raw);
        let names: Vec<_> = s.iter().map(|(n, m)| (n.as_str(), m.len())).collect();
        assert_eq!(
            names,
            [
                ("", 0),
                ("ogh-greeting", 1),
                ("ogh-req 1", 2),
                ("ogh-req 2", 0),
                ("ogh-drain", 0)
            ]
        );
    }

    #[test]
    fn sender_script_enforces_the_allow_list() {
        assert!(SENDER_PS1.contains("@('GET', 'SUBSCRIBE', 'UNSUBSCRIBE') -cnotcontains $v"));
    }
}
