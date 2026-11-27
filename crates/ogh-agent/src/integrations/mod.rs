//! F-INT-01 / F-INT-02 / F-INT-05: Open G HUB's local integrations, listed
//! and configured with G HUB's integration API (renderer `app.asar`, agent
//! `lghub_agent.exe`, conformance corpus `get__api__v1__integrations`):
//!
//! * `GET /api/v1/integrations` (also subscribed) → `integrations.
//!   Integrations {integrations: [Integration]}`; each `Integration` has
//!   `guid, name, author, description, enabled, isOfficial, isGame,
//!   launchType (MANUAL, ON_STARTUP, ON_FOCUS), supportedApplicationIds,
//!   individualApplicationPreferences, hasInstallation, installationMessage,
//!   downloadMessage, downloadUrl, pluginPath, iconUrl` and one SDK entry:
//!   `actionSdk {enabled, instantiatedOnce, actions[{name, actionId,
//!   actionIcon, parameters[{parameterId, errorMessage, assignmentMessage,
//!   parameterType, listSelection[{value, displayName, parameters}],
//!   parameters}]}]}` or `ledSdk {enabled, instantiatedOnce,
//!   configOptions[ConfigOption]}`.
//! * `SET /api/v1/integration/install` `Install {guid, customTags
//!   {plugin_path}}`, `…/enable` `EnabledStatus {guid, enabled,
//!   applicationId, sdkType}` (sdk types `LIGHTING, LCD, ACTION, WHEEL`;
//!   none: the whole integration), `…/launch_type` `LaunchStatus {guid,
//!   launchType}`, `…/config_option` `SpecificConfigOption {guid,
//!   fullKeyPath, configOption, sdkType}`.
//!
//! Only Open G HUB's two integrations are listed, with G HUB's guids (so
//! action cards imported from G HUB keep working): OBS ([`obs`]) and
//! Counter-Strike ([`gsi`], lighting in [`game_fx`]). Nothing is downloaded
//! and nothing leaves the machine. No applet runs: `targetApplication` and
//! the icons of G HUB's local web server are absent.
//!
//! HYPOTHESES: the answers of the SETs (G HUB's are not observed; here the
//! updated `Integration`, and the list broadcast on `/api/v1/integrations`);
//! `enabled` without `sdkType` switches the whole integration,
//! `applicationId` is only kept; OBS's connection options (`connection/
//! {port, password}` under `actionSdk.configOptions`) and Counter-Strike's
//! port (`gsi/port`) are Open G HUB's (G HUB's applets have none); the
//! launch type only matters for OBS (`ON_STARTUP`: connection kept).

pub(crate) mod digest;
pub(crate) mod game_fx;
pub(crate) mod gsi;
pub(crate) mod obs;

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::Duration;

use ogh_model::macros::ActionMacro;
use ogh_protocol::{AnyPayload, Request, TypeUrl};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::agent::Inner;
use crate::api::{pack, payload};
use crate::db::lock;
use crate::error::{ApiError, ApiResult};

/// G HUB's guid of its OBS integration.
pub const OBS_GUID: &str = "ae67192054b1d99f";
/// G HUB's guid of its CS:GO integration.
pub const CS_GUID: &str = "d80729d7af63b9e";
/// G HUB's application id of the desktop (OBS's supported application).
const DESKTOP_APP_ID: &str = "420fd454-0c36-499d-bde4-146823b16147";
/// G HUB's application id of CS:GO.
const CS_APP_ID: &str = "ca572e6a-c76d-4e34-bd64-3665c0d0b0c1";
/// Settings key of the integrations' state.
pub(crate) const KEY: &str = "integrations";
/// Path of the list.
pub(crate) const PATH: &str = "/api/v1/integrations";
/// Longest wait for OBS's scenes when the list is read.
const LIST_WAIT: Duration = Duration::from_millis(500);

/// `(template, verbs)`, same letters as the main route table.
pub(crate) const ROUTES: &[(&str, &str)] = &[
    (PATH, "GU"),
    ("/api/v1/integration/install", "SP"),
    ("/api/v1/integration/enable", "SP"),
    ("/api/v1/integration/launch_type", "SP"),
    ("/api/v1/integration/config_option", "SP"),
];

