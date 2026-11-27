//! Lua scripts (F-PRO-16): the script library and the script of each
//! profile, with the routes of G HUB's renderer:
//!
//! * `GET /scripts` → `{scripts: [{scriptId, name, description}]}`;
//! * `GET|SET /script/new {name?}` → the new script;
//! * `SET /script/delete {scriptId}` (profiles using it lose it);
//! * `SET /script/name {scriptId, name}`, `/script/description {scriptId,
//!   description}`, `/script/duplicate {scriptId}`;
//! * `GET /script/editor/content {scriptId}` → `{scriptId, content}`,
//!   `SET` with `content` saves it;
//! * `SET /profile/script_id {id | profileId, scriptId}` (empty: none).
//!
//! HYPOTHESIS: the answer shapes (not observed on G HUB's agent) and the
//! name of a new script. Scripts are kept in Open G HUB's settings
//! (`ogh/scripts`); G HUB keeps them as files in `LGHUB\scripts`.

use ogh_protocol::{AnyPayload, Request, TypeUrl, Verb};
use serde::{Deserialize, Serialize};

use crate::agent::Inner;
use crate::api::{new_id, pack, payload_or_default};
use crate::error::{ApiError, ApiResult};

/// Settings key of the script library.
const SCRIPTS: &str = "ogh/scripts";
/// Broadcast path of the library.
pub(crate) const PATH_SCRIPTS: &str = "/scripts";
/// Longest script name (characters): G HUB's script editor limit.
pub(crate) const NAME_MAX: usize = 100;
/// Longest script description (characters): G HUB's limit.
pub(crate) const DESCRIPTION_MAX: usize = 1000;

/// Template of a new script (G-series Lua API: one entry point).
pub(crate) const NEW_SCRIPT: &str = concat!(
    "-- Runs while its profile is active.\n",
    "function OnEvent(event, arg)\n",
    "    OutputLogMessage(\"event = %s, arg = %s\\n\", event, arg)\n",
    "end\n",
);

/// One script.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct Script {
    pub script_id: String,
    pub name: String,
    pub description: String,
    /// Lua source (not listed by `GET /scripts`).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub content: String,
}

/// The library.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct Scripts {
    pub scripts: Vec<Script>,
}

impl Scripts {
    fn get_mut(&mut self, id: &str) -> ApiResult<&mut Script> {
        self.scripts
            .iter_mut()
            .find(|s| s.script_id == id)
            .ok_or_else(|| ApiError::not_found(format!("script '{id}' not found")))
    }

    /// `base`, or `base 2`, `base 3`… so that names stay distinct.
    fn free_name(&self, base: &str) -> String {
        let taken = |n: &str| self.scripts.iter().any(|s| s.name == n);
        if !taken(base) {
            return base.to_owned();
        }
        (2..).map(|i| format!("{base} {i}")).find(|n| !taken(n)).unwrap_or_default()
    }

    /// The listing (no sources).
    fn listing(&self) -> Self {
        Self {
            scripts: self.scripts.iter().map(|s| Script { content: String::new(), ..s.clone() }).collect(),
        }
    }
}

/// Script operations (one per route).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Op {
    List,
    New,
    Delete,
    Name,
    Description,
    Duplicate,
    Content,
    ProfileScript,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct ScriptRequest {
    script_id: String,
    name: Option<String>,
    description: Option<String>,
    content: Option<String>,
    /// `/profile/script_id`: the profile (`id` or `profileId`).
    id: String,
    profile_id: String,
}

fn url(message: &str) -> TypeUrl {
    TypeUrl::logi("scripting", message)
}

fn checked_name(name: &str) -> ApiResult<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(ApiError::invalid_arg("script name is empty"));
    }
    if name.chars().count() > NAME_MAX {
        return Err(ApiError::invalid_arg(format!("script name longer than {NAME_MAX} characters")));
    }
    Ok(name.to_owned())
}

/// F-LUA-05: the Lua API documentation, built in (the UI's editor shows
/// the same file).
pub(crate) const API_DOC: &str = include_str!("../../../docs/lua-api.md");
/// File name of the documentation written for `/script/documentation`.
pub(crate) const API_DOC_FILE: &str = "lua-api.md";

/// Writes the documentation into `dir` (unless already there, unchanged)
/// and returns its path.
pub(crate) fn write_api_doc(dir: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
    let path = dir.join(API_DOC_FILE);
    if std::fs::read_to_string(&path).ok().as_deref() != Some(API_DOC) {
        std::fs::create_dir_all(dir)?;
        let tmp = dir.join(format!("{API_DOC_FILE}.{}.tmp", std::process::id()));
        std::fs::write(&tmp, API_DOC)?;
        std::fs::rename(&tmp, &path)?;
    }
    Ok(path)
}

impl Inner {
    /// `GET /script/documentation {language}`: G HUB's renderer opens the
    /// `localPath` it answers. The documentation is written next to the
    /// settings (`docs/`), or in the temporary folder when they are not
    /// on disk. HYPOTHESIS: one documentation whatever `language` (ours
    /// is in French); G HUB's other answer members are not observed.
    pub(crate) fn script_documentation(&self) -> ApiResult<Option<AnyPayload>> {
        let dir = self
            .db
            .with_store(|s| s.path())
            .and_then(|p| p.parent().map(|d| d.join("docs")))
            .unwrap_or_else(|| std::env::temp_dir().join("open-g-hub"));
        let path = write_api_doc(&dir).map_err(|e| ApiError::runtime(format!("documentation not written: {e}")))?;
        pack(url("Documentation"), &serde_json::json!({ "localPath": path.display().to_string() }))
    }

    /// The library as stored.
    pub(crate) fn scripts(&self) -> Scripts {
        self.db.read(|c| c.setting(SCRIPTS)).unwrap_or_default()
    }

