//! Macro editor overlay (G HUB's `MACRO_EDITOR`): name, repeat mode, step
//! lanes, recording (keys pressed while the editor has focus), standard delays,
//! validation with the agent's result codes, and assignment to the button
//! selected in the Assignments panel.

use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::base::{Presence, Transition};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::app::{Confirm, ConfirmAction, NoticeKind, OpenGHubApp};
use crate::i18n::{t, t_args};
use crate::macro_card;
use crate::macros::{self, Issue, Lane, MacroDef, MediaKey, MouseBtn, RepeatMode, Step, WheelDir, TEXT_MAX};
use crate::theme::{color, glow, layout, motion, radius, space, text_size};
use crate::widgets::{ButtonKind, Segment, button, caption, icon, icon_button, pill, segmented, text_field};
use crate::widgets::FocusRing;

/// Action of a step-palette chip.
type StepAdder = Box<dyn Fn(&mut OpenGHubApp, &mut Window, &mut Context<OpenGHubApp>)>;

/// What the inline composer adds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Composer {
    Keystroke,
    Text,
    Launch,
    /// Scroll step: notches typed (3 digits).
    Wheel,
}

pub struct MacroInputs {
    pub name: Entity<InputState>,
    pub composer: Entity<InputState>,
}

/// Editor session state. The draft is only written to the store on save.
pub struct MacroEditor {
    pub draft: MacroDef,
    pub original: Option<MacroDef>,
    pub lane: Lane,
    pub recording: bool,
    pub rec_gen: u64,
    /// Focus target while recording: key events of the editor reach it.
    pub rec_focus: FocusHandle,
    /// Key transitions → steps while recording (F-MAC-03).
    pub rec: Recorder,
    /// Modifier state last seen (modifiers arrive as state changes).
    pub rec_mods: Modifiers,
    pub show_up_down: bool,
    pub composer: Option<Composer>,
    pub composer_error: Option<SharedString>,
    pub attempted: bool,
    /// Slot id to assign the macro to once saved.
    pub target_slot: Option<String>,
    /// Rows shown at the last render (`usize::MAX`: not rendered yet).
    pub seen_rows: usize,
    /// Rows from this index entered with the last growth (they fade in).
    pub enter_from: usize,
    /// Changes with every growth: replays the entrance of the new rows.
    pub enter_key: u64,
}

/// F-MAC-15: cancelling asks first only when something would be lost: an
/// edited macro that differs from its saved form, or a new one with a name
/// or steps.
pub fn draft_dirty(original: Option<&MacroDef>, draft: &MacroDef) -> bool {
    match original {
        Some(o) => o != draft,
        None => !draft.steps.is_empty() || !draft.name.trim().is_empty(),
    }
}

/// Turns the key transitions seen while recording into macro steps
/// (F-MAC-03): the real delay between them (unless the macro uses the
/// default delay), no auto-repeat, no release of a key pressed before the
/// recording started, and the keys still held released when it stops.
#[derive(Debug, Default)]
pub struct Recorder {
    last: Option<std::time::Instant>,
    held: Vec<&'static str>,
}

impl Recorder {
    /// Steps for a press (`down`) or release of `name` at `now`.
    pub fn transition(
        &mut self,
        name: &'static str,
        down: bool,
        now: std::time::Instant,
        default_delay: bool,
    ) -> Vec<Step> {
        if down == self.held.contains(&name) {
            return Vec::new(); // auto-repeat, or a release of a key held before
        }
        if down {
            self.held.push(name);
        } else {
            self.held.retain(|k| *k != name);
        }
        let mut steps = Vec::with_capacity(2);
        if let (Some(last), false) = (self.last, default_delay) {
            let ms = now.duration_since(last).as_millis().clamp(1, 60_000) as u32;
            steps.push(Step::Delay(ms));
        }
        self.last = Some(now);
        let name = name.to_string();
        steps.push(if down { Step::KeyDown(name) } else { Step::KeyUp(name) });
        steps
    }

    /// Releases of the keys still held (recording stopped).
    pub fn finish(&mut self) -> Vec<Step> {
        self.last = None;
        std::mem::take(&mut self.held).into_iter().map(|k| Step::KeyUp(k.into())).collect()
    }
}


/// Emojis offered by the text step (G HUB: an emoji picker).
const EMOJIS: &[&str] = &[
    "😀", "😂", "🤣", "😊", "😍", "😎", "🤔", "😅", "😭", "😡", "🥳", "😴", "👍", "👎", "👏", "🙏", "💪", "👋",
    "🔥", "💯", "❤️", "💀", "🎉", "✨", "⚡", "🎮", "🏆", "🎯", "⏱️", "✅", "❌", "⚠️", "🚀", "💣", "🛡️", "🗡️",
];

fn step_icon(step: &Step) -> IconName {
    match step {
        Step::KeyDown(_) | Step::KeyUp(_) => IconName::Keyboard,
        Step::MouseDown(_) | Step::MouseUp(_) => IconName::MousePointer2,
        Step::Delay(_) => IconName::Timer,
        Step::Text(_) => IconName::Type,
        Step::Media(_) => IconName::Music,
        Step::Launch(_) => IconName::Rocket,
        Step::Shortcut(_) => IconName::Command,
        Step::Wheel(..) => IconName::MousePointer2,
        Step::Effect { .. } => IconName::Sun,
    }
}

/// Human label of a displayed row (one step, or a collapsed down+up pair).
fn row_label(steps: &[&Step]) -> SharedString {
    match steps {
        [Step::KeyDown(k), Step::KeyUp(_)] => crate::keys::display(k).into(),
        [Step::MouseDown(b), Step::MouseUp(_)] => t(b.label_key()),
        [Step::KeyDown(k)] => format!("{}  ↓", crate::keys::display(k)).into(),
        [Step::KeyUp(k)] => format!("{}  ↑", crate::keys::display(k)).into(),
        [Step::MouseDown(b)] => format!("{}  ↓", t(b.label_key())).into(),
        [Step::MouseUp(b)] => format!("{}  ↑", t(b.label_key())).into(),
        [Step::Delay(ms)] => format!("{} · {}", t("MACRO_EDITOR_DELAY"), macros::format_delay(*ms)).into(),
        [Step::Text(s)] => format!("“{s}”").into(),
        [Step::Media(m)] => t(m.label_key()),
        [Step::Shortcut(k)] => t(k),
        [Step::Wheel(d, n)] => format!("{} × {n}", t(d.label_key())).into(),
        [Step::Launch(p)] => t_args("MACRO_EDITOR_LAUNCH_APPLICATION_NAME", &[("APP_NAME", p)]),
        [Step::Effect { name, .. }] => format!("{} · {name}", t("OGH_STEP_LIGHTING_EFFECT")).into(),
        _ => SharedString::default(),
    }
}

fn next_mouse(b: MouseBtn) -> MouseBtn {
    let i = MouseBtn::ALL.iter().position(|x| *x == b).unwrap_or(0);
    MouseBtn::ALL[(i + 1) % MouseBtn::ALL.len()]
}

