//! First-launch onboarding (F-ONG-02): G HUB's introduction slides, shown
//! once after the splash while the configuration's `onboardingShown` is
//! false, then saved as shown. Open G HUB has no account nor cloud: the
//! analytics, community (Logi ID) and marketing e-mail screens are left out.

use gpui_kit::base::{spring, Presence, Transition};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::app::OpenGHubApp;
use crate::i18n::t;
use crate::theme::{color, motion, radius, space, text_size};
use crate::widgets::{button, ButtonKind};

/// `(title key, text key)` of the slides, in order.
pub const SLIDES: &[(&str, &str)] = &[
    ("ONBOARDING_SCREEN_2_HEADER", "ONBOARDING_SCREEN_2_TEXT"),
    ("ONBOARDING_SCREEN_3_HEADER", "ONBOARDING_SCREEN_3_TEXT"),
    ("ONBOARDING_SCREEN_4_HEADER", "ONBOARDING_SCREEN_4_TEXT"),
    ("ONBOARDING_SCREEN_5_HEADER", "ONBOARDING_SCREEN_5_TEXT"),
    ("ONBOARDING_SCREEN_6_HEADER", "ONBOARDING_SCREEN_6_TEXT"),
];

/// F-ONG-07: G HUB's `intro-text` / `text-show` (the title rises and
/// appears, then the description fades in) as `(start, end)` fractions of
/// [`TEXT_SHOW`]. Reduced motion makes the presence finish at once.
const TITLE_PHASE: (f32, f32) = (0.0, 0.6);
const TEXT_PHASE: (f32, f32) = (0.35, 1.0);

/// Length of the staggered title then text appearance.
const TEXT_SHOW: std::time::Duration = std::time::Duration::from_millis(700);

/// Rise of the title, in pixels, before it settles.
const TITLE_RISE: f32 = 24.0;

/// Progress of a staggered part: `p` (0..1 of the whole appearance)
/// rescaled to `phase`, clamped.
pub fn staggered(p: f32, phase: (f32, f32)) -> f32 {
    let (start, end) = phase;
    if end <= start {
        return if p >= end { 1.0 } else { 0.0 };
    }
    ((p - start) / (end - start)).clamp(0.0, 1.0)
}

/// Where the slide show stands.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Onboarding {
    /// The overlay is up.
    pub open: bool,
    /// Index of the current slide.
    pub slide: usize,
    /// Slide changes so far (fresh key for each slide-in).
    pub transitions: u64,
    /// The last change went backwards (the slide comes in from the left).
    pub backwards: bool,
}

/// What a navigation button leads to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Show this slide.
    Slide(usize),
    /// Close the slide show and save it as shown.
    Finish,
}

/// Whether to open the slide show at start-up: not seen yet, and in demo
/// mode only when `OGH_DEMO_ONBOARDING=1` asks for it.
pub fn should_open(onboarding_shown: bool, demo: bool, demo_forced: bool) -> bool {
    !onboarding_shown && (!demo || demo_forced)
}

/// NEXT from `slide` in a show of `len` slides (FINISH on the last one).
pub fn next_in(slide: usize, len: usize) -> Step {
    if slide + 1 < len {
        Step::Slide(slide + 1)
    } else {
        Step::Finish
    }
}

/// BACK from `slide` (none on the first one).
pub fn previous(slide: usize) -> Option<usize> {
    slide.checked_sub(1)
}

pub fn is_last_in(slide: usize, len: usize) -> bool {
    slide + 1 >= len
}

/// Which slide show is on screen: the first-launch one (F-ONG-02) or the
/// presentation of a new device (F-ONG-04), which reuses its layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Show {
    First,
    Device,
    /// F-ONG-05: a feature tour.
    Feature,
}

impl Show {
    fn id(self) -> &'static str {
        match self {
            Show::First => "onboarding",
            Show::Device => "device-splash",
            Show::Feature => "feature-onboarding",
        }
    }

    fn skip_key(self) -> &'static str {
        match self {
            Show::First | Show::Feature => "ONBOARDING_SCREEN_SKIP_BUTTON",
            Show::Device => "DEVICE_ONBOARDING_SLIDE_SHOW_SKIP_BUTTON_TEXT",
        }
    }

    fn finish_key(self) -> &'static str {
        match self {
            Show::First | Show::Feature => "BUTTON_FINISH",
            Show::Device => "INSTALLER_GENERIC_LETS_PARTY",
        }
    }
}