/// SDK of an integration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sdk {
    /// `actionSdk`, sdk type `ACTION`.
    Action,
    /// `ledSdk`, sdk type `LIGHTING`.
    Led,
}

impl Sdk {
    fn type_name(self) -> &'static str {
        match self {
            Self::Action => "ACTION",
            Self::Led => "LIGHTING",
        }
    }
}

/// Kind and default of an option.
#[derive(Debug, Clone, Copy)]
enum Kind {
    Color([u8; 3]),
    Bool(bool),
    Int { default: i64, min: i64, max: i64 },
    Text,
}

struct Opt {
    label: &'static str,
    key: &'static str,
    kind: Kind,
}

struct Group {
    label: &'static str,
    key: &'static str,
    opts: &'static [Opt],
}

const fn opt(label: &'static str, key: &'static str, kind: Kind) -> Opt {
    Opt { label, key, kind }
}

/// An integration of Open G HUB.
struct Def {
    guid: &'static str,
    name: &'static str,
    description: &'static str,
    app_id: &'static str,
    launch_type: &'static str,
    has_installation: bool,
    installation_message: &'static str,
    download_message: &'static str,
    download_url: &'static str,
    sdk: Sdk,
    groups: &'static [Group],
}

/// Port option of both integrations (range of a TCP port).
const fn port(default: u16) -> Kind {
    Kind::Int { default: default as i64, min: 1, max: 65535 }
}

const OBS_GROUPS: &[Group] = &[Group {
    label: "Connection",
    key: "connection",
    opts: &[opt("obs-websocket port", "port", port(obs::DEFAULT_PORT)), opt("Password", "password", Kind::Text)],
}];

/// G HUB's options of its CS:GO applet (`flash_only_reload`,
/// `smooth_health` and `alternative_health_layout` concern keyboards'
/// keys, kept for the round trip), then the server's port.
const CS_GROUPS: &[Group] = &[
    Group {
        label: "Colors",
        key: "colors",
        opts: &[
            opt("Terrorist", "terrorist", Kind::Color([163, 86, 0])),
            opt("Counter-Terrorist", "counterTerrorist", Kind::Color([0, 0, 255])),
            opt("Menu", "menu", Kind::Color([255; 3])),
            opt("Ammo", "ammo", Kind::Color([255; 3])),
            opt("Flash winning team color", "flash_winning_team", Kind::Bool(true)),
            opt("Chat", "chat", Kind::Color([255; 3])),
            opt("Show chat color", "show_chat", Kind::Bool(true)),
        ],
    },
    Group {
        label: "Miscellaneous",
        key: "misc",
        opts: &[
            opt("Show health", "show_health", Kind::Bool(true)),
            opt("Flash health", "flash_health", Kind::Bool(true)),
            opt("Flash health %", "flash_health_percent", Kind::Int { default: 30, min: 0, max: 100 }),
            opt("Smooth health keys", "smooth_health", Kind::Bool(false)),
            opt("Show Health on F-keys", "alternative_health_layout", Kind::Bool(false)),
            opt("Flash ammo", "flash_ammo", Kind::Bool(true)),
            opt("Flash ammo %", "flash_ammo_percent", Kind::Int { default: 20, min: 0, max: 100 }),
            opt("Flash only reload key", "flash_only_reload", Kind::Bool(false)),
        ],
    },
    Group { label: "Game state", key: "gsi", opts: &[opt("Local port", "port", port(gsi::DEFAULT_PORT))] },
];

