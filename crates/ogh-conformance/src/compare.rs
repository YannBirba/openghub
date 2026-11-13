//! Response comparison at increasing strictness levels.
//!
//! * [`Level::Code`]: envelope (`msgId`, `verb`, `path`, `origin`) and
//!   `result.code`; also whether an answer arrived at all.
//! * [`Level::Type`]: the payload's `@type` (or its absence).
//! * [`Level::Schema`]: structural compatibility of the payload, see [`Shape`].
//! * [`Level::Value`]: exact equality at selected JSON pointers.
//!
//! Levels are cumulative: checking at `Schema` also checks `Code` and `Type`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Strictness level of a comparison.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// Envelope and `result.code`.
    #[default]
    Code,
    /// Payload `@type`.
    Type,
    /// Payload structure.
    Schema,
    /// Exact values at selected pointers.
    Value,
}

impl Level {
    /// All levels, in increasing strictness.
    pub const ALL: [Level; 4] = [Level::Code, Level::Type, Level::Schema, Level::Value];

    /// Lower-case name.
    pub fn as_str(&self) -> &'static str {
        match self {
            Level::Code => "code",
            Level::Type => "type",
            Level::Schema => "schema",
            Level::Value => "value",
        }
    }
}

impl fmt::Display for Level {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for Level {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Level::ALL
            .into_iter()
            .find(|l| l.as_str() == s)
            .ok_or_else(|| format!("unknown level `{s}` (code, type, schema, value)"))
    }
}

/// One difference between the recorded and the actual response.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Mismatch {
    /// Level at which the difference matters.
    pub level: Level,
    /// JSON pointer into the response (`*` stands for any array index or map key).
    pub pointer: String,
    /// What differs.
    pub message: String,
}

impl fmt::Display for Mismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}] {}: {}", self.level, self.pointer, self.message)
    }
}

/// What to compare, beyond the level.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CompareOptions {
    /// Highest level checked.
    pub level: Option<Level>,
    /// Pointers (with `*` wildcards) whose values must be equal at [`Level::Value`].
    pub values: Vec<String>,
    /// Pointers removed from both sides before any payload comparison.
    pub ignore: Vec<String>,
    /// Pointers of objects that are maps keyed by ids (compared by value schema).
    pub maps: Vec<String>,
}

impl CompareOptions {
    fn level(&self) -> Level {
        self.level.unwrap_or(Level::Schema)
    }
}

/// Upper bound on reported mismatches per case.
pub const MAX_MISMATCHES: usize = 40;