impl Onboarding {
    /// Starts again from the first slide.
    pub fn restart(&mut self) {
        self.open = true;
        self.slide = 0;
        self.backwards = false;
        self.transitions += 1;
    }

    /// Moves to `step`; true when the slide show is over.
    pub fn go(&mut self, step: Step) -> bool {
        self.go_in(step, SLIDES.len())
    }

    /// [`Self::go`] in a show of `len` slides.
    pub fn go_in(&mut self, step: Step, len: usize) -> bool {
        match step {
            Step::Slide(i) => {
                self.backwards = i < self.slide;
                self.slide = i.min(len.saturating_sub(1));
                self.transitions += 1;
                false
            }
            Step::Finish => {
                self.open = false;
                true
            }
        }
    }
}

fn demo_onboarding_forced() -> bool {
    std::env::var("OGH_DEMO_ONBOARDING").is_ok_and(|v| v != "0")
}

impl OpenGHubApp {
    /// First configuration from the agent: open the slide show if needed.
    pub fn onboarding_from_configuration(&mut self, onboarding_shown: bool) {
        if should_open(onboarding_shown, crate::agent_link::demo_requested(), demo_onboarding_forced()) {
            self.onboarding.restart();
        }
    }

    fn onboarding_go(&mut self, step: Step, cx: &mut Context<Self>) {
        if self.onboarding.go(step) {
            self.push_configuration("onboardingShown", serde_json::Value::Bool(true), cx);
            // F-UPD-04: the onboarding stood in for the release notes.
            if !self.release_notes.open {
                self.close_release_notes(cx);
            }
        }
        cx.notify();
    }

    /// SKIP (and Escape): the slide show ends, saved as shown.
    pub fn skip_onboarding(&mut self, cx: &mut Context<Self>) {
        self.onboarding_go(Step::Finish, cx);
    }

    /// The overlay is on screen (start-up splash gone).
    pub fn onboarding_shown_now(&self) -> bool {
        self.onboarding.open && !self.startup.splash_shown()
    }

    /// F-ONG-04: the device presentation is on screen (after the start-up
    /// splash and the first-launch slides).
    pub fn device_splash_shown_now(&self) -> bool {
        self.device_splash.is_some() && !self.startup.splash_shown() && !self.onboarding.open
    }

    fn slides_go(&mut self, show: Show, step: Step, cx: &mut Context<Self>) {
        match show {
            Show::First => self.onboarding_go(step, cx),
            Show::Device => self.device_splash_go(step, cx),
            Show::Feature => self.feature_tour_go(step, cx),
        }
    }

    fn device_splash_go(&mut self, step: Step, cx: &mut Context<Self>) {
        let over = self.device_splash.as_mut().is_some_and(|s| s.state.go_in(step, s.slides.len()));
        if over {
            self.finish_device_splash(cx);
        }
        cx.notify();
    }

    /// SKIP (and Escape) or the last slide: the presentation closes and is
    /// stored as seen on every connected device of the model, like G HUB.
    pub fn finish_device_splash(&mut self, cx: &mut Context<Self>) {
        let Some(splash) = self.device_splash.take() else {
            return;
        };
        self.device_splash_done.insert(crate::device_splash::base_model(&splash.model).to_owned());
        let ids: Vec<String> = self
            .store
            .devices
            .iter()
            .filter(|d| d.id == splash.device_id || d.device_model == splash.model)
            .map(|d| d.id.clone())
            .collect();
        let calls = ids
            .iter()
            .map(|id| {
                (
                    ogh_protocol::Verb::Set,
                    format!("/devices/{id}/persistent_data"),
                    crate::device_splash::seen_payload(),
                )
            })
            .collect();
        self.device_splash_seen.extend(ids);
        self.agent_calls(calls, cx);
        cx.notify();
    }