const DEFS: &[Def] = &[
    Def {
        guid: OBS_GUID,
        name: "APPLET_OBS_NAME",
        description: "APPLET_OBS_DESCRIPTION",
        app_id: DESKTOP_APP_ID,
        launch_type: "MANUAL",
        // obs-websocket is part of OBS 28 and later: nothing to install.
        has_installation: false,
        installation_message: "",
        download_message: "APPLET_OBS_DOWNLOAD_MESSAGE",
        download_url: "https://obsproject.com/",
        sdk: Sdk::Action,
        groups: OBS_GROUPS,
    },
    Def {
        guid: CS_GUID,
        name: "APPLET_CS_GO_NAME",
        description: "APPLET_CS_GO_DESCRIPTION",
        app_id: CS_APP_ID,
        launch_type: "ON_FOCUS",
        has_installation: true,
        installation_message: "APPLET_CS_GO_INSTALLATION_MESSAGE",
        download_message: "",
        download_url: "",
        sdk: Sdk::Led,
        groups: CS_GROUPS,
    },
];

fn def(guid: &str) -> ApiResult<&'static Def> {
    DEFS.iter().find(|d| d.guid == guid).ok_or_else(|| ApiError::invalid_arg(format!("unknown integration '{guid}'")))
}

/// What the user changed, per integration guid.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Stored {
    enabled: Option<bool>,
    launch_type: Option<String>,
    sdk_enabled: Option<bool>,
    installed: bool,
    /// Where the game's cfg file was written.
    plugin_path: String,
    /// Token of the game state cfg file.
    token: String,
    /// `fullKey` → value of an option.
    options: BTreeMap<String, Value>,
    /// `individualApplicationPreferences`.
    applications: BTreeMap<String, bool>,
}

impl Stored {
    fn enabled(&self) -> bool {
        self.enabled.unwrap_or(true)
    }

    fn sdk_enabled(&self) -> bool {
        self.sdk_enabled.unwrap_or(true)
    }

    fn launch_type<'a>(&'a self, d: &'a Def) -> &'a str {
        self.launch_type.as_deref().unwrap_or(d.launch_type)
    }

    /// Whether the integration and its SDK are on.
    fn on(&self) -> bool {
        self.enabled() && self.sdk_enabled()
    }

    fn value(&self, d: &Def, full_key: &str) -> Value {
        if let Some(v) = self.options.get(full_key) {
            return v.clone();
        }
        let (g, k) = full_key.split_once('/').unwrap_or_default();
        d.groups
            .iter()
            .filter(|x| x.key == g)
            .flat_map(|x| x.opts)
            .find(|o| o.key == k)
            .map(|o| default_value(o.kind))
            .unwrap_or(Value::Null)
    }

    fn bool(&self, d: &Def, key: &str) -> bool {
        self.value(d, key).as_bool().unwrap_or_default()
    }

    fn int(&self, d: &Def, key: &str) -> i64 {
        self.value(d, key).as_i64().unwrap_or_default()
    }

    fn text(&self, d: &Def, key: &str) -> String {
        self.value(d, key).as_str().unwrap_or_default().to_owned()
    }

    fn color(&self, d: &Def, key: &str) -> [u8; 3] {
        let v = self.value(d, key);
        ["red", "green", "blue"].map(|c| (v["rgba"][c].as_f64().unwrap_or_default().clamp(0.0, 1.0) * 255.0).round() as u8)
    }

    fn port(&self, d: &Def, key: &str) -> u16 {
        u16::try_from(self.int(d, key)).ok().filter(|p| *p != 0).unwrap_or(match d.sdk {
            Sdk::Action => obs::DEFAULT_PORT,
            Sdk::Led => gsi::DEFAULT_PORT,
        })
    }
}

fn rgba(c: [u8; 3]) -> Value {
    let f = |v: u8| f64::from(f32::from(v) / 255.0);
    json!({ "rgba": { "red": f(c[0]), "green": f(c[1]), "blue": f(c[2]), "alpha": 1 }, "tag": "" })
}

fn default_value(kind: Kind) -> Value {
    match kind {
        Kind::Color(c) => rgba(c),
        Kind::Bool(b) => json!(b),
        Kind::Int { default, .. } => json!(default),
        Kind::Text => json!(""),
    }
}

