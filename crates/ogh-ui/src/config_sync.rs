//! Configuration import / export from the UI: the first-launch G HUB import
//! offer, and the settings page actions (export to a portable file, import
//! a file or G HUB's settings). The agent does the work
//! (`/ghub/import`, `/config/export`, `/config/import`); it broadcasts the
//! new configuration, which refreshes the views.

use std::path::PathBuf;

use gpui_kit::*;
use ogh_protocol::Verb;
use serde_json::{Value, json};

use crate::app::{Confirm, ConfirmAction, NoticeKind, OpenGHubApp};
use crate::i18n::{t, t_args};

/// Suggested name of an exported file.
pub const EXPORT_FILE_NAME: &str = "open-g-hub-config.oghconfig";

#[derive(serde::Deserialize, Default)]
#[serde(default)]
struct ImportResult {
    applications: usize,
    profiles: usize,
}

#[derive(serde::Deserialize, Default)]
#[serde(default)]
struct GhubStatus {
    available: bool,
    offered: bool,
}

impl OpenGHubApp {
    /// After the first agent answer: offers the G HUB import once, when G
    /// HUB's settings are on this machine.
    pub fn offer_ghub_import(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.agent.clone() else { return };
        cx.spawn(async move |this, cx| {
            let r = cx.background_spawn(async move { client.get("/ghub/import") }).await;
            let status: GhubStatus = r.payload.as_ref().and_then(|p| p.unpack().ok()).unwrap_or_default();
            if status.available && !status.offered {
                let _ = this.update(cx, |this, cx| {
                    if this.confirm.is_none() {
                        this.confirm = Some(Confirm {
                            title: t("OGH_GHUB_IMPORT_TITLE"),
                            message: t("OGH_GHUB_IMPORT_MESSAGE"),
                            action: ConfirmAction::OfferGhubImport,
                            confirm_label: t("OGH_GHUB_IMPORT_ACCEPT"),
                            danger: false,
                            alternative: None,
                        });
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    /// Imports G HUB's settings (`true`) or declines the offer (`false`).
    pub fn import_ghub(&mut self, import: bool, cx: &mut Context<Self>) {
        self.config_request("/ghub/import", json!({ "import": import }), import, cx);
    }

    /// Replaces the configuration with `path`.
    pub fn import_config_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let path = path.display().to_string();
        self.config_request("/config/import", json!({ "path": path }), true, cx);
    }

    /// Sends an import request; reports the result when `report` is set.
    fn config_request(&mut self, path: &'static str, body: Value, report: bool, cx: &mut Context<Self>) {
        let Some(client) = self.agent.clone() else { return };
        cx.spawn(async move |this, cx| {
            let r = cx.background_spawn(async move { client.request(Verb::Set, path, Some(body)) }).await;
            let ok = r.code().is_success();
            let what = r.result.as_ref().map(|x| x.what.clone()).unwrap_or_default();
            let result: ImportResult = r.payload.as_ref().and_then(|p| p.unpack().ok()).unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                if !ok {
                    tracing::warn!(%path, %what, "configuration import refused");
                    this.push_toast(t_args("OGH_CONFIG_IMPORT_FAILED", &[("ERROR", &what)]), NoticeKind::Warning, cx);
                } else if report {
                    this.push_toast(
                        t_args(
                            "OGH_CONFIG_IMPORTED",
                            &[("APPS", &result.applications.to_string()), ("PROFILES", &result.profiles.to_string())],
                        ),
                        NoticeKind::Success,
                        cx,
                    );
                }
                this.refresh_from_agent(cx);
            });
        })
        .detach();
    }

    /// Asks where to save, then exports the configuration there.
    pub fn export_config(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.agent.clone() else { return };
        let dir = dirs_home();
        let picked = cx.prompt_for_new_path(&dir, Some(EXPORT_FILE_NAME));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = picked.await else { return };
            let body = json!({ "path": path.display().to_string() });
            let r = cx.background_spawn(async move { client.request(Verb::Set, "/config/export", Some(body)) }).await;
            let what = r.result.as_ref().map(|x| x.what.clone()).unwrap_or_default();
            let ok = r.code().is_success();
            let _ = this.update(cx, |this, cx| {
                let shown = path.display().to_string();
                if ok {
                    this.push_toast(t_args("OGH_CONFIG_EXPORTED", &[("PATH", &shown)]), NoticeKind::Success, cx);
                } else {
                    this.push_toast(t_args("OGH_CONFIG_EXPORT_FAILED", &[("ERROR", &what)]), NoticeKind::Warning, cx);
                }
            });
        })
        .detach();
    }

    /// Asks for a file, then confirms before replacing the configuration.
    pub fn pick_config_file(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("OGH_CONFIG_IMPORT")),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let _ = this.update(cx, |this, cx| {
                let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                this.confirm = Some(Confirm {
                    title: t("OGH_CONFIG_REPLACE_TITLE"),
                    message: t_args("OGH_CONFIG_REPLACE_MESSAGE", &[("SOURCE", &name)]),
                    action: ConfirmAction::ImportConfig(path),
                    confirm_label: t("OGH_GHUB_IMPORT_ACCEPT"),
                    danger: true,
                    alternative: None,
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// Settings page: confirms, then imports G HUB's settings.
    pub fn confirm_ghub_import(&mut self, cx: &mut Context<Self>) {
        self.confirm = Some(Confirm {
            title: t("OGH_CONFIG_REPLACE_TITLE"),
            message: t_args("OGH_CONFIG_REPLACE_MESSAGE", &[("SOURCE", "Logitech G HUB")]),
            action: ConfirmAction::ImportGhub,
            confirm_label: t("OGH_GHUB_IMPORT_ACCEPT"),
            danger: true,
            alternative: None,
        });
        cx.notify();
    }
}

/// The user's home folder (documents are not always present).
pub(crate) fn dirs_home() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}
