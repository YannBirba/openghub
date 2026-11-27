//! Release notes of Open G HUB (F-UPD-04), G HUB's `/resources/release_notes`
//! as its renderer uses it: `GET` answers `{content, seen}` (the renderer
//! keeps `content` and opens its `/release_notes` screen while `seen` is
//! false), `SET {seen: true}` marks them read and answers `{seen}`.
//!
//! The notes are the section of `CHANGELOG.md` (built into the binary) for
//! the running version; nothing is downloaded. "Seen" means the last
//! version whose notes were read, kept in the settings, is this one: the
//! screen shows once after each update (on the first start, the UI
//! marks them read when its onboarding ends, without showing them).
//!
//! HYPOTHESIS: G HUB's answer type and its other members are not observed;
//! `version` is ours.

use ogh_protocol::{AnyPayload, Broadcast, Request, TypeUrl, Verb};
use serde_json::json;

use crate::agent::Inner;
use crate::api::pack;
use crate::error::{ApiError, ApiResult};

/// The change log, built in.
pub(crate) const CHANGELOG: &str = include_str!("../../../CHANGELOG.md");
/// Settings key of the last version whose notes were read.
pub(crate) const SEEN_KEY: &str = "release_notes_seen_version";
/// This build's version.
pub(crate) const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Body of the `## <version>` section of `changelog` (without its title,
/// trimmed); empty when the version has no section.
pub(crate) fn section(changelog: &str, version: &str) -> String {
    let mut out = Vec::new();
    let mut inside = false;
    for line in changelog.lines() {
        if let Some(title) = line.strip_prefix("## ") {
            if inside {
                break;
            }
            inside = title.trim().trim_start_matches('v') == version;
            continue;
        }
        if inside {
            out.push(line);
        }
    }
    out.join("\n").trim().to_owned()
}

fn url() -> TypeUrl {
    TypeUrl::logi("resources", "Release.Notes")
}

#[derive(Debug, Default, serde::Deserialize)]
#[serde(default)]
struct Seen {
    seen: Option<bool>,
}

impl Inner {
    /// `true` when this version's notes were read.
    pub(crate) fn release_notes_seen(&self) -> bool {
        self.db.read(|c| c.setting::<String>(SEEN_KEY)).as_deref() == Some(VERSION)
    }

    /// `GET / SET /resources/release_notes`.
    pub(crate) fn release_notes(&self, req: &Request) -> ApiResult<Option<AnyPayload>> {
        if req.verb == Verb::Set {
            let Seen { seen } = crate::api::payload(req)?;
            let seen = seen.ok_or_else(ApiError::wrong_payload)?;
            // Unread again: the screen shows at the next start.
            let v = if seen { json!(VERSION) } else { json!("") };
            self.db.write(|c| c.set_setting_value(SEEN_KEY, v));
            let out = AnyPayload::pack(&url(), &json!({"seen": seen}))?;
            self.bus.publish(Broadcast::new(req.path.clone(), Some(out)));
        }
        pack(
            url(),
            &json!({
                "content": section(CHANGELOG, VERSION),
                "seen": self.release_notes_seen(),
                "version": VERSION,
            }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{section, CHANGELOG, VERSION};

    #[test]
    fn the_running_version_has_notes() {
        let notes = section(CHANGELOG, VERSION);
        assert!(notes.lines().filter(|l| l.starts_with("- ")).count() >= 5, "{notes}");
    }

    #[test]
    fn one_section_only() {
        let log = "# Notes\n\n## 0.2.0\n\n- new\n\n## v0.1.0\n\n- old\n";
        assert_eq!(section(log, "0.2.0"), "- new");
        assert_eq!(section(log, "0.1.0"), "- old");
        assert_eq!(section(log, "9.9.9"), "");
    }
}
