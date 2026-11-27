//! Coach marks (F-ONG-06): one-time hints with G HUB's texts, dismissed by
//! "GOT IT". The ids seen are kept in the configuration's
//! `seenCoachMarks` (G HUB's member) and can be reset from the settings.

use gpui_kit::base::{Presence, Transition};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::app::{OpenGHubApp, Route, Tool};
use crate::i18n::t;
use crate::theme::{color, layout, motion, radius, space, text_size};
use crate::widgets::{button, ButtonKind};

/// Where a hint sits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Anchor {
    /// Under the active profile selector (top bar, centre).
    ProfileSelector,
    /// Top of the device's side panel.
    SidePanel,
}

/// `(id, text key, anchor)` of the hints Open G HUB shows.
const MARKS: &[(&str, &str, Anchor)] = &[
    ("APPLICATION_BAR_PROFILE", "COACH_MARKS_APPLICATION_BAR_PROFILE", Anchor::ProfileSelector),
    ("DPI_CHANGE", "COACH_MARKS_DPI_CHANGE", Anchor::SidePanel),
];

/// The hint to show on `route` (with `tool` open on a device), if not seen.
pub(crate) fn pending(route: &Route, tool: Option<Tool>, seen: &[String]) -> Option<(&'static str, &'static str)> {
    MARKS
        .iter()
        .filter(|(id, _, _)| !seen.iter().any(|s| s == id))
        .find(|(_, _, anchor)| match anchor {
            Anchor::ProfileSelector => *route == Route::Home,
            Anchor::SidePanel => matches!(route, Route::Device(_)) && tool == Some(Tool::Sensitivity),
        })
        .map(|(id, key, _)| (*id, *key))
}

/// F-SET-05 "Watch the tutorial again" (G HUB's `RESET_COACH_MARKS`): the
/// onboarding slide show (F-ONG-02) starts again from its first slide and
/// every hint counts as unseen.
pub(crate) fn reset_tutorial(onboarding: &mut crate::views::onboarding::Onboarding, seen: &mut Vec<String>) {
    onboarding.restart();
    seen.clear();
}

fn anchor_of(id: &str) -> Anchor {
    MARKS.iter().find(|(m, _, _)| *m == id).map_or(Anchor::ProfileSelector, |(_, _, a)| *a)
}

impl OpenGHubApp {
    /// Marks hint `id` seen and saves the list.
    fn dismiss_coach_mark(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.seen_coach_marks.iter().any(|s| s == id) {
            self.seen_coach_marks.push(id.to_owned());
        }
        let list = serde_json::json!(self.seen_coach_marks);
        self.push_configuration("seenCoachMarks", list, cx);
        cx.notify();
    }

    /// "Watch the tutorial again": the onboarding slide show (F-ONG-02)
    /// opens again and every hint shows again after it.
    pub fn reset_coach_marks(&mut self, cx: &mut Context<Self>) {
        reset_tutorial(&mut self.onboarding, &mut self.seen_coach_marks);
        self.push_configuration("seenCoachMarks", serde_json::json!([]), cx);
        cx.notify();
    }

    /// The pending hint of the current screen (none during start-up or a
    /// dialog).
    pub fn render_coach_mark(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.startup.splash_shown() || self.confirm.is_some() || self.onboarding.open {
            return None;
        }
        let tool = self.current_device_id().and_then(|d| self.device_ui(&d).and_then(|u| u.tool));
        let (id, key) = pending(&self.route, tool, &self.seen_coach_marks)?;
        let p = Presence::new(ElementId::Name(format!("coach-{id}").into()), true)
            .transition(Transition::new(motion::TOAST_SLIDE))
            .sample(window, cx)
            .progress;
        let card = div()
            .id("coach-mark")
            .absolute()
            .w(px(300.))
            .flex()
            .flex_col()
            .gap(space::MD)
            .p(space::LG)
            .rounded(radius::LG)
            .bg(color::surface())
            .border_1()
            .border_color(color::accent().opacity(0.6))
            .shadow(crate::theme::elevation())
            .opacity(p)
            .occlude()
            .child(div().text_size(text_size::SMALL).text_color(color::text()).child(t(key)))
            .child(div().flex().justify_end().child(button(
                "coach-dismiss",
                t("COACH_MARKS_DISMISS_BUTTON_TEXT"),
                ButtonKind::Primary,
                cx.listener(move |this, _, _, cx| this.dismiss_coach_mark(id, cx)),
            )));
        let top = layout::TOP_BAR_HEIGHT + px(8.) + px((1.0 - p) * 8.0);
        Some(match anchor_of(id) {
            Anchor::ProfileSelector => div()
                .absolute()
                .top(top)
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(card.relative())
                .into_any_element(),
            Anchor::SidePanel => card.top(top + px(60.)).right(space::XXL).into_any_element(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{pending, reset_tutorial, Route, Tool, MARKS};
    use crate::views::onboarding::{next_in, Onboarding, SLIDES};

    #[test]
    fn watching_the_tutorial_again_resets_hints_and_onboarding() {
        let mut o = Onboarding::default();
        o.restart();
        while !o.go(next_in(o.slide, SLIDES.len())) {}
        assert!(!o.open);
        let mut seen = vec!["APPLICATION_BAR_PROFILE".to_string(), "DPI_CHANGE".to_string()];
        let before = o.transitions;
        reset_tutorial(&mut o, &mut seen);
        assert_eq!((o.open, o.slide, o.backwards), (true, 0, false));
        assert!(o.transitions > before, "fresh slide-in");
        assert!(seen.is_empty());
        assert_eq!(pending(&Route::Home, None, &seen).map(|m| m.0), Some("APPLICATION_BAR_PROFILE"));
    }

    #[test]
    fn hints_follow_the_screen_and_the_seen_list() {
        let none: Vec<String> = Vec::new();
        assert_eq!(pending(&Route::Home, None, &none).map(|m| m.0), Some("APPLICATION_BAR_PROFILE"));
        let dev = Route::Device("dev00000000".into());
        assert_eq!(pending(&dev, Some(Tool::Sensitivity), &none).map(|m| m.0), Some("DPI_CHANGE"));
        assert_eq!(pending(&dev, Some(Tool::Lighting), &none), None);
        assert_eq!(pending(&Route::Settings, None, &none), None);
        let seen = vec!["APPLICATION_BAR_PROFILE".to_string()];
        assert_eq!(pending(&Route::Home, None, &seen), None);
        for (_, key, _) in MARKS {
            assert!(crate::i18n::has(key), "{key}");
        }
    }
}
