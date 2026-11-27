//! "Non-interactive device" notice (F-DEV-08), G HUB's
//! `NON_INTERACTIVE_DEVICE_NOTICE_OVERLAY`: a device whose
//! `capabilities.nonInteractive` is set has no panel. G HUB keeps it off
//! the home screen and, when it shows up, lists it in this notice ("G HUB
//! is not required for the following device") with a "don't show this
//! message again" box and a close button.
//!
//! Conditions read in G HUB's renderer: the overlay opens while a present
//! non-interactive device's model is neither in the configuration's
//! `nonInteractivePrompted` (saved by the box) nor in the session's list
//! (filled on close, emptied of a model when its device goes away); it lists
//! the present non-interactive devices whose model is not saved.
//!
//! HYPOTHESIS: G HUB never opens a page for such a device (it has no card);
//! Open G HUB shows the notice again if one is opened some other way, rather
//! than an empty page.

use gpui_kit::base::{Presence, Transition};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::app::OpenGHubApp;
use crate::i18n::t;
use crate::mock::Device;
use crate::theme::{color, motion, space, text_size};
use crate::widgets::{button, dialog_title, modal, ButtonKind};

/// Session state of the notice.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct NonInteractiveNotice {
    /// Models saved as "don't show again" (`nonInteractivePrompted`).
    pub prompted: Vec<String>,
    /// Models already announced this session.
    pub session: Vec<String>,
    /// Model whose page was asked for: shown even if saved or announced.
    pub forced: Option<String>,
    /// State of the "don't show again" box.
    pub dont_show_again: bool,
}

/// G HUB's `C$`: a present device without a panel.
fn eligible(d: &Device) -> bool {
    d.non_interactive && d.state != "ABSENT"
}

impl NonInteractiveNotice {
    /// Names listed by the notice, or none when it is closed.
    pub fn listed(&self, devices: &[Device]) -> Vec<String> {
        let forced = |d: &Device| self.forced.as_deref() == Some(d.device_model.as_str());
        let due = devices.iter().any(|d| {
            eligible(d) && (forced(d) || (!self.prompted.contains(&d.device_model) && !self.session.contains(&d.device_model)))
        });
        if !due {
            return Vec::new();
        }
        devices
            .iter()
            .filter(|d| eligible(d) && (forced(d) || !self.prompted.contains(&d.device_model)))
            .map(|d| d.display_name.clone())
            .collect()
    }

    /// The devices went away: their models may be announced again.
    pub fn forget_absent(&mut self, devices: &[Device]) {
        self.session.retain(|m| devices.iter().any(|d| eligible(d) && d.device_model == *m));
        if self.forced.as_ref().is_some_and(|m| !devices.iter().any(|d| eligible(d) && d.device_model == *m)) {
            self.forced = None;
        }
    }

    /// Close: every listed model counts as announced; with the box ticked,
    /// returns the new `nonInteractivePrompted` list to save.
    pub fn close(&mut self, devices: &[Device]) -> Option<Vec<String>> {
        let models: Vec<String> = devices
            .iter()
            .filter(|d| eligible(d))
            .map(|d| d.device_model.clone())
            .collect();
        for m in &models {
            if !self.session.contains(m) {
                self.session.push(m.clone());
            }
        }
        self.forced = None;
        if !std::mem::take(&mut self.dont_show_again) {
            return None;
        }
        for m in models {
            if !self.prompted.contains(&m) {
                self.prompted.push(m);
            }
        }
        Some(self.prompted.clone())
    }
}

/// `nonInteractivePrompted` of a configuration's extra members.
pub fn prompted_of(extra: &serde_json::Map<String, serde_json::Value>) -> Vec<String> {
    extra
        .get("nonInteractivePrompted")
        .and_then(serde_json::Value::as_array)
        .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
        .unwrap_or_default()
}

impl OpenGHubApp {
    /// Opening the page of `device_id`: a device without a panel gets its
    /// notice instead. True when the page must not open.
    pub fn non_interactive_instead(&mut self, device_id: &str, cx: &mut Context<Self>) -> bool {
        let Some(model) = self.store.device(device_id).filter(|d| d.non_interactive).map(|d| d.device_model.clone()) else {
            return false;
        };
        self.non_interactive.forced = Some(model);
        cx.notify();
        true
    }

    /// CLOSE (or Escape): the notice goes, saved when the box is ticked.
    pub fn close_non_interactive_notice(&mut self, cx: &mut Context<Self>) {
        if let Some(list) = self.non_interactive.close(&self.store.devices) {
            self.push_configuration("nonInteractivePrompted", serde_json::json!(list), cx);
        }
        cx.notify();
    }

