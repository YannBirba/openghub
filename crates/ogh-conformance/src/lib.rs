//! Conformance suite derived from recorded G HUB behaviour.
//!
//! G HUB ships no test suite of its own, so Open G HUB's agent is judged
//! against the observed behaviour of G HUB's agent: a corpus of read-only
//! requests and of G HUB's (sanitised) answers is recorded by
//! `tools/record_ghub_corpus.py`, replayed against a target agent, and the
//! answers are compared at configurable strictness ([`Level`]):
//!
//! 1. `code`: envelope and `result.code`;
//! 2. `type`: payload `@type`;
//! 3. `schema`: structural compatibility ([`compare::Shape`]);
//! 4. `value`: exact values at selected pointers (static device data).
//!
//! Known, accepted differences live in `tests/corpus/expectations.toml`,
//! each linked to an entry of `docs/differences.md`. See `docs/conformance.md`.

#![warn(missing_docs)]

pub mod compare;
pub mod corpus;
pub mod expectations;
#[cfg(feature = "agent")]
pub mod inprocess;
pub mod report;
pub mod runner;
pub mod target;

pub use compare::{compare, CompareOptions, Level, Mismatch};
pub use corpus::{Case, CaseRequest, Corpus};
pub use expectations::{Expectations, Status, TargetKind};
pub use report::{Counts, Report};
pub use runner::{diff, run, CaseResult, Outcome, RunOptions};
pub use target::{PowerShellTarget, Target, WireRequest, WsTarget};

#[cfg(feature = "agent")]
pub use inprocess::InProcessTarget;
