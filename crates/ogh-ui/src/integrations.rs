//! F-INT-01: the integrations listed by the agent (`GET /api/v1/
//! integrations`, G HUB's `integrations.Integrations`) and the payloads of
//! G HUB's integration writes (`/api/v1/integration/{install, enable,
//! launch_type, config_option}`, shapes of G HUB's renderer).

use serde_json::{json, Value};

/// Launch types, in G HUB's order, with their labels.
pub const LAUNCH_TYPES: [(&str, &str); 3] = [
    ("MANUAL", "INTEGRATION_LAUNCH_OPTION_MANUAL"),
    ("ON_STARTUP", "INTEGRATION_LAUNCH_OPTION_ON_STARTUP"),
    ("ON_FOCUS", "INTEGRATION_LAUNCH_OPTION_ON_FOCUS"),
];

/// The SDK of an integration: `ledSdk` (sdk type `LIGHTING`) or
/// `actionSdk` (`ACTION`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sdk {
    Led,
    Action,
}

impl Sdk {
    /// `sdkType` of the writes.
    pub fn type_name(self) -> &'static str {
        match self {
            Self::Led => "LIGHTING",
            Self::Action => "ACTION",
        }
    }

    fn field(self) -> &'static str {
        match self {
            Self::Led => "ledSdk",
            Self::Action => "actionSdk",
        }
    }
}

/// Value of a configuration option.
#[derive(Debug, Clone, PartialEq)]
pub enum OptValue {
    Color([u8; 3]),
    Bool(bool),
    Int { value: i64, min: Option<i64>, max: Option<i64> },
    Text(String),
}

/// A configuration option (`ConfigOption` inside a group).
#[derive(Debug, Clone, PartialEq)]
pub struct Opt {
    pub label: String,
    pub full_key: String,
    pub value: OptValue,
    /// The option as listed (sent back changed, like G HUB's renderer).
    raw: Value,
}

/// A group of options.
#[derive(Debug, Clone, PartialEq)]
pub struct OptGroup {
    pub label: String,
    pub options: Vec<Opt>,
}

/// An integration.
#[derive(Debug, Clone, PartialEq)]
pub struct Integration {
    pub guid: String,
    /// String keys (`APPLET_OBS_NAME`…).
    pub name: String,
    pub description: String,
    pub enabled: bool,
    pub launch_type: String,
    pub sdk: Sdk,
    pub sdk_enabled: bool,
    pub has_installation: bool,
    /// Installed (`ledSdk.instantiatedOnce`).
    pub installed: bool,
    pub installation_message: String,
    pub download_message: String,
    pub download_url: String,
    /// Where the integration's file goes (the folder the agent found).
    pub plugin_path: String,
    /// `(name key, actionId)`.
    pub actions: Vec<(String, String)>,
    pub groups: Vec<OptGroup>,
}

fn s(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_owned()
}

fn rgb(v: &Value) -> [u8; 3] {
    ["red", "green", "blue"].map(|c| (v["rgba"][c].as_f64().unwrap_or_default().clamp(0.0, 1.0) * 255.0).round() as u8)
}

fn option(v: &Value) -> Option<Opt> {
    let value = if let Some(c) = v.get("colorVal") {
        OptValue::Color(rgb(&c["value"]))
    } else if let Some(b) = v.get("boolVal") {
        OptValue::Bool(b["value"].as_bool().unwrap_or_default())
    } else if let Some(i) = v.get("intVal") {
        let bound = |use_key: &str, key: &str| if i[use_key] == true { i[key].as_i64() } else { None };
        OptValue::Int { value: i["value"].as_i64().unwrap_or_default(), min: bound("useMinValue", "minValue"), max: bound("useMaxValue", "maxValue") }
    } else {
        OptValue::Text(s(&v.get("stringVal")?["value"]))
    };
    Some(Opt { label: s(&v["label"]), full_key: s(&v["fullKey"]), value, raw: v.clone() })
}

fn groups(options: &Value) -> Vec<OptGroup> {
    let mut out = Vec::new();
    let mut loose = Vec::new();
    for o in options.as_array().into_iter().flatten() {
        match o.get("groupVal") {
            Some(g) => out.push(OptGroup {
                label: s(&o["label"]),
                options: g["subValues"].as_array().into_iter().flatten().filter_map(option).collect(),
            }),
            None => loose.extend(option(o)),
        }
    }
    if !loose.is_empty() {
        // G HUB's ungrouped options.
        out.push(OptGroup { label: "INTEGRATION_UNGROUPED_OPTIONS".into(), options: loose });
    }
    out
}

