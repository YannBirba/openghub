//! Replaying the corpus against a target and judging the answers.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::compare::{code_of, compare, Level, Mismatch};
use crate::corpus::{map_value, Case, Corpus, G502_ID, STREAMCAM_ID};
use crate::expectations::{Expectations, Status, TargetKind};
use crate::report::Report;
use crate::target::{Target, WireRequest};

/// Settings of a run.
#[derive(Debug, Clone)]
pub struct RunOptions {
    /// Strictness (else the expectations' default, else `schema`).
    pub level: Option<Level>,
    /// Only cases whose id matches one of these globs (all when empty).
    pub filter: Vec<glob::Pattern>,
    /// Which expectations apply.
    pub target_kind: TargetKind,
    /// Recorded device id → target device id. `None`: discover through
    /// `GET /devices/list`, matching devices by model.
    pub device_map: Option<BTreeMap<String, String>>,
    /// Answer timeout for `GET`s.
    pub timeout: Duration,
}

impl Default for RunOptions {
    fn default() -> Self {
        Self {
            level: None,
            filter: Vec::new(),
            target_kind: TargetKind::Ours,
            device_map: None,
            timeout: Duration::from_millis(3000),
        }
    }
}

/// Verdict for one case.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Outcome {
    /// Matches G HUB at the requested level.
    Pass,
    /// Unexpected difference.
    Fail,
    /// Known, accepted difference.
    ExpectedDiff,
    /// Marked as a known difference but now matches: the expectation is stale.
    Fixed,
    /// Not run.
    Skip,
}

impl Outcome {
    /// Short label.
    pub fn as_str(&self) -> &'static str {
        match self {
            Outcome::Pass => "pass",
            Outcome::Fail => "FAIL",
            Outcome::ExpectedDiff => "expected-diff",
            Outcome::Fixed => "fixed",
            Outcome::Skip => "skip",
        }
    }
}

/// Result of one case.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaseResult {
    /// Case id.
    pub id: String,
    /// Category.
    pub category: String,
    /// Kind (`read`, `error-probe`, …).
    pub kind: String,
    /// Request line, e.g. `GET /mouse/dev00000000/info`.
    pub request: String,
    /// Verdict.
    pub outcome: Outcome,
    /// Strictness applied.
    pub level: Level,
    /// Highest level fully matched (`None`: not even the code).
    pub level_reached: Option<Level>,
    /// G HUB's result code (`-` when it did not answer).
    pub expected_code: String,
    /// The target's result code (`-` when it did not answer).
    pub actual_code: String,
    /// Differences found.
    pub mismatches: Vec<Mismatch>,
    /// Reasons from the expectations (skip / accepted difference).
    pub reasons: Vec<String>,
    /// Linked entries of `docs/differences.md`.
    pub differences: Vec<String>,
}

/// Recorded device id → model, from the corpus's own `GET /devices/list`.
pub fn recorded_models(corpus: &Corpus) -> BTreeMap<String, String> {
    let mut m = BTreeMap::from([
        (G502_ID.to_string(), "g502_hero".to_string()),
        (STREAMCAM_ID.to_string(), "streamcam".to_string()),
    ]);
    if let Some(list) = corpus
        .cases
        .iter()
        .find(|c| c.id == "get__devices__list")
        .and_then(|c| c.response.as_ref())
    {
        m.extend(device_models(list));
    }
    m
}

fn device_models(list: &Value) -> BTreeMap<String, String> {
    list.pointer("/payload/deviceInfos")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|d| {
            Some((
                d.get("id")?.as_str()?.to_string(),
                d.get("deviceModel")?.as_str()?.to_string(),
            ))
        })
        .collect()
}