fn next_shortcut(key: &'static str) -> &'static str {
    let all = crate::cards::system_shortcuts();
    let i = all.iter().position(|s| s.0 == key).unwrap_or(0);
    all[(i + 1) % all.len()].0
}

fn next_wheel(d: WheelDir) -> WheelDir {
    let i = WheelDir::ALL.iter().position(|x| *x == d).unwrap_or(0);
    WheelDir::ALL[(i + 1) % WheelDir::ALL.len()]
}

fn next_media(m: MediaKey) -> MediaKey {
    let i = MediaKey::ALL.iter().position(|x| *x == m).unwrap_or(0);
    MediaKey::ALL[(i + 1) % MediaKey::ALL.len()]
}

impl OpenGHubApp {
    // ── lifecycle ────────────────────────────────────────────────────────

    fn ensure_macro_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.macro_inputs.is_some() {
            return;
        }
        let name = cx.new(|cx| InputState::new(window, cx).placeholder(t("MACRO_EDITOR_NAME_PLACEHOLDER")));
        let composer = cx.new(|cx| InputState::new(window, cx));
        self.subscriptions.push(cx.subscribe_in(&name, window, |this, state, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Change) {
                let value = state.read(cx).value().to_string();
                if let Some(ed) = this.macro_editor.as_mut() {
                    ed.draft.name = value;
                }
                cx.notify();
            }
        }));
        self.subscriptions.push(cx.subscribe_in(&composer, window, |this, _, ev: &InputEvent, window, cx| match ev {
            InputEvent::PressEnter { .. } => this.submit_composer(window, cx),
            InputEvent::Change => {
                let wheel = this.macro_editor.as_ref().is_some_and(|ed| ed.composer == Some(Composer::Wheel));
                if let Some(ed) = this.macro_editor.as_mut() {
                    ed.composer_error = None;
                }
                // The scroll-step field keeps 3 digits, like G HUB's.
                if wheel {
                    if let Some(inputs) = &this.macro_inputs {
                        let raw = inputs.composer.read(cx).value().to_string();
                        let clean = macros::ticks_field(&raw);
                        if clean != raw {
                            inputs.composer.update(cx, |s, cx| s.set_value(clean, window, cx));
                        }
                    }
                }
                cx.notify();
            }
            _ => {}
        }));
        self.macro_inputs = Some(MacroInputs { name, composer });
    }

    /// Opens the editor on an existing macro, or a new one for the active
    /// profile's application. `target_slot` is assigned on save.
    pub fn open_macro_editor(&mut self, macro_id: Option<String>, target_slot: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.ensure_macro_inputs(window, cx);
        let app_id = self
            .store
            .active_profile()
            .map(|p| p.application_id.clone())
            .unwrap_or_else(|| crate::mock::DESKTOP_APP.into());
        let original = macro_id.and_then(|id| self.store.macros.iter().find(|m| m.id == id).cloned());
        let draft = original.clone().unwrap_or_else(|| MacroDef::new(String::new(), app_id));
        if let Some(inputs) = &self.macro_inputs {
            let name = draft.name.clone();
            inputs.name.update(cx, |s, cx| {
                s.set_value(name, window, cx);
                s.focus(window, cx);
            });
        }
        self.macro_editor = Some(MacroEditor {
            draft,
            original,
            lane: Lane::Press,
            recording: false,
            rec_gen: 0,
            rec_focus: cx.focus_handle(),
            rec: Recorder::default(),
            rec_mods: Modifiers::default(),
            show_up_down: false,
            composer: None,
            composer_error: None,
            attempted: false,
            target_slot,
            seen_rows: usize::MAX,
            enter_from: usize::MAX,
            enter_key: 0,
        });
        self.macro_open = true;
        self.profile_menu_open = false;
        cx.notify();
    }

    pub fn close_macro_editor(&mut self, cx: &mut Context<Self>) {
        if let Some(ed) = self.macro_editor.as_mut() {
            ed.recording = false;
        }
        self.macro_open = false;
        cx.notify();
    }

    fn macro_dirty(&self) -> bool {
        self.macro_editor
            .as_ref()
            .is_some_and(|ed| draft_dirty(ed.original.as_ref(), &ed.draft))
    }

    pub fn cancel_macro(&mut self, cx: &mut Context<Self>) {
        if !self.macro_dirty() {
            self.close_macro_editor(cx);
            return;
        }
        self.confirm = Some(Confirm {
            title: t("MACRO_EDITOR_CANCEL"),
            message: t("MACRO_EDITOR_ERROR_USER_CANCELED"),
            action: ConfirmAction::SaveMacro,
            confirm_label: t("MACRO_EDITOR_SAVE_BUTTON"),
            danger: false,
            alternative: Some((t("OGH_DISCARD"), ConfirmAction::DiscardMacro)),
        });
        cx.notify();
    }

    fn macro_issues(&self) -> Vec<Issue> {
        let Some(ed) = &self.macro_editor else {
            return vec![];
        };
        let siblings: Vec<&str> = self
            .store
            .macros_of(&ed.draft.application_id)
            .filter(|m| m.id != ed.draft.id)
            .map(|m| m.name.as_str())
            .collect();
        macros::validate(&ed.draft, siblings)
    }

    pub fn save_macro(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let issues = self.macro_issues();
        if let Some(ed) = self.macro_editor.as_mut() {
            ed.attempted = true;
            ed.recording = false;
        }
        if issues.iter().any(Issue::blocking) {
            cx.notify();
            return;
        }
        if let Some(first) = issues.first() {
            self.confirm = Some(Confirm {
                title: t("MACRO_EDITOR_SAVE_BUTTON"),
                message: first.message(),
                action: ConfirmAction::SaveMacro,
                confirm_label: t("MACRO_EDITOR_SAVE_BUTTON"),
                danger: false,
                alternative: None,
            });
            cx.notify();
            return;
        }
        self.commit_macro(window, cx);
    }

    /// Writes the draft (validation already accepted) and assigns it.
    pub fn commit_macro(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(ed) = self.macro_editor.as_mut() else {
            return;
        };
        if ed.draft.name.trim().is_empty() || ed.draft.steps.is_empty() {
            ed.attempted = true;
            cx.notify();
            return;
        }
        ed.recording = false;
        let draft = ed.draft.clone();
        let target = ed.target_slot.clone();
        let name = draft.name.trim().to_string();
        let mut card = match macro_card::card(&draft) {
            Ok(card) => card,
            Err(err) => {
                self.push_toast(macro_card::message(&err).into(), NoticeKind::Warning, cx);
                return;
            }
        };
        let id = self.store.save_macro(draft);
        if let Some(ed) = self.macro_editor.as_mut() {
            ed.draft.id = id.clone();
            ed.original = Some(ed.draft.clone());
        }
        card.id = id.clone();
        if let Some(m) = card.macro_.as_mut() {
            m.id = id.clone();
        }
        let mut calls = vec![(
            ogh_protocol::Verb::Set,
            "/card".to_string(),
            serde_json::to_value(&card).unwrap_or_default(),
        )];
        let profile = self.store.active_profile.clone();
        match target {
            Some(slot) => {
                calls.push((
                    ogh_protocol::Verb::Set,
                    "/assignment".to_string(),
                    serde_json::json!({"profileId": profile, "slotId": slot, "cardId": id}),
                ));
                self.agent_calls(calls, cx);
                self.store.assign(slot.clone(), id);
                let short = slot.split('_').nth(1).unwrap_or(&slot).to_uppercase();
                self.push_toast(
                    t_args("OGH_MACRO_ASSIGNED", &[("NAME", &name), ("SLOT", &short)]),
                    NoticeKind::Success,
                    cx,
                );
            }
            None => {
                self.agent_calls(calls, cx);
                self.push_toast(t_args("OGH_MACRO_SAVED", &[("NAME", &name)]), NoticeKind::Success, cx);
            }
        }
        self.close_macro_editor(cx);
    }

    // ── editing ──────────────────────────────────────────────────────────

    fn edit_draft(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut MacroEditor)) {
        if let Some(ed) = self.macro_editor.as_mut() {
            f(ed);
        }
        cx.notify();
    }

    fn push_step(ed: &mut MacroEditor, step: Step) {
        let lane = if ed.draft.mode == RepeatMode::Sequence { ed.lane } else { Lane::Press };
        ed.draft.steps.push((lane, step));
    }

    /// Starts or stops recording. While recording, the editor has focus
    /// and every key pressed or released in it becomes a step (with the
    /// real delay between them unless the macro uses the default delay).
    pub fn toggle_recording(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ed) = self.macro_editor.as_mut() else {
            return;
        };
        ed.recording = !ed.recording;
        ed.rec_gen += 1;
        if ed.recording {
            ed.rec = Recorder::default();
            ed.rec_mods = window.modifiers();
            window.focus(&ed.rec_focus, cx);
        } else {
            // Release what is still held so the macro stays balanced.
            for step in ed.rec.finish() {
                Self::push_step(ed, step);
            }
        }
        cx.notify();
    }

    /// Records a key transition (`name` from [`crate::keys`]).
    fn record_key(&mut self, name: &'static str, down: bool, cx: &mut Context<Self>) {
        let Some(ed) = self.macro_editor.as_mut().filter(|e| e.recording) else {
            return;
        };
        let steps = ed.rec.transition(name, down, std::time::Instant::now(), ed.draft.use_default_delay);
        if steps.is_empty() {
            return;
        }
        for step in steps {
            Self::push_step(ed, step);
        }
        cx.notify();
    }

    fn on_record_key_down(&mut self, ev: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.macro_editor.as_ref().is_some_and(|e| e.recording) {
            return;
        }
        cx.stop_propagation();
        if ev.is_held {
            return;
        }
        match crate::keys::from_gpui(&ev.keystroke.key) {
            Some(k) => self.record_key(k.name, true, cx),
            None => tracing::debug!(key = %ev.keystroke.key, "key not recordable"),
        }
    }

    fn on_record_key_up(&mut self, ev: &KeyUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.macro_editor.as_ref().is_some_and(|e| e.recording) {
            return;
        }
        cx.stop_propagation();
        if let Some(k) = crate::keys::from_gpui(&ev.keystroke.key) {
            self.record_key(k.name, false, cx);
        }
    }

    fn on_record_modifiers(&mut self, ev: &ModifiersChangedEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(ed) = self.macro_editor.as_mut().filter(|e| e.recording) else {
            return;
        };
        let (old, new) = (ed.rec_mods, ev.modifiers);
        ed.rec_mods = new;
        for (was, is, name) in [
            (old.control, new.control, "Left Ctrl"),
            (old.shift, new.shift, "Left Shift"),
            (old.alt, new.alt, "Left Alt"),
            (old.platform, new.platform, "Left Win"),
        ] {
            if was != is {
                self.record_key(name, is, cx);
            }
        }
    }

    /// Adds a press + release of `name` (key picker) and closes the composer.
    fn pick_key(&mut self, name: &'static str, cx: &mut Context<Self>) {
        self.edit_draft(cx, |ed| {
            Self::push_step(ed, Step::KeyDown(name.into()));
            Self::push_step(ed, Step::KeyUp(name.into()));
            ed.composer = None;
            ed.composer_error = None;
        });
    }

    /// Appends `emoji` to the text being composed (within the length limit).
    fn insert_emoji(&mut self, emoji: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(inputs) = &self.macro_inputs else { return };
        inputs.composer.update(cx, |s, cx| {
            let text = format!("{}{emoji}", s.value());
            if text.chars().count() <= TEXT_MAX {
                s.set_value(text, window, cx);
            }
            s.focus(window, cx);
        });
        cx.notify();
    }

    fn open_composer(&mut self, kind: Composer, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ed) = self.macro_editor.as_mut() {
            ed.composer = Some(kind);
            ed.composer_error = None;
        }
        let placeholder = match kind {
            Composer::Keystroke => t("OGH_KEY_PLACEHOLDER"),
            Composer::Text => t("MACRO_EDITOR_TEXT_PLACEHOLDER"),
            Composer::Launch => t("OGH_APP_PATH_PLACEHOLDER"),
            Composer::Wheel => t("OGH_WHEEL_TICKS"),
        };
        if let Some(inputs) = &self.macro_inputs {
            inputs.composer.update(cx, |s, cx| {
                s.set_placeholder(placeholder, window, cx);
                s.set_value("", window, cx);
                s.focus(window, cx);
            });
        }
        cx.notify();
    }

    fn submit_composer(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let value = self
            .macro_inputs
            .as_ref()
            .map(|i| i.composer.read(cx).value().to_string())
            .unwrap_or_default();
        let Some(ed) = self.macro_editor.as_mut() else {
            return;
        };
        let Some(kind) = ed.composer else {
            return;
        };
        let trimmed = value.trim();
        let result: Result<Vec<Step>, SharedString> = match kind {
            Composer::Keystroke if trimmed.is_empty() => Err(t("OGH_KEY_PLACEHOLDER")),
            Composer::Keystroke => match crate::keys::find(trimmed).or_else(|| crate::keys::search(trimmed).first().copied()) {
                Some(k) => Ok(vec![Step::KeyDown(k.name.into()), Step::KeyUp(k.name.into())]),
                None => Err(t_args("OGH_KEY_UNKNOWN", &[("KEY", trimmed)])),
            },
            Composer::Text if trimmed.is_empty() => Err(t("MACRO_EDITOR_TEXT_PLACEHOLDER")),
            Composer::Text if value.chars().count() > TEXT_MAX => Err(t_args(
                "OGH_NAME_TOO_LONG",
                &[("LEN", &value.chars().count().to_string()), ("MAX", &TEXT_MAX.to_string())],
            )),
            Composer::Text => Ok(vec![Step::Text(value.clone())]),
            Composer::Launch if !crate::validate::is_absolute_path(trimmed) => Err(t("OGH_PATH_NOT_ABSOLUTE")),
            Composer::Launch => Ok(vec![Step::Launch(trimmed.to_string())]),
            Composer::Wheel => match macros::parse_ticks(trimmed) {
                Some(n) => Ok(vec![Step::Wheel(WheelDir::Up, n)]),
                None => Err(t("OGH_WHEEL_TICKS")),
            },
        };
        match result {
            Ok(steps) => {
                for s in steps {
                    Self::push_step(ed, s);
                }
                ed.composer = None;
                ed.composer_error = None;
            }
            Err(e) => ed.composer_error = Some(e),
        }
        cx.notify();
    }

    // ── rendering ────────────────────────────────────────────────────────

    pub fn render_macro_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let sample = Presence::new("macro-editor", self.macro_open)
            .transition(Transition::new(motion::PAGE_ENTER).easing(crate::app::easing_enter(cx)))
            .sample(window, cx);
        if !sample.should_render() || self.macro_editor.is_none() {
            return None;
        }
        let p = sample.progress;
        let issues = self.macro_issues();
        let header = self.macro_header(cx);
        let sidebar = self.macro_sidebar(window, cx);
        let steps = self.macro_steps(&issues, window, cx);
        let rec_focus = self.macro_editor.as_ref().map(|e| e.rec_focus.clone()).expect("editor open");
        Some(
            div()
                .id("macro-editor")
                .track_focus(&rec_focus)
                .on_key_down(cx.listener(Self::on_record_key_down))
                .on_key_up(cx.listener(Self::on_record_key_up))
                .on_modifiers_changed(cx.listener(Self::on_record_modifiers))
                .absolute()
                .top(layout::TOP_BAR_HEIGHT)
                .left_0()
                .right_0()
                .bottom_0()
                .flex()
                .flex_col()
                .opacity(p)
                .bg(color::bg_raised())
                .border_t_1()
                .border_color(color::border())
                .occlude()
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .min_h_0()
                        .mt(px((1.0 - p) * 36.0))
                        .child(header)
                        .child(div().flex_1().flex().min_h_0().child(sidebar).child(steps)),
                )
                .into_any_element(),
        )
    }

    fn macro_header(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let ed = self.macro_editor.as_ref().expect("editor open");
        let name_input = self.macro_inputs.as_ref().map(|i| i.name.clone());
        let attempted = ed.attempted;
        let name_issue = if attempted {
            self.macro_issues().into_iter().find(|i| matches!(i, Issue::Name(_))).map(|i| i.message())
        } else {
            None
        };
        let app_name = self
            .store
            .application(&ed.draft.application_id)
            .map(|a| t(&a.name))
            .unwrap_or_default();
        let target = ed.target_slot.clone();
        let editing = ed.original.is_some();
        let macro_id = ed.draft.id.clone();
        let macro_name = ed.draft.name.clone();
        div()
            .flex()
            .items_start()
            .gap(space::LG)
            .px(space::XXL)
            .pt(space::XL)
            .pb(space::LG)
            .border_b_1()
            .border_color(color::border())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(44.))
                    .flex_none()
                    .rounded(radius::LG)
                    .bg(color::accent_soft())
                    .child(icon(IconName::ListOrdered, px(22.), color::accent())),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(space::SM)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(space::SM)
                            .child(caption(t("DEVICE_ASSIGNMENTS_TAB_LABEL_MACROS")))
                            // No empty pill when the macro's application is unknown.
                            .when(!app_name.is_empty(), |d| d.child(pill(app_name, color::text_secondary())))
                            .when_some(target, |d, slot| {
                                let short = slot.split('_').nth(1).unwrap_or(&slot).to_uppercase();
                                d.child(pill(t_args("OGH_ASSIGNED_TO", &[("SLOT", &short)]), color::accent()))
                            }),
                    )
                    .children(name_input.map(|input| {
                        div()
                            .max_w(px(520.))
                            .rounded(radius::MD)
                            .border_1()
                            .border_color(if name_issue.is_some() { color::danger().opacity(0.7) } else { transparent_black() })
                            .child(Input::new(&input))
                    }))
                    .when_some(name_issue, |d, msg| {
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .text_size(text_size::SMALL)
                                .text_color(color::danger())
                                .child(icon(IconName::CircleAlert, px(14.), color::danger()))
                                .child(msg),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::SM)
                    .pt(px(22.))
                    .when(editing, |d| {
                        d.child(
                            button(
                                "macro-delete",
                                t("MACRO_EDITOR_DELETE_BUTTON"),
                                ButtonKind::Danger,
                                cx.listener(move |this, _, _, cx| {
                                    this.ask_confirm(
                                        t_args("APPLICATION_OVERLAY_DELETE_NOTIFICATION_TITLE", &[("NAME", &macro_name)]),
                                        t("MACRO_EDITOR_ERROR_USER_DELETED"),
                                        ConfirmAction::DeleteMacro(macro_id.clone()),
                                        cx,
                                    )
                                }),
                            )
                            .child(icon(IconName::Trash, px(14.), color::danger())),
                        )
                    })
                    .child(button(
                        "macro-cancel",
                        t("MACRO_EDITOR_CANCEL"),
                        ButtonKind::Ghost,
                        cx.listener(|this, _, _, cx| this.cancel_macro(cx)),
                    ))
                    .child(button(
                        "macro-save",
                        t("MACRO_EDITOR_SAVE_BUTTON"),
                        ButtonKind::Primary,
                        cx.listener(|this, _, window, cx| this.save_macro(window, cx)),
                    )),
            )
    }

    fn macro_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ed = self.macro_editor.as_ref().expect("editor open");
        let mode = ed.draft.mode;
        let use_default = ed.draft.use_default_delay;
        let delay = ed.draft.default_delay;
        let show_up_down = ed.show_up_down;
        let macro_color = ed.draft.color;
        // Selection eases between cards (spring) instead of jumping.
        let picked: Vec<f32> = RepeatMode::ALL
            .iter()
            .enumerate()
            .map(|(i, m)| {
                gpui_kit::base::spring(
                    ElementId::NamedInteger("macro-type-pick".into(), i as u64),
                    if *m == mode { 1.0 } else { 0.0 },
                    motion::spring_control(),
                    window,
                    cx,
                )
                .clamp(0.0, 1.0)
            })
            .collect();
        let types = RepeatMode::ALL.iter().enumerate().map(|(i, m)| {
            let m = *m;
            let k = picked[i];
            div()
                .id(ElementId::NamedInteger("macro-type".into(), i as u64))
                .flex()
                .flex_col()
                .gap(px(3.))
                .px(space::MD)
                .py(space::SM)
                .rounded(radius::MD)
                .cursor_pointer()
                .focus_ring()
                .border_1()
                .border_color(color::border().blend(color::accent().opacity(0.5 * k)))
                .bg(color::surface().blend(color::accent_soft().opacity(k)))
                .hover(|s| s.bg(color::surface_2()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.edit_draft(cx, |ed| {
                        ed.draft.mode = m;
                        ed.lane = Lane::Press;
                    })
                }))
                .child(
                    div()
                        .text_size(text_size::SMALL)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(color::text().blend(color::accent().opacity(k)))
                        .child(t(m.label_key())),
                )
                .child(
                    div()
                        .text_size(text_size::CAPTION)
                        .text_color(color::text_muted())
                        .child(t(m.help_key())),
                )
        });
        div()
            .id("macro-sidebar")
            .w(px(300.))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .gap(space::LG)
            .px(space::XL)
            .py(space::LG)
            .overflow_y_scroll()
            .border_r_1()
            .border_color(color::border())
            .child(caption(t("MACRO_EDITOR_MACRO_TYPES")))
            .child(div().flex().flex_col().gap(space::SM).children(types))
            .child(caption(t("MACRO_EDITOR_MACRO_OPTIONS")))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(space::SM)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(space::SM)
                            .child(div().flex_1().min_w_0().text_size(text_size::SMALL).child(t("MACRO_EDITOR_DEFAULT_DELAY_TEXT")))
                            .child(
                                Switch::new("macro-default-delay")
                                    .accessibility_label(t("MACRO_EDITOR_DEFAULT_DELAY_TEXT"))
                                    .checked(use_default)
                                    .color(color::accent())
                                    .on_change(cx.listener(|this, on: &bool, _, cx| {
                                        let on = *on;
                                        this.edit_draft(cx, |ed| ed.draft.use_default_delay = on)
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .text_size(text_size::CAPTION)
                            .text_color(color::text_muted())
                            .child(if use_default {
                                t("MACRO_EDITOR_DEFAULT_DELAY_HELP_TEXT")
                            } else {
                                t("MACRO_EDITOR_CUSTOM_DELAYS_HELP_TEXT")
                            }),
                    )
                    .when(use_default, |d| {
                        d.child(delay_stepper("default-delay", delay, cx.listener(|this, delta: &i32, _, cx| {
                            let delta = *delta;
                            this.edit_draft(cx, |ed| {
                                ed.draft.default_delay =
                                    (ed.draft.default_delay as i64 + delta as i64).clamp(0, 10_000) as u32
                            })
                        })))
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(space::SM)
                    // min_w_0 lets the label wrap instead of overflowing the sidebar.
                    .child(div().flex_1().min_w_0().text_size(text_size::SMALL).child(t("MACRO_EDITOR_MACRO_OPTIONS_SHOW_UP_DOWN_KEYPRESS")))
                    .child(
                        Switch::new("macro-show-updown")
                            .accessibility_label(t("MACRO_EDITOR_MACRO_OPTIONS_SHOW_UP_DOWN_KEYPRESS"))
                            .checked(show_up_down)
                            .color(color::accent())
                            .on_change(cx.listener(|this, on: &bool, _, cx| {
                                let on = *on;
                                this.edit_draft(cx, |ed| ed.show_up_down = on)
                            })),
                    ),
            )
            // F-MAC-12: colour of the macro, or none.
            .child(caption(t("MACRO_EDITOR_MACRO_OPTIONS_COLOR_TITLE")))
            .child(crate::widgets::color_swatches(
                "macro-color",
                &crate::macros::MACRO_COLORS,
                macro_color,
                t("MACRO_EDITOR_MACRO_OPTIONS_COLOR_RESET_BUTTON"),
                cx.listener(|this, rgb: &Option<[u8; 3]>, _, cx| {
                    let rgb = *rgb;
                    this.edit_draft(cx, |ed| ed.draft.color = rgb)
                }),
            ))
    }

    fn macro_steps(&mut self, issues: &[Issue], window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Rows added since the last render fade and slide in (the opening
        // list and deletions do not animate).
        if let Some(ed) = self.macro_editor.as_mut() {
            let len = macros::rows(&ed.draft, ed.lane, ed.show_up_down).len();
            if ed.seen_rows != usize::MAX && len > ed.seen_rows {
                ed.enter_from = ed.seen_rows;
                ed.enter_key += 1;
            } else if len < ed.seen_rows {
                ed.enter_from = usize::MAX;
            }
            ed.seen_rows = len;
        }
        let ed = self.macro_editor.as_ref().expect("editor open");
        let (enter_from, enter_key) = (ed.enter_from, ed.enter_key);
        let mode = ed.draft.mode;
        let lane = ed.lane;
        let recording = ed.recording;
        let use_default = ed.draft.use_default_delay;
        let default_delay = ed.draft.default_delay;
        let attempted = ed.attempted;
        let composer = ed.composer;
        let composer_error = ed.composer_error.clone();
        let rows = macros::rows(&ed.draft, lane, ed.show_up_down);
        let steps: Vec<Step> = ed.draft.steps.iter().map(|(_, s)| s.clone()).collect();
        let composer_input = self.macro_inputs.as_ref().map(|i| i.composer.clone());
        let composer_value = composer_input
            .as_ref()
            .map(|i| i.read(cx).value().to_string())
            .unwrap_or_default();
        let composer_len = composer_value.chars().count();
        let ambient = crate::app::ambient_motion(window, cx);

        let lane_tabs = (mode == RepeatMode::Sequence).then(|| {
            let segs: Vec<Segment> = Lane::ALL
                .iter()
                .map(|l| {
                    let l = *l;
                    Segment {
                        label: t(l.label_key()),
                        selected: l == lane,
                        on_click: Box::new(cx.listener(move |this, _, _, cx| this.edit_draft(cx, |ed| ed.lane = l))),
                    }
                })
                .collect();
            segmented("macro-lanes", segs)
        });

        // Toolbar: record + step palette.
        let rec_dot = div().size(px(10.)).rounded(radius::PILL).bg(color::danger());
        let rec_dot = if recording && ambient {
            rec_dot
                .with_animation(
                    "rec-blink",
                    Animation::new(Duration::from_millis(1000)).repeat(),
                    |el, phase| el.opacity(0.35 + 0.65 * (0.5 + 0.5 * (phase * std::f32::consts::TAU).cos())),
                )
                .into_any_element()
        } else {
            rec_dot.into_any_element()
        };
        let record = div()
            .id("macro-record")
            .flex()
            .items_center()
            .gap(space::SM)
            .px(space::LG)
            .py(px(8.))
            .rounded(radius::PILL)
            .cursor_pointer()
            .focus_ring()
            .border_1()
            .border_color(color::danger().opacity(if recording { 0.8 } else { 0.4 }))
            .bg(color::danger().opacity(if recording { 0.18 } else { 0.06 }))
            .when(recording, |d| d.shadow(glow(color::danger(), 0.5)))
            .hover(|s| s.bg(color::danger().opacity(0.22)))
            .text_size(text_size::SMALL)
            .font_weight(FontWeight::MEDIUM)
            .text_color(color::danger())
            .on_click(cx.listener(|this, _, window, cx| this.toggle_recording(window, cx)))
            .child(rec_dot)
            .child(if recording { t("MACRO_EDITOR_STOP_RECORDING") } else { t("MACRO_EDITOR_RECORD") });

        let chip = |id: &'static str, ic: IconName, label: SharedString, f: StepAdder, cx: &mut Context<Self>| {
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(px(6.))
                .px(space::MD)
                .py(px(7.))
                .rounded(radius::PILL)
                .cursor_pointer()
                .focus_ring()
                .border_1()
                .border_color(color::border_strong())
                .text_size(text_size::CAPTION)
                .font_weight(FontWeight::MEDIUM)
                .text_color(color::text_secondary())
                .hover(|s| s.bg(color::surface_2()).text_color(color::text()))
                .on_click(cx.listener(move |this, _, window, cx| f(this, window, cx)))
                .child(icon(ic, px(14.), color::text_secondary()))
                .child(label)
        };
        let palette = div()
            .flex()
            .flex_wrap()
            .gap(space::SM)
            .child(chip("add-key", IconName::Keyboard, t("OGH_STEP_KEYSTROKE"), Box::new(|this, w, cx| this.open_composer(Composer::Keystroke, w, cx)), cx))
            .child(chip("add-text", IconName::Type, t("MACRO_EDITOR_ADD_NEW_TEXT"), Box::new(|this, w, cx| this.open_composer(Composer::Text, w, cx)), cx))
            .child(chip("add-delay", IconName::Timer, t("MACRO_EDITOR_DELAY"), Box::new(|this, _, cx| {
                this.edit_draft(cx, |ed| {
                    let d = ed.draft.default_delay.max(1);
                    Self::push_step(ed, Step::Delay(d))
                })
            }), cx))
            .child(chip("add-mouse", IconName::MousePointer2, crate::i18n::ui_case(&t("DEVICE_ASSIGNMENTS_TAB_LABEL_SYSTEM_SUBMENU_MOUSE")), Box::new(|this, _, cx| {
                this.edit_draft(cx, |ed| {
                    Self::push_step(ed, Step::MouseDown(MouseBtn::Left));
                    Self::push_step(ed, Step::MouseUp(MouseBtn::Left));
                })
            }), cx))
            .child(chip("add-wheel", IconName::MousePointer2, t("OGH_STEP_WHEEL"), Box::new(|this, w, cx| this.open_composer(Composer::Wheel, w, cx)), cx))
            .child(chip("add-media", IconName::Music, crate::i18n::ui_case(&t("DEVICE_ASSIGNMENTS_TAB_LABEL_SYSTEM_SUBMENU_MEDIA")), Box::new(|this, _, cx| {
                this.edit_draft(cx, |ed| Self::push_step(ed, Step::Media(MediaKey::PlayPause)))
            }), cx))
            .child(chip("add-system", IconName::Command, t("MACRO_EDITOR_SYSTEM"), Box::new(|this, _, cx| {
                this.edit_draft(cx, |ed| Self::push_step(ed, Step::Shortcut(crate::cards::system_shortcuts()[0].0)))
            }), cx))
            .child(chip("add-launch", IconName::Rocket, t("MACRO_EDITOR_LAUNCH_APPLICATION"), Box::new(|this, w, cx| this.open_composer(Composer::Launch, w, cx)), cx))
            // F-MAC-09: a saved lighting effect (F-LGT-22); offered once one
            // exists, the step's label cycles through them.
            .when_some(self.store.saved_effects.first().map(|e| (e.id.clone(), e.name.clone())), |d, (id, name)| {
                d.child(chip("add-effect", IconName::Sun, t("OGH_STEP_LIGHTING_EFFECT"), Box::new(move |this, _, cx| {
                    let step = Step::Effect { id: id.clone(), name: name.clone() };
                    this.edit_draft(cx, |ed| Self::push_step(ed, step))
                }), cx))
            });

        let composer_el = composer.zip(composer_input).map(|(kind, input)| {
            let label = match kind {
                Composer::Keystroke => t("OGH_STEP_KEYSTROKE"),
                Composer::Text => t("MACRO_EDITOR_ADD_NEW_TEXT"),
                Composer::Launch => t("MACRO_EDITOR_LAUNCH_APPLICATION"),
                Composer::Wheel => t("OGH_STEP_WHEEL"),
            };
            div()
                .flex()
                .flex_col()
                .gap(space::SM)
                .p(space::MD)
                .rounded(radius::LG)
                .bg(color::surface())
                .border_1()
                .border_color(color::accent().opacity(0.35))
                .child(text_field(
                    label,
                    &input,
                    composer_error,
                    (kind == Composer::Text).then_some((composer_len, TEXT_MAX)),
                ))
                .when(kind == Composer::Text, |d| {
                    // Emoji picker: click one to add it to the text.
                    d.child(
                        div().id("emoji-picker").flex().flex_wrap().gap(px(2.)).children(EMOJIS.iter().enumerate().map(|(i, e)| {
                            let e: &'static str = e;
                            div()
                                .id(ElementId::NamedInteger("emoji".into(), i as u64))
                                .size(px(30.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(radius::SM)
                                .cursor_pointer()
                                .focus_ring()
                                .text_size(px(17.))
                                .hover(|s| s.bg(color::surface_2()))
                                .on_click(cx.listener(move |this, _, window, cx| this.insert_emoji(e, window, cx)))
                                .child(e)
                        })),
                    )
                })
                .when(kind == Composer::Keystroke, |d| {
                    // Live key search: click a key to add it.
                    let hits = crate::keys::search(&composer_value);
                    d.child(
                        div()
                            .id("key-picker")
                            .flex()
                            .flex_wrap()
                            .gap(px(6.))
                            .max_h(px(168.))
                            .overflow_y_scroll()
                            .children(hits.into_iter().take(60).enumerate().map(|(i, k)| {
                                let name = k.name;
                                div()
                                    .id(ElementId::NamedInteger("key-hit".into(), i as u64))
                                    .px(space::SM)
                                    .py(px(4.))
                                    .rounded(radius::SM)
                                    .border_1()
                                    .border_color(color::border())
                                    .bg(color::bg())
                                    .cursor_pointer()
                                    .focus_ring()
                                    .text_size(text_size::SMALL)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .hover(|s| s.border_color(color::accent().opacity(0.6)).text_color(color::accent()))
                                    .on_click(cx.listener(move |this, _, _, cx| this.pick_key(name, cx)))
                                    .child(crate::keys::label(k))
                            })),
                    )
                })
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(space::SM)
                        .child(button("composer-cancel", t("BUTTON_CANCEL"), ButtonKind::Ghost, cx.listener(|this, _, _, cx| {
                            this.edit_draft(cx, |ed| ed.composer = None)
                        })))
                        .child(button("composer-add", t("BUTTON_ADD"), ButtonKind::Primary, cx.listener(|this, _, window, cx| {
                            this.submit_composer(window, cx)
                        }))),
                )
        });

        // Step list.
        let mut list = div().flex().flex_col();
        if rows.is_empty() {
            list = list.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(space::SM)
                    .py(px(48.))
                    .rounded(radius::LG)
                    .border_1()
                    .border_dashed()
                    .border_color(color::border_strong())
                    .child(icon(IconName::CirclePlay, px(32.), color::text_muted()))
                    .child(
                        div()
                            .text_size(text_size::SMALL)
                            .text_color(color::text_muted())
                            .child(t_args("MACRO_EDITOR_RECORDING_HELP_TEXT", &[("RECORD_BUTTON", "●")])),
                    ),
            );
        }
        let count = rows.len();
        for (ri, row) in rows.into_iter().enumerate() {
            let first = row.steps[0];
            let refs: Vec<&Step> = row.steps.iter().map(|i| &steps[*i]).collect();
            let label = row_label(&refs);
            let ic = step_icon(refs[0]);
            let row_issue = if attempted || issues.iter().any(|i| !i.blocking()) {
                issues.iter().find(|i| i.step().is_some_and(|s| row.steps.contains(&s))).cloned()
            } else {
                None
            };
            let is_delay = matches!(refs[0], Step::Delay(_));
            let delay_value = if let Step::Delay(ms) = refs[0] { *ms } else { 0 };
            let wheel_ticks = if let Step::Wheel(_, n) = refs[0] { Some(*n) } else { None };
            let cyclable = matches!(
                refs[0],
                Step::MouseDown(_) | Step::MouseUp(_) | Step::Media(_) | Step::Shortcut(_) | Step::Wheel(..) | Step::Effect { .. }
            );
            let indices = row.steps.clone();
            let del = indices.clone();
            let cyc = indices.clone();
            let issue_tint = row_issue.as_ref().map(|i| if i.blocking() { color::danger() } else { color::warning() });

            if ri > 0 && use_default && !is_delay {
                list = list.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(space::SM)
                        .pl(px(30.))
                        .h(px(18.))
                        .child(div().w(px(1.)).h_full().bg(color::border_strong()))
                        .child(
                            div()
                                .text_size(px(10.))
                                .font_family(crate::fonts::mono_family())
                                .text_color(color::text_disabled())
                                .child(macros::format_delay(default_delay)),
                        ),
                );
            } else if ri > 0 {
                list = list.child(div().h(px(6.)));
            }
            let row_el =
                div()
                    .id(ElementId::NamedInteger("macro-row".into(), ri as u64))
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .px(space::MD)
                    .py(px(8.))
                    .rounded(radius::MD)
                    .bg(color::surface())
                    .border_1()
                    .border_color(issue_tint.map(|c| c.opacity(0.6)).unwrap_or(color::border()))
                    .hover(|s| s.bg(color::surface_2()))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(space::SM)
                            .child(icon(IconName::GripVertical, px(14.), color::text_disabled()))
                            .child(
                                div()
                                    .w(px(22.))
                                    .text_size(text_size::CAPTION)
                                    .font_features(crate::fonts::tabular())
                                    .text_color(color::text_muted())
                                    .child(format!("{}", ri + 1)),
                            )
                            .child(icon(ic, px(16.), if is_delay { color::text_muted() } else { color::accent() }))
                            .child(
                                div()
                                    .id(ElementId::NamedInteger("macro-row-label".into(), ri as u64))
                                    .flex_1()
                                    .truncate()
                                    .text_size(text_size::BODY)
                                    .when(is_delay, |d| d.font_family(crate::fonts::mono_family()).text_color(color::text_secondary()))
                                    .when(cyclable, |d| d.cursor_pointer().hover(|s| s.text_color(color::accent())))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if !cyclable {
                                            return;
                                        }
                                        let cyc = cyc.clone();
                                        let effects: Vec<(String, String)> =
                                            this.store.saved_effects.iter().map(|e| (e.id.clone(), e.name.clone())).collect();
                                        this.edit_draft(cx, |ed| {
                                            for i in &cyc {
                                                if let Some((_, s)) = ed.draft.steps.get_mut(*i) {
                                                    let next = match &*s {
                                                        Step::MouseDown(b) => Step::MouseDown(next_mouse(*b)),
                                                        Step::MouseUp(b) => Step::MouseUp(next_mouse(*b)),
                                                        Step::Media(m) => Step::Media(next_media(*m)),
                                                        Step::Shortcut(k) => Step::Shortcut(next_shortcut(k)),
                                                        Step::Wheel(d, n) => Step::Wheel(next_wheel(*d), *n),
                                                        Step::Effect { id, name } => {
                                                            let (id, name) = macros::next_effect(&effects, id).map_or((id, name), |e| (&e.0, &e.1));
                                                            Step::Effect { id: id.clone(), name: name.clone() }
                                                        }
                                                        other => other.clone(),
                                                    };
                                                    *s = next;
                                                }
                                            }
                                        })
                                    }))
                                    .child(label),
                            )
                            .when_some(wheel_ticks, |d, n| {
                                d.child(stepper(
                                    ElementId::NamedInteger("wheel-ticks".into(), first as u64),
                                    format!("× {n}"),
                                    1,
                                    cx.listener(move |this, delta: &i32, _, cx| {
                                        let delta = *delta;
                                        this.edit_draft(cx, |ed| {
                                            if let Some((_, Step::Wheel(_, n))) = ed.draft.steps.get_mut(first) {
                                                *n = (i32::from(*n) + delta).clamp(1, i32::from(macros::WHEEL_TICKS_MAX)) as u16;
                                            }
                                        })
                                    }),
                                ))
                            })
                            .when(is_delay, |d| {
                                d.child(delay_stepper(
                                    ElementId::NamedInteger("delay-step".into(), first as u64),
                                    delay_value,
                                    cx.listener(move |this, delta: &i32, _, cx| {
                                        let delta = *delta;
                                        this.edit_draft(cx, |ed| {
                                            if let Some((_, Step::Delay(ms))) = ed.draft.steps.get_mut(first) {
                                                *ms = (*ms as i64 + delta as i64).clamp(1, macros::MAX_DELAY_MS as i64) as u32;
                                            }
                                        })
                                    }),
                                ))
                            })
                            .child(icon_button(
                                ElementId::NamedInteger("macro-up".into(), ri as u64),
                                IconName::ArrowUp,
                                t("OGH_MOVE_UP"),
                                false,
                                cx.listener(move |this, _, _, cx| {
                                    this.edit_draft(cx, |ed| {
                                        if first > 0 {
                                            let len = indices.len();
                                            let block: Vec<_> = ed.draft.steps.drain(first..first + len).collect();
                                            let at = first - 1;
                                            for (k, s) in block.into_iter().enumerate() {
                                                ed.draft.steps.insert(at + k, s);
                                            }
                                        }
                                    })
                                }),
                            ))
                            .child(icon_button(
                                ElementId::NamedInteger("macro-del".into(), ri as u64),
                                IconName::Trash,
                                t("APPLICATION_OVERLAY_DELETE_BUTTON_TOOLTIP"),
                                false,
                                cx.listener(move |this, _, _, cx| {
                                    let mut del = del.clone();
                                    del.sort_unstable();
                                    this.edit_draft(cx, |ed| {
                                        for i in del.iter().rev() {
                                            if *i < ed.draft.steps.len() {
                                                ed.draft.steps.remove(*i);
                                            }
                                        }
                                    })
                                }),
                            )),
                    )
                    .when_some(row_issue.zip(issue_tint), |d, (issue, tint)| {
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .pl(px(54.))
                                .text_size(text_size::CAPTION)
                                .text_color(tint)
                                .child(icon(IconName::CircleAlert, px(12.), tint))
                                .child(issue.message()),
                        )
                    });
            list = if ri >= enter_from {
                list.child(row_el.with_animation(
                    ElementId::NamedInteger(format!("macro-row-in-{enter_key}").into(), ri as u64),
                    Animation::new(motion::OVERLAY).with_easing(ease_out_quint()),
                    |el, d| el.opacity(d).mt(px((1.0 - d) * -6.0)),
                ))
            } else {
                list.child(row_el)
            };
        }

        let global_issues: Vec<SharedString> = if attempted {
            issues.iter().filter(|i| matches!(i, Issue::Empty)).map(|i| i.message()).collect()
        } else {
            vec![]
        };

        div()
            .id("macro-steps")
            .flex_1()
            .h_full()
            .flex()
            .flex_col()
            .gap(space::LG)
            .px(space::XXL)
            .py(space::LG)
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::MD)
                    .child(record)
                    .when(recording, |d| {
                        d.child(
                            div()
                                .text_size(text_size::SMALL)
                                .text_color(color::danger())
                                .child(t("MACRO_EDITOR_CURRENTLY_RECORDING_HELP_TEXT")),
                        )
                    })
                    .child(div().flex_1())
                    .child(pill(
                        t_args(if count == 1 { "OGH_STEP_COUNT_ONE" } else { "OGH_STEP_COUNT" }, &[("N", &count.to_string())]),
                        color::text_secondary(),
                    )),
            )
            .child(palette)
            .children(lane_tabs)
            .children(composer_el)
            .children(global_issues.into_iter().map(|m| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(text_size::SMALL)
                    .text_color(color::danger())
                    .child(icon(IconName::CircleAlert, px(14.), color::danger()))
                    .child(m)
            }))
            .child(list)
    }
}