/// The integrations of a `GET /api/v1/integrations` payload (entries
/// without an LED or action SDK are skipped).
pub fn parse(list: &Value) -> Vec<Integration> {
    list["integrations"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|i| {
            let sdk = [Sdk::Led, Sdk::Action].into_iter().find(|k| i.get(k.field()).is_some())?;
            let body = &i[sdk.field()];
            Some(Integration {
                guid: s(&i["guid"]),
                name: s(&i["name"]),
                description: s(&i["description"]),
                enabled: i["enabled"].as_bool().unwrap_or(true),
                launch_type: s(&i["launchType"]),
                sdk,
                sdk_enabled: body["enabled"].as_bool().unwrap_or(true),
                has_installation: i["hasInstallation"] == true,
                installed: body["instantiatedOnce"] == true,
                installation_message: s(&i["installationMessage"]),
                download_message: s(&i["downloadMessage"]),
                download_url: s(&i["downloadUrl"]),
                plugin_path: s(&i["pluginPath"]),
                actions: body["actions"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|a| (s(&a["name"]), s(&a["actionId"])))
                    .collect(),
                groups: groups(&body["configOptions"]),
            })
        })
        .collect()
}

/// `EnabledStatus`: the whole integration (`sdk: None`) or its SDK.
pub fn enable_payload(i: &Integration, sdk: Option<Sdk>, enabled: bool) -> Value {
    json!({ "guid": i.guid, "enabled": enabled, "applicationId": "", "sdkType": sdk.map(Sdk::type_name).unwrap_or_default() })
}

/// `LaunchStatus`.
pub fn launch_payload(i: &Integration, launch_type: &str) -> Value {
    json!({ "guid": i.guid, "launchType": launch_type })
}

/// `Install`; `path`: the folder chosen by the user (manual install).
pub fn install_payload(i: &Integration, path: Option<&str>) -> Value {
    match path.map(str::trim).filter(|p| !p.is_empty()) {
        Some(p) => json!({ "guid": i.guid, "customTags": { "plugin_path": p } }),
        None => json!({ "guid": i.guid }),
    }
}

/// `SpecificConfigOption` setting option `o` of `i` to `value`.
pub fn option_payload(i: &Integration, o: &Opt, value: &OptValue) -> Value {
    let mut raw = o.raw.clone();
    let (field, v) = match value {
        OptValue::Color([r, g, b]) => {
            let f = |c: &u8| f64::from(*c) / 255.0;
            ("colorVal", json!({ "rgba": { "red": f(r), "green": f(g), "blue": f(b), "alpha": 1 }, "tag": "" }))
        }
        OptValue::Bool(b) => ("boolVal", json!(b)),
        OptValue::Int { value, .. } => ("intVal", json!(value)),
        OptValue::Text(t) => ("stringVal", json!(t)),
    };
    raw[field]["value"] = v;
    json!({ "guid": i.guid, "fullKeyPath": o.full_key, "configOption": raw, "sdkType": i.sdk.type_name() })
}

/// The number typed for an integer option, within its bounds.
pub fn parse_int(text: &str, min: Option<i64>, max: Option<i64>) -> Option<i64> {
    let v: i64 = text.trim().parse().ok()?;
    (min.is_none_or(|m| v >= m) && max.is_none_or(|m| v <= m)).then_some(v)
}

impl Integration {
    /// Sets option `full_key` here too (the agent's answer follows).
    pub fn set_option(&mut self, full_key: &str, value: OptValue) {
        for o in self.groups.iter_mut().flat_map(|g| g.options.iter_mut()) {
            if o.full_key == full_key {
                o.value = value.clone();
            }
        }
    }

    /// The option `full_key`.
    pub fn option(&self, full_key: &str) -> Option<&Opt> {
        self.groups.iter().flat_map(|g| &g.options).find(|o| o.full_key == full_key)
    }
}

#[cfg(test)]
mod tests {
    use super::{enable_payload, install_payload, launch_payload, option_payload, parse, parse_int, OptValue, Sdk};
    use serde_json::json;

