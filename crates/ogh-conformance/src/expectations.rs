//! Per-case expectations (`tests/corpus/expectations.toml`).
//!
//! The file lists known and accepted differences between Open G HUB and
//! G HUB, each with a reason and a link to an entry of `docs/differences.md`:
//!
//! ```toml
//! [defaults]
//! level = "schema"               # default strictness when the CLI gives none
//! values = ["/result/what"]      # pointers compared exactly at level `value`
//!
//! [[rule]]
//! cases = ["get__lighting__palette__*"]   # globs over case ids
//! status = "expected-diff"                # pass | expected-diff | skip
//! accept = "value"                        # only value differences are accepted
//! values = ["/payload"]
//! reason = "Palettes are original Open G HUB content"
//! difference = "D-004"
//! ```
//!
//! Every matching rule applies, in file order: scalar settings of later
//! rules win, lists (`values`, `ignore`, `maps`) accumulate.

use std::path::Path;

use anyhow::Context;
use serde::{Deserialize, Serialize};

use crate::compare::{CompareOptions, Level};
use crate::corpus::Case;

/// What a case is expected to do.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    /// Must match G HUB.
    #[default]
    Pass,
    /// Known difference: mismatches are accepted.
    ExpectedDiff,
    /// Not run.
    Skip,
}

/// Target kinds a rule can be restricted to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TargetKind {
    /// Open G HUB's agent (WebSocket or in process).
    Ours,
    /// Live G HUB used as reference in `diff` mode.
    Diff,
}

/// `[defaults]` section.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Defaults {
    /// Default strictness.
    pub level: Option<Level>,
    /// Pointers always compared at the value level.
    #[serde(default)]
    pub values: Vec<String>,
    /// Pointers always ignored.
    #[serde(default)]
    pub ignore: Vec<String>,
    /// Pointers of id-keyed maps.
    #[serde(default)]
    pub maps: Vec<String>,
}

/// One `[[rule]]`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    /// Glob patterns over case ids.
    pub cases: Vec<String>,
    /// Restricts the rule to some targets (all when empty).
    #[serde(default)]
    pub targets: Vec<TargetKind>,
    /// Expected status.
    pub status: Option<Status>,
    /// Caps the strictness for these cases.
    pub level: Option<Level>,
    /// With `expected-diff`: only mismatches at this level or above are
    /// accepted (e.g. `"value"`: same schema, different content). Default: `code`.
    pub accept: Option<Level>,
    /// Extra pointers compared exactly.
    #[serde(default)]
    pub values: Vec<String>,
    /// Extra pointers ignored.
    #[serde(default)]
    pub ignore: Vec<String>,
    /// Extra id-keyed maps.
    #[serde(default)]
    pub maps: Vec<String>,
    /// Why (required for `expected-diff` and `skip`).
    pub reason: Option<String>,
    /// Entry of `docs/differences.md` (`D-NNN`).
    pub difference: Option<String>,
    #[serde(skip)]
    patterns: Vec<glob::Pattern>,
}

/// The parsed expectations file.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Expectations {
    /// Defaults.
    #[serde(default)]
    pub defaults: Defaults,
    /// Rules, in file order.
    #[serde(default, rename = "rule")]
    pub rules: Vec<Rule>,
}

/// Expectations resolved for one case.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Resolved {
    /// Expected status.
    pub status: Status,
    /// Lowest level at which mismatches are accepted (`expected-diff`).
    pub accept: Level,
    /// Comparison settings (level = cap from rules, if any).
    pub options: CompareOptions,
    /// Reasons of every matching rule that set a status or level.
    pub reasons: Vec<String>,
    /// Linked differences.
    pub differences: Vec<String>,
}

impl Expectations {
    /// Parses TOML text.
    pub fn parse(text: &str) -> anyhow::Result<Self> {
        let mut e: Expectations = toml::from_str(text)?;
        for (i, r) in e.rules.iter_mut().enumerate() {
            anyhow::ensure!(!r.cases.is_empty(), "rule #{} has no `cases`", i + 1);
            if matches!(r.status, Some(Status::ExpectedDiff | Status::Skip)) {
                anyhow::ensure!(
                    r.reason.as_deref().is_some_and(|s| !s.trim().is_empty()),
                    "rule #{} ({:?}) needs a `reason`",
                    i + 1,
                    r.cases
                );
            }
            r.patterns = r
                .cases
                .iter()
                .map(|c| {
                    glob::Pattern::new(c).with_context(|| format!("rule #{}: bad glob {c}", i + 1))
                })
                .collect::<anyhow::Result<_>>()?;
        }
        Ok(e)
    }