/// `Integration.ConfigOption` of option `o` in group `g`.
fn option_json(stored: &Stored, d: &Def, g: &Group, o: &Opt) -> Value {
    let full = format!("{}/{}", g.key, o.key);
    let value = stored.value(d, &full);
    let mut v = json!({ "label": o.label, "key": o.key, "fullKey": full, "displayOrder": 0 });
    let (field, body) = match o.kind {
        Kind::Color(c) => ("colorVal", json!({ "defaultValue": rgba(c), "value": value })),
        Kind::Bool(b) => ("boolVal", json!({ "defaultValue": b, "value": value })),
        Kind::Int { default, min, max } => (
            "intVal",
            json!({ "defaultValue": default, "value": value, "useMinValue": true, "minValue": min,
                    "useMaxValue": true, "maxValue": max }),
        ),
        Kind::Text => ("stringVal", json!({ "defaultValue": "", "value": value })),
    };
    v[field] = body;
    v
}

fn config_options(stored: &Stored, d: &Def) -> Value {
    d.groups
        .iter()
        .map(|g| {
            let sub: Vec<Value> = g.opts.iter().map(|o| option_json(stored, d, g, o)).collect();
            json!({ "label": g.label, "key": g.key, "fullKey": g.key, "displayOrder": 0,
                    "groupVal": { "isCollapsed": false, "subValues": sub } })
        })
        .collect()
}

/// `Action.Parameter` of type LIST.
fn list_parameter(id: &str, what: &str, values: &[String]) -> Value {
    let list: Vec<Value> = values.iter().map(|v| json!({ "value": v, "displayName": v, "parameters": [] })).collect();
    json!({
        "parameterId": id,
        "errorMessage": format!("APPLET_OBS_{what}_INVALID"),
        "assignmentMessage": format!("APPLET_OBS_{what}_SELECTION"),
        "parameterType": "LIST",
        "listSelection": list,
        "parameters": [],
    })
}

/// OBS's actions; `lists`: its scenes and inputs when reached.
fn obs_actions(lists: &obs::Lists) -> Value {
    obs::ACTIONS
        .iter()
        .map(|(id, name)| {
            let parameters = match *id {
                "obs_scene_activate" => vec![list_parameter(obs::SCENE_PARAM, "SCENE", &lists.scenes)],
                id if id.starts_with("obs_mixer_") => vec![list_parameter(obs::MIXER_PARAM, "MIXER", &lists.inputs)],
                _ => Vec::new(),
            };
            json!({ "name": name, "actionId": id, "actionIcon": "", "parameters": parameters })
        })
        .collect()
}

/// `Integration` of `d`.
fn integration_json(d: &Def, stored: &Stored, lists: &obs::Lists, plugin_path: &str) -> Value {
    let mut prefs = Map::new();
    prefs.insert(d.app_id.to_owned(), json!({ "enabled": stored.applications.get(d.app_id).copied().unwrap_or(true) }));
    for (app, on) in &stored.applications {
        prefs.insert(app.clone(), json!({ "enabled": on }));
    }
    let mut v = json!({
        "supportedApplicationIds": [d.app_id],
        "name": d.name,
        "author": "APPLET_AUTHOR_LOGITECH",
        "description": d.description,
        "guid": d.guid,
        "enabled": stored.enabled(),
        "isOfficial": true,
        "isGame": false,
        "launchType": stored.launch_type(d),
        "individualApplicationPreferences": prefs,
        "hasInstallation": d.has_installation,
        "installationMessage": d.installation_message,
        "downloadMessage": d.download_message,
        "downloadUrl": d.download_url,
        "pluginPath": plugin_path,
        "iconUrl": "",
        "poster": "",
    });
    match d.sdk {
        Sdk::Action => {
            v["actionSdk"] = json!({ "enabled": stored.sdk_enabled(), "instantiatedOnce": false,
                                     "actions": obs_actions(lists), "configOptions": config_options(stored, d) });
        }
        Sdk::Led => {
            v["ledSdk"] = json!({ "enabled": stored.sdk_enabled(), "instantiatedOnce": stored.installed,
                                  "configOptions": config_options(stored, d) });
        }
    }
    v
}

