//! Feature tours (F-ONG-05): G HUB's `/feature-onboarding` route, opened
//! with `{feature: FKC_FEATURE_OVERLAY | DYNAMIC_SWITCHES_FEATURE_OVERLAY}`.
//! Both are slide shows on the onboarding layout (`views/onboarding.rs`);
//! banners stay hidden while one is up, as G HUB's `shouldHideNotification`.
//!
//! * Analog switches (`DYNAMIC_SWITCHES_*`): G HUB's five screens and texts.
//! * Full keyboard customization (`FKC_ONBOARDING_*`): G HUB's four chapter
//!   titles; G HUB plays a video for each (its URLs are not known), Open
//!   G HUB writes what the chapter covers instead.
//!
//! Open from Settings › General, or `openghub://feature-onboarding/<feature>`.

use crate::app::OpenGHubApp;
use crate::device_splash::slide_text;
use crate::i18n::t;
use crate::views::onboarding::{Onboarding, Step};

pub const FKC: &str = "FKC_FEATURE_OVERLAY";
pub const DYNAMIC_SWITCHES: &str = "DYNAMIC_SWITCHES_FEATURE_OVERLAY";
/// The tours, with the key of their replay button.
pub const TOURS: [(&str, &str); 2] = [(FKC, "FKC_ONBOARDING"), (DYNAMIC_SWITCHES, "DYNAMIC_SWITCHES_REPLAY_BUTTON_DEVICE_SETTINGS")];

/// A tour on screen.
#[derive(Debug, Clone)]
pub struct FeatureTour {
    pub feature: &'static str,
    pub state: Onboarding,
}

/// `(title, text)` slides of `feature`; `None` for an unknown one.
pub fn slides(feature: &str) -> Option<Vec<(String, String)>> {
    let s = |title: &str, body: &str| (crate::i18n::ui_case(&slide_text(title, "")).to_string(), slide_text(body, ""));
    match feature {
        DYNAMIC_SWITCHES => {
            let list: Vec<String> = (1..=4)
                .map(|i| format!("• {}", slide_text(&format!("DYNAMIC_SWITCHES_ONBOARDING_SCREEN_1_CONTENT_{i}"), "").trim_end_matches(':')))
                .collect();
            let mut out = vec![(crate::i18n::ui_case(&slide_text("DYNAMIC_SWITCHES_ONBOARDING_SCREEN_1_TITLE", "")).to_string(), list.join("\n"))];
            out.extend((2..=5).map(|i| {
                s(&format!("DYNAMIC_SWITCHES_ONBOARDING_SCREEN_{i}_TITLE"), &format!("DYNAMIC_SWITCHES_ONBOARDING_SCREEN_{i}_BODY"))
            }));
            Some(out)
        }
        FKC => Some(
            [
                ("FKC_ONBOARDING_GETTING_STARTED", "OGH_FKC_TOUR_GETTING_STARTED"),
                ("FKC_ONBOARDING_LAYERS", "OGH_FKC_TOUR_LAYERS"),
                ("FKC_ONBOARDING_MODIFIERS", "OGH_FKC_TOUR_MODIFIERS"),
                ("FKC_ONBOARDING_PRESETS", "OGH_FKC_TOUR_PRESETS"),
            ]
            .into_iter()
            .map(|(title, body)| s(title, body))
            .collect(),
        ),
        _ => None,
    }
}

/// The feature named by a route segment (case-insensitive).
pub fn feature_named(name: &str) -> Option<&'static str> {
    [FKC, DYNAMIC_SWITCHES].into_iter().find(|f| f.eq_ignore_ascii_case(name))
}

impl OpenGHubApp {
    /// Opens the tour of `feature` from its first slide.
    pub fn open_feature_tour(&mut self, feature: &str, cx: &mut gpui_kit::Context<Self>) {
        let Some(feature) = feature_named(feature) else { return };
        let mut state = Onboarding::default();
        state.restart();
        self.feature_tour = Some(FeatureTour { feature, state });
        cx.notify();
    }

    /// The tour is on screen (after the start-up splash and the other
    /// slide shows).
    pub fn feature_tour_shown_now(&self) -> bool {
        self.feature_tour.is_some() && !self.startup.splash_shown() && !self.onboarding.open
    }

    pub fn feature_tour_go(&mut self, step: Step, cx: &mut gpui_kit::Context<Self>) {
        let len = self.feature_tour.as_ref().and_then(|t| slides(t.feature)).map_or(0, |s| s.len());
        if self.feature_tour.as_mut().is_some_and(|t| t.state.go_in(step, len)) {
            self.feature_tour = None;
        }
        cx.notify();
    }

    /// SKIP, Escape or the last slide.
    pub fn close_feature_tour(&mut self, cx: &mut gpui_kit::Context<Self>) {
        self.feature_tour = None;
        cx.notify();
    }
}

/// Label of a tour's replay button.
pub fn replay_label(key: &str) -> gpui_kit::SharedString {
    t(key)
}

#[cfg(test)]
mod tests {
    use super::{DYNAMIC_SWITCHES, FKC, feature_named, slides};

    /// G HUB's analog switch tour (5 screens, line breaks kept) and the four
    /// FKC chapters, all translated.
    #[test]
    fn tours_have_their_slides() {
        crate::i18n::set_language("fr-FR");
        let d = slides(DYNAMIC_SWITCHES).unwrap();
        assert_eq!(d.len(), 5);
        assert_eq!(d[0].0, "Aperçu du switch analogique");
        assert!(d[0].1.contains("• Déclencheur rapide"));
        assert_eq!(d[1].0, "Point d’actionnement");
        assert!(d[1].1.contains('\n') && !d[1].1.contains("{LINE_BREAK}"));
        let f = slides(FKC).unwrap();
        assert_eq!(f.len(), 4);
        assert_eq!(f[0].0, "Première utilisation");
        assert!(f.iter().all(|(_, body)| !body.starts_with("OGH_")), "bodies are translated");
        assert_eq!(feature_named("fkc_feature_overlay"), Some(FKC));
        assert_eq!(slides("OTHER"), None);
        crate::i18n::set_language("en-US");
    }
}
