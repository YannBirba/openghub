//! Checks on the recorded corpus and the expectations file themselves.

use std::collections::BTreeSet;
use std::path::Path;

use ogh_conformance::compare::{compare, CompareOptions, Level};
use ogh_conformance::corpus::{default_corpus_dir, default_expectations_file, READ_ONLY_VERBS};
use ogh_conformance::{Corpus, Expectations, TargetKind};
use serde_json::Value;

fn workspace() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
}

fn corpus() -> Corpus {
    Corpus::load(&default_corpus_dir()).expect("corpus")
}

#[test]
fn corpus_loads_and_is_read_only() {
    let c = corpus();
    assert!(c.cases.len() >= 400, "{} cases", c.cases.len());
    let cats = c.categories();
    for cat in ["errors", "subscribe", "mouse", "lighting", "devices"] {
        assert!(cats.contains_key(cat), "missing category {cat}");
    }
    for case in &c.cases {
        assert!(
            READ_ONLY_VERBS.contains(&case.request.verb.as_str()),
            "{}",
            case.id
        );
        let wire = case.request.wire.as_deref().unwrap_or_default();
        assert!(
            wire.contains(&format!("\"verb\":\"{}\"", case.request.verb)),
            "{}",
            case.id
        );
        // G HUB answers every GET (possibly with an error), and never (UN)SUBSCRIBE.
        if case.request.verb == "GET" && case.request.expects_correlated_answer() {
            assert!(case.response.is_some(), "{}: no answer recorded", case.id);
        }
    }
}

/// Every case knows its position in the recording, and positions are unique.
#[test]
fn corpus_keeps_the_recording_order() {
    let c = corpus();
    let seqs: BTreeSet<u64> = c.cases.iter().map(|c| c.seq.expect("seq")).collect();
    assert_eq!(seqs.len(), c.cases.len());
    // Recorded msg ids follow the same order.
    for case in &c.cases {
        if let Some(id) = &case.request.msg_id {
            assert_eq!(id.parse::<u64>().ok(), case.seq, "{}", case.id);
        }
    }
}

#[test]
fn corpus_is_sanitised() {
    // The developer's own identifiers (serials, user, host) live outside
    // the repository, in local/private-ids.json (git-ignored), when present.
    let mut forbidden: Vec<String> = vec!["hostid".into()];
    let private = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../local/private-ids.json");
    if let Some(v) = std::fs::read_to_string(private).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) {
        if let Some(serials) = v["serials"].as_object() {
            forbidden.extend(serials.keys().map(|k| k.to_lowercase()));
        }
        for key in ["user", "host"] {
            if let Some(s) = v[key].as_str().filter(|s| !s.is_empty()) {
                let s = s.to_lowercase();
                if key == "user" {
                    forbidden.push(format!("users\\\\{s}"));
                    forbidden.push(format!("users/{s}"));
                } else {
                    forbidden.push(s);
                }
            }
        }
    }
    let dir = default_corpus_dir();
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let text = std::fs::read_to_string(&path).unwrap().to_lowercase();
        for f in &forbidden {
            assert!(!text.contains(f.as_str()), "{} contains a private identifier", path.display());
        }
        assert!(
            !text.contains("token\":"),
            "{} contains a token",
            path.display()
        );
    }
}

/// Every GET route of docs/api-reference.md is recorded (for both devices
/// when it is per device), unless deliberately excluded as unsafe.
#[test]
fn corpus_covers_the_api_reference() {
    let manifest: Value = serde_json::from_str(
        &std::fs::read_to_string(default_corpus_dir().join("manifest.json")).unwrap(),
    )
    .unwrap();
    let excluded: BTreeSet<&str> = manifest["excludedUnsafeGet"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    let recorded: BTreeSet<String> = corpus()
        .cases
        .iter()
        .filter(|c| c.request.verb == "GET")
        .map(|c| c.request.path.clone())
        .collect();
    let reference = std::fs::read_to_string(workspace().join("docs/api-reference.md")).unwrap();
    let mut checked = 0;
    for line in reference.lines() {
        let Some(rest) = line.strip_prefix("| `") else {
            continue;
        };
        let Some((template, rest)) = rest.split_once("` | ") else {
            continue;
        };
        let verbs = rest.split('|').next().unwrap_or("");
        if !verbs.split(',').any(|v| v.trim() == "GET") || excluded.contains(template) {
            continue;
        }
        for dev in ["dev00000000", "dev00000001"] {
            let path = template.replace("%(id)s", dev);
            assert!(recorded.contains(&path), "{path} not recorded");
            checked += 1;
        }
    }
    assert!(checked > 150, "{checked}");
}

#[test]
fn expectations_are_valid_and_documented() {
    let e = Expectations::load(&default_expectations_file()).unwrap();
    let c = corpus();
    let unused = e.unused_rules(c.cases.iter().map(|c| c.id.as_str()));
    assert!(unused.is_empty(), "rules matching no case: {unused:?}");
    let differences = std::fs::read_to_string(workspace().join("docs/differences.md")).unwrap();
    for id in e.difference_ids() {
        assert!(
            differences.contains(&format!("## {id} ")),
            "{id} missing from docs/differences.md"
        );
    }
    // Every rule accepting or skipping something says why (checked at parse
    // time) and links to a documented difference.
    for r in &e.rules {
        if r.status.is_some_and(|s| s != ogh_conformance::Status::Pass) {
            assert!(
                r.difference.is_some(),
                "rule {:?} has no `difference`",
                r.cases
            );
        }
    }
    // StreamCam cases are skipped for our agent only.
    let cam = c
        .cases
        .iter()
        .find(|c| c.id == "get__uvc__dev00000001__deep__settings")
        .unwrap();
    assert_eq!(
        e.resolve(cam, TargetKind::Ours).status,
        ogh_conformance::Status::Skip
    );
    assert_eq!(
        e.resolve(cam, TargetKind::Diff).status,
        ogh_conformance::Status::Pass
    );
}

/// The engine judges G HUB conformant to itself at every level.
#[test]
fn recording_matches_itself() {
    let e = Expectations::load(&default_expectations_file()).unwrap();
    for case in corpus().cases {
        let mut opts: CompareOptions = e.resolve(&case, TargetKind::Ours).options;
        opts.level = Some(Level::Value);
        opts.values.push("/payload".into());
        let m = compare(case.response.as_ref(), case.response.as_ref(), &opts);
        assert!(m.is_empty(), "{}: {m:?}", case.id);
    }
}

/// Recorded schema facts the agent relies on.
#[test]
fn g502_reference_data() {
    let c = corpus();
    let info = c
        .cases
        .iter()
        .find(|c| c.id == "get__mouse__dev00000000__info")
        .unwrap();
    let p = &info.response.as_ref().unwrap()["payload"];
    assert_eq!(p["dpiInfo"]["range"]["min"], 100);
    assert_eq!(p["dpiInfo"]["range"]["max"], 25600);
    assert_eq!(p["dpiInfo"]["range"]["steps"], 50);
    assert_eq!(
        p["reportRates"]["rates"],
        serde_json::json!([1000, 500, 250, 125])
    );
}