/// The lighting options of the Counter-Strike integration.
fn look(s: &Stored) -> game_fx::Look {
    let d = &DEFS[1];
    let pct = |k: &str| s.int(d, k).clamp(0, 100) as u8;
    game_fx::Look {
        terrorist: s.color(d, "colors/terrorist"),
        counter_terrorist: s.color(d, "colors/counterTerrorist"),
        menu: s.color(d, "colors/menu"),
        ammo: s.color(d, "colors/ammo"),
        chat: s.color(d, "colors/chat"),
        show_chat: s.bool(d, "colors/show_chat"),
        flash_winner: s.bool(d, "colors/flash_winning_team"),
        show_health: s.bool(d, "misc/show_health"),
        flash_health: s.bool(d, "misc/flash_health"),
        flash_health_percent: pct("misc/flash_health_percent"),
        flash_ammo: s.bool(d, "misc/flash_ammo"),
        flash_ammo_percent: pct("misc/flash_ammo_percent"),
    }
}

/// The new value of option `full_key` of `d` in `option` (the renderer
/// sends the whole `ConfigOption`), checked against its kind.
fn option_value(d: &Def, full_key: &str, option: &Value) -> ApiResult<Value> {
    let (g, k) = full_key.split_once('/').ok_or_else(|| ApiError::invalid_arg(format!("no option '{full_key}'")))?;
    let o = d
        .groups
        .iter()
        .filter(|x| x.key == g)
        .flat_map(|x| x.opts)
        .find(|o| o.key == k)
        .ok_or_else(|| ApiError::invalid_arg(format!("no option '{full_key}'")))?;
    let bad = || ApiError::invalid_arg(format!("bad value for '{full_key}'"));
    Ok(match o.kind {
        Kind::Color(_) => {
            let v = &option["colorVal"]["value"];
            let c = ["red", "green", "blue"].map(|c| v["rgba"][c].as_f64());
            let [Some(r), Some(gr), Some(b)] = c else { return Err(bad()) };
            json!({ "rgba": { "red": r.clamp(0.0, 1.0), "green": gr.clamp(0.0, 1.0), "blue": b.clamp(0.0, 1.0), "alpha": 1 }, "tag": "" })
        }
        Kind::Bool(_) => json!(option["boolVal"]["value"].as_bool().ok_or_else(bad)?),
        Kind::Int { min, max, .. } => json!(option["intVal"]["value"].as_i64().ok_or_else(bad)?.clamp(min, max)),
        Kind::Text => json!(option["stringVal"]["value"].as_str().ok_or_else(bad)?),
    })
}

/// `Install`.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Install {
    guid: String,
    custom_tags: BTreeMap<String, String>,
}

/// `EnabledStatus`.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct EnabledStatus {
    guid: String,
    enabled: bool,
    application_id: String,
    sdk_type: String,
}

/// `LaunchStatus`.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct LaunchStatus {
    guid: String,
    launch_type: String,
}

/// `SpecificConfigOption`.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct SpecificConfigOption {
    guid: String,
    full_key_path: String,
    config_option: Value,
    sdk_type: String,
}

fn t(message: &str) -> TypeUrl {
    TypeUrl::logi("integrations", message)
}

/// The running parts of the integrations.
pub(crate) struct Integrations {
    pub(crate) obs: obs::ObsLink,
    pub(crate) game: game_fx::GameFx,
    gsi: Mutex<Option<gsi::Server>>,
    /// The agent drives the real machine (not a test or a preview): OBS is
    /// reached only then.
    live: bool,
}

impl Integrations {
    pub(crate) fn new(live: bool) -> Self {
        Self { obs: obs::ObsLink::default(), game: game_fx::GameFx::default(), gsi: Mutex::new(None), live }
    }

    /// Port of the game state server, while it runs.
    pub(crate) fn gsi_port(&self) -> Option<u16> {
        lock(&self.gsi).as_ref().map(|s| s.port)
    }
}

impl gsi::Sink for Inner {
    fn state(&self, s: gsi::CsState) {
        if let Some(me) = self.self_arc() {
            self.integrations.game.post(std::sync::Arc::downgrade(&me), s);
        }
    }
}

impl Inner {
    fn integrations_stored(&self) -> BTreeMap<String, Stored> {
        self.db.read(|c| c.setting::<BTreeMap<String, Stored>>(KEY)).unwrap_or_default()
    }