    /// Lua source of `script_id`, if it exists.
    pub(crate) fn script_source(&self, script_id: &str) -> Option<String> {
        self.scripts().scripts.into_iter().find(|s| s.script_id == script_id).map(|s| s.content)
    }

    pub(crate) fn script_route(&self, op: Op, req: &Request) -> ApiResult<Option<AnyPayload>> {
        let r: ScriptRequest = payload_or_default(req)?;
        let write = req.verb == Verb::Set || op == Op::New;
        if op == Op::List || (op == Op::Content && req.verb == Verb::Get) {
            let lib = self.scripts();
            return match op {
                Op::List => pack(url("Scripts"), &lib.listing()),
                _ => {
                    let s = lib
                        .scripts
                        .into_iter()
                        .find(|s| s.script_id == r.script_id)
                        .ok_or_else(|| ApiError::not_found(format!("script '{}' not found", r.script_id)))?;
                    pack(url("Script"), &s)
                }
            };
        }
        if !write {
            return Err(ApiError::invalid_arg("unsupported verb"));
        }
        if op == Op::ProfileScript {
            return self.set_profile_script(r);
        }
        let out = self.db.write(|c| -> ApiResult<Script> {
            let mut lib: Scripts = c.setting(SCRIPTS).unwrap_or_default();
            let out = match op {
                Op::New => {
                    let name = match r.name.as_deref() {
                        Some(n) => lib.free_name(&checked_name(n)?),
                        None => lib.free_name("Script"),
                    };
                    let s = Script {
                        script_id: new_id(),
                        name,
                        description: r.description.unwrap_or_default(),
                        content: r.content.unwrap_or_else(|| NEW_SCRIPT.to_owned()),
                    };
                    lib.scripts.push(s.clone());
                    s
                }
                Op::Delete => {
                    let s = lib.get_mut(&r.script_id)?.clone();
                    lib.scripts.retain(|x| x.script_id != r.script_id);
                    let users: Vec<String> = c
                        .profiles
                        .iter()
                        .filter(|p| p.script_id == r.script_id)
                        .map(|p| p.id.clone())
                        .collect();
                    for id in users {
                        if let Some(p) = c.profile_mut(&id) {
                            p.script_id.clear();
                        }
                    }
                    s
                }
                Op::Name => {
                    let name = checked_name(r.name.as_deref().unwrap_or_default())?;
                    let s = lib.get_mut(&r.script_id)?;
                    s.name = name;
                    s.clone()
                }
                Op::Description => {
                    let description = r.description.unwrap_or_default();
                    if description.chars().count() > DESCRIPTION_MAX {
                        return Err(ApiError::invalid_arg(format!(
                            "script description longer than {DESCRIPTION_MAX} characters"
                        )));
                    }
                    let s = lib.get_mut(&r.script_id)?;
                    s.description = description;
                    s.clone()
                }
                Op::Duplicate => {
                    let src = lib.get_mut(&r.script_id)?.clone();
                    let s = Script { script_id: new_id(), name: lib.free_name(&src.name), ..src };
                    lib.scripts.push(s.clone());
                    s
                }
                Op::Content => {
                    let content = r.content.ok_or_else(|| ApiError::invalid_arg("content missing"))?;
                    let s = lib.get_mut(&r.script_id)?;
                    s.content = content;
                    s.clone()
                }
                Op::List | Op::ProfileScript => unreachable!("handled above"),
            };
            c.set_setting(SCRIPTS, &lib)?;
            Ok(out)
        })?;
        self.publish(PATH_SCRIPTS, url("Scripts"), &self.scripts().listing());
        if op == Op::Delete {
            self.publish_profiles();
        }
        // An edited, renamed or deleted script of the active profile reloads.
        self.sync_script();
        pack(url("Script"), &out)
    }

    fn set_profile_script(&self, r: ScriptRequest) -> ApiResult<Option<AnyPayload>> {
        let profile_id = [r.profile_id, r.id].into_iter().find(|s| !s.is_empty()).unwrap_or_else(|| self.active_profile());
        if !r.script_id.is_empty() && self.script_source(&r.script_id).is_none() {
            return Err(ApiError::not_found(format!("script '{}' not found", r.script_id)));
        }
        let profile = self.db.write(|c| -> ApiResult<ogh_model::Profile> {
            let p = c
                .profile_mut(&profile_id)
                .ok_or_else(|| ApiError::not_found(format!("profile '{profile_id}' not found")))?;
            p.script_id.clone_from(&r.script_id);
            Ok(p.clone())
        })?;
        self.publish_profiles();
        self.sync_script();
        pack(crate::types::urls::profile(), &profile)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The template keeps its indentation and is valid G-series Lua.
    #[test]
    fn template_is_indented() {
        assert!(NEW_SCRIPT.contains("\n    OutputLogMessage(\"event = %s, arg = %s\\n\", event, arg)\n"));
    }

    #[test]
    fn names_stay_distinct() {
        let mut lib = Scripts::default();
        assert_eq!(lib.free_name("Script"), "Script");
        lib.scripts.push(Script { name: "Script".into(), ..Default::default() });
        lib.scripts.push(Script { name: "Script 2".into(), ..Default::default() });
        assert_eq!(lib.free_name("Script"), "Script 3");
        assert!(checked_name("  ").is_err());
        assert!(checked_name(&"x".repeat(NAME_MAX + 1)).is_err());
        assert_eq!(checked_name(" Rapid fire ").unwrap(), "Rapid fire");
        let listed = Scripts { scripts: vec![Script { content: "lua".into(), ..Default::default() }] }.listing();
        assert!(listed.scripts[0].content.is_empty(), "the listing has no source");
    }
}
