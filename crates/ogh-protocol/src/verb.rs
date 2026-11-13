//! Protocol verbs.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Verb of a request or server message.
///
/// The set is the one observed in the G HUB renderer (`GET, SET, REMOVE,
/// SUBSCRIBE, UNSUBSCRIBE, BROADCAST`) plus `OPTIONS`, which the agent emits on
/// `/` right after a client connects. Unknown verbs are preserved verbatim so
/// that a message can always be re-serialised unchanged.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Verb {
    /// Read a resource.
    Get,
    /// Create or update a resource / trigger an action.
    Set,
    /// Delete a resource.
    Remove,
    /// Subscribe to broadcasts on a path.
    Subscribe,
    /// Cancel a subscription.
    Unsubscribe,
    /// Server-initiated notification.
    Broadcast,
    /// Greeting sent by the agent on connection (`path = "/"`).
    Options,
    /// Any other verb, kept as-is.
    Unknown(String),
}

impl Verb {
    /// Wire representation of the verb.
    pub fn as_str(&self) -> &str {
        match self {
            Verb::Get => "GET",
            Verb::Set => "SET",
            Verb::Remove => "REMOVE",
            Verb::Subscribe => "SUBSCRIBE",
            Verb::Unsubscribe => "UNSUBSCRIBE",
            Verb::Broadcast => "BROADCAST",
            Verb::Options => "OPTIONS",
            Verb::Unknown(s) => s,
        }
    }

    /// Parses a wire verb; never fails (unknown values become [`Verb::Unknown`]).
    pub fn parse(s: &str) -> Self {
        match s {
            "GET" => Verb::Get,
            "SET" => Verb::Set,
            "REMOVE" => Verb::Remove,
            "SUBSCRIBE" => Verb::Subscribe,
            "UNSUBSCRIBE" => Verb::Unsubscribe,
            "BROADCAST" => Verb::Broadcast,
            "OPTIONS" => Verb::Options,
            other => Verb::Unknown(other.to_owned()),
        }
    }
}

impl fmt::Display for Verb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Verb {
    type Err = std::convert::Infallible;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(Verb::parse(s))
    }
}

impl Serialize for Verb {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for Verb {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Ok(Verb::parse(&s))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_verbs_round_trip() {
        for v in [
            Verb::Get,
            Verb::Set,
            Verb::Remove,
            Verb::Subscribe,
            Verb::Unsubscribe,
            Verb::Broadcast,
            Verb::Options,
        ] {
            let json = serde_json::to_string(&v).unwrap();
            assert_eq!(serde_json::from_str::<Verb>(&json).unwrap(), v);
        }
    }

    #[test]
    fn unknown_verb_is_preserved() {
        let v: Verb = serde_json::from_str("\"PATCH\"").unwrap();
        assert_eq!(v, Verb::Unknown("PATCH".into()));
        assert_eq!(serde_json::to_string(&v).unwrap(), "\"PATCH\"");
    }
}