    fn list() -> serde_json::Value {
        json!({"integrations": [
            {"guid": "ae67192054b1d99f", "name": "APPLET_OBS_NAME", "enabled": true, "launchType": "MANUAL",
             "hasInstallation": false, "pluginPath": "",
             "actionSdk": {"enabled": false, "actions": [{"name": "APPLET_OBS_START_STREAM", "actionId": "obs_stream_start"}],
                "configOptions": [{"label": "Connection", "key": "connection", "fullKey": "connection", "groupVal": {"subValues": [
                    {"label": "Port", "key": "port", "fullKey": "connection/port", "intVal": {"value": 4455, "useMinValue": true, "minValue": 1, "useMaxValue": true, "maxValue": 65535}},
                    {"label": "Password", "key": "password", "fullKey": "connection/password", "stringVal": {"defaultValue": "", "value": "pw"}}]}}]}},
            {"guid": "d80729d7af63b9e", "name": "APPLET_CS_GO_NAME", "launchType": "ON_FOCUS", "hasInstallation": true,
             "pluginPath": "/steam/cfg",
             "ledSdk": {"enabled": true, "instantiatedOnce": true, "configOptions": [
                {"label": "Colors", "key": "colors", "fullKey": "colors", "groupVal": {"subValues": [
                    {"label": "Menu", "key": "menu", "fullKey": "colors/menu", "colorVal": {"value": {"rgba": {"red": 1, "green": 0.5, "blue": 0, "alpha": 1}}}},
                    {"label": "Show chat color", "key": "show_chat", "fullKey": "colors/show_chat", "boolVal": {"value": true}}]}},
                {"label": "Loose", "key": "x", "fullKey": "x", "boolVal": {"value": false}}]}},
            {"guid": "lcd", "name": "LCD", "lcdSdk": {}}
        ]})
    }

    #[test]
    fn parses_g_hub_integrations() {
        let all = parse(&list());
        assert_eq!(all.len(), 2, "unknown SDKs skipped");
        let obs = &all[0];
        assert_eq!((obs.sdk, obs.sdk_enabled, obs.enabled), (Sdk::Action, false, true));
        assert_eq!(obs.actions, [("APPLET_OBS_START_STREAM".to_owned(), "obs_stream_start".to_owned())]);
        assert_eq!(obs.option("connection/port").unwrap().value, OptValue::Int { value: 4455, min: Some(1), max: Some(65535) });
        assert_eq!(obs.option("connection/password").unwrap().value, OptValue::Text("pw".into()));
        let cs = &all[1];
        assert_eq!((cs.sdk, cs.installed, cs.plugin_path.as_str()), (Sdk::Led, true, "/steam/cfg"));
        assert_eq!(cs.option("colors/menu").unwrap().value, OptValue::Color([255, 128, 0]));
        assert_eq!(cs.groups.last().unwrap().label, "INTEGRATION_UNGROUPED_OPTIONS");
    }

    #[test]
    fn g_hub_write_payloads() {
        let all = parse(&list());
        let (obs, cs) = (&all[0], &all[1]);
        assert_eq!(enable_payload(obs, None, false), json!({"guid": obs.guid, "enabled": false, "applicationId": "", "sdkType": ""}));
        assert_eq!(enable_payload(cs, Some(Sdk::Led), true)["sdkType"], "LIGHTING");
        assert_eq!(launch_payload(obs, "ON_STARTUP"), json!({"guid": obs.guid, "launchType": "ON_STARTUP"}));
        assert_eq!(install_payload(cs, None), json!({"guid": cs.guid}));
        assert_eq!(install_payload(cs, Some(" /games/cs ")), json!({"guid": cs.guid, "customTags": {"plugin_path": "/games/cs"}}));
        let menu = cs.option("colors/menu").unwrap();
        let p = option_payload(cs, menu, &OptValue::Color([0, 0, 255]));
        assert_eq!(p["fullKeyPath"], "colors/menu");
        assert_eq!(p["sdkType"], "LIGHTING");
        assert_eq!(p["configOption"]["label"], "Menu");
        assert_eq!(p["configOption"]["colorVal"]["value"]["rgba"]["blue"], 1.0);
        let port = obs.option("connection/port").unwrap();
        assert_eq!(option_payload(obs, port, &OptValue::Int { value: 4460, min: None, max: None })["configOption"]["intVal"]["value"], 4460);
        assert_eq!(parse_int(" 4460 ", Some(1), Some(65535)), Some(4460));
        assert_eq!(parse_int("0", Some(1), None), None);
        assert_eq!(parse_int("x", None, None), None);
        let mut cs = cs.clone();
        cs.set_option("colors/show_chat", OptValue::Bool(false));
        assert_eq!(cs.option("colors/show_chat").unwrap().value, OptValue::Bool(false));
    }
}
