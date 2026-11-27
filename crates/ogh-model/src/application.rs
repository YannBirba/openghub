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

/// Sets (`Some`) or removes (`None`) the colour of the command category
/// `tag` in `colors`, as G HUB's renderer edits `categoryColors`: the entry
/// of `tag` is dropped, then appended again when a colour is given.
pub fn set_category_color(colors: &mut Vec<CategoryColor>, tag: &str, hex: Option<&str>) {
    colors.retain(|c| c.tag != tag);
    if let Some(hex) = hex.filter(|h| !h.is_empty()) {
        colors.push(CategoryColor { tag: tag.to_owned(), hex: hex.to_ascii_lowercase() });
    }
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

    /// Colour (`#rrggbb`) of the command category `tag` (F-ASG-24).
    pub fn category_color(&self, tag: &str) -> Option<&str> {
        self.category_colors.iter().find(|c| c.tag == tag).map(|c| c.hex.as_str())
    }

    /// Sets (`Some`) or removes (`None`) the colour of the command category
    /// `tag` (see [`set_category_color`]).
    pub fn set_category_color(&mut self, tag: &str, hex: Option<&str>) {
        set_category_color(&mut self.category_colors, tag, hex);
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

#[cfg(test)]
mod tests {
    use super::{Application, CategoryColor};

    /// F-ASG-24: one entry per category; `None` removes it.
    #[test]
    fn category_colors_are_replaced_and_removed() {
        let mut app: Application =
            serde_json::from_value(serde_json::json!({"categoryColors": [{"tag": "Combat", "hex": "#ff0000"}]})).unwrap();
        assert_eq!(app.category_color("Combat"), Some("#ff0000"));
        app.set_category_color("Combat", Some("#00FF00"));
        app.set_category_color("Build", Some("#0000ff"));
        assert_eq!(
            app.category_colors,
            vec![
                CategoryColor { tag: "Combat".into(), hex: "#00ff00".into() },
                CategoryColor { tag: "Build".into(), hex: "#0000ff".into() },
            ]
        );
        app.set_category_color("Combat", None);
        assert_eq!(app.category_color("Combat"), None);
        assert_eq!(serde_json::to_value(&app).unwrap()["categoryColors"], serde_json::json!([{"tag": "Build", "hex": "#0000ff"}]));
    }
}