    fn integration_stored(&self, guid: &str) -> Stored {
        self.integrations_stored().remove(guid).unwrap_or_default()
    }

    fn save_stored(&self, guid: &str, s: Stored) {
        let mut all = self.integrations_stored();
        all.insert(guid.to_owned(), s);
        match serde_json::to_value(&all) {
            Ok(v) => self.db.write(|c| c.set_setting_value(KEY, v)),
            Err(e) => tracing::error!("integrations not saved: {e}"),
        }
    }

    fn obs_settings(&self, s: &Stored) -> obs::Settings {
        let d = &DEFS[0];
        obs::Settings {
            port: s.port(d, "connection/port"),
            password: s.text(d, "connection/password"),
            keep: s.launch_type(d) == "ON_STARTUP",
        }
    }

    /// Where the game's cfg file goes: the folder written, else the one
    /// found in the Steam installs.
    fn cs_plugin_path(&self, s: &Stored) -> String {
        if !s.plugin_path.is_empty() {
            return s.plugin_path.clone();
        }
        if !self.integrations.live {
            return String::new();
        }
        gsi::find_cfg_dir(&gsi::steam_roots()).map(|p| p.display().to_string()).unwrap_or_default()
    }

    /// The list, OBS's scenes and inputs included when OBS answers.
    async fn integrations_json(&self) -> Value {
        let all = self.integrations_stored();
        let none = Stored::default();
        let obs_stored = all.get(OBS_GUID).unwrap_or(&none);
        let lists = if self.integrations.live && obs_stored.on() {
            self.integrations.obs.lists(&self.obs_settings(obs_stored), LIST_WAIT).await
        } else {
            obs::Lists::default()
        };
        let list: Vec<Value> = DEFS
            .iter()
            .map(|d| {
                let s = all.get(d.guid).unwrap_or(&none);
                let path = if d.guid == CS_GUID { self.cs_plugin_path(s) } else { String::new() };
                integration_json(d, s, &lists, &path)
            })
            .collect();
        json!({ "integrations": list })
    }

    fn integration_of(&self, d: &Def) -> Value {
        let s = self.integration_stored(d.guid);
        let path = if d.guid == CS_GUID { s.plugin_path.clone() } else { String::new() };
        integration_json(d, &s, &obs::Lists::default(), &path)
    }

    /// Saves a change, starts / stops what it concerns, announces the list.
    async fn changed(&self, d: &Def, s: Stored) -> ApiResult<Option<AnyPayload>> {
        self.save_stored(d.guid, s);
        self.sync_integrations().await;
        let list = self.integrations_json().await;
        self.publish(PATH, t("Integrations"), &list);
        pack(t("Integration"), &self.integration_of(d))
    }

    /// Starts or stops the OBS connection kept at startup and the game
    /// state server after a change (and when the agent starts).
    pub(crate) async fn sync_integrations(&self) {
        let all = self.integrations_stored();
        let none = Stored::default();
        let o = all.get(OBS_GUID).unwrap_or(&none);
        let settings = self.obs_settings(o);
        if self.integrations.live && o.on() && settings.keep {
            self.integrations.obs.keep(&settings);
        } else {
            self.integrations.obs.stop();
        }

        let c = all.get(CS_GUID).unwrap_or(&none);
        self.integrations.game.set_look(look(c));
        let want = (c.on() && c.installed && !c.token.is_empty()).then(|| c.port(&DEFS[1], "gsi/port"));
        let running = self.integrations.gsi_port();
        if want.is_some() && want == running {
            return;
        }
        lock(&self.integrations.gsi).take();
        self.integrations.game.stop();
        let (Some(port), Some(me)) = (want, self.self_arc()) else { return };
        match gsi::start(port, c.token.clone(), std::sync::Arc::downgrade(&me)).await {
            Ok(server) => *lock(&self.integrations.gsi) = Some(server),
            Err(e) => tracing::warn!(port, "game state server not started: {e}"),
        }
    }

