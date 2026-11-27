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
const SLIDES: &[(&str, &str)] = &[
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

/// NEXT from `slide` (FINISH on the last one).
pub fn next(slide: usize) -> Step {
    if slide + 1 < SLIDES.len() {
        Step::Slide(slide + 1)
    } else {
        Step::Finish
    }
}

/// BACK from `slide` (none on the first one).
pub fn previous(slide: usize) -> Option<usize> {
    slide.checked_sub(1)
}

pub fn is_last(slide: usize) -> bool {
    slide + 1 >= SLIDES.len()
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
        match step {
            Step::Slide(i) => {
                self.backwards = i < self.slide;
                self.slide = i.min(SLIDES.len() - 1);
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

    pub fn render_onboarding(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.onboarding_shown_now() {
            return None;
        }
        let slide = self.onboarding.slide.min(SLIDES.len() - 1);
        let (title, text) = SLIDES[slide];
        // The overlay fades in once; each slide slides in from its side.
        let shown = Presence::new("onboarding-overlay", true)
            .transition(Transition::new(motion::PAGE_ENTER))
            .sample(window, cx)
            .progress;
        let p = Presence::new(SharedString::from(format!("onboarding-slide-{}", self.onboarding.transitions)), true)
            .transition(Transition::new(motion::PAGE_ENTER))
            .sample(window, cx)
            .progress;
        let words = Presence::new(SharedString::from(format!("onboarding-text-{}", self.onboarding.transitions)), true)
            .transition(Transition::new(TEXT_SHOW))
            .sample(window, cx)
            .progress;
        let (title_p, text_p) = (staggered(words, TITLE_PHASE), staggered(words, TEXT_PHASE));
        let dir = if self.onboarding.backwards { -1.0 } else { 1.0 };
        // Position dots: the wide marker springs to the current slide.
        let marker = spring("onboarding-dots", slide as f32, motion::spring_control(), window, cx);
        let n = SLIDES.len();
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
        let last = is_last(slide);
        let back = previous(slide).map(|prev| {
            button(
                "onboarding-back",
                t("BACK"),
                ButtonKind::Ghost,
                cx.listener(move |this, _, _, cx| this.onboarding_go(Step::Slide(prev), cx)),
            )
        });
        let forward = button(
            "onboarding-next",
            if last { t("BUTTON_FINISH") } else { t("ONBOARDING_SCREEN_NEXT_BUTTON") },
            ButtonKind::Primary,
            cx.listener(move |this, _, _, cx| this.onboarding_go(next(slide), cx)),
        );
        let skip = (!last).then(|| {
            button(
                "onboarding-skip",
                t("ONBOARDING_SCREEN_SKIP_BUTTON"),
                ButtonKind::Ghost,
                cx.listener(|this, _, _, cx| this.skip_onboarding(cx)),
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
            .font_weight(FontWeight::BOLD)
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
                    .font_weight(FontWeight::BOLD)
                    .text_center()
                    .child(t(title).to_uppercase()),
            )
            .child(
                div()
                    .opacity(text_p)
                    .text_size(text_size::BODY)
                    .text_color(color::text_muted())
                    .text_center()
                    .child(t(text)),
            );
        Some(
            div()
                .id("onboarding")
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
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{is_last, next, previous, should_open, staggered, Onboarding, Step, SLIDES, TEXT_PHASE, TITLE_PHASE};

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
        assert_eq!(next(0), Step::Slide(1));
        assert_eq!(next(SLIDES.len() - 1), Step::Finish);
        assert_eq!(previous(0), None);
        assert_eq!(previous(2), Some(1));
        assert!(!is_last(0));
        assert!(is_last(SLIDES.len() - 1));
        let mut o = Onboarding::default();
        o.restart();
        assert!(o.open);
        assert!(!o.go(next(o.slide)));
        assert_eq!(o.slide, 1);
        assert!(!o.backwards);
        assert!(!o.go(Step::Slide(previous(o.slide).unwrap())));
        assert!(o.backwards);
        let mut finished = false;
        while !finished {
            finished = o.go(next(o.slide));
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
