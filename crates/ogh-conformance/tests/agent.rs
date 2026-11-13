//! Conformance of Open G HUB's agent (simulated G502 HERO), in process.
//!
//! The full run never fails the build on differences (the agent is under
//! development); it prints the score and writes the reports to
//! `target/conformance/`. Set `OGH_CONFORMANCE_MIN_SCORE` (strict %, schema
//! level) to turn it into a gate. Static G502 data, however, must match.
#![cfg(feature = "agent")]

use std::path::PathBuf;

use ogh_conformance::corpus::{default_corpus_dir, default_expectations_file};
use ogh_conformance::{run, Corpus, Expectations, InProcessTarget, Level, Outcome, RunOptions};

fn reports_dir() -> PathBuf {
    // Tests run from the crate directory: resolve a relative
    // CARGO_TARGET_DIR against the workspace root, as cargo does.
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .map(|t| if t.is_absolute() { t } else { workspace.join(t) })
        .unwrap_or_else(|| workspace.join("target"));
    target.join("conformance")
}

#[test]
fn conformance_against_simulated_agent() {
    let corpus = Corpus::load(&default_corpus_dir()).unwrap();
    let expectations = Expectations::load(&default_expectations_file()).unwrap();
    let mut target = InProcessTarget::simulated().unwrap();
    let report = run(&corpus, &expectations, &mut target, &RunOptions::default()).unwrap();
    println!("{}", report.human(15));
    let dir = reports_dir();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("report.json"), report.json()).unwrap();
    std::fs::write(dir.join("junit.xml"), report.junit()).unwrap();
    println!(
        "CONFORMANCE: {:.1}% strict, {:.1}% with accepted differences (reports in {})",
        report.summary.strict_score(),
        report.summary.accepted_score(),
        dir.display()
    );
    // The simulated G502 answers for the recorded G502.
    assert_eq!(
        report.device_map.get("dev00000000").map(String::as_str),
        Some("dev00000000")
    );
    // StreamCam cases are skipped until webcam support exists.
    assert!(report
        .results
        .iter()
        .filter(|r| r.id.contains("dev00000001"))
        .all(|r| r.outcome == Outcome::Skip));
    if let Some(min) = std::env::var("OGH_CONFORMANCE_MIN_SCORE")
        .ok()
        .and_then(|s| s.parse::<f64>().ok())
    {
        assert!(
            report.summary.strict_score() >= min,
            "conformance below {min}%"
        );
    }
}

/// G502 HERO static data (DPI range and step, report rates, identity and
/// capabilities in the device list) must be identical to G HUB's.
#[test]
fn g502_static_data_matches_exactly() {
    let corpus = Corpus::load(&default_corpus_dir()).unwrap();
    let expectations = Expectations::load(&default_expectations_file()).unwrap();
    let mut target = InProcessTarget::simulated().unwrap();
    let opts = RunOptions {
        level: Some(Level::Value),
        filter: vec![glob::Pattern::new("get__mouse__dev00000000__info").unwrap()],
        ..Default::default()
    };
    let report = run(&corpus, &expectations, &mut target, &opts).unwrap();
    let r = &report.results[0];
    assert_eq!(r.outcome, Outcome::Pass, "{:#?}", r.mismatches);
}