/// `− value +` control for delays (10 ms steps).
fn delay_stepper(
    id: impl Into<ElementId>,
    value: u32,
    on_change: impl Fn(&i32, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    stepper(id, macros::format_delay(value), 10, on_change)
}

/// `− text +` control; `on_change` gets `-step` or `step`.
fn stepper(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    step: i32,
    on_change: impl Fn(&i32, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let text: SharedString = text.into();
    let on_change = std::rc::Rc::new(on_change);
    let minus = on_change.clone();
    let id: ElementId = id.into();
    div()
        .flex()
        .items_center()
        .gap(px(2.))
        .p(px(2.))
        .rounded(radius::MD)
        .bg(color::bg())
        .border_1()
        .border_color(color::border())
        .child(icon_button(
            ElementId::Name(format!("{id:?}-minus").into()),
            IconName::Minus,
            t("OGH_DECREASE"),
            false,
            move |_, w, cx| minus(&-step, w, cx),
        ).size(px(26.)))
        .child(
            div()
                .min_w(px(64.))
                .text_center()
                .text_size(text_size::SMALL)
                .font_family(crate::fonts::mono_family())
                .child(text),
        )
        .child(icon_button(
            ElementId::Name(format!("{id:?}-plus").into()),
            IconName::Plus,
            t("OGH_INCREASE"),
            false,
            move |_, w, cx| on_change(&step, w, cx),
        ).size(px(26.)))
}

#[cfg(test)]
mod recorder_tests {
    use super::{draft_dirty, MacroDef, Recorder, Step};

    /// F-MAC-15: only a change that would be lost asks for confirmation.
    #[test]
    fn cancel_asks_only_when_something_would_be_lost() {
        let empty = MacroDef::new("m".into(), "app".into());
        assert!(!draft_dirty(None, &empty), "untouched new macro");
        let mut blank_name = MacroDef::new("m".into(), "app".into());
        blank_name.name = "   ".into();
        assert!(!draft_dirty(None, &blank_name));
        let mut named = MacroDef::new("m".into(), "app".into());
        named.name = "Knife".into();
        assert!(draft_dirty(None, &named), "new macro with a name");
        let mut stepped = MacroDef::new("m".into(), "app".into());
        stepped.steps.push((crate::macros::Lane::Press, Step::Delay(50)));
        assert!(draft_dirty(None, &stepped), "new macro with a step");
        let saved = named.clone();
        assert!(!draft_dirty(Some(&saved), &named), "edited back to its saved form");
        named.name = "Knife 2".into();
        assert!(draft_dirty(Some(&saved), &named), "renamed");
    }
    use std::time::{Duration, Instant};

    /// F-MAC-03: real delays between transitions, auto-repeat ignored.
    #[test]
    fn recording_keeps_real_delays_and_ignores_repeats() {
        let t0 = Instant::now();
        let mut r = Recorder::default();
        assert_eq!(r.transition("A", true, t0, false), [Step::KeyDown("A".into())]);
        assert!(r.transition("A", true, t0 + Duration::from_millis(30), false).is_empty(), "auto-repeat");
        assert_eq!(
            r.transition("A", false, t0 + Duration::from_millis(120), false),
            [Step::Delay(120), Step::KeyUp("A".into())]
        );
        assert!(r.transition("B", false, t0 + Duration::from_millis(130), false).is_empty(), "never pressed");
    }

    /// With the macro's default delay, no delay steps are recorded.
    #[test]
    fn default_delay_records_no_delays() {
        let t0 = Instant::now();
        let mut r = Recorder::default();
        r.transition("Left Ctrl", true, t0, true);
        let steps = r.transition("C", true, t0 + Duration::from_millis(80), true);
        assert_eq!(steps, [Step::KeyDown("C".into())]);
    }

    /// Stopping releases what is still held, so the macro stays balanced.
    #[test]
    fn stopping_releases_held_keys() {
        let t0 = Instant::now();
        let mut r = Recorder::default();
        r.transition("Left Shift", true, t0, true);
        r.transition("A", true, t0, true);
        r.transition("A", false, t0, true);
        assert_eq!(r.finish(), [Step::KeyUp("Left Shift".into())]);
        assert!(r.finish().is_empty());
    }
}