    /// The notice is up (not over the splash or the onboarding).
    pub fn non_interactive_notice_shown(&self) -> bool {
        !self.startup.splash_shown() && !self.onboarding.open && !self.non_interactive.listed(&self.store.devices).is_empty()
    }

    pub fn render_non_interactive_notice(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.non_interactive.forget_absent(&self.store.devices);
        let shown = self.non_interactive_notice_shown();
        let sample = Presence::new("non-interactive-notice", shown)
            .transition(Transition::new(motion::OVERLAY))
            .sample(window, cx);
        if !shown {
            // Nothing to keep while fading out: the list is already gone.
            return None;
        }
        let names = self.non_interactive.listed(&self.store.devices);
        let (scrim, card) = modal(
            "non-interactive-scrim",
            sample.progress,
            px(440.),
            cx.listener(|this, _, _, cx| this.close_non_interactive_notice(cx)),
        );
        let checked = self.non_interactive.dont_show_again;
        Some(
            scrim
                .child(
                    card.child(dialog_title(t("NON_INTERACTIVE_DEVICE_NOTICE_TITLE")))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(space::XS)
                                .text_size(text_size::BODY)
                                .text_color(color::text_secondary())
                                .children(names.into_iter().map(|n| div().child(format!("• {n}")))),
                        )
                        .child(
                            Checkbox::new("non-interactive-device-notice-checkbox")
                                .label(t("NON_INTERACTIVE_DEVICE_NOTICE_CHECKBOX"))
                                .checked(checked)
                                .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                    this.non_interactive.dont_show_again = *checked;
                                    cx.notify();
                                })),
                        )
                        .child(div().flex().justify_end().child(button(
                            "non-interactive-device-notice-submit",
                            t("NON_INTERACTIVE_DEVICE_NOTICE_BUTTON"),
                            ButtonKind::Primary,
                            cx.listener(|this, _, _, cx| this.close_non_interactive_notice(cx)),
                        ))),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{prompted_of, NonInteractiveNotice};
    use crate::mock::{Device, MockStore};

    fn device(id: &str, model: &str, non_interactive: bool) -> Device {
        let mut d = MockStore::new("en-US".into()).devices.remove(0);
        d.id = id.into();
        d.device_model = model.into();
        d.display_name = format!("Name {model}");
        d.non_interactive = non_interactive;
        d.state = "ACTIVE".into();
        d
    }

    #[test]
    fn announced_once_per_session_until_the_device_leaves() {
        let mut n = NonInteractiveNotice::default();
        let mut devices = vec![device("dev0", "g502", false), device("dev1", "headset_dongle", true)];
        assert_eq!(n.listed(&devices), ["Name headset_dongle"]);
        assert_eq!(n.close(&devices), None, "box not ticked: nothing saved");
        assert!(n.listed(&devices).is_empty());
        devices[1].state = "ABSENT".into();
        n.forget_absent(&devices);
        assert!(n.session.is_empty());
        devices[1].state = "ACTIVE".into();
        assert_eq!(n.listed(&devices).len(), 1, "announced again after coming back");
    }

    #[test]
    fn dont_show_again_saves_the_models() {
        let mut n = NonInteractiveNotice { prompted: vec!["old".into()], ..Default::default() };
        let devices = vec![device("dev1", "dongle", true)];
        n.dont_show_again = true;
        assert_eq!(n.close(&devices), Some(vec!["old".to_string(), "dongle".to_string()]));
        assert!(!n.dont_show_again);
        n.session.clear();
        assert!(n.listed(&devices).is_empty(), "saved models never show");
        // Asking for its page shows the notice anyway.
        n.forced = Some("dongle".into());
        assert_eq!(n.listed(&devices), ["Name dongle"]);
        n.close(&devices);
        assert_eq!(n.forced, None);
    }

    #[test]
    fn saved_list_is_read_from_the_configuration() {
        let extra = serde_json::json!({"nonInteractivePrompted": ["a", 3, "b"]});
        assert_eq!(prompted_of(extra.as_object().unwrap()), ["a", "b"]);
        assert!(prompted_of(&serde_json::Map::new()).is_empty());
        for key in ["NON_INTERACTIVE_DEVICE_NOTICE_TITLE", "NON_INTERACTIVE_DEVICE_NOTICE_CHECKBOX", "NON_INTERACTIVE_DEVICE_NOTICE_BUTTON"] {
            assert!(crate::i18n::has(key), "{key}");
        }
    }
}
