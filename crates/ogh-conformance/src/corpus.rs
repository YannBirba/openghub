//! Loading the recorded corpus (`tests/corpus/ghub-2025.3/*.json`).
//!
//! Each file is one [`Case`]: the request sent to G HUB's agent and the
//! (sanitised) response it gave, as written by `tools/record_ghub_corpus.py`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Verbs that may be sent to a real G HUB agent. Anything else modifies the
/// user's devices or settings and is refused.
pub const READ_ONLY_VERBS: [&str; 3] = ["GET", "SUBSCRIBE", "UNSUBSCRIBE"];

/// Device id of the G502 HERO in the recording (and of the simulated G502).
pub const G502_ID: &str = "dev00000000";
/// Device id of the StreamCam in the recording.
pub const STREAMCAM_ID: &str = "dev00000001";

/// How the envelope's message id is encoded, to probe envelope parsing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MsgIdStyle {
    /// `"msg_id": "12"` (what the renderer sends).
    #[default]
    String,
    /// `"msg_id": 12`.
    Number,
    /// No `msg_id` (what the Electron main process sends).
    Missing,
    /// Regular id plus an unknown envelope member.
    Extra,
    /// The JSON text is cut before its closing brace.
    Truncated,
}

/// The request half of a case.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaseRequest {
    /// Verb (`GET`, `SUBSCRIBE` or `UNSUBSCRIBE`).
    pub verb: String,
    /// Concrete path.
    pub path: String,
    /// Payload, when one was sent. `Some(Value::Null)` means an explicit `null`.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub payload: Option<Value>,
    /// Envelope encoding of the message id.
    #[serde(default)]
    pub msg_id_style: MsgIdStyle,
    /// Message id used during the recording.
    #[serde(default)]
    pub msg_id: Option<String>,
    /// Exact text sent during the recording.
    #[serde(default)]
    pub wire: Option<String>,
}

/// Distinguishes an absent `payload` member from `"payload": null`.
fn present<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(d).map(Some)
}

impl CaseRequest {
    /// Builds the wire text for this request with message id `msg_id`,
    /// replacing device ids according to `device_map` (recorded → target).
    pub fn wire_text(&self, msg_id: &str, device_map: &BTreeMap<String, String>) -> String {
        // Replay the recorded text when the id is unchanged: G HUB echoes
        // rejected texts verbatim, so member order matters.
        if let Some(w) = &self.wire {
            if self.msg_id.as_deref().is_none_or(|m| m == msg_id) {
                return map_str(w, device_map);
            }
        }
        // Built by hand to keep the member order of the recording
        // (msg_id, verb, path, payload): G HUB echoes rejected texts verbatim.
        let path = map_str(&self.path, device_map);
        let json = |v: &Value| v.to_string();
        let mut members: Vec<String> = Vec::with_capacity(5);
        match self.msg_id_style {
            MsgIdStyle::String | MsgIdStyle::Extra | MsgIdStyle::Truncated => {
                members.push(format!(
                    "\"msg_id\":{}",
                    json(&Value::String(msg_id.into()))
                ));
            }
            MsgIdStyle::Number => {
                let n: u64 = msg_id.parse().unwrap_or(0);
                members.push(format!("\"msg_id\":{n}"));
            }
            MsgIdStyle::Missing => {}
        }
        members.push(format!(
            "\"verb\":{}",
            json(&Value::String(self.verb.clone()))
        ));
        members.push(format!("\"path\":{}", json(&Value::String(path))));
        if let Some(p) = &self.payload {
            members.push(format!("\"payload\":{}", json(&map_value(p, device_map))));
        }
        if self.msg_id_style == MsgIdStyle::Extra {
            members.push("\"ogh_extra\":true".into());
        }
        let mut text = format!("{{{}}}", members.join(","));
        if self.msg_id_style == MsgIdStyle::Truncated {
            text.pop();
        }
        text
    }

    /// Whether the verb may be sent to a real G HUB agent.
    pub fn is_read_only(&self) -> bool {
        READ_ONLY_VERBS.contains(&self.verb.as_str())
    }