/// Maps recorded device ids to the target's, matching models.
pub fn discover_devices(
    target: &mut dyn Target,
    recorded: &BTreeMap<String, String>,
    timeout: Duration,
) -> anyhow::Result<BTreeMap<String, String>> {
    let req = WireRequest {
        text: r#"{"msg_id":"ogh-discover","verb":"GET","path":"/devices/list"}"#.into(),
        msg_id: Some("ogh-discover".into()),
        correlated: true,
        verb: "GET".into(),
        timeout,
    };
    let answer = target.exchange(&[req])?.pop().flatten();
    let present = answer.as_ref().map(device_models).unwrap_or_default();
    let mut map = BTreeMap::new();
    for (rec_id, rec_model) in recorded {
        let base = |m: &str| m.split("_ext").next().unwrap_or(m).to_string();
        if let Some((id, _)) = present.iter().find(|(_, m)| base(m) == base(rec_model)) {
            map.insert(rec_id.clone(), id.clone());
        }
    }
    Ok(map)
}

/// Replays `corpus` against `target`.
pub fn run(
    corpus: &Corpus,
    expectations: &Expectations,
    target: &mut dyn Target,
    opts: &RunOptions,
) -> anyhow::Result<Report> {
    let level = opts
        .level
        .or(expectations.defaults.level)
        .unwrap_or(Level::Schema);
    let device_map = match &opts.device_map {
        Some(m) => m.clone(),
        None => discover_devices(target, &recorded_models(corpus), opts.timeout)?,
    };
    let reverse: BTreeMap<String, String> = device_map
        .iter()
        .map(|(a, b)| (b.clone(), a.clone()))
        .collect();

    let selected: Vec<&Case> = corpus
        .cases
        .iter()
        .filter(|c| opts.filter.is_empty() || opts.filter.iter().any(|p| p.matches(&c.id)))
        .collect();

    let mut results: Vec<Option<CaseResult>> = Vec::with_capacity(selected.len());
    let mut to_send: Vec<(usize, WireRequest)> = Vec::new();
    for (i, case) in selected.iter().enumerate() {
        let exp = expectations.resolve(case, opts.target_kind);
        let missing: Vec<&str> = case
            .devices()
            .into_iter()
            .filter(|d| !device_map.contains_key(*d))
            .collect();
        if exp.status == Status::Skip || !missing.is_empty() {
            let mut reasons = exp.reasons.clone();
            if !missing.is_empty() {
                reasons.push(format!(
                    "device {} not present on the target",
                    missing.join(", ")
                ));
            }
            results.push(Some(skeleton(
                case,
                Outcome::Skip,
                level,
                reasons,
                exp.differences,
            )));
            continue;
        }
        results.push(None);
        let msg_id = case
            .request
            .msg_id
            .clone()
            .unwrap_or_else(|| format!("ogh{}", i + 1));
        let correlated = case.request.expects_correlated_answer();
        let timeout = if case.request.verb == "GET" {
            opts.timeout
        } else {
            opts.timeout.min(Duration::from_millis(800))
        };
        to_send.push((
            i,
            WireRequest {
                text: case.request.wire_text(&msg_id, &device_map),
                msg_id: (case.request.msg_id_style != crate::corpus::MsgIdStyle::Missing)
                    .then_some(msg_id),
                correlated,
                verb: case.request.verb.clone(),
                timeout: if correlated {
                    timeout
                } else {
                    timeout.min(Duration::from_millis(1500))
                },
            },
        ));
    }

    // Replay in recording order (G HUB's routing depends on earlier SUBSCRIBEs).
    to_send.sort_by(|(a, _), (b, _)| selected[*a].replay_key().cmp(&selected[*b].replay_key()));
    let reqs: Vec<WireRequest> = to_send.iter().map(|(_, r)| r.clone()).collect();
    let answers = target.exchange(&reqs)?;
    for ((i, _), answer) in to_send.iter().zip(answers) {
        let case = selected[*i];
        let exp = expectations.resolve(case, opts.target_kind);
        let actual = answer.map(|a| map_value(&a, &reverse));
        let mut copts = exp.options.clone();
        let effective = copts.level.map_or(level, |cap| cap.min(level));
        copts.level = Some(effective);
        let mismatches = compare(case.response.as_ref(), actual.as_ref(), &copts);
        let outcome = judge(exp.status, exp.accept, effective, &mismatches);
        let mut r = skeleton(case, outcome, effective, exp.reasons, exp.differences);
        r.level_reached = level_reached(&mismatches, effective);
        r.actual_code = actual.as_ref().map(code_of).unwrap_or_else(|| "-".into());
        r.mismatches = mismatches;
        results[*i] = Some(r);
    }
    Ok(Report::new(
        target.name(),
        corpus.dir.display().to_string(),
        level,
        device_map,
        results.into_iter().flatten().collect(),
    ))
}