/// Compares `actual` against the recorded `expected` response.
pub fn compare(
    expected: Option<&Value>,
    actual: Option<&Value>,
    opts: &CompareOptions,
) -> Vec<Mismatch> {
    let mut out = BTreeSet::new();
    let level = opts.level();
    let (exp, act) = match (expected, actual) {
        (None, None) => return Vec::new(),
        (None, Some(a)) => {
            out.insert(mm(
                Level::Code,
                "",
                format!("G HUB sent no answer, target answered {}", code_of(a)),
            ));
            return out.into_iter().collect();
        }
        (Some(e), None) => {
            out.insert(mm(
                Level::Code,
                "",
                format!("no answer (G HUB answered {})", code_of(e)),
            ));
            return out.into_iter().collect();
        }
        (Some(e), Some(a)) => (strip(e, &opts.ignore), strip(a, &opts.ignore)),
    };

    // Code level: envelope and result code.
    for key in ["msgId", "verb", "path", "origin"] {
        if let Some(e) = exp.get(key) {
            match act.get(key) {
                Some(a) if a == e => {}
                Some(a) => {
                    out.insert(mm(
                        Level::Code,
                        &format!("/{key}"),
                        format!("expected {e}, got {a}"),
                    ));
                }
                None => {
                    out.insert(mm(
                        Level::Code,
                        &format!("/{key}"),
                        format!("missing (expected {e})"),
                    ));
                }
            }
        }
    }
    let (ec, ac) = (code_of(&exp), code_of(&act));
    if ec != ac {
        out.insert(mm(
            Level::Code,
            "/result/code",
            format!("expected {ec}, got {ac}"),
        ));
    }

    if level >= Level::Type {
        let (ep, ap) = (exp.get("payload"), act.get("payload"));
        match (ep, ap) {
            (None, Some(a)) if !is_empty_object(a) => {
                out.insert(mm(Level::Type, "/payload", "G HUB sent no payload".into()));
            }
            (Some(e), None) if !is_empty_object(e) => {
                out.insert(mm(Level::Type, "/payload", "payload missing".into()));
            }
            (Some(e), Some(a)) => {
                let (et, at) = (e.get("@type"), a.get("@type"));
                if et != at {
                    out.insert(mm(
                        Level::Type,
                        "/payload/@type",
                        format!("expected {}, got {}", show(et), show(at)),
                    ));
                }
                if level >= Level::Schema {
                    let mut e = e.clone();
                    let mut a = a.clone();
                    if let (Some(e), Some(a)) = (e.as_object_mut(), a.as_object_mut()) {
                        e.remove("@type");
                        a.remove("@type");
                    }
                    let shape = Shape::of(&e, "/payload", &opts.maps);
                    shape.check(&a, "/payload", &mut out);
                }
            }
            _ => {}
        }
    }

    if level >= Level::Value {
        for pattern in &opts.values {
            for (ptr, e) in resolve(&exp, pattern) {
                match act.pointer(&ptr) {
                    Some(a) if values_equal(e, a) => {}
                    Some(a) => {
                        out.insert(mm(
                            Level::Value,
                            &ptr,
                            format!("expected {}, got {}", short(e), short(a)),
                        ));
                    }
                    None => {
                        out.insert(mm(
                            Level::Value,
                            &ptr,
                            format!("missing (expected {})", short(e)),
                        ));
                    }
                }
            }
        }
    }
    out.into_iter().take(MAX_MISMATCHES).collect()
}

fn mm(level: Level, pointer: &str, message: String) -> Mismatch {
    Mismatch {
        level,
        pointer: pointer.to_string(),
        message,
    }
}

/// `result.code` of a response; a missing result counts as `SUCCESS`.
pub fn code_of(resp: &Value) -> String {
    resp.pointer("/result/code")
        .and_then(Value::as_str)
        .unwrap_or("SUCCESS")
        .to_string()
}

fn is_empty_object(v: &Value) -> bool {
    v.as_object().is_some_and(|o| o.is_empty())
}

fn show(v: Option<&Value>) -> String {
    v.map(Value::to_string).unwrap_or_else(|| "nothing".into())
}

fn short(v: &Value) -> String {
    let s = v.to_string();
    if s.len() > 120 {
        let cut = (0..=117)
            .rev()
            .find(|i| s.is_char_boundary(*i))
            .unwrap_or(0);
        format!("{}…", &s[..cut])
    } else {
        s
    }
}

/// Equality that treats `1` and `1.0` alike.
pub fn values_equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x == y || x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(a, b)| values_equal(a, b))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(k, a)| y.get(k).is_some_and(|b| values_equal(a, b)))
        }
        _ => a == b,
    }
}

// ---------------------------------------------------------------------------
// JSON pointers with wildcards
// ---------------------------------------------------------------------------

fn split_pointer(p: &str) -> Vec<String> {
    if p.is_empty() {
        return Vec::new();
    }
    p.trim_start_matches('/')
        .split('/')
        .map(|s| s.replace("~1", "/").replace("~0", "~"))
        .collect()
}

fn escape(seg: &str) -> String {
    seg.replace('~', "~0").replace('/', "~1")
}

