//! Run reports: human summary, JUnit XML and JSON.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::compare::Level;
use crate::runner::{CaseResult, Outcome};

/// Counters for a set of cases.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counts {
    /// Cases.
    pub total: usize,
    /// Matching G HUB.
    pub pass: usize,
    /// Unexpected differences.
    pub fail: usize,
    /// Accepted differences.
    pub expected_diff: usize,
    /// Accepted differences that no longer differ.
    pub fixed: usize,
    /// Not run.
    pub skip: usize,
}

impl Counts {
    fn add(&mut self, o: Outcome) {
        self.total += 1;
        match o {
            Outcome::Pass => self.pass += 1,
            Outcome::Fail => self.fail += 1,
            Outcome::ExpectedDiff => self.expected_diff += 1,
            Outcome::Fixed => self.fixed += 1,
            Outcome::Skip => self.skip += 1,
        }
    }

    /// Cases actually run.
    pub fn run(&self) -> usize {
        self.total - self.skip
    }

    /// Share of run cases matching G HUB (accepted differences count as misses).
    pub fn strict_score(&self) -> f64 {
        ratio(self.pass + self.fixed, self.run())
    }

    /// Share of run cases matching or differing in an accepted way.
    pub fn accepted_score(&self) -> f64 {
        ratio(self.pass + self.fixed + self.expected_diff, self.run())
    }
}

fn ratio(a: usize, b: usize) -> f64 {
    if b == 0 {
        100.0
    } else {
        100.0 * a as f64 / b as f64
    }
}

/// A complete run.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Report {
    /// Target description.
    pub target: String,
    /// Corpus directory.
    pub corpus: String,
    /// Requested strictness.
    pub level: Level,
    /// Recorded → target device ids.
    pub device_map: BTreeMap<String, String>,
    /// Totals.
    pub summary: Counts,
    /// Share of run cases fully matching at each level, regardless of expectations.
    pub level_scores: BTreeMap<Level, f64>,
    /// Per category.
    pub categories: BTreeMap<String, Counts>,
    /// Per case.
    pub results: Vec<CaseResult>,
}

impl Report {
    /// Builds the summaries.
    pub fn new(
        target: String,
        corpus: String,
        level: Level,
        device_map: BTreeMap<String, String>,
        results: Vec<CaseResult>,
    ) -> Self {
        let mut summary = Counts::default();
        let mut categories: BTreeMap<String, Counts> = BTreeMap::new();
        for r in &results {
            summary.add(r.outcome);
            categories
                .entry(r.category.clone())
                .or_default()
                .add(r.outcome);
        }
        let ran: Vec<&CaseResult> = results
            .iter()
            .filter(|r| r.outcome != Outcome::Skip)
            .collect();
        let level_scores = Level::ALL
            .into_iter()
            .filter(|l| *l <= level)
            .map(|l| {
                let ok = ran
                    .iter()
                    .filter(|r| r.level_reached.is_some_and(|x| x >= l || x == r.level))
                    .count();
                (l, ratio(ok, ran.len()))
            })
            .collect();
        Self {
            target,
            corpus,
            level,
            device_map,
            summary,
            level_scores,
            categories,
            results,
        }
    }

    /// Whether any case failed unexpectedly (drives the exit code).
    pub fn has_unexpected_failures(&self) -> bool {
        self.summary.fail > 0
    }