/// Differential mode: the live answers of `reference` (G HUB) replace the
/// recorded ones, then `ours` is judged against them.
pub fn diff(
    corpus: &Corpus,
    expectations: &Expectations,
    reference: &mut dyn Target,
    ours: &mut dyn Target,
    opts: &RunOptions,
) -> anyhow::Result<Report> {
    let ref_map = discover_devices(reference, &recorded_models(corpus), opts.timeout)?;
    let reverse: BTreeMap<String, String> = ref_map
        .iter()
        .map(|(a, b)| (b.clone(), a.clone()))
        .collect();
    let mut live = corpus.clone();
    live.cases
        .sort_by(|a, b| a.replay_key().cmp(&b.replay_key()));
    live.cases.retain(|c| {
        (opts.filter.is_empty() || opts.filter.iter().any(|p| p.matches(&c.id)))
            && c.devices().iter().all(|d| ref_map.contains_key(*d))
    });
    let reqs: Vec<WireRequest> = live
        .cases
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let id = c
                .request
                .msg_id
                .clone()
                .unwrap_or_else(|| format!("ogh{}", i + 1));
            let correlated = c.request.expects_correlated_answer();
            WireRequest {
                text: c.request.wire_text(&id, &ref_map),
                msg_id: (c.request.msg_id_style != crate::corpus::MsgIdStyle::Missing)
                    .then_some(id),
                correlated,
                verb: c.request.verb.clone(),
                timeout: if c.request.verb == "GET" && correlated {
                    opts.timeout
                } else {
                    Duration::from_millis(800)
                },
            }
        })
        .collect();
    let answers = reference.exchange(&reqs)?;
    for (c, a) in live.cases.iter_mut().zip(answers) {
        c.response = a.map(|a| map_value(&a, &reverse));
    }
    live.cases.sort_by(|a, b| a.id.cmp(&b.id));
    let opts = RunOptions {
        target_kind: TargetKind::Diff,
        ..opts.clone()
    };
    let mut report = run(&live, expectations, ours, &opts)?;
    report.target = format!("{} vs live {}", report.target, reference.name());
    Ok(report)
}

/// Verdict from the expectation and the mismatches found.
///
/// With `expected-diff`, only mismatches at `accept` or above are accepted;
/// lower ones still fail. When nothing at `accept` or above differs the
/// expectation is stale (`Fixed`), unless that level was not even checked.
pub fn judge(status: Status, accept: Level, checked: Level, mismatches: &[Mismatch]) -> Outcome {
    let (accepted, rejected): (Vec<&Mismatch>, Vec<&Mismatch>) =
        mismatches.iter().partition(|m| m.level >= accept);
    match status {
        Status::ExpectedDiff if !rejected.is_empty() => Outcome::Fail,
        Status::ExpectedDiff if !accepted.is_empty() => Outcome::ExpectedDiff,
        Status::ExpectedDiff if checked < accept => Outcome::Pass,
        Status::ExpectedDiff => Outcome::Fixed,
        _ if mismatches.is_empty() => Outcome::Pass,
        _ => Outcome::Fail,
    }
}

fn skeleton(
    case: &Case,
    outcome: Outcome,
    level: Level,
    reasons: Vec<String>,
    differences: Vec<String>,
) -> CaseResult {
    CaseResult {
        id: case.id.clone(),
        category: case.category.clone(),
        kind: case.kind.clone(),
        request: format!("{} {}", case.request.verb, case.request.path),
        outcome,
        level,
        level_reached: None,
        expected_code: case
            .response
            .as_ref()
            .map(code_of)
            .unwrap_or_else(|| "-".into()),
        actual_code: "-".into(),
        mismatches: Vec::new(),
        reasons,
        differences,
    }
}

