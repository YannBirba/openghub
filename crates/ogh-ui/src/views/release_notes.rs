//! Release notes of Open G HUB (F-UPD-04), G HUB's `/release_notes`
//! screen: after an update, the notes of the running version (the agent's
//! `GET /resources/release_notes`, a section of the built-in
//! `CHANGELOG.md`) are shown once; closing them sends
//! `SET /resources/release_notes {seen: true}`, which the agent keeps in
//! its settings.
//!
//! On the first start the onboarding stands in for them: they are marked
//! read when it ends, without being shown. HYPOTHESIS: G HUB's choice on a
//! first start is not observed.

use gpui_kit::base::{Presence, Transition};
use gpui_kit::prelude::*;
use gpui_kit::*;
use ogh_protocol::Verb;

use crate::app::OpenGHubApp;
use crate::i18n::{t, t_args};
use crate::theme::{color, motion, space, text_size};
use crate::widgets::{button, dialog_title, modal, ButtonKind};

/// The agent's answer (`content`, `seen`, `version`).
#[derive(Debug, Default, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(default)]
pub struct ReleaseNotes {
    /// Markdown list of the changes.
    pub content: String,
    /// Already read for this version.
    pub seen: bool,
    /// Version the notes belong to.
    pub version: String,
}

/// Session state of the screen.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ReleaseNotesScreen {
    /// The screen is up.
    pub open: bool,
    /// The agent's notes, once read.
    pub notes: Option<ReleaseNotes>,
}

/// Whether to show the notes at start-up: not read yet, not on the first
/// start (the onboarding is up) and not in demo mode.
pub fn should_open(notes: &ReleaseNotes, first_start: bool, demo: bool) -> bool {
    !notes.seen && !first_start && !demo
}

/// The points of a Markdown list (`- ` or `* `); a line that is not a
/// point continues the previous one. Blank lines are skipped.
pub fn items(content: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in content.lines().map(str::trim).filter(|l| !l.is_empty()) {
        match line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            Some(point) => out.push(point.trim().to_owned()),
            None => match out.last_mut() {
                Some(last) => {
                    last.push(' ');
                    last.push_str(line);
                }
                None => out.push(line.to_owned()),
            },
        }
    }
    out
}

impl ReleaseNotesScreen {
    /// The first notes from the agent: opens the screen if needed. Later
    /// answers are ignored (the screen's own `seen` wins).
    pub fn received(&mut self, notes: ReleaseNotes, first_start: bool, demo: bool) {
        if self.notes.is_none() {
            self.open = should_open(&notes, first_start, demo);
            self.notes = Some(notes);
        }
    }

    /// Closes the screen; `true` when the notes must be saved as read.
    pub fn close(&mut self) -> bool {
        self.open = false;
        match &mut self.notes {
            Some(n) if !n.seen => {
                n.seen = true;
                true
            }
            _ => false,
        }
    }
}

impl OpenGHubApp {
    /// The screen is on screen (no splash, no onboarding over it).
    pub fn release_notes_shown(&self) -> bool {
        self.release_notes.open && !self.startup.splash_shown() && !self.onboarding.open
    }

    /// Closes the screen (or, after the onboarding, marks the notes read
    /// without showing them).
    pub fn close_release_notes(&mut self, cx: &mut Context<Self>) {
        if self.release_notes.close() {
            self.agent_call(Verb::Set, "/resources/release_notes", serde_json::json!({ "seen": true }), cx);
        }
        cx.notify();
    }

    pub fn render_release_notes(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let shown = self.release_notes_shown();
        let sample = Presence::new("release-notes", shown)
            .transition(Transition::new(motion::OVERLAY))
            .sample(window, cx);
        let notes = self.release_notes.notes.as_ref().filter(|_| shown)?;
        let points = items(&notes.content);
        let title = t_args("OGH_RELEASE_NOTES_TITLE", &[("VERSION", notes.version.as_str())]);
        let (scrim, card) = modal(
            "release-notes-scrim",
            sample.progress,
            px(520.),
            cx.listener(|this, _, _, cx| this.close_release_notes(cx)),
        );
        let body = if points.is_empty() {
            div().child(t("RELEASE_NOTES_NO_NOTES")).into_any_element()
        } else {
            div()
                .id("release-notes-list")
                .max_h(px(360.))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(space::SM)
                .children(points.into_iter().map(|p| div().child(format!("• {p}"))))
                .into_any_element()
        };
        Some(
            scrim
                .child(
                    card.child(dialog_title(title))
                        .child(
                            div()
                                .text_size(text_size::SMALL)
                                .text_color(color::text_muted())
                                .child(t("RELEASE_NOTES_NEW_VERSION")),
                        )
                        .child(
                            div()
                                .text_size(text_size::BODY)
                                .text_color(color::text_secondary())
                                .child(body),
                        )
                        .child(div().flex().justify_end().child(button(
                            "release-notes-close",
                            t("RELEASE_NOTES_GOT_IT_BUTTON"),
                            ButtonKind::Primary,
                            cx.listener(|this, _, _, cx| this.close_release_notes(cx)),
                        ))),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{items, should_open, ReleaseNotes, ReleaseNotesScreen};

    fn notes(seen: bool) -> ReleaseNotes {
        ReleaseNotes { content: "- one\n- two\n".into(), seen, version: "0.1.0".into() }
    }

    #[test]
    fn shown_once_after_an_update_only() {
        assert!(should_open(&notes(false), false, false));
        assert!(!should_open(&notes(true), false, false));
        // First start: the onboarding instead.
        assert!(!should_open(&notes(false), true, false));
        assert!(!should_open(&notes(false), false, true));
    }

    #[test]
    fn closing_marks_read_once() {
        let mut s = ReleaseNotesScreen::default();
        s.received(notes(false), false, false);
        assert!(s.open);
        // Later snapshots do not reopen it.
        assert!(s.close());
        assert!(!s.open);
        s.received(notes(false), false, false);
        assert!(!s.open);
        assert!(!s.close(), "already marked read");
        // After the onboarding: marked read without being shown.
        let mut s = ReleaseNotesScreen::default();
        s.received(notes(false), true, false);
        assert!(!s.open);
        assert!(s.close());
        let mut s = ReleaseNotesScreen::default();
        s.received(notes(true), true, false);
        assert!(!s.close(), "nothing to save");
    }

    #[test]
    fn points_of_the_list() {
        assert_eq!(items("- one\n  continued\n\n* two\n"), ["one continued", "two"]);
        assert_eq!(items("plain\n- point"), ["plain", "point"]);
        assert!(items("").is_empty());
    }
}