    /// Human-readable summary: one line per category, then the failures.
    pub fn human(&self, max_failures: usize) -> String {
        let mut s = String::new();
        let _ = writeln!(s, "Conformance of {} (level {})", self.target, self.level);
        let _ = writeln!(s, "corpus: {}", self.corpus);
        if !self.device_map.is_empty() {
            let m: Vec<String> = self
                .device_map
                .iter()
                .map(|(a, b)| format!("{a}→{b}"))
                .collect();
            let _ = writeln!(s, "devices: {}", m.join(", "));
        }
        let _ = writeln!(s);
        let _ = writeln!(
            s,
            "{:<26} {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} {:>7}",
            "category", "cases", "pass", "fail", "known", "fixed", "skip", "score"
        );
        let _ = writeln!(s, "{}", "-".repeat(72));
        let mut line = |name: &str, c: &Counts| {
            let _ = writeln!(
                s,
                "{:<26} {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} {:>6.1}%",
                name,
                c.total,
                c.pass,
                c.fail,
                c.expected_diff,
                c.fixed,
                c.skip,
                c.strict_score()
            );
        };
        for (name, c) in &self.categories {
            line(name, c);
        }
        let _ = writeln!(s, "{}", "-".repeat(72));
        let total = self.summary.clone();
        let mut s2 = String::new();
        let _ = writeln!(
            s2,
            "{:<26} {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} {:>6.1}%",
            "TOTAL",
            total.total,
            total.pass,
            total.fail,
            total.expected_diff,
            total.fixed,
            total.skip,
            total.strict_score()
        );
        s.push_str(&s2);
        let _ = writeln!(
            s,
            "\nconformance: {:.1}% strict, {:.1}% with accepted differences ({} cases run, {} skipped)",
            total.strict_score(),
            total.accepted_score(),
            total.run(),
            total.skip
        );
        let levels: Vec<String> = self
            .level_scores
            .iter()
            .map(|(l, v)| format!("{l} {v:.1}%"))
            .collect();
        let _ = writeln!(s, "by level (ignoring expectations): {}", levels.join(", "));

        let failures: Vec<&CaseResult> = self
            .results
            .iter()
            .filter(|r| r.outcome == Outcome::Fail)
            .collect();
        if !failures.is_empty() {
            let _ = writeln!(s, "\nunexpected failures ({}):", failures.len());
            for r in failures.iter().take(max_failures) {
                let first = r
                    .mismatches
                    .first()
                    .map(ToString::to_string)
                    .unwrap_or_default();
                let more = r.mismatches.len().saturating_sub(1);
                let _ = writeln!(
                    s,
                    "  {:<60} {} -> {}  {}{}",
                    r.request,
                    r.expected_code,
                    r.actual_code,
                    first,
                    if more > 0 {
                        format!(" (+{more})")
                    } else {
                        String::new()
                    }
                );
            }
            if failures.len() > max_failures {
                let _ = writeln!(
                    s,
                    "  … {} more (see the JSON report)",
                    failures.len() - max_failures
                );
            }
        }
        let fixed: Vec<&CaseResult> = self
            .results
            .iter()
            .filter(|r| r.outcome == Outcome::Fixed)
            .collect();
        if !fixed.is_empty() {
            let _ = writeln!(
                s,
                "\nstale expectations (marked as differing, now matching): {}",
                fixed.len()
            );
            for r in fixed.iter().take(max_failures) {
                let _ = writeln!(s, "  {} [{}]", r.id, r.differences.join(", "));
            }
        }
        s
    }

    /// JUnit XML: one `<testsuite>` per category, one `<testcase>` per case.
    pub fn junit(&self) -> String {
        let mut s = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
        let _ = writeln!(
            s,
            "<testsuites name=\"ogh-conformance\" tests=\"{}\" failures=\"{}\" skipped=\"{}\">",
            self.summary.total, self.summary.fail, self.summary.skip
        );
        for (cat, counts) in &self.categories {
            let _ = writeln!(
                s,
                "  <testsuite name=\"{}\" tests=\"{}\" failures=\"{}\" skipped=\"{}\">",
                xml(cat),
                counts.total,
                counts.fail,
                counts.skip
            );
            for r in self.results.iter().filter(|r| &r.category == cat) {
                let _ = write!(
                    s,
                    "    <testcase classname=\"conformance.{}\" name=\"{}\"",
                    xml(cat),
                    xml(&r.id)
                );
                let detail = |r: &CaseResult| {
                    r.mismatches
                        .iter()
                        .map(|m| xml(&m.to_string()))
                        .collect::<Vec<_>>()
                        .join("\n")
                };
                match r.outcome {
                    Outcome::Pass => s.push_str("/>\n"),
                    Outcome::Fail => {
                        let _ = writeln!(
                            s,
                            ">\n      <failure message=\"{}\">{}</failure>\n    </testcase>",
                            xml(&format!(
                                "{}: {} -> {}",
                                r.request, r.expected_code, r.actual_code
                            )),
                            detail(r)
                        );
                    }
                    Outcome::Skip => {
                        let _ = writeln!(
                            s,
                            ">\n      <skipped message=\"{}\"/>\n    </testcase>",
                            xml(&r.reasons.join("; "))
                        );
                    }
                    Outcome::ExpectedDiff | Outcome::Fixed => {
                        let _ = writeln!(
                            s,
                            ">\n      <system-out>{} [{}] {}\n{}</system-out>\n    </testcase>",
                            r.outcome.as_str(),
                            xml(&r.differences.join(", ")),
                            xml(&r.reasons.join("; ")),
                            detail(r)
                        );
                    }
                }
            }
            s.push_str("  </testsuite>\n");
        }
        s.push_str("</testsuites>\n");
        s
    }