    /// Whether the answer is expected to echo the message id in `msgId`.
    ///
    /// G HUB only parses string ids: numeric ids, truncated text and missing
    /// ids get an answer with an empty `msgId` (or none at all).
    pub fn expects_correlated_answer(&self) -> bool {
        matches!(self.msg_id_style, MsgIdStyle::String | MsgIdStyle::Extra)
    }
}

/// One recorded exchange.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Case {
    /// Stable identifier (also the file stem).
    pub id: String,
    /// Position in the recording. Replays follow it: G HUB's routing is
    /// stateful (once a path was subscribed on a connection, `GET` on it
    /// answers `INVALID_ARG "no handler …"` instead of `NO_SUCH_PATH`).
    #[serde(default)]
    pub seq: Option<u64>,
    /// Category (first path segment, or `errors` / `subscribe`).
    pub category: String,
    /// `read`, `read-variant`, `subscribe`, `unsubscribe` or `error-probe`.
    pub kind: String,
    /// Human description.
    #[serde(default)]
    pub description: String,
    /// Route template from `docs/api-reference.md` (`%(id)s` placeholders).
    #[serde(default)]
    pub template: Option<String>,
    /// Device the request addresses, if any.
    #[serde(default)]
    pub device: Option<String>,
    /// The request.
    pub request: CaseRequest,
    /// G HUB's response, `None` when it did not answer.
    #[serde(default)]
    pub response: Option<Value>,
}

impl Case {
    /// Sort key reproducing the recording order (cases without `seq` last).
    pub fn replay_key(&self) -> (u64, &str) {
        (self.seq.unwrap_or(u64::MAX), &self.id)
    }

    /// Every device id the case mentions (path, payload or `device`).
    pub fn devices(&self) -> Vec<&'static str> {
        let text = format!(
            "{} {} {}",
            self.request.path,
            self.request
                .payload
                .as_ref()
                .map(Value::to_string)
                .unwrap_or_default(),
            self.device.as_deref().unwrap_or("")
        );
        [G502_ID, STREAMCAM_ID]
            .into_iter()
            .filter(|d| text.contains(d))
            .collect()
    }
}

/// A loaded corpus.
#[derive(Debug, Clone, Default)]
pub struct Corpus {
    /// Directory it was read from.
    pub dir: PathBuf,
    /// Cases sorted by id.
    pub cases: Vec<Case>,
}

impl Corpus {
    /// Loads every `*.json` case of `dir` (except `manifest.json`).
    pub fn load(dir: &Path) -> anyhow::Result<Self> {
        let mut cases = Vec::new();
        let entries = fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))?;
        for entry in entries {
            let path = entry?.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json")
                || path.file_name().and_then(|n| n.to_str()) == Some("manifest.json")
            {
                continue;
            }
            let text = fs::read_to_string(&path)?;
            let case: Case = serde_json::from_str(&text)
                .with_context(|| format!("parsing {}", path.display()))?;
            if !case.request.is_read_only() {
                bail!(
                    "{}: verb {} is not read-only",
                    path.display(),
                    case.request.verb
                );
            }
            cases.push(case);
        }
        cases.sort_by(|a, b| a.id.cmp(&b.id));
        if let Some(w) = cases.windows(2).find(|w| w[0].id == w[1].id) {
            bail!("duplicate case id {}", w[0].id);
        }
        Ok(Self {
            dir: dir.to_path_buf(),
            cases,
        })
    }

    /// Number of cases per category.
    pub fn categories(&self) -> BTreeMap<&str, usize> {
        let mut m = BTreeMap::new();
        for c in &self.cases {
            *m.entry(c.category.as_str()).or_insert(0) += 1;
        }
        m
    }
}

/// Default corpus location, relative to the workspace root.
pub fn default_corpus_dir() -> PathBuf {
    workspace_root().join("tests/corpus/ghub-2025.3")
}

/// Default expectations file.
pub fn default_expectations_file() -> PathBuf {
    workspace_root().join("tests/corpus/expectations.toml")
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .map(Path::to_path_buf)
        .unwrap_or_default()
}

