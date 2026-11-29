//! Updates of Open G HUB in the settings (F-UPD-01, F-UPD-02, F-UPD-09).
//!
//! G HUB's `#settings-updates-check` button walks through NOT READY YET →
//! CHECK FOR UPDATE → CHECKING… → DOWNLOAD UPDATE → DOWNLOADING… →
//! PROCESSING FILES… → INSTALL UPDATE, with "UPDATE ERROR, CLICK TO RETRY"
//! and an unsupported state; the agent's `/updates/status` drives it here
//! (`crates/ogh-agent/src/updates.rs`). The automatic updates switch is
//! G HUB's `updates.PeriodicCheck` (`checkPeriodically` and
//! `downloadAutomatically`), the channel its `updates.Channel` `name`.

use gpui_kit::prelude::*;
use gpui_kit::*;
use serde_json::{json, Value};

use crate::app::OpenGHubApp;
use crate::i18n::{t, t_args};
use crate::theme::{color, space, text_size};
use crate::views::settings::card;
use crate::widgets::{ButtonKind, Segment, button_busy, caption, segmented, toggle_row};

/// What the update button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateAction {
    Check,
    Download,
    Install,
    /// Busy or unavailable: the button is shown disabled.
    None,
}

/// Label key and action of the button for an agent `state`.
pub fn update_button(state: &str) -> (&'static str, UpdateAction) {
    match state {
        "" => ("APPLICATION_SETTINGS_UPDATES_INITIALIZING", UpdateAction::None),
        "CHECKING" => ("APPLICATION_SETTINGS_CHECKING_FOR_UPDATES", UpdateAction::None),
        "UPDATE_AVAILABLE" => ("APPLICATION_SETTINGS_DOWNLOAD_UPDATE", UpdateAction::Download),
        "DOWNLOADING" => ("APPLICATION_SETTINGS_DOWNLOADING_UPDATE", UpdateAction::None),
        "UNPACKING" => ("APPLICATION_SETTINGS_UNPACKING_UPDATE", UpdateAction::None),
        "READY_TO_INSTALL" => ("APPLICATION_SETTINGS_INSTALL_UPDATE", UpdateAction::Install),
        "INSTALLING" => ("OGH_UPDATE_INSTALLING", UpdateAction::None),
        "ERROR" => ("APPLICATION_SETTINGS_UPDATE_ERROR", UpdateAction::Check),
        "NOT_SUPPORTED" => ("OGH_UPDATE_NOT_SUPPORTED", UpdateAction::Check),
        _ => ("APPLICATION_SETTINGS_CHECK_FOR_UPDATE", UpdateAction::Check),
    }
}

/// Agent path of an action.
pub fn action_path(a: UpdateAction) -> Option<&'static str> {
    match a {
        UpdateAction::Check => Some("/updates/check_now"),
        UpdateAction::Download => Some("/updates/download"),
        UpdateAction::Install => Some("/updates/install"),
        UpdateAction::None => None,
    }
}

/// First lines of release notes, for the settings (Markdown kept as text).
pub fn notes_excerpt(notes: &str, lines: usize) -> String {
    notes.lines().map(str::trim_end).filter(|l| !l.trim().is_empty()).take(lines).collect::<Vec<_>>().join("\n")
}

impl OpenGHubApp {
    /// Reads the update status and settings once (the status then follows
    /// `/updates/status`).
    pub fn load_updates(&mut self, cx: &mut Context<Self>) {
        if self.updates_loaded {
            return;
        }
        self.updates_loaded = true;
        let Some(client) = self.agent.clone() else { return };
        cx.spawn(async move |this, cx| {
            let got = cx
                .background_spawn(async move {
                    let get = |p: &str| client.get(p).payload.map(|p| p.to_value()).unwrap_or(Value::Null);
                    (get("/updates/status"), get("/updates/periodic_check"), get("/updates/channel"))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let (status, periodic, channel) = got;
                if !status.is_null() {
                    this.update_status = status;
                }
                this.update_auto = periodic["checkPeriodically"].as_bool().unwrap_or(true);
                this.update_beta = channel["name"] == "beta";
                cx.notify();
            });
        })
        .detach();
    }

