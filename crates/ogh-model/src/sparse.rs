//! Conversion of full proto3 JSON (API form) to the sparse stored form.
//!
//! G HUB persists its document with proto3 default values omitted, while the
//! API returns every field. Open G HUB types serialise the full form; this
//! module strips defaults to reproduce the stored form for export.

use serde_json::{Map, Value};

/// Members that are protobuf `map<…>` fields: omitted when empty (a present
/// but empty sub-*message* such as `"delay": {}` is kept).
///
/// HYPOTHESIS: list built from the captures; proto3 JSON drops empty maps but
/// keeps set sub-messages, and the two cannot be told apart from JSON alone.
pub const MAP_FIELDS: &[&str] = &[
    "parameters",
    "erroneousParameters",
    "devices",
    "layerRemappings",
    "infoMap",
    "fwEntities",
    "derivativeOverrides",
    "typeMap",
];

/// Scalar members with explicit presence (proto3 `optional`): kept even
/// when they hold the default value.
///
/// HYPOTHESIS: `reportRate.wirelessRate` is stored as `0` in `settings.db`
/// yet absent from some API cards, which only explicit presence explains.
pub const PRESENCE_FIELDS: &[&str] = &["wirelessRate"];

/// Name of the proto3 zero value of most G HUB enums.
///
/// HYPOTHESIS: `INVALID` is value 0 (sequence components carry
/// `"type": "INVALID"` in the API and no `type` in the stored form).
pub const ENUM_ZERO: &str = "INVALID";

fn is_default_scalar(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::Bool(b) => !b,
        Value::Number(n) => n.as_f64() == Some(0.0),
        Value::String(s) => s.is_empty() || s == ENUM_ZERO,
        Value::Array(a) => a.is_empty(),
        Value::Object(_) => false,
    }
}

/// Returns `value` with proto3 default members removed, recursively.
/// Array elements are kept (only their own members are stripped).
pub fn to_sparse(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut out = Map::new();
            for (k, v) in map {
                if is_default_scalar(v) && !(PRESENCE_FIELDS.contains(&k.as_str()) && !v.is_null())
                {
                    continue;
                }
                if MAP_FIELDS.contains(&k.as_str()) && v.as_object().is_some_and(Map::is_empty) {
                    continue;
                }
                out.insert(k.clone(), to_sparse(v));
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(to_sparse).collect()),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn strips_defaults_keeps_messages() {
        let full = json!({
            "id": "x", "name": "", "readOnly": false, "category": "",
            "macro": {"type": "SEQUENCE", "onboardable": true, "targetSignatures": [],
                "sequence": {"heldSequence": {"components": [], "interruptible": false},
                    "simpleSequence": {"components": [
                        {"delay": {"durationMs": 0}, "type": "INVALID", "name": ""},
                        {"keyboard": {"hidUsage": "4", "isDown": false, "displayName": "A"}, "type": "INVALID", "name": ""}
                    ]}},
                "action": {"parameters": {}, "erroneousParameters": {}, "actionId": "a"}}
        });
        let sparse = to_sparse(&full);
        assert_eq!(
            sparse,
            json!({
                "id": "x",
                "macro": {"type": "SEQUENCE", "onboardable": true,
                    "sequence": {"heldSequence": {},
                        "simpleSequence": {"components": [
                            {"delay": {}},
                            {"keyboard": {"hidUsage": "4", "displayName": "A"}}
                        ]}},
                    "action": {"actionId": "a"}}
            })
        );
        assert_eq!(to_sparse(&json!([0, ""])), json!([0, ""]));
    }
}
