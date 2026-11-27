//! Saved lighting effects (F-LGT-22): G HUB's `/lighting/effect/*` routes,
//! kept locally (no cloud).
//!
//! Formats from G HUB's renderer (`resources/app.asar`):
//! * `SET /lighting/effect/save {prefab: {id?, deviceSupport, name, type},
//!   info}` (actions `SAVE_SOFTWARE_LIGHTING_EFFECT`,
//!   `REGISTER_SOFTWARE_LIGHTING_EFFECT`…); the answer's `id` is the
//!   effect's (new when `prefab.id` is absent). The renderer subscribes to
//!   the path and lists the prefabs again.
//! * `REMOVE /lighting/effect/delete <effect>` (only `id` is used here);
//!   subscribed too (`DELETE_SOFTWARE_LIGHTING_EFFECT`).
//! * `GET /lighting/effect/info {id}` → `{info}`;
//!   `GET /lighting/effect/presets {id}` → `{list: [{values}]}`; no payload:
//!   `INVALID_ARG "Wrong payload format!"` (conformance corpus).
//! * `GET /lighting/effect/prefabs` → `Effect.Prefabs {list}`.
//!
//! HYPOTHESIS: the answer types of `save` / `info` (`Effect.Prefab`,
//! `Effect.Package`) and the error of an unknown id are not observed. The
//! `info` of an effect saved by Open G HUB's UI is `{effects: [LightingEffect]}`
//! (one per zone), a shape of its own; G HUB's `info` is kept verbatim.

use ogh_protocol::{AnyPayload, Request, TypeUrl, Verb};
use serde::Deserialize;
use serde_json::{json, Map, Value};

use ogh_model::LightingEffect;

use crate::agent::Inner;
use crate::api::payload;
use crate::error::{ApiError, ApiResult};

/// Settings key of the saved effects (`[{prefab, info}]`).
pub(crate) const KEY: &str = "ogh/lighting/effects";

/// Built-in prefabs (Open G HUB's own ids, read-only).
const BUILT_IN: &[(&str, &str, bool)] = &[
    ("5b0c1f8e-0a51-4c3e-9b1e-6f0e3c2a0001", "SOLID", true),
    ("5b0c1f8e-0a51-4c3e-9b1e-6f0e3c2a0002", "COLOR_CYCLE", false),
    ("5b0c1f8e-0a51-4c3e-9b1e-6f0e3c2a0003", "BREATHING", false),
];

fn t(message: &str) -> TypeUrl {
    TypeUrl::logi("software_lighting", message)
}

