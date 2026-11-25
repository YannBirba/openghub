//! Profile scripts without the `lua` feature: scripts are stored and linked
//! to profiles, but not run; the console says so once per load.

use ogh_protocol::{AnyPayload, Broadcast, TypeUrl};
use tokio::sync::broadcast;

use crate::config::InputBackend;

/// Broadcast path of the script console.
pub(crate) const PATH_OUTPUT: &str = "/script/editor/output";

/// Stand-in for the Lua runtime.
pub(crate) struct ScriptHost {
    out: broadcast::Sender<Broadcast>,
}

impl ScriptHost {
    pub(crate) fn new(_backend: InputBackend, out: broadcast::Sender<Broadcast>) -> Self {
        Self { out }
    }

    pub(crate) fn load(&self, script: Option<(String, String)>) {
        if script.is_some() {
            let url = TypeUrl::logi("scripting", "Output");
            let text = "Lua scripts are not built into this Open G HUB agent\n";
            if let Ok(p) = AnyPayload::pack(&url, &serde_json::json!({ "text": text })) {
                let _ = self.out.send(Broadcast::new(PATH_OUTPUT, Some(p)));
            }
        }
    }

    pub(crate) fn button(&self, _pressed: bool, _number: u8) {}
}