    fn run_update_action(&mut self, a: UpdateAction, cx: &mut Context<Self>) {
        let Some(path) = action_path(a) else { return };
        let Some(client) = self.agent.clone() else { return };
        cx.spawn(async move |this, cx| {
            let resp = cx.background_spawn(async move { client.request(ogh_protocol::Verb::Set, path, Some(json!({}))) }).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(v) = resp.payload.as_ref().map(|p| p.to_value()).filter(|v| v["state"].is_string()) {
                    this.update_status = v;
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Settings › About: the update section.
    pub fn settings_updates(&mut self, cx: &mut Context<Self>) -> Div {
        self.load_updates(cx);
        let s = self.update_status.clone();
        let state = s["state"].as_str().unwrap_or("").to_owned();
        let (key, action) = update_button(&state);
        let mut label = t(key).to_string();
        if state == "DOWNLOADING" {
            let pct = (s["progress"].as_f64().unwrap_or(0.0) * 100.0).round();
            label = format!("{label} {pct} %");
        }
        let version = s["version"].as_str().unwrap_or("").to_owned();
        let info = match state.as_str() {
            "NO_UPDATES" if self.update_checked => Some(t("OGH_UPDATE_UP_TO_DATE").to_string()),
            "ERROR" | "NOT_SUPPORTED" => s["errorMessage"].as_str().filter(|m| !m.is_empty()).map(str::to_owned),
            _ if !version.is_empty() => Some(t_args("OGH_UPDATE_AVAILABLE", &[("VERSION", &version)]).to_string()),
            _ => None,
        };
        let notes = notes_excerpt(s["notes"].as_str().unwrap_or(""), 8);
        let beta = self.update_beta;
        let channel = ["stable", "beta"]
            .into_iter()
            .map(|c| Segment {
                label: t(if c == "beta" { "OGH_UPDATE_CHANNEL_BETA" } else { "OGH_UPDATE_CHANNEL_STABLE" }),
                selected: (c == "beta") == beta,
                on_click: Box::new(cx.listener(move |this, _, _, cx| {
                    this.update_beta = c == "beta";
                    this.agent_call(ogh_protocol::Verb::Set, "/updates/channel", json!({ "name": c }), cx);
                    cx.notify();
                })),
            })
            .collect::<Vec<_>>();
        card()
            .gap(space::MD)
            .child(caption(t("SETTINGS_UPDATES_TAB")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::MD)
                    .child(button_busy(
                        "settings-updates-check",
                        label,
                        if matches!(action, UpdateAction::Download | UpdateAction::Install) { ButtonKind::Primary } else { ButtonKind::Ghost },
                        // Checking, downloading, unpacking, installing: the
                        // button shows the work in progress.
                        action == UpdateAction::None && !state.is_empty(),
                        cx.listener(move |this, _, _, cx| {
                            if action == UpdateAction::Check {
                                this.update_checked = true;
                            }
                            this.run_update_action(action, cx)
                        }),
                    ))
                    .children(info.map(|i| div().text_size(text_size::SMALL).text_color(color::text_secondary()).child(i))),
            )
            .when(!notes.is_empty() && !version.is_empty(), |d| {
                d.child(
                    div()
                        .text_size(text_size::SMALL)
                        .text_color(color::text_muted())
                        .font_weight(FontWeight::NORMAL)
                        .max_h(px(160.))
                        .overflow_hidden()
                        .child(notes),
                )
            })
            .child(toggle_row(
                "updates-automatic",
                t("APPLICATION_SETTINGS_UPDATES_ENABLE_AUTOMATIC_UPDATES"),
                Some(t("OGH_UPDATE_AUTOMATIC_DESCRIPTION")),
                self.update_auto,
                cx.listener(|this, checked: &bool, _, cx| {
                    this.update_auto = *checked;
                    this.agent_call(
                        ogh_protocol::Verb::Set,
                        "/updates/periodic_check",
                        json!({ "checkPeriodically": *checked, "downloadAutomatically": *checked }),
                        cx,
                    );
                    cx.notify();
                }),
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(space::SM)
                    .child(div().text_size(text_size::SMALL).text_color(color::text_secondary()).child(t("APPLICATION_SETTINGS_UPDATES_CHANNEL")))
                    .child(segmented("updates-channel", channel)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{UpdateAction, action_path, notes_excerpt, update_button};

    /// G HUB's button cycle, driven by the agent's states.
    #[test]
    fn button_follows_the_agent_state() {
        assert_eq!(update_button(""), ("APPLICATION_SETTINGS_UPDATES_INITIALIZING", UpdateAction::None));
        assert_eq!(update_button("NO_UPDATES").1, UpdateAction::Check);
        assert_eq!(update_button("CHECKING").1, UpdateAction::None);
        assert_eq!(update_button("UPDATE_AVAILABLE"), ("APPLICATION_SETTINGS_DOWNLOAD_UPDATE", UpdateAction::Download));
        assert_eq!(update_button("DOWNLOADING").1, UpdateAction::None);
        assert_eq!(update_button("UNPACKING").0, "APPLICATION_SETTINGS_UNPACKING_UPDATE");
        assert_eq!(update_button("READY_TO_INSTALL"), ("APPLICATION_SETTINGS_INSTALL_UPDATE", UpdateAction::Install));
        assert_eq!(update_button("ERROR"), ("APPLICATION_SETTINGS_UPDATE_ERROR", UpdateAction::Check));
        assert_eq!(action_path(UpdateAction::Install), Some("/updates/install"));
        assert_eq!(action_path(UpdateAction::None), None);
        for (key, _) in ["", "CHECKING", "INSTALLING", "NOT_SUPPORTED", "NO_UPDATES"].map(update_button) {
            assert_ne!(crate::i18n::t(key).as_ref(), key, "{key} is translated");
        }
    }

    #[test]
    fn notes_are_cut() {
        assert_eq!(notes_excerpt("# 0.3\n\n- a\n- b\n- c", 3), "# 0.3\n- a\n- b");
    }
}