    pub fn render_onboarding(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.onboarding_shown_now() {
            let slides = SLIDES.iter().map(|(title, text)| (crate::i18n::ui_case(&t(title)).to_string(), t(text).to_string())).collect();
            return Some(self.render_slides(Show::First, self.onboarding.clone(), slides, window, cx));
        }
        // F-ONG-04: G HUB closes the presentation when its device goes.
        if let Some(splash) = &self.device_splash {
            if !self.store.device(&splash.device_id).is_some_and(|d| d.is_ready()) {
                self.device_splash = None;
            }
        }
        if !self.device_splash_shown_now() {
            if !self.feature_tour_shown_now() {
                return None;
            }
            let tour = self.feature_tour.clone()?;
            let slides = crate::views::feature_tour::slides(tour.feature)?;
            return Some(self.render_slides(Show::Feature, tour.state, slides, window, cx));
        }
        let splash = self.device_splash.clone()?;
        let slides = splash
            .slides
            .iter()
            .map(|s| {
                let body: Vec<String> = s.body.iter().map(|k| crate::device_splash::slide_text(k, &splash.name)).collect();
                (crate::i18n::ui_case(&crate::device_splash::slide_text(s.title, &splash.name)).to_string(), body.join("\n"))
            })
            .collect();
        Some(self.render_slides(Show::Device, splash.state, slides, window, cx))
    }