/// Every concrete pointer matching `pattern` in `v`, with its value.
pub fn resolve<'a>(v: &'a Value, pattern: &str) -> Vec<(String, &'a Value)> {
    fn go<'a>(v: &'a Value, segs: &[String], prefix: String, out: &mut Vec<(String, &'a Value)>) {
        let Some((head, rest)) = segs.split_first() else {
            out.push((prefix, v));
            return;
        };
        match (head.as_str(), v) {
            ("*", Value::Array(a)) => {
                for (i, x) in a.iter().enumerate() {
                    go(x, rest, format!("{prefix}/{i}"), out);
                }
            }
            ("*", Value::Object(o)) => {
                for (k, x) in o {
                    go(x, rest, format!("{prefix}/{}", escape(k)), out);
                }
            }
            (key, Value::Object(o)) => {
                if let Some(x) = o.get(key) {
                    go(x, rest, format!("{prefix}/{}", escape(key)), out);
                }
            }
            (idx, Value::Array(a)) => {
                if let Some(x) = idx.parse::<usize>().ok().and_then(|i| a.get(i)) {
                    go(x, rest, format!("{prefix}/{idx}"), out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    go(v, &split_pointer(pattern), String::new(), &mut out);
    out
}

/// A copy of `v` without the members matched by `patterns`.
pub fn strip(v: &Value, patterns: &[String]) -> Value {
    fn go(v: &mut Value, segs: &[String]) {
        let Some((head, rest)) = segs.split_first() else {
            return;
        };
        if rest.is_empty() {
            match v {
                Value::Object(o) if head == "*" => o.clear(),
                Value::Object(o) => {
                    o.remove(head.as_str());
                }
                Value::Array(a) if head == "*" => a.clear(),
                _ => {}
            }
            return;
        }
        match v {
            Value::Object(o) if head == "*" => o.values_mut().for_each(|x| go(x, rest)),
            Value::Object(o) => {
                if let Some(x) = o.get_mut(head.as_str()) {
                    go(x, rest);
                }
            }
            Value::Array(a) if head == "*" => a.iter_mut().for_each(|x| go(x, rest)),
            Value::Array(a) => {
                if let Some(x) = head.parse::<usize>().ok().and_then(|i| a.get_mut(i)) {
                    go(x, rest);
                }
            }
            _ => {}
        }
    }
    let mut v = v.clone();
    for p in patterns {
        go(&mut v, &split_pointer(p));
    }
    v
}

/// Whether a generalised pointer (`*` for indices/keys) matches a pattern.
fn pointer_matches(pattern: &str, pointer: &str) -> bool {
    let (p, q) = (split_pointer(pattern), split_pointer(pointer));
    p.len() == q.len() && p.iter().zip(&q).all(|(a, b)| a == "*" || a == b)
}

// ---------------------------------------------------------------------------
// Structural schema
// ---------------------------------------------------------------------------

/// Structural description of a JSON value, inferred from a recording.
///
/// Rules: every field G HUB sent must be present with the same JSON type
/// (fields absent from some elements of the same array are optional);
/// additional fields are allowed; arrays are compared by element schema (the
/// union of all recorded elements); objects keyed by ids (`devNNNNNNNN`,
/// UUIDs, numbers, device signatures, or listed in
/// [`CompareOptions::maps`]) are maps compared by value schema; `null` and
/// empty arrays/objects accept anything.
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    /// Accepts anything.
    Any,
    /// JSON boolean.
    Bool,
    /// JSON number.
    Number,
    /// JSON string.
    String,
    /// Array of elements of the given shape.
    Array(Box<Shape>),
    /// Object with known fields (`true` = required).
    Object(BTreeMap<String, (Shape, bool)>),
    /// Map keyed by ids.
    Map(Box<Shape>),
    /// Values of several kinds were recorded at the same place.
    Union(Vec<Shape>),
}

impl Shape {
    /// Infers the shape of `v`, found at (generalised) pointer `at`.
    pub fn of(v: &Value, at: &str, maps: &[String]) -> Shape {
        match v {
            Value::Null => Shape::Any,
            Value::Bool(_) => Shape::Bool,
            Value::Number(_) => Shape::Number,
            Value::String(_) => Shape::String,
            Value::Array(a) => {
                let child = format!("{at}/*");
                let el = a
                    .iter()
                    .map(|x| Shape::of(x, &child, maps))
                    .reduce(Shape::merge)
                    .unwrap_or(Shape::Any);
                Shape::Array(Box::new(el))
            }
            Value::Object(o) => {
                let is_map = maps.iter().any(|p| pointer_matches(p, at))
                    || (!o.is_empty() && o.keys().all(|k| is_id_like(k)));
                if is_map {
                    let child = format!("{at}/*");
                    let el = o
                        .values()
                        .map(|x| Shape::of(x, &child, maps))
                        .reduce(Shape::merge)
                        .unwrap_or(Shape::Any);
                    Shape::Map(Box::new(el))
                } else {
                    Shape::Object(
                        o.iter()
                            .map(|(k, x)| {
                                let child = format!("{at}/{}", escape(k));
                                (k.clone(), (Shape::of(x, &child, maps), true))
                            })
                            .collect(),
                    )
                }
            }
        }
    }

    fn kind(&self) -> &'static str {
        match self {
            Shape::Any => "any",
            Shape::Bool => "boolean",
            Shape::Number => "number",
            Shape::String => "string",
            Shape::Array(_) => "array",
            Shape::Object(_) | Shape::Map(_) => "object",
            Shape::Union(_) => "union",
        }
    }

    /// Union of two shapes.
    pub fn merge(self, other: Shape) -> Shape {
        match (self, other) {
            (Shape::Any, x) | (x, Shape::Any) => x,
            (Shape::Array(a), Shape::Array(b)) => Shape::Array(Box::new(a.merge(*b))),
            (Shape::Map(a), Shape::Map(b)) => Shape::Map(Box::new(a.merge(*b))),
            (Shape::Map(a), Shape::Object(o)) | (Shape::Object(o), Shape::Map(a)) => {
                let v = o.into_values().map(|(s, _)| s).fold(*a, Shape::merge);
                Shape::Map(Box::new(v))
            }
            (Shape::Object(a), Shape::Object(mut b)) => {
                // Required only when required on both sides.
                let mut out = BTreeMap::new();
                for (k, (sa, ra)) in a {
                    match b.remove(&k) {
                        Some((sb, rb)) => out.insert(k, (sa.merge(sb), ra && rb)),
                        None => out.insert(k, (sa, false)),
                    };
                }
                for (k, (sb, _)) in b {
                    out.insert(k, (sb, false));
                }
                Shape::Object(out)
            }
            (Shape::Union(a), Shape::Union(b)) => b.into_iter().fold(Shape::Union(a), Shape::merge),
            (Shape::Union(mut u), x) | (x, Shape::Union(mut u)) => {
                match u.iter().position(|s| s.kind() == x.kind()) {
                    Some(i) => {
                        let s = u.remove(i);
                        u.insert(i, s.merge(x));
                    }
                    None => u.push(x),
                }
                Shape::Union(u)
            }
            (a, b) if a.kind() == b.kind() => a,
            (a, b) => Shape::Union(vec![a, b]),
        }
    }

    /// Checks `v` (at concrete pointer `at`) against this shape.
    pub fn check(&self, v: &Value, at: &str, out: &mut BTreeSet<Mismatch>) {
        if out.len() >= MAX_MISMATCHES * 4 {
            return;
        }
        let kind = json_kind(v);
        let bad = |out: &mut BTreeSet<Mismatch>, expected: &str| {
            out.insert(mm(
                Level::Schema,
                &generalise(at),
                format!("expected {expected}, got {kind}"),
            ));
        };
        match self {
            Shape::Any => {}
            Shape::Bool | Shape::Number | Shape::String => {
                if kind != self.kind() {
                    bad(out, self.kind());
                }
            }
            Shape::Array(el) => match v {
                Value::Array(a) => {
                    for (i, x) in a.iter().enumerate() {
                        el.check(x, &format!("{at}/{i}"), out);
                    }
                }
                _ => bad(out, "array"),
            },
            Shape::Map(el) => match v {
                Value::Object(o) => {
                    for (k, x) in o {
                        el.check(x, &format!("{at}/{}", escape(k)), out);
                    }
                }
                _ => bad(out, "object"),
            },
            Shape::Object(fields) => match v {
                Value::Object(o) => {
                    for (k, (s, required)) in fields {
                        let child = format!("{at}/{}", escape(k));
                        match o.get(k) {
                            Some(x) => s.check(x, &child, out),
                            None if *required => {
                                out.insert(mm(
                                    Level::Schema,
                                    &generalise(&child),
                                    format!("missing field ({})", s.kind()),
                                ));
                            }
                            None => {}
                        }
                    }
                }
                _ => bad(out, "object"),
            },
            Shape::Union(u) => match u.iter().find(|s| s.kind() == kind) {
                Some(s) => s.check(v, at, out),
                None => {
                    let kinds: Vec<_> = u.iter().map(Shape::kind).collect();
                    bad(out, &kinds.join(" or "));
                }
            },
        }
    }
}

fn json_kind(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

/// Replaces array indices and id-like keys by `*` so that one structural
/// problem repeated over many elements is reported once.
fn generalise(pointer: &str) -> String {
    let mut out = String::new();
    for seg in split_pointer(pointer) {
        out.push('/');
        if seg.parse::<usize>().is_ok() || is_id_like(&seg) {
            out.push('*');
        } else {
            out.push_str(&escape(&seg));
        }
    }
    out
}

/// Keys that identify entities rather than name fields.
pub fn is_id_like(k: &str) -> bool {
    let is_hex = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_hexdigit());
    // devNNNNNNNN
    if k.len() == 11 && k.starts_with("dev") && k[3..].chars().all(|c| c.is_ascii_digit()) {
        return true;
    }
    // numbers
    if !k.is_empty() && k.chars().all(|c| c.is_ascii_digit()) {
        return true;
    }
    // UUIDs, optionally in braces
    let u = k.trim_start_matches('{').trim_end_matches('}');
    let parts: Vec<&str> = u.split('-').collect();
    if parts.len() == 5
        && parts.iter().map(|p| p.len()).eq([8, 4, 4, 4, 12])
        && parts.iter().all(|p| is_hex(p))
    {
        return true;
    }
    // Device signatures and slot ids: `MOUSE.g502_hero.0.100000001[:…]`
    let dotted: Vec<&str> = k.split(':').next().unwrap_or("").split('.').collect();
    dotted.len() >= 4
        && dotted[0]
            .chars()
            .all(|c| c.is_ascii_uppercase() || c == '_')
        && !dotted[0].is_empty()
        && dotted[2].chars().all(|c| c.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn opts(level: Level) -> CompareOptions {
        CompareOptions {
            level: Some(level),
            ..Default::default()
        }
    }

    fn resp(code: &str, payload: Value) -> Value {
        json!({"msgId": "1", "verb": "GET", "path": "/x", "origin": "backend",
               "result": {"code": code, "what": ""}, "payload": payload})
    }

    #[test]
    fn identical_responses_match_at_every_level() {
        let r = resp("SUCCESS", json!({"@type": "t", "a": 1, "b": [1, 2]}));
        let o = CompareOptions {
            level: Some(Level::Value),
            values: vec!["/payload".into()],
            ..Default::default()
        };
        assert!(compare(Some(&r), Some(&r), &o).is_empty());
    }

    #[test]
    fn code_and_answer_presence() {
        let ok = resp("SUCCESS", json!({}));
        let err = json!({"msgId": "1", "verb": "GET", "path": "/x", "origin": "backend",
                         "result": {"code": "NO_SUCH_PATH", "what": "message path '/x' not found."}});
        let m = compare(Some(&err), Some(&ok), &opts(Level::Code));
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].pointer, "/result/code");
        assert_eq!(
            compare(Some(&err), None, &opts(Level::Code))[0].level,
            Level::Code
        );
        assert_eq!(compare(None, Some(&ok), &opts(Level::Code)).len(), 1);
        assert!(compare(None, None, &opts(Level::Value)).is_empty());
        let mut other_path = err.clone();
        other_path["path"] = json!("/y");
        assert_eq!(
            compare(Some(&err), Some(&other_path), &opts(Level::Code))[0].pointer,
            "/path"
        );
    }

    #[test]
    fn type_level() {
        let a = resp(
            "SUCCESS",
            json!({"@type": "type.googleapis.com/logi.protocol.mouse.Info"}),
        );
        let b = resp(
            "SUCCESS",
            json!({"@type": "type.googleapis.com/logi.protocol.util.Enable"}),
        );
        assert!(compare(Some(&a), Some(&b), &opts(Level::Code)).is_empty());
        let m = compare(Some(&a), Some(&b), &opts(Level::Type));
        assert_eq!(m[0].pointer, "/payload/@type");
        let mut none = b.clone();
        none.as_object_mut().unwrap().remove("payload");
        assert_eq!(
            compare(Some(&a), Some(&none), &opts(Level::Type))[0].message,
            "payload missing"
        );
    }

    #[test]
    fn schema_allows_extra_fields_but_not_missing_or_retyped_ones() {
        let e = resp(
            "SUCCESS",
            json!({"@type": "t", "a": 1, "s": "x", "o": {"k": true}}),
        );
        let extra = resp(
            "SUCCESS",
            json!({"@type": "t", "a": 2, "s": "y", "o": {"k": false}, "z": 0}),
        );
        assert!(compare(Some(&e), Some(&extra), &opts(Level::Schema)).is_empty());
        let missing = resp("SUCCESS", json!({"@type": "t", "a": 2, "o": {}}));
        let m = compare(Some(&e), Some(&missing), &opts(Level::Schema));
        let ptrs: Vec<_> = m.iter().map(|m| m.pointer.as_str()).collect();
        assert_eq!(ptrs, ["/payload/o/k", "/payload/s"]);
        let retyped = resp(
            "SUCCESS",
            json!({"@type": "t", "a": "2", "s": "y", "o": {"k": 1}}),
        );
        let m = compare(Some(&e), Some(&retyped), &opts(Level::Schema));
        assert_eq!(m.len(), 2);
        assert!(
            m[0].message.contains("expected number, got string"),
            "{m:?}"
        );
    }

    #[test]
    fn arrays_compare_by_element_schema() {
        // `b` is only in one recorded element: optional.
        let e = resp("SUCCESS", json!({"l": [{"a": 1, "b": 2}, {"a": 3}]}));
        let a = resp(
            "SUCCESS",
            json!({"l": [{"a": 1}, {"a": 5, "c": 1}, {"a": 9, "b": 1}]}),
        );
        assert!(compare(Some(&e), Some(&a), &opts(Level::Schema)).is_empty());
        let bad = resp("SUCCESS", json!({"l": [{"b": 1}, {"b": 2}]}));
        let m = compare(Some(&e), Some(&bad), &opts(Level::Schema));
        assert_eq!(m.len(), 1, "{m:?}");
        assert_eq!(m[0].pointer, "/payload/l/*/a");
        // Empty arrays on either side are compatible.
        let empty = resp("SUCCESS", json!({"l": []}));
        assert!(compare(Some(&e), Some(&empty), &opts(Level::Schema)).is_empty());
        assert!(compare(Some(&empty), Some(&a), &opts(Level::Schema)).is_empty());
    }

    #[test]
    fn id_keyed_maps_compare_by_value_schema() {
        let e = resp(
            "SUCCESS",
            json!({"m": {"dev00000000": {"x": 1}, "dev00000001": {"x": 2}}}),
        );
        let a = resp("SUCCESS", json!({"m": {"dev00000007": {"x": 3, "y": 0}}}));
        assert!(compare(Some(&e), Some(&a), &opts(Level::Schema)).is_empty());
        let bad = resp("SUCCESS", json!({"m": {"dev00000007": {"x": "3"}}}));
        let m = compare(Some(&e), Some(&bad), &opts(Level::Schema));
        assert_eq!(m[0].pointer, "/payload/m/*/x");
        // Explicit maps for keys that do not look like ids.
        let e = resp("SUCCESS", json!({"m": {"foo": 1}}));
        let a = resp("SUCCESS", json!({"m": {"bar": 2}}));
        assert_eq!(compare(Some(&e), Some(&a), &opts(Level::Schema)).len(), 1);
        let o = CompareOptions {
            level: Some(Level::Schema),
            maps: vec!["/payload/m".into()],
            ..Default::default()
        };
        assert!(compare(Some(&e), Some(&a), &o).is_empty());
    }

    #[test]
    fn value_level_uses_pointers_and_wildcards() {
        let e = resp(
            "SUCCESS",
            json!({"dpi": {"min": 100, "max": 25600}, "rates": [1000, 500], "name": "x"}),
        );
        let a = resp(
            "SUCCESS",
            json!({"dpi": {"min": 100.0, "max": 16000}, "rates": [1000, 500], "name": "y"}),
        );
        let o = CompareOptions {
            level: Some(Level::Value),
            values: vec!["/payload/dpi/*".into(), "/payload/rates".into()],
            ..Default::default()
        };
        let m = compare(Some(&e), Some(&a), &o);
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].pointer, "/payload/dpi/max");
        // Not checked below the value level.
        assert!(compare(Some(&e), Some(&a), &opts(Level::Schema)).is_empty());
    }

    #[test]
    fn ignored_pointers() {
        let e = resp("SUCCESS", json!({"t": "2025", "l": [{"ts": 1, "a": 1}]}));
        let a = resp("SUCCESS", json!({"l": [{"a": 1}]}));
        let o = CompareOptions {
            level: Some(Level::Value),
            values: vec!["/payload".into()],
            ignore: vec!["/payload/t".into(), "/payload/l/*/ts".into()],
            ..Default::default()
        };
        assert!(
            compare(Some(&e), Some(&a), &o).is_empty(),
            "{:?}",
            compare(Some(&e), Some(&a), &o)
        );
    }

    #[test]
    fn unions_and_nulls() {
        let e = resp("SUCCESS", json!({"l": [1, "a", null]}));
        let a = resp("SUCCESS", json!({"l": ["b", 2]}));
        assert!(compare(Some(&e), Some(&a), &opts(Level::Schema)).is_empty());
        let a = resp("SUCCESS", json!({"l": [true]}));
        assert_eq!(compare(Some(&e), Some(&a), &opts(Level::Schema)).len(), 1);
    }

    #[test]
    fn id_like_keys() {
        for k in [
            "dev00000000",
            "12",
            "123e4567-e89b-12d3-a456-426614174000",
            "{123e4567-e89b-12d3-a456-426614174000}",
            "CAMERA.streamcam.1.ABCD0001:CROP_SETTINGS",
            "MOUSE.g502_hero.0.100000001",
        ] {
            assert!(is_id_like(k), "{k}");
        }
        for k in ["deviceInfos", "ZONE_PRIMARY", "dev", "a.b.c"] {
            assert!(!is_id_like(k), "{k}");
        }
    }

    #[test]
    fn resolve_and_strip() {
        let v = json!({"a": [{"b": 1}, {"b": 2}], "c~/": 3});
        let r = resolve(&v, "/a/*/b");
        assert_eq!(
            r.iter().map(|(p, _)| p.as_str()).collect::<Vec<_>>(),
            ["/a/0/b", "/a/1/b"]
        );
        assert_eq!(resolve(&v, "/c~0~1")[0].1, &json!(3));
        assert_eq!(
            strip(&v, &["/a/*/b".into()]),
            json!({"a": [{}, {}], "c~/": 3})
        );
        assert!(pointer_matches("/payload/*/x", "/payload/*/x"));
        assert!(!pointer_matches("/payload/x", "/payload/*/x"));
    }
}