    /// Reads a file.
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        Self::parse(&text).with_context(|| format!("parsing {}", path.display()))
    }

    /// Resolves the expectations of `case` for a target kind.
    pub fn resolve(&self, case: &Case, target: TargetKind) -> Resolved {
        let mut r = Resolved {
            options: CompareOptions {
                level: None,
                values: self.defaults.values.clone(),
                ignore: self.defaults.ignore.clone(),
                maps: self.defaults.maps.clone(),
            },
            ..Default::default()
        };
        for rule in self.matching(&case.id, target) {
            if let Some(s) = rule.status {
                r.status = s;
            }
            if let Some(l) = rule.level {
                r.options.level = Some(l);
            }
            if let Some(l) = rule.accept {
                r.accept = l;
            }
            r.options.values.extend(rule.values.iter().cloned());
            r.options.ignore.extend(rule.ignore.iter().cloned());
            r.options.maps.extend(rule.maps.iter().cloned());
            if rule.status.is_some() || rule.level.is_some() || rule.accept.is_some() {
                if let Some(reason) = &rule.reason {
                    r.reasons.push(reason.clone());
                }
            }
            if let Some(d) = &rule.difference {
                r.differences.push(d.clone());
            }
        }
        r
    }

    /// Rules applying to case `id` for `target`.
    pub fn matching<'a>(
        &'a self,
        id: &'a str,
        target: TargetKind,
    ) -> impl Iterator<Item = &'a Rule> + 'a {
        self.rules.iter().filter(move |r| {
            (r.targets.is_empty() || r.targets.contains(&target))
                && r.patterns.iter().any(|p| p.matches(id))
        })
    }

    /// Indices of rules matching none of `ids` (likely stale).
    pub fn unused_rules<'a>(&self, ids: impl IntoIterator<Item = &'a str> + Clone) -> Vec<usize> {
        (0..self.rules.len())
            .filter(|&i| {
                !ids.clone()
                    .into_iter()
                    .any(|id| self.rules[i].patterns.iter().any(|p| p.matches(id)))
            })
            .collect()
    }

    /// Every difference id referenced by a rule.
    pub fn difference_ids(&self) -> Vec<&str> {
        self.rules
            .iter()
            .filter_map(|r| r.difference.as_deref())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::corpus::{CaseRequest, MsgIdStyle};

    fn case(id: &str) -> Case {
        Case {
            id: id.into(),
            seq: None,
            category: "x".into(),
            kind: "read".into(),
            description: String::new(),
            template: None,
            device: None,
            request: CaseRequest {
                verb: "GET".into(),
                path: "/x".into(),
                payload: None,
                msg_id_style: MsgIdStyle::String,
                msg_id: None,
                wire: None,
            },
            response: None,
        }
    }

    const TOML: &str = r#"
        [defaults]
        level = "schema"
        values = ["/result/what"]

        [[rule]]
        cases = ["get__lighting__palette__*"]
        status = "expected-diff"
        values = ["/payload"]
        reason = "original palettes"
        difference = "D-004"

        [[rule]]
        cases = ["*dev00000001*"]
        targets = ["ours"]
        status = "skip"
        reason = "no webcam support"

        [[rule]]
        cases = ["get__mouse__dev00000000__info"]
        values = ["/payload/dpiMin"]

        [[rule]]
        cases = ["get__lighting__palette__mono"]
        accept = "value"
    "#;

    #[test]
    fn rules_accumulate_in_order() {
        let e = Expectations::parse(TOML).unwrap();
        assert_eq!(e.defaults.level, Some(Level::Schema));
        let r = e.resolve(&case("get__lighting__palette__mono"), TargetKind::Ours);
        assert_eq!(r.status, Status::ExpectedDiff);
        assert_eq!(r.options.values, ["/result/what", "/payload"]);
        assert_eq!(r.differences, ["D-004"]);
        assert_eq!(r.accept, Level::Value);
        assert_eq!(r.reasons, ["original palettes"]);
        let r = e.resolve(&case("get__mouse__dev00000001__info"), TargetKind::Ours);
        assert_eq!(r.status, Status::Skip);
        let r = e.resolve(&case("get__mouse__dev00000001__info"), TargetKind::Diff);
        assert_eq!(r.status, Status::Pass);
        let r = e.resolve(&case("get__mouse__dev00000000__info"), TargetKind::Ours);
        assert_eq!((r.status, r.options.values.len()), (Status::Pass, 2));
        assert!(r.reasons.is_empty());
        let ids = ["get__lighting__palette__mono", "zzz"];
        assert_eq!(e.unused_rules(ids.iter().copied()), [1, 2]);
        assert_eq!(
            e.resolve(&case("zzz"), TargetKind::Ours).accept,
            Level::Code
        );
    }

    #[test]
    fn reasons_are_mandatory_for_accepted_differences() {
        let err = Expectations::parse("[[rule]]\ncases=[\"a\"]\nstatus=\"skip\"\n").unwrap_err();
        assert!(err.to_string().contains("reason"), "{err}");
        assert!(Expectations::parse("[[rule]]\ncases=[]\n").is_err());
        assert!(Expectations::parse("[[rule]]\ncases=[\"a\"]\nbogus=1\n").is_err());
    }
}