fn built_in() -> impl Iterator<Item = Value> {
    BUILT_IN.iter().map(|(id, ty, default)| {
        json!({"id": id, "type": ty,
               "deviceSupport": ["MOUSE_RGB_ZONAL", "KEYBOARD_RGB_ZONAL"],
               "infoPath": "", "name": ty, "readOnly": true,
               "default": default, "applicationId": ""})
    })
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct IdPayload {
    id: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct SavePayload {
    prefab: Map<String, Value>,
    info: Value,
}

fn id_of(v: &Value) -> &str {
    v.pointer("/prefab/id").and_then(Value::as_str).unwrap_or("")
}

/// A saved effect's prefab as listed (`readOnly: false`).
fn listed(saved: &Value) -> Value {
    let mut p = saved.get("prefab").cloned().unwrap_or_else(|| json!({}));
    if let Some(m) = p.as_object_mut() {
        m.insert("readOnly".into(), json!(false));
        for (k, d) in [("infoPath", json!("")), ("default", json!(false)), ("applicationId", json!(""))] {
            m.entry(k).or_insert(d);
        }
    }
    p
}

impl Inner {
    /// F-MAC-09: a macro's lighting step: applies the saved effect `id` to
    /// every connected device with RGB zones, on the zones the effect names
    /// (others are left as they are). Software lighting, like
    /// `SET /lighting/<id>/state`: the profile is not changed.
    ///
    /// HYPOTHESIS: only effects saved by Open G HUB's UI (`info.effects`)
    /// can be played; G HUB's own `info` and the built-in prefabs carry no
    /// zone effects and are skipped with a log.
    pub(crate) async fn apply_saved_effect(&self, id: &str) {
        let effects: Vec<LightingEffect> = self
            .saved_effects()
            .iter()
            .find(|s| id_of(s) == id)
            .and_then(|s| s.pointer("/info/effects"))
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();
        if effects.is_empty() {
            tracing::info!(effect = %id, "lighting effect step not played: no zone effects saved");
            return;
        }
        for dev in self.devices.connected_handles() {
            if crate::api::require_feature(&dev, ogh_hid::features::ids::COLOR_LED_EFFECTS).is_err() {
                continue;
            }
            let zones = effects.iter().filter(|e| {
                dev.probe.zones.iter().any(|z| crate::devices::convert::zone_type(z.location) == e.zone_type)
            });
            match crate::api::write_zone_effects(&dev, zones).await {
                Ok(()) => tracing::info!(effect = %id, device = %dev.info.id, "lighting effect applied by a macro"),
                Err(e) => tracing::warn!(effect = %id, device = %dev.info.id, "lighting effect step failed: {e}"),
            }
        }
    }

    fn saved_effects(&self) -> Vec<Value> {
        self.db.read(|c| c.setting::<Vec<Value>>(KEY)).unwrap_or_default()
    }

    /// `/lighting/effect/{prefabs,info,presets,save,delete}`.
    pub(crate) fn lighting_effect_route(&self, tpl: &str, req: &Request) -> ApiResult<Option<AnyPayload>> {
        match tpl {
            "/lighting/effect/prefabs" => {
                let list: Vec<Value> = built_in().chain(self.saved_effects().iter().map(listed)).collect();
                crate::api::pack(t("Effect.Prefabs"), &json!({ "list": list }))
            }
            "/lighting/effect/info" | "/lighting/effect/presets" => {
                let IdPayload { id } = payload(req)?;
                let saved = self.saved_effects();
                let found = saved.iter().find(|s| id_of(s) == id);
                if found.is_none() && !BUILT_IN.iter().any(|b| b.0 == id) {
                    return Err(ApiError::invalid_arg(format!("effect '{id}' not found")));
                }
                if tpl.ends_with("presets") {
                    return crate::api::pack(t("Effect.Presets"), &json!({ "list": [] }));
                }
                let (prefab, info) = match found {
                    Some(s) => (listed(s), s.get("info").cloned().unwrap_or_else(|| json!({}))),
                    None => (built_in().find(|p| p["id"] == id.as_str()).unwrap_or_default(), json!({})),
                };
                crate::api::pack(t("Effect.Package"), &json!({ "prefab": prefab, "info": info }))
            }
            "/lighting/effect/save" if req.verb == Verb::Set => {
                let SavePayload { mut prefab, info } = payload(req)?;
                let id = prefab
                    .get("id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(crate::api::new_id);
                if BUILT_IN.iter().any(|b| b.0 == id) {
                    return Err(ApiError::invalid_arg("built-in effects are read-only"));
                }
                prefab.insert("id".into(), json!(id));
                prefab.remove("readOnly");
                let entry = json!({ "prefab": prefab, "info": info });
                self.db.write(|c| {
                    let mut all: Vec<Value> = c.setting(KEY).unwrap_or_default();
                    match all.iter_mut().find(|s| id_of(s) == id) {
                        Some(s) => *s = entry.clone(),
                        None => all.push(entry.clone()),
                    }
                    c.set_setting_value(KEY, Value::Array(all));
                });
                let out = listed(&entry);
                self.publish(&req.path, t("Effect.Prefab"), &out);
                tracing::info!(%id, "lighting effect saved");
                crate::api::pack(t("Effect.Prefab"), &out)
            }
            "/lighting/effect/delete" if req.verb == Verb::Remove => {
                let IdPayload { id } = payload(req)?;
                if BUILT_IN.iter().any(|b| b.0 == id) {
                    return Err(ApiError::invalid_arg("built-in effects are read-only"));
                }
                let removed = self.db.write(|c| {
                    let mut all: Vec<Value> = c.setting(KEY).unwrap_or_default();
                    let pos = all.iter().position(|s| id_of(s) == id)?;
                    let gone = all.remove(pos);
                    c.set_setting_value(KEY, Value::Array(all));
                    Some(gone)
                });
                let gone = removed.ok_or_else(|| ApiError::invalid_arg(format!("effect '{id}' not found")))?;
                let out = listed(&gone);
                self.publish(&req.path, t("Effect.Prefab"), &out);
                tracing::info!(%id, "lighting effect deleted");
                crate::api::pack(t("Effect.Prefab"), &out)
            }
            _ => Ok(None),
        }
    }
}