    /// Pretty JSON.
    pub fn json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }
}

/// Escapes text for XML attributes and content.
fn xml(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&apos;"),
            c if (c as u32) < 0x20 && !matches!(c, '\n' | '\t' | '\r') => {}
            c => o.push(c),
        }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compare::Mismatch;

    fn result(id: &str, cat: &str, outcome: Outcome) -> CaseResult {
        CaseResult {
            id: id.into(),
            category: cat.into(),
            kind: "read".into(),
            request: format!("GET /{cat}"),
            outcome,
            level: Level::Schema,
            level_reached: if outcome == Outcome::Pass {
                Some(Level::Schema)
            } else {
                Some(Level::Code)
            },
            expected_code: "SUCCESS".into(),
            actual_code: "SUCCESS".into(),
            mismatches: if outcome == Outcome::Fail {
                vec![Mismatch {
                    level: Level::Type,
                    pointer: "/payload/@type".into(),
                    message: "a<b & \"c\"".into(),
                }]
            } else {
                vec![]
            },
            reasons: vec!["why".into()],
            differences: vec!["D-001".into()],
        }
    }

    fn report() -> Report {
        Report::new(
            "t".into(),
            "c".into(),
            Level::Schema,
            BTreeMap::new(),
            vec![
                result("a", "mouse", Outcome::Pass),
                result("b", "mouse", Outcome::Fail),
                result("c", "lighting", Outcome::ExpectedDiff),
                result("d", "lighting", Outcome::Skip),
            ],
        )
    }

    #[test]
    fn scores() {
        let r = report();
        assert_eq!(r.summary.run(), 3);
        assert!((r.summary.strict_score() - 100.0 / 3.0).abs() < 1e-9);
        assert!((r.summary.accepted_score() - 200.0 / 3.0).abs() < 1e-9);
        assert_eq!(r.categories["mouse"].fail, 1);
        assert!(r.has_unexpected_failures());
        assert_eq!(r.level_scores[&Level::Code], 100.0);
        assert!((r.level_scores[&Level::Schema] - 100.0 / 3.0).abs() < 1e-9);
    }

    #[test]
    fn junit_is_escaped_and_well_formed() {
        let x = report().junit();
        assert!(x.contains("<testsuite name=\"mouse\" tests=\"2\" failures=\"1\" skipped=\"0\">"));
        assert!(x.contains("a&lt;b &amp; &quot;c&quot;"));
        assert!(x.contains("<skipped message=\"why\"/>"));
        assert_eq!(x.matches("<testcase").count(), 4);
        assert_eq!(x.matches("</testsuite>").count(), 2);
    }

    #[test]
    fn human_and_json() {
        let r = report();
        let h = r.human(10);
        assert!(h.contains("TOTAL"), "{h}");
        assert!(h.contains("unexpected failures (1)"));
        let back: Report = serde_json::from_str(&r.json()).unwrap();
        assert_eq!(back.summary, r.summary);
    }
}