/// Highest level `L <= max` with no mismatch at `L` or below.
pub fn level_reached(mismatches: &[Mismatch], max: Level) -> Option<Level> {
    let failed: BTreeSet<Level> = mismatches.iter().map(|m| m.level).collect();
    Level::ALL
        .into_iter()
        .take_while(|l| *l <= max && failed.range(..=*l).next().is_none())
        .last()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::corpus::{CaseRequest, MsgIdStyle};
    use serde_json::json;

    /// A fake agent answering from a closure.
    struct Fake<F: FnMut(&Value) -> Option<Value>>(F);

    impl<F: FnMut(&Value) -> Option<Value>> Target for Fake<F> {
        fn name(&self) -> String {
            "fake".into()
        }
        fn exchange(&mut self, requests: &[WireRequest]) -> anyhow::Result<Vec<Option<Value>>> {
            Ok(requests
                .iter()
                .map(|r| (self.0)(&serde_json::from_str(&r.text).unwrap()))
                .collect())
        }
    }

    fn case(id: &str, path: &str, response: Option<Value>) -> Case {
        Case {
            id: id.into(),
            seq: None,
            category: path.split('/').nth(1).unwrap_or("root").into(),
            kind: "read".into(),
            description: String::new(),
            template: None,
            device: None,
            request: CaseRequest {
                verb: "GET".into(),
                path: path.into(),
                payload: None,
                msg_id_style: MsgIdStyle::String,
                msg_id: Some("1".into()),
                wire: None,
            },
            response,
        }
    }

    fn ok(path: &str, payload: Value) -> Value {
        json!({"msgId": "1", "verb": "GET", "path": path, "origin": "backend",
               "result": {"code": "SUCCESS", "what": ""}, "payload": payload})
    }

    fn echo_agent(req: &Value) -> Option<Value> {
        let path = req["path"].as_str().unwrap();
        if path == "/devices/list" {
            return Some(json!({"msgId": req["msg_id"], "verb": "GET", "path": path,
                "payload": {"deviceInfos": [{"id": "dev00000005", "deviceModel": "g502_hero"}]}}));
        }
        let mut r = ok(path, json!({"@type": "t", "v": 1}));
        r["msgId"] = req["msg_id"].clone();
        Some(r)
    }

    #[test]
    fn devices_are_mapped_and_absent_devices_skipped() {
        let corpus = Corpus {
            dir: "c".into(),
            cases: vec![
                case(
                    "a",
                    "/mouse/dev00000000/info",
                    Some(ok("/mouse/dev00000000/info", json!({"@type": "t", "v": 2}))),
                ),
                case(
                    "b",
                    "/mouse/dev00000001/info",
                    Some(ok("/mouse/dev00000001/info", json!({}))),
                ),
                case("c", "/x", Some(ok("/x", json!({"@type": "u"})))),
            ],
        };
        let mut seen = Vec::new();
        let mut t = Fake(|r: &Value| {
            seen.push(r["path"].as_str().unwrap().to_string());
            echo_agent(r)
        });
        let report = run(
            &corpus,
            &Expectations::default(),
            &mut t,
            &RunOptions::default(),
        )
        .unwrap();
        let outcomes: Vec<_> = report
            .results
            .iter()
            .map(|r| (r.id.as_str(), r.outcome))
            .collect();
        assert_eq!(
            outcomes,
            [
                ("a", Outcome::Pass),
                ("b", Outcome::Skip),
                ("c", Outcome::Fail)
            ]
        );
        assert!(
            seen.contains(&"/mouse/dev00000005/info".to_string()),
            "{seen:?}"
        );
        assert_eq!(report.results[2].level_reached, Some(Level::Code));
        assert_eq!(report.device_map["dev00000000"], "dev00000005");
    }

    #[test]
    fn expectations_turn_failures_into_accepted_differences() {
        let corpus = Corpus {
            dir: "c".into(),
            cases: vec![
                case("x1", "/x", Some(ok("/x", json!({"@type": "u"})))),
                case("x2", "/x", Some(ok("/x", json!({"@type": "t"})))),
            ],
        };
        let e = Expectations::parse(
            "[[rule]]\ncases=[\"x*\"]\nstatus=\"expected-diff\"\nreason=\"r\"\ndifference=\"D-001\"\n",
        )
        .unwrap();
        let opts = RunOptions {
            device_map: Some(BTreeMap::new()),
            ..Default::default()
        };
        let report = run(&corpus, &e, &mut Fake(echo_agent), &opts).unwrap();
        assert_eq!(report.results[0].outcome, Outcome::ExpectedDiff);
        assert_eq!(report.results[1].outcome, Outcome::Fixed);
        assert_eq!(report.summary.fail, 0);
        assert!(!report.has_unexpected_failures());
    }

    #[test]
    fn diff_mode_uses_live_reference_answers() {
        let corpus = Corpus {
            dir: "c".into(),
            cases: vec![case(
                "x",
                "/x",
                Some(ok("/x", json!({"@type": "recorded"}))),
            )],
        };
        let report = run(
            &corpus,
            &Expectations::default(),
            &mut Fake(echo_agent),
            &RunOptions::default(),
        )
        .unwrap();
        assert_eq!(report.results[0].outcome, Outcome::Fail);
        let report = diff(
            &corpus,
            &Expectations::default(),
            &mut Fake(echo_agent),
            &mut Fake(echo_agent),
            &RunOptions::default(),
        )
        .unwrap();
        assert_eq!(
            report.results[0].outcome,
            Outcome::Pass,
            "{:?}",
            report.results[0]
        );
    }

    #[test]
    fn replays_follow_the_recording_order() {
        let mut a = case("a", "/a", None);
        let mut b = case("b", "/b", None);
        let c = case("c", "/c", None);
        a.seq = Some(2);
        b.seq = Some(1);
        let corpus = Corpus {
            dir: "c".into(),
            cases: vec![a, b, c],
        };
        let mut sent = Vec::new();
        let mut t = Fake(|r: &Value| {
            sent.push(r["path"].as_str().unwrap().to_string());
            None
        });
        let opts = RunOptions {
            device_map: Some(BTreeMap::new()),
            ..Default::default()
        };
        let report = run(&corpus, &Expectations::default(), &mut t, &opts).unwrap();
        assert_eq!(sent, ["/b", "/a", "/c"]);
        // Reports stay sorted by id.
        let ids: Vec<_> = report.results.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, ["a", "b", "c"]);
    }

    #[test]
    fn verdicts() {
        let m = |l| Mismatch {
            level: l,
            pointer: String::new(),
            message: String::new(),
        };
        let (pass, diff) = (Status::Pass, Status::ExpectedDiff);
        assert_eq!(judge(pass, Level::Code, Level::Schema, &[]), Outcome::Pass);
        assert_eq!(
            judge(pass, Level::Code, Level::Schema, &[m(Level::Type)]),
            Outcome::Fail
        );
        assert_eq!(
            judge(diff, Level::Code, Level::Schema, &[m(Level::Code)]),
            Outcome::ExpectedDiff
        );
        assert_eq!(judge(diff, Level::Code, Level::Schema, &[]), Outcome::Fixed);
        // Value differences accepted, but the schema must still match.
        assert_eq!(
            judge(diff, Level::Value, Level::Value, &[m(Level::Value)]),
            Outcome::ExpectedDiff
        );
        assert_eq!(
            judge(
                diff,
                Level::Value,
                Level::Value,
                &[m(Level::Schema), m(Level::Value)]
            ),
            Outcome::Fail
        );
        assert_eq!(judge(diff, Level::Value, Level::Schema, &[]), Outcome::Pass);
        assert_eq!(judge(diff, Level::Value, Level::Value, &[]), Outcome::Fixed);
    }

    #[test]
    fn levels_reached() {
        let m = |l| Mismatch {
            level: l,
            pointer: String::new(),
            message: String::new(),
        };
        assert_eq!(level_reached(&[], Level::Schema), Some(Level::Schema));
        assert_eq!(
            level_reached(&[m(Level::Schema)], Level::Value),
            Some(Level::Type)
        );
        assert_eq!(level_reached(&[m(Level::Code)], Level::Value), None);
    }
}
