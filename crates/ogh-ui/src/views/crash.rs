//! F-CRA-01: G HUB's crash dialog (`#crash-handler-dialog`), local version.
//! Title, text and RESTART are G HUB's (`CRASH_*` keys); the reference id
//! has its copy button; "send feedback" (a Logitech web form) becomes
//! "open logs". Nothing goes over the network (see `crate::crash`).

use gpui_kit::assets::IconName;
use gpui_kit::base::spring;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::app::{NoticeKind, OpenGHubApp};
use crate::crash::{CrashReport, CrashSource};
use crate::i18n::t;
use crate::theme::{color, motion, space, text_size};
use crate::widgets::{ButtonKind, button, dialog_title, icon_button, modal};

/// The agent crash to show, given the one shown and the last answered:
/// a crash is offered once (the agent keeps it until acknowledged).
pub fn agent_crash_to_offer(
    shown: Option<&CrashReport>,
    answered: Option<&str>,
    agent: Option<String>,
) -> Option<CrashReport> {
    let reference_id = agent?;
    if shown.is_some() || answered == Some(reference_id.as_str()) {
        return None;
    }
    Some(CrashReport { source: CrashSource::Agent, reference_id })
}

impl OpenGHubApp {
    /// Shows the agent's crash, if new (after each refresh).
    pub fn offer_agent_crash(&mut self, agent: Option<String>) {
        if let Some(c) = agent_crash_to_offer(self.crash.as_ref(), self.crash_answered.as_deref(), agent) {
            tracing::warn!(reference = %c.reference_id, "the agent restarted after a crash");
            self.crash = Some(c);
        }
    }

    /// RESTART (and Escape, like G HUB's close): the crash is acknowledged
    /// and everything is read again from the agent.
    pub fn restart_after_crash(&mut self, cx: &mut Context<Self>) {
        let Some(c) = self.crash.take() else { return };
        match c.source {
            CrashSource::Ui => crate::crash::clear_ui_marker(&crate::crash::ui_marker_path(&crate::log_file_path())),
            CrashSource::Agent => {
                self.agent_call(ogh_protocol::Verb::Set, "/agent/crash", serde_json::json!({}), cx);
                self.crash_answered = Some(c.reference_id);
            }
        }
        self.refresh_from_agent(cx);
        cx.notify();
    }

    /// Opens the folder of the log that holds the crash.
    pub fn open_crash_logs(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.crash.as_ref().map(|c| c.source) else { return };
        let dir = match source {
            CrashSource::Ui => crate::log_file_path().parent().map(std::path::Path::to_path_buf),
            CrashSource::Agent => crate::crash::agent_log_dir(),
        };
        let opened = dir.as_deref().map(crate::crash::open_folder);
        if !matches!(opened, Some(Ok(()))) {
            tracing::warn!(?dir, ?opened, "logs folder not opened");
            self.push_toast(t("OGH_CRASH_LOGS_NOT_OPENED"), NoticeKind::Warning, cx);
        }
    }

    pub fn render_crash_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = spring(
            ElementId::Name("crash-dialog".into()),
            if self.crash.is_some() { 1.0 } else { 0.0 },
            motion::spring_card(),
            window,
            cx,
        );
        let crash = self.crash.clone()?;
        let p = p.clamp(0.0, 1.0);
        let (scrim, card) = modal("crash-handler-dialog", p, px(460.), cx.listener(|this, _, _, cx| this.restart_after_crash(cx)));
        let reference = crash.reference_id.clone();
        Some(
            scrim
                .child(
                    card.child(dialog_title(t("CRASH_ERROR_TITLE")))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(space::SM)
                                .text_size(text_size::BODY)
                                .text_color(color::text_secondary())
                                .when(crash.source == CrashSource::Agent, |d| d.child(t("OGH_CRASH_AGENT")))
                                .child(t("CRASH_ERROR_CONTENT")),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(space::SM)
                                .text_size(text_size::SMALL)
                                .text_color(color::text_muted())
                                .child(format!("{}{}", t("CRASH_REFERENCE_ID"), crash.reference_id))
                                .child(icon_button(
                                    "crash-copy-reference",
                                    IconName::Copy,
                                    t("COPY_TO_CLIPBOARD"),
                                    false,
                                    cx.listener(move |this, _, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(reference.clone()));
                                        this.push_toast(t("COPY_TO_CLIPBOARD"), NoticeKind::Info, cx);
                                    }),
                                )),
                        )
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap(space::SM)
                                .child(
                                    button(
                                        "crash-open-logs",
                                        t("OGH_CRASH_OPEN_LOGS"),
                                        ButtonKind::Ghost,
                                        cx.listener(|this, _, _, cx| this.open_crash_logs(cx)),
                                    )
                                    .child(crate::widgets::icon(IconName::FolderOpen, px(14.), color::text_secondary())),
                                )
                                .child(button(
                                    "crash-restart",
                                    t("CRASH_RESTART_BUTTON"),
                                    ButtonKind::Primary,
                                    cx.listener(|this, _, _, cx| this.restart_after_crash(cx)),
                                )),
                        ),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::agent_crash_to_offer;
    use crate::crash::{CrashReport, CrashSource};

    #[test]
    fn agent_crash_is_offered_once() {
        assert_eq!(agent_crash_to_offer(None, None, None), None);
        let c = agent_crash_to_offer(None, None, Some("A-1".into())).unwrap();
        assert_eq!(c, CrashReport { source: CrashSource::Agent, reference_id: "A-1".into() });
        // Already on screen, or answered while the agent still reports it.
        assert_eq!(agent_crash_to_offer(Some(&c), None, Some("A-1".into())), None);
        assert_eq!(agent_crash_to_offer(None, Some("A-1"), Some("A-1".into())), None);
        // A later crash is offered again.
        assert!(agent_crash_to_offer(None, Some("A-1"), Some("A-2".into())).is_some());
    }

    /// G HUB's keys, plus the Open G HUB extras of the local version.
    #[test]
    fn dialog_strings_exist() {
        for k in [
            "CRASH_ERROR_TITLE",
            "CRASH_ERROR_CONTENT",
            "CRASH_REFERENCE_ID",
            "CRASH_RESTART_BUTTON",
            "COPY_TO_CLIPBOARD",
            "OGH_CRASH_OPEN_LOGS",
            "OGH_CRASH_AGENT",
            "OGH_CRASH_LOGS_NOT_OPENED",
        ] {
            assert!(crate::i18n::has(k), "{k}");
        }
    }
}