/// Replaces device ids inside a string.
pub fn map_str(s: &str, map: &BTreeMap<String, String>) -> String {
    let mut out = s.to_string();
    for (from, to) in map {
        if from != to && out.contains(from.as_str()) {
            out = out.replace(from.as_str(), to);
        }
    }
    out
}

/// Replaces device ids in every string (keys included) of a JSON value.
pub fn map_value(v: &Value, map: &BTreeMap<String, String>) -> Value {
    if map.iter().all(|(a, b)| a == b) {
        return v.clone();
    }
    match v {
        Value::String(s) => Value::String(map_str(s, map)),
        Value::Array(a) => Value::Array(a.iter().map(|x| map_value(x, map)).collect()),
        Value::Object(o) => Value::Object(
            o.iter()
                .map(|(k, x)| (map_str(k, map), map_value(x, map)))
                .collect(),
        ),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn req(style: MsgIdStyle, payload: Option<Value>) -> CaseRequest {
        CaseRequest {
            verb: "GET".into(),
            path: "/mouse/dev00000000/info".into(),
            payload,
            msg_id_style: style,
            msg_id: None,
            wire: None,
        }
    }

    #[test]
    fn wire_text_styles() {
        let none = BTreeMap::new();
        let r = req(MsgIdStyle::String, None);
        assert_eq!(
            r.wire_text("7", &none),
            r#"{"msg_id":"7","verb":"GET","path":"/mouse/dev00000000/info"}"#
        );
        let n = req(MsgIdStyle::Number, Some(json!({})));
        assert!(n.wire_text("7", &none).starts_with(r#"{"msg_id":7,"#));
        let m = req(MsgIdStyle::Missing, None);
        assert!(!m.wire_text("7", &none).contains("msg_id"));
        assert!(!m.expects_correlated_answer());
        let t = req(MsgIdStyle::Truncated, None);
        assert!(!t.wire_text("7", &none).ends_with('}'));
        let e = req(MsgIdStyle::Extra, None);
        assert!(e.wire_text("7", &none).contains("ogh_extra"));
    }

    #[test]
    fn null_payload_is_kept() {
        let r: CaseRequest =
            serde_json::from_value(json!({"verb": "GET", "path": "/cards", "payload": null}))
                .unwrap();
        assert_eq!(r.payload, Some(Value::Null));
        assert!(r
            .wire_text("1", &BTreeMap::new())
            .contains(r#""payload":null"#));
        let r: CaseRequest =
            serde_json::from_value(json!({"verb": "GET", "path": "/cards"})).unwrap();
        assert_eq!(r.payload, None);
    }

    #[test]
    fn recorded_wire_text_is_replayed() {
        let mut r = req(MsgIdStyle::String, Some(json!({"b": 1, "a": 2})));
        r.msg_id = Some("5".into());
        r.wire = Some(r#"{"msg_id":"5","verb":"GET","path":"/mouse/dev00000000/info","payload":{"b":1,"a":2}}"#.into());
        let map = BTreeMap::from([("dev00000000".to_string(), "dev00000003".to_string())]);
        assert_eq!(
            r.wire_text("5", &map),
            r#"{"msg_id":"5","verb":"GET","path":"/mouse/dev00000003/info","payload":{"b":1,"a":2}}"#
        );
        assert!(r.wire_text("6", &map).contains(r#""msg_id":"6""#));
    }

    #[test]
    fn device_mapping() {
        let map = BTreeMap::from([("dev00000000".to_string(), "dev00000042".to_string())]);
        let r = req(MsgIdStyle::String, Some(json!({"id": "dev00000000"})));
        let text = r.wire_text("1", &map);
        assert!(text.contains("/mouse/dev00000042/info"));
        assert!(text.contains(r#""id":"dev00000042""#));
        assert_eq!(
            map_value(&json!({"dev00000000": ["dev00000000"]}), &map),
            json!({"dev00000042": ["dev00000042"]})
        );
    }

    #[test]
    fn verbs_are_checked() {
        let mut r = req(MsgIdStyle::String, None);
        assert!(r.is_read_only());
        r.verb = "SET".into();
        assert!(!r.is_read_only());
    }
}
