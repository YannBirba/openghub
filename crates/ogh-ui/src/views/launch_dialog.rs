//! "Launch application" card editor (F-ASG-11): name, program path and
//! arguments; saving creates a G HUB `LAUNCH_APPLICATION` card listed in
//! the Actions tab, assignable like any other card.

use gpui_kit::base::{Presence, Transition};
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::*;
use gpui_kit::*;
use ogh_protocol::Verb;
use serde_json::json;

use crate::app::{NoticeKind, OpenGHubApp};
use crate::i18n::t;
use crate::theme::{color, motion, space, text_size};
use crate::widgets::{button, dialog_title, modal, text_field, ButtonKind};

/// G HUB's limits.
pub const MAX_ARGUMENTS: usize = 10;
pub const MAX_ARGUMENT_LEN: usize = 128;
pub const MAX_NAME_LEN: usize = 30;

/// Fields of the dialog.
pub struct LaunchDialog {
    pub name: Entity<InputState>,
    pub path: Entity<InputState>,
    pub args: Entity<InputState>,
    pub error: Option<SharedString>,
}

/// Arguments of a command line: blanks separate, `"…"` keeps blanks.
pub fn split_args(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut has = false;
    for c in line.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                has = true;
            }
            c if c.is_whitespace() && !quoted => {
                if has {
                    out.push(std::mem::take(&mut cur));
                    has = false;
                }
            }
            c => {
                cur.push(c);
                has = true;
            }
        }
    }
    if has {
        out.push(cur);
    }
    out
}

/// The card body, or the message of what is wrong.
pub fn launch_card(name: &str, path: &str, args: &str) -> Result<serde_json::Value, &'static str> {
    let path = path.trim().trim_matches('"');
    if path.is_empty() {
        return Err("APPLICATION_LAUNCH_EDITOR_PATH_PLACEHOLDER");
    }
    let args = split_args(args);
    if args.len() > MAX_ARGUMENTS || args.iter().any(|a| a.chars().count() > MAX_ARGUMENT_LEN) {
        return Err("OGH_LAUNCH_ARGS_TOO_LONG");
    }
    // File name without extension, `\` and `/` both separators (the
    // path may be a Windows one on any system).
    let file = path.rsplit(['\\', '/']).next().unwrap_or(path);
    let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
    let name: String = match name.trim() {
        "" => stem.to_owned(),
        n => n.chars().take(MAX_NAME_LEN).collect(),
    };
    Ok(json!({
        "name": name,
        "attribute": "MACRO_PLAYBACK",
        "macro": {"type": "LAUNCH_APPLICATION", "app": {"executablePath": path, "argumentList": args}},
    }))
}

impl OpenGHubApp {
    pub fn open_launch_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let field = |key: &str, window: &mut Window, cx: &mut Context<Self>| {
            let placeholder = t(key);
            cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
        };
        let name = field("APPLICATION_LAUNCH_EDITOR_NAME_PLACEHOLDER", window, cx);
        let path = field("APPLICATION_LAUNCH_EDITOR_PATH_PLACEHOLDER", window, cx);
        let args = field("APPLICATION_LAUNCH_EDITOR_ARGUMENTS_PLACEHOLDER", window, cx);
        path.update(cx, |s, cx| s.focus(window, cx));
        self.launch_dialog = Some(LaunchDialog { name, path, args, error: None });
        self.launch_open = true;
        cx.notify();
    }

    fn save_launch_card(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.launch_dialog.as_mut() else { return };
        let (name, path, args) = (
            d.name.read(cx).value().to_string(),
            d.path.read(cx).value().to_string(),
            d.args.read(cx).value().to_string(),
        );
        match launch_card(&name, &path, &args) {
            Ok(card) => {
                self.launch_open = false;
                self.agent_call(Verb::Set, "/card", card, cx);
                self.push_toast(t("OGH_LAUNCH_CREATED"), NoticeKind::Success, cx);
                self.refresh_later(std::time::Duration::from_millis(300), cx);
            }
            Err(key) => d.error = Some(t(key)),
        }
        cx.notify();
    }

    pub fn render_launch_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let sample = Presence::new("launch-dialog", self.launch_open)
            .transition(Transition::new(motion::OVERLAY))
            .sample(window, cx);
        if !sample.should_render() {
            return None;
        }
        let d = self.launch_dialog.as_ref()?;
        let (scrim, card) = modal(
            "launch-scrim",
            sample.progress,
            px(480.),
            cx.listener(|this, _, _, cx| {
                this.launch_open = false;
                cx.notify();
            }),
        );
        Some(
            scrim
                .child(
                    card.child(dialog_title(t("APPLICATION_LAUNCH_EDITOR_HEADER")))
                        .child(text_field(t("APPLICATION_LAUNCH_EDITOR_PATH"), &d.path, d.error.clone(), None))
                        .child(text_field(t("APPLICATION_LAUNCH_EDITOR_NAME"), &d.name, None, None))
                        .child(text_field(t("APPLICATION_LAUNCH_EDITOR_ARGUMENTS"), &d.args, None, None))
                        .child(
                            div()
                                .text_size(text_size::CAPTION)
                                .text_color(color::text_muted())
                                .child(t("APPLICATION_LAUNCH_ARGUMENTS_HELP_TEXT")),
                        )
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap(space::SM)
                                .child(button(
                                    "launch-cancel",
                                    t("BUTTON_CANCEL"),
                                    ButtonKind::Ghost,
                                    cx.listener(|this, _, _, cx| {
                                        this.launch_open = false;
                                        cx.notify();
                                    }),
                                ))
                                .child(button(
                                    "launch-save",
                                    t("APPLICATION_LAUNCH_EDITOR_SAVE_BUTTON"),
                                    ButtonKind::Primary,
                                    cx.listener(|this, _, _, cx| this.save_launch_card(cx)),
                                )),
                        ),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{launch_card, split_args};

    #[test]
    fn arguments_and_cards() {
        assert_eq!(split_args(r#"-a  "two words" x"#), ["-a", "two words", "x"]);
        assert_eq!(split_args(r#""" "#), [""], "an explicit empty argument");
        assert!(split_args("   ").is_empty());
        let c = launch_card("", r#""C:\Games\game.exe""#, "-windowed").unwrap();
        assert_eq!(c["name"], "game");
        assert_eq!(c["macro"]["type"], "LAUNCH_APPLICATION");
        assert_eq!(c["macro"]["app"]["executablePath"], r"C:\Games\game.exe");
        assert_eq!(c["macro"]["app"]["argumentList"][0], "-windowed");
        assert!(launch_card("x", "  ", "").is_err());
        assert!(launch_card("x", "p", &"a ".repeat(11)).is_err());
    }
}
