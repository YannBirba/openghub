//! Applications (games and the special "Desktop" application).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Name (localisation key) of the special desktop application, whose
/// profile applies when no game-specific profile does.
pub const DESKTOP_APPLICATION_NAME: &str = "APPLICATION_NAME_DESKTOP";

/// A pre-mapped game command (`commands[]`), pointing to a card.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ApplicationCommand {
    /// Display name.
    pub name: String,
    /// Category (matches a [`CategoryColor::tag`]).
    pub category: String,
    /// Card executed by the command.
    pub card_id: String,
}

/// Colour of a command category.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CategoryColor {
    /// Category name.
    pub tag: String,
    /// `#rrggbb`.
    pub hex: String,
}

/// An application known to G HUB.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Application {
    /// UUID (identical to `database_id` in captures).
    pub application_id: String,
    /// Catalogue id.
    pub database_id: String,
    /// Name or localisation key.
    pub name: String,
    /// macOS bundle id.
    pub bundle_id: String,
    /// Catalogue version.
    pub version: u32,
    /// Install time.
    pub install_time: String,
    /// Last run (`YYYYMMDDTHHMMSS.micro`).
    pub last_run_time: String,
    /// Detected install path.
    pub application_path: String,
    /// Detected install folder.
    pub application_folder: String,
    /// Poster.
    pub poster: String,
    /// Background.
    pub background: String,
    /// Theme music.
    pub theme_music: String,
    /// Running process id (0 when not running).
    pub process_id: u32,
    /// Session id.
    pub session_id: u32,
    /// Command line.
    pub command_line: String,
    /// Pre-mapped commands.
    pub commands: Vec<ApplicationCommand>,
    /// Category colours.
    pub category_colors: Vec<CategoryColor>,
    /// Added by the user.
    pub is_custom: bool,
    /// Poster URL (served by the agent).
    pub poster_url: String,
    /// Title position on the poster.
    pub poster_title_position: String,
    /// Disabled by the user (no automatic profile switch).
    pub is_disabled: bool,
    /// Detected as installed.
    pub is_installed: bool,
    /// Executables watched for automatic profile switching.
    pub user_paths: Vec<String>,
    /// Custom poster path.
    pub poster_path: String,
    /// Unknown members.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Application {
    /// `true` for the special desktop application.
    pub fn is_desktop(&self) -> bool {
        self.name == DESKTOP_APPLICATION_NAME
    }

    /// Effective id: `applicationId`, else `databaseId`.
    pub fn id(&self) -> &str {
        if self.application_id.is_empty() {
            &self.database_id
        } else {
            &self.application_id
        }
    }
}

/// `applications.Applications` payload (and stored `applications` document).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Applications {
    /// Applications.
    pub applications: Vec<Application>,
}

impl Applications {
    /// The desktop application.
    pub fn desktop(&self) -> Option<&Application> {
        self.applications.iter().find(|a| a.is_desktop())
    }

    /// Application by id.
    pub fn get(&self, id: &str) -> Option<&Application> {
        self.applications.iter().find(|a| a.id() == id)
    }
}