    /// One slide show: `slides` are `(title, text)`, `state` where it stands.
    fn render_slides(
        &mut self,
        show: Show,
        state: Onboarding,
        slides: Vec<(String, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = show.id();
        let n = slides.len().max(1);
        let slide = state.slide.min(n - 1);
        let (title, text) = slides.get(slide).cloned().unwrap_or_default();
        // The overlay fades in once; each slide slides in from its side.
        let shown = Presence::new(SharedString::from(format!("{id}-overlay")), true)
            .transition(Transition::new(motion::PAGE_ENTER))
            .sample(window, cx)
            .progress;
        let p = Presence::new(SharedString::from(format!("{id}-slide-{}", state.transitions)), true)
            .transition(Transition::new(motion::PAGE_ENTER))
            .sample(window, cx)
            .progress;
        let words = Presence::new(SharedString::from(format!("{id}-text-{}", state.transitions)), true)
            .transition(Transition::new(TEXT_SHOW))
            .sample(window, cx)
            .progress;
        let (title_p, text_p) = (staggered(words, TITLE_PHASE), staggered(words, TEXT_PHASE));
        let dir = if state.backwards { -1.0 } else { 1.0 };
        // Position dots: the wide marker springs to the current slide.
        let marker = spring(SharedString::from(format!("{id}-dots")), slide as f32, motion::spring_control(), window, cx);
        let dot_w = 8.0;
        let gap = 8.0;
        let dots = div()
            .relative()
            .h(px(dot_w))
            .w(px(n as f32 * dot_w + (n - 1) as f32 * gap))
            .children((0..n).map(move |i| {
                div()
                    .absolute()
                    .top_0()
                    .left(px(i as f32 * (dot_w + gap)))
                    .size(px(dot_w))
                    .rounded(radius::PILL)
                    .bg(color::border_strong())
            }))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left(px(marker.clamp(0.0, (n - 1) as f32) * (dot_w + gap)))
                    .size(px(dot_w))
                    .rounded(radius::PILL)
                    .bg(color::accent()),
            );
        let last = is_last_in(slide, n);
        let back = previous(slide).map(|prev| {
            button(
                SharedString::from(format!("{id}-back")),
                t("BACK"),
                ButtonKind::Ghost,
                cx.listener(move |this, _, _, cx| this.slides_go(show, Step::Slide(prev), cx)),
            )
        });
        let forward = button(
            SharedString::from(format!("{id}-next")),
            if last { t(show.finish_key()) } else { t("ONBOARDING_SCREEN_NEXT_BUTTON") },
            ButtonKind::Primary,
            cx.listener(move |this, _, _, cx| this.slides_go(show, next_in(slide, n), cx)),
        );
        let skip = (!last).then(|| {
            button(
                SharedString::from(format!("{id}-skip")),
                t(show.skip_key()),
                ButtonKind::Ghost,
                cx.listener(move |this, _, _, cx| this.slides_go(show, Step::Finish, cx)),
            )
        });
        // A plain accent ring with the slide number (no Logitech art).
        let emblem = div()
            .size(px(96.))
            .rounded(radius::PILL)
            .border_2()
            .border_color(color::accent())
            .bg(color::accent_soft())
            .flex()
            .items_center()
            .justify_center()
            .text_size(text_size::DISPLAY)
            .font_weight(FontWeight::MEDIUM)
            .text_color(color::accent())
            .child(format!("{}", slide + 1));
        let content = div()
            .ml(px((1.0 - p) * 32.0 * dir))
            .opacity(p)
            .flex()
            .flex_col()
            .items_center()
            .gap(space::LG)
            .max_w(px(560.))
            .child(emblem)
            .child(
                div()
                    .mt(px((1.0 - title_p) * TITLE_RISE))
                    .opacity(title_p)
                    .text_size(text_size::DISPLAY)
                    .font_weight(FontWeight::MEDIUM)
                    .text_center()
                    .child(title),
            )
            .child(
                div()
                    .opacity(text_p)
                    .text_size(text_size::BODY)
                    .text_color(color::text_muted())
                    .text_center()
                    .child(text),
            );
        div()
            .id(id)
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .bg(color::bg())
            .opacity(shown)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(space::XXL)
            .p(space::XXL)
            .child(content)
            .child(dots)
            .child(
                div()
                    .w(px(560.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().flex().gap(space::SM).children(skip))
                    .child(div().flex().gap(space::SM).children(back).child(forward)),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        is_last_in, next_in, previous, should_open, staggered, Onboarding, Step, SLIDES, TEXT_PHASE,
        TITLE_PHASE,
    };

    /// F-ONG-04: a show of any length walks its own slides.
    #[test]
    fn shows_of_other_lengths_walk_their_slides() {
        assert_eq!(next_in(0, 2), Step::Slide(1));
        assert_eq!(next_in(1, 2), Step::Finish);
        assert!(is_last_in(1, 2) && !is_last_in(0, 2));
        let mut o = Onboarding::default();
        o.restart();
        assert!(!o.go_in(Step::Slide(9), 2));
        assert_eq!(o.slide, 1);
        assert!(o.go_in(next_in(o.slide, 2), 2));
        assert!(!o.open);
    }

    #[test]
    fn title_appears_before_the_text() {
        assert_eq!((staggered(0.0, TITLE_PHASE), staggered(0.0, TEXT_PHASE)), (0.0, 0.0));
        // Early on, the title is on its way and the text still hidden.
        assert!(staggered(0.3, TITLE_PHASE) > 0.0);
        assert_eq!(staggered(0.3, TEXT_PHASE), 0.0);
        assert_eq!(staggered(TITLE_PHASE.1, TITLE_PHASE), 1.0);
        assert!(staggered(TITLE_PHASE.1, TEXT_PHASE) < 1.0);
        // Both settled at the end (and at once under reduced motion,
        // where the presence reports 1 immediately).
        assert_eq!((staggered(1.0, TITLE_PHASE), staggered(1.0, TEXT_PHASE)), (1.0, 1.0));
        assert_eq!(staggered(0.5, (0.5, 0.5)), 1.0);
    }

    #[test]
    fn shown_once_and_not_in_demo_unless_asked() {
        assert!(should_open(false, false, false));
        assert!(!should_open(true, false, false));
        assert!(!should_open(false, true, false));
        assert!(should_open(false, true, true));
        assert!(!should_open(true, true, true));
    }

    #[test]
    fn navigation_walks_the_slides_then_finishes() {
        assert_eq!(next_in(0, SLIDES.len()), Step::Slide(1));
        assert_eq!(next_in(SLIDES.len() - 1, SLIDES.len()), Step::Finish);
        assert_eq!(previous(0), None);
        assert_eq!(previous(2), Some(1));
        assert!(!is_last_in(0, SLIDES.len()));
        assert!(is_last_in(SLIDES.len() - 1, SLIDES.len()));
        let mut o = Onboarding::default();
        o.restart();
        assert!(o.open);
        assert!(!o.go(next_in(o.slide, SLIDES.len())));
        assert_eq!(o.slide, 1);
        assert!(!o.backwards);
        assert!(!o.go(Step::Slide(previous(o.slide).unwrap())));
        assert!(o.backwards);
        let mut finished = false;
        while !finished {
            finished = o.go(next_in(o.slide, SLIDES.len()));
        }
        assert!(!o.open);
        o.restart();
        assert_eq!((o.open, o.slide), (true, 0));
    }

    #[test]
    fn slide_texts_exist() {
        for (title, text) in SLIDES {
            assert!(crate::i18n::has(title), "{title}");
            assert!(crate::i18n::has(text), "{text}");
        }
        for key in ["BACK", "BUTTON_FINISH", "ONBOARDING_SCREEN_NEXT_BUTTON", "ONBOARDING_SCREEN_SKIP_BUTTON"] {
            assert!(crate::i18n::has(key), "{key}");
        }
    }
}
