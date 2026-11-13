//! `google.protobuf.Any`-style payload wrapper.
//!
//! Every payload produced by the agent is a protobuf message serialised as
//! proto3 JSON with an extra `"@type"` member holding its type URL, e.g.
//! `"type.googleapis.com/logi.protocol.profiles.ProfileId"`.

use std::fmt;

use serde::de::{DeserializeOwned, Error as _};
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::ProtocolError;

/// Prefix shared by every type URL.
pub const TYPE_URL_PREFIX: &str = "type.googleapis.com/";
/// Protobuf package root of the G HUB messages.
pub const LOGI_PROTOCOL_PREFIX: &str = "logi.protocol.";

/// A parsed type URL `type.googleapis.com/logi.protocol.<package>.<Message>`.
///
/// `message` can be a nested name such as `Device.Info.List`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TypeUrl {
    /// Protobuf package below `logi.protocol` (e.g. `devices`).
    pub package: String,
    /// Message name, possibly nested (e.g. `Device.Info.List`).
    pub message: String,
}

impl TypeUrl {
    /// Builds a `logi.protocol` type URL.
    pub fn logi(package: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            package: package.into(),
            message: message.into(),
        }
    }

    /// Parses a full type URL. Returns `None` if it is not a `logi.protocol` URL
    /// with at least a package and a message name.
    pub fn parse(url: &str) -> Option<Self> {
        let full = url.strip_prefix(TYPE_URL_PREFIX).unwrap_or(url);
        let rest = full.strip_prefix(LOGI_PROTOCOL_PREFIX)?;
        let (package, message) = rest.split_once('.')?;
        if package.is_empty() || message.is_empty() {
            return None;
        }
        Some(Self::logi(package, message))
    }
}

impl fmt::Display for TypeUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{TYPE_URL_PREFIX}{LOGI_PROTOCOL_PREFIX}{}.{}",
            self.package, self.message
        )
    }
}

/// A JSON payload carrying its protobuf type URL in `"@type"`.
///
/// The remaining members are kept untouched in [`AnyPayload::fields`], so a
/// payload of a type unknown to Open G HUB still round-trips byte-for-byte
/// (modulo member order, `@type` always being written first).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AnyPayload {
    /// Full type URL, empty when the payload had no `@type` (common in requests).
    pub type_url: String,
    /// All other JSON members.
    pub fields: Map<String, Value>,
}

impl AnyPayload {
    /// Creates a payload from a type URL and its fields.
    pub fn new(type_url: impl Into<String>, fields: Map<String, Value>) -> Self {
        Self {
            type_url: type_url.into(),
            fields,
        }
    }

    /// Serialises `value` (which must serialise to a JSON object) and tags it.
    pub fn pack<T: Serialize>(type_url: &TypeUrl, value: &T) -> Result<Self, ProtocolError> {
        let fields = match serde_json::to_value(value)? {
            Value::Object(mut map) => {
                map.remove("@type");
                map
            }
            other => {
                return Err(ProtocolError::Json(serde_json::Error::custom(format!(
                    "payload must be a JSON object, got {other}"
                ))))
            }
        };
        Ok(Self::new(type_url.to_string(), fields))
    }

    /// Deserialises the fields into `T`, ignoring the type URL.
    pub fn unpack<T: DeserializeOwned>(&self) -> Result<T, ProtocolError> {
        Ok(serde_json::from_value(Value::Object(self.fields.clone()))?)
    }

    /// Deserialises into `T` after checking the type URL equals `expected`.
    pub fn unpack_as<T: DeserializeOwned>(&self, expected: &TypeUrl) -> Result<T, ProtocolError> {
        let expected = expected.to_string();
        if self.type_url != expected {
            return Err(ProtocolError::TypeMismatch {
                expected,
                found: self.type_url.clone(),
            });
        }
        self.unpack()
    }

    /// Parsed type URL, if it is a `logi.protocol` one.
    pub fn parsed_type(&self) -> Option<TypeUrl> {
        TypeUrl::parse(&self.type_url)
    }

    /// The payload as a plain JSON object, `@type` included when present.
    pub fn to_value(&self) -> Value {
        let mut map = Map::with_capacity(self.fields.len() + 1);
        if !self.type_url.is_empty() {
            map.insert("@type".into(), Value::String(self.type_url.clone()));
        }
        for (k, v) in &self.fields {
            map.insert(k.clone(), v.clone());
        }
        Value::Object(map)
    }
}

impl Serialize for AnyPayload {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let extra = usize::from(!self.type_url.is_empty());
        let mut map = serializer.serialize_map(Some(self.fields.len() + extra))?;
        if !self.type_url.is_empty() {
            map.serialize_entry("@type", &self.type_url)?;
        }
        for (k, v) in &self.fields {
            map.serialize_entry(k, v)?;
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for AnyPayload {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let mut fields = Map::<String, Value>::deserialize(deserializer)?;
        let type_url = match fields.remove("@type") {
            None => String::new(),
            Some(Value::String(s)) => s,
            Some(other) => {
                return Err(D::Error::custom(format!(
                    "`@type` must be a string, got {other}"
                )))
            }
        };
        Ok(Self { type_url, fields })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn type_url_parse_and_display() {
        let t =
            TypeUrl::parse("type.googleapis.com/logi.protocol.devices.Device.Info.List").unwrap();
        assert_eq!(t.package, "devices");
        assert_eq!(t.message, "Device.Info.List");
        assert_eq!(
            t.to_string(),
            "type.googleapis.com/logi.protocol.devices.Device.Info.List"
        );
        assert!(TypeUrl::parse("type.googleapis.com/google.protobuf.Empty").is_none());
        assert!(TypeUrl::parse("type.googleapis.com/logi.protocol.devices").is_none());
    }

    #[test]
    fn any_keeps_type_and_fields() {
        let v =
            json!({"@type": "type.googleapis.com/logi.protocol.profiles.ProfileId", "id": "abc"});
        let any: AnyPayload = serde_json::from_value(v.clone()).unwrap();
        assert_eq!(any.parsed_type().unwrap().message, "ProfileId");
        assert_eq!(any.fields["id"], "abc");
        assert_eq!(serde_json::to_value(&any).unwrap(), v);
        assert_eq!(any.to_value(), v);
        let s = serde_json::to_string(&any).unwrap();
        assert!(s.starts_with("{\"@type\""), "{s}");
    }

    #[test]
    fn pack_unpack_typed() {
        #[derive(Serialize, Deserialize, PartialEq, Debug)]
        struct ProfileId {
            id: String,
        }
        let url = TypeUrl::logi("profiles", "ProfileId");
        let any = AnyPayload::pack(&url, &ProfileId { id: "x".into() }).unwrap();
        let back: ProfileId = any.unpack_as(&url).unwrap();
        assert_eq!(back, ProfileId { id: "x".into() });
        let other = TypeUrl::logi("profiles", "Profiles");
        assert!(matches!(
            any.unpack_as::<ProfileId>(&other),
            Err(ProtocolError::TypeMismatch { .. })
        ));
        assert!(AnyPayload::pack(&url, &3).is_err());
    }

    #[test]
    fn untyped_payload_has_no_type_member() {
        let any: AnyPayload = serde_json::from_value(json!({"id": "1"})).unwrap();
        assert!(any.type_url.is_empty());
        assert_eq!(serde_json::to_value(&any).unwrap(), json!({"id": "1"}));
        assert!(serde_json::from_value::<AnyPayload>(json!({"@type": 3})).is_err());
    }
}
