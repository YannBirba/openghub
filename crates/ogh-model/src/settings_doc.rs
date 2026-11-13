//! The document persisted by G HUB in `settings.db` (`data.file`).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::application::Applications;
use crate::card::CardCollection;
use crate::profile::{PersistentFeatures, Profiles};
use crate::sparse::to_sparse;

/// Top-level key of the applications collection.
pub const KEY_APPLICATIONS: &str = "applications";
/// Top-level key of the cards collection.
pub const KEY_CARDS: &str = "cards";
/// Top-level key of the profiles collection.
pub const KEY_PROFILES: &str = "profiles";
/// Top-level key of the persistent features.
pub const KEY_PERSISTENT_FEATURES: &str = "persistent_features";

/// G HUB's single JSON settings document.
///
/// Top-level keys are "paths" (`applications`, `cards`, `profiles`,
/// `persistent_features`, `language`, `devices/known`,
/// `/uvc/<signature>/deep/settings`…). The four entity collections are
/// typed; every other key is kept verbatim in `other`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GhubSettingsDocument {
    /// Applications.
    pub applications: Applications,
    /// Cards (user cards only: built-ins are generated).
    pub cards: CardCollection,
    /// Profiles.
    pub profiles: Profiles,
    /// Persistent features.
    pub persistent_features: PersistentFeatures,
    /// All other keys.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

impl GhubSettingsDocument {
    /// Parses the JSON text stored in `data.file`.
    pub fn from_json(text: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(text)
    }

    /// Serialises in G HUB's stored (sparse) form.
    pub fn to_ghub_value(&self) -> Result<Value, serde_json::Error> {
        let mut map = self.other.clone();
        map.insert(
            KEY_APPLICATIONS.into(),
            to_sparse(&serde_json::to_value(&self.applications)?),
        );
        let mut cards = to_sparse(&serde_json::to_value(&self.cards)?);
        if let Value::Object(c) = &mut cards {
            c.remove("filter");
        }
        map.insert(KEY_CARDS.into(), cards);
        map.insert(
            KEY_PROFILES.into(),
            to_sparse(&serde_json::to_value(&self.profiles)?),
        );
        map.insert(
            KEY_PERSISTENT_FEATURES.into(),
            to_sparse(&serde_json::to_value(&self.persistent_features)?),
        );
        Ok(Value::Object(map))
    }
}