    /// F-INT-02: runs the integration action of a card; `false` when no
    /// integration of Open G HUB takes it.
    pub(crate) fn integration_action(&self, a: &ActionMacro) -> bool {
        if a.integration_id != OBS_GUID {
            return false;
        }
        let Some(action) = obs::action(&a.action_id, &a.parameters) else {
            tracing::info!(action = %a.action_id, "OBS action not known or without its parameter");
            return false;
        };
        let s = self.integration_stored(OBS_GUID);
        if !s.on() {
            tracing::info!(action = %a.action_id, "OBS integration disabled: action ignored");
            return false;
        }
        if self.integrations.live {
            self.integrations.obs.run(&self.obs_settings(&s), action);
        }
        true
    }

    /// Answers a route of [`ROUTES`].
    pub(crate) async fn integration_route(&self, tpl: &str, req: &Request) -> ApiResult<Option<AnyPayload>> {
        match tpl {
            PATH => pack(t("Integrations"), &self.integrations_json().await),
            "/api/v1/integration/install" => {
                let Install { guid, custom_tags } = payload(req)?;
                let d = def(&guid)?;
                let mut s = self.integration_stored(d.guid);
                if d.guid == CS_GUID {
                    let chosen = custom_tags.get("plugin_path").filter(|p| !p.is_empty());
                    let dir = match chosen {
                        Some(p) => gsi::cfg_dir_in(std::path::Path::new(p)),
                        None if self.integrations.live => gsi::find_cfg_dir(&gsi::steam_roots()),
                        None => None,
                    }
                    .ok_or_else(|| ApiError::not_found("Counter-Strike's cfg folder was not found"))?;
                    if s.token.is_empty() {
                        s.token = uuid::Uuid::new_v4().simple().to_string();
                    }
                    let port = s.port(d, "gsi/port");
                    std::fs::write(dir.join(gsi::CFG_NAME), gsi::cfg_file(port, &s.token))
                        .map_err(|e| ApiError::runtime(format!("{}: {e}", dir.display())))?;
                    tracing::info!(dir = %dir.display(), "game state cfg written");
                    s.plugin_path = dir.display().to_string();
                }
                s.installed = true;
                self.changed(d, s).await
            }
            "/api/v1/integration/enable" => {
                let EnabledStatus { guid, enabled, application_id, sdk_type } = payload(req)?;
                let d = def(&guid)?;
                let mut s = self.integration_stored(d.guid);
                match sdk_type.as_str() {
                    "" if !application_id.is_empty() => {
                        s.applications.insert(application_id, enabled);
                    }
                    "" => s.enabled = Some(enabled),
                    sdk if sdk == d.sdk.type_name() => s.sdk_enabled = Some(enabled),
                    other => return Err(ApiError::invalid_arg(format!("no {other} SDK in this integration"))),
                }
                self.changed(d, s).await
            }
            "/api/v1/integration/launch_type" => {
                let LaunchStatus { guid, launch_type } = payload(req)?;
                let d = def(&guid)?;
                if !matches!(launch_type.as_str(), "MANUAL" | "ON_STARTUP" | "ON_FOCUS") {
                    return Err(ApiError::invalid_arg(format!("bad launch type '{launch_type}'")));
                }
                let mut s = self.integration_stored(d.guid);
                s.launch_type = Some(launch_type);
                self.changed(d, s).await
            }
            "/api/v1/integration/config_option" => {
                let SpecificConfigOption { guid, full_key_path, config_option, sdk_type } = payload(req)?;
                let d = def(&guid)?;
                if !sdk_type.is_empty() && sdk_type != d.sdk.type_name() {
                    return Err(ApiError::invalid_arg(format!("no {sdk_type} SDK in this integration")));
                }
                let key = if full_key_path.is_empty() { config_option["fullKey"].as_str().unwrap_or_default().to_owned() } else { full_key_path };
                let value = option_value(d, &key, &config_option)?;
                let mut s = self.integration_stored(d.guid);
                let port_changed = key == "gsi/port" && s.value(d, &key) != value;
                s.options.insert(key, value);
                // The cfg file follows the port.
                if port_changed && s.installed && !s.plugin_path.is_empty() {
                    let dir = std::path::PathBuf::from(&s.plugin_path);
                    if let Err(e) = std::fs::write(dir.join(gsi::CFG_NAME), gsi::cfg_file(s.port(d, "gsi/port"), &s.token)) {
                        tracing::warn!(dir = %dir.display(), "game state cfg not updated: {e}");
                    }
                }
                self.changed(d, s).await
            }
            _ => Err(ApiError::no_such_path()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{config_options, integration_json, look, obs, option_value, Stored, CS_GUID, DEFS, OBS_GUID};
    use serde_json::{json, Value};

    /// The listing has G HUB's shape (keys of the corpus' OBS and CS:GO
    /// entries, without `targetApplication`).
    #[test]
    fn integration_shapes() {
        let s = Stored::default();
        let lists = obs::Lists { scenes: vec!["Game".into()], inputs: vec![] };
        let o = integration_json(&DEFS[0], &s, &lists, "");
        assert_eq!(o["guid"], OBS_GUID);
        assert_eq!(o["launchType"], "MANUAL");
        let actions = o["actionSdk"]["actions"].as_array().unwrap();
        assert_eq!(actions[0], json!({"name": "APPLET_OBS_START_STREAM", "actionId": "obs_stream_start", "actionIcon": "", "parameters": []}));
        let scene = actions.iter().find(|a| a["actionId"] == "obs_scene_activate").unwrap();
        assert_eq!(scene["parameters"][0]["listSelection"], json!([{"value": "Game", "displayName": "Game", "parameters": []}]));
        assert_eq!(scene["parameters"][0]["assignmentMessage"], "APPLET_OBS_SCENE_SELECTION");
        let c = integration_json(&DEFS[1], &s, &lists, "/x/cfg");
        assert_eq!(c["guid"], CS_GUID);
        assert_eq!(c["pluginPath"], "/x/cfg");
        for k in ["supportedApplicationIds", "author", "description", "enabled", "isOfficial", "isGame", "individualApplicationPreferences", "hasInstallation", "installationMessage", "downloadMessage", "downloadUrl", "iconUrl"] {
            assert!(o.get(k).is_some() && c.get(k).is_some(), "{k}");
        }
        let groups = c["ledSdk"]["configOptions"].as_array().unwrap();
        let ct = &groups[0]["groupVal"]["subValues"][1];
        assert_eq!(ct["fullKey"], "colors/counterTerrorist");
        assert_eq!(ct["colorVal"]["value"]["rgba"]["blue"], 1.0);
        let pct = &groups[1]["groupVal"]["subValues"][2];
        assert_eq!((pct["fullKey"].as_str(), pct["intVal"]["value"].as_i64()), (Some("misc/flash_health_percent"), Some(30)));
    }

    #[test]
    fn options_are_checked_and_read() {
        let cs = &DEFS[1];
        let color = json!({"fullKey": "colors/menu", "colorVal": {"value": {"rgba": {"red": 1, "green": 0.5, "blue": 0, "alpha": 1}}}});
        let v = option_value(cs, "colors/menu", &color).unwrap();
        assert!(option_value(cs, "colors/nope", &color).is_err());
        assert!(option_value(cs, "misc/show_health", &color).is_err(), "kind mismatch");
        let pct = option_value(cs, "misc/flash_ammo_percent", &json!({"intVal": {"value": 250}})).unwrap();
        assert_eq!(pct, 100, "clamped");
        let mut s = Stored::default();
        s.options.insert("colors/menu".into(), v);
        s.options.insert("misc/flash_ammo_percent".into(), pct);
        let l = look(&s);
        assert_eq!((l.menu, l.flash_ammo_percent, l.terrorist), ([255, 128, 0], 100, [163, 86, 0]));
        // The listing shows the stored value.
        let groups = config_options(&s, cs);
        assert_eq!(groups[0]["groupVal"]["subValues"][2]["colorVal"]["value"]["rgba"]["green"], 0.5);
        let obs_opts: Value = config_options(&s, &DEFS[0]);
        assert_eq!(obs_opts[0]["groupVal"]["subValues"][0]["intVal"]["value"], 4455);
    }
}
