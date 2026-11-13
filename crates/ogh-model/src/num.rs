//! Number formatting helpers preserving G HUB's JSON output.
//!
//! Proto3 JSON writes whole floating-point values without a fraction
//! (`"alpha": 1`, `"advanced": [0, 2]`); these helpers do the same so that
//! exported documents stay byte-compatible.

use serde::{Serialize, Serializer};

fn as_whole(v: f64) -> Option<i64> {
    // Exactly representable whole numbers only; the range check makes the cast lossless.
    (v.fract() == 0.0 && v.abs() < 9.0e15).then_some(v as i64)
}

/// Serialises an `f64`, as an integer when it is whole.
pub(crate) fn f64_whole<S: Serializer>(v: &f64, s: S) -> Result<S::Ok, S::Error> {
    match as_whole(*v) {
        Some(i) => s.serialize_i64(i),
        None => s.serialize_f64(*v),
    }
}

struct Whole(f64);

impl Serialize for Whole {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        f64_whole(&self.0, s)
    }
}

/// Serialises a `Vec<f64>`, whole values as integers.
pub(crate) fn f64_vec_whole<S: Serializer>(v: &[f64], s: S) -> Result<S::Ok, S::Error> {
    s.collect_seq(v.iter().map(|x| Whole(*x)))
}
