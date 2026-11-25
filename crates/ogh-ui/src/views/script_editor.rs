//! Lua script editor (F-PRO-16), opened from a profile row: the script
//! library on the left, the Lua source (code editor) in the middle, the
//! console (`/script/editor/output`) below. "Save and run" stores the
//! source; the agent reloads it when its profile is active.

use gpui_kit::assets::IconName;
use gpui_kit::base::{Presence, Transition};
use gpui_kit::component::input::{Editor, EditorState, InputEvent};
use gpui_kit::prelude::*;
use gpui_kit::*;
use ogh_protocol::Verb;
use serde_json::{json, Value};

use crate::app::{NoticeKind, OpenGHubApp};
use crate::i18n::t;
use crate::theme::{color, layout, motion, radius, space, text_size};
use crate::widgets::{button, icon, icon_button, ButtonKind, FocusRing};

/// Console lines kept.
const CONSOLE_LINES: usize = 200;

/// Editor state.
pub struct ScriptEditorUi {
    /// Profile the editor was opened for.
    pub profile_id: String,
    pub profile_name: SharedString,
    /// `(script id, name)` of the library.
    pub scripts: Vec<(String, String)>,
    pub selected: Option<String>,
    /// Script linked to the profile (`""`: none).
    pub linked: String,
    pub source: Entity<EditorState>,
    /// Source changed since loaded or saved.
    pub dirty: bool,
    pub console: Vec<SharedString>,
}

/// Library listing of `GET /scripts`.
fn script_list(v: &Value) -> Vec<(String, String)> {
    v["scripts"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|s| Some((s["scriptId"].as_str()?.to_owned(), s["name"].as_str()?.to_owned())))
                .collect()
        })
        .unwrap_or_default()
}

/// Console text of a `/script/editor/output` broadcast: `(text, clear)`.
pub fn console_message(v: &Value) -> (String, bool) {
    (v["text"].as_str().unwrap_or_default().to_owned(), v["clear"].as_bool().unwrap_or(false))
}

/// Appends `text` to `lines` (one entry per line, the oldest dropped).
pub fn push_console(lines: &mut Vec<SharedString>, text: &str) {
    for line in text.lines() {
        lines.push(line.to_owned().into());
    }
    let extra = lines.len().saturating_sub(CONSOLE_LINES);
    lines.drain(..extra);
}

impl OpenGHubApp {
    /// Opens the editor for `profile_id`, on its script (or the first one).
    pub fn open_script_editor(&mut self, profile_id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.agent.clone() else { return };
        let profile_name = self.store.profiles.iter().find(|p| p.id == profile_id).map(|p| t(&p.name)).unwrap_or_default();
        let source = cx.new(|cx| EditorState::new(window, cx).language("lua").line_number(true));
        self.subscriptions.push(cx.subscribe(&source, |this, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                if let Some(ed) = this.script_editor.as_mut() {
                    ed.dirty = true;
                }
                cx.notify();
            }
        }));
        self.script_editor = Some(ScriptEditorUi {
            profile_id: profile_id.clone(),
            profile_name,
            scripts: Vec::new(),
            selected: None,
            linked: String::new(),
            source,
            dirty: false,
            console: Vec::new(),
        });
        self.script_open = true;
        self.watch_script_console(cx);
        cx.spawn_in(window, async move |this, cx| {
            let (list, profiles) = cx
                .background_spawn(async move {
                    (client.get("/scripts"), client.get("/profiles"))
                })
                .await;
            let scripts = list.payload.map(|p| script_list(&p.to_value())).unwrap_or_default();
            let linked = profiles
                .payload
                .and_then(|p| {
                    p.to_value()["profiles"]
                        .as_array()?
                        .iter()
                        .find(|x| x["id"] == profile_id.as_str())
                        .map(|x| x["scriptId"].as_str().unwrap_or_default().to_owned())
                })
                .unwrap_or_default();
            let _ = this.update_in(cx, |this, window, cx| {
                let pick = Some(linked.clone()).filter(|l| !l.is_empty()).or_else(|| scripts.first().map(|s| s.0.clone()));
                if let Some(ed) = this.script_editor.as_mut() {
                    ed.scripts = scripts;
                    ed.linked = linked;
                }
                if let Some(id) = pick {
                    this.select_script(id, window, cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Starts listening to the script console (once).
    fn watch_script_console(&mut self, cx: &mut Context<Self>) {
        if self.script_console_watched {
            return;
        }
        let Some(client) = self.agent.clone() else { return };
        self.script_console_watched = true;
        cx.spawn(async move |this, cx| {
            let rx = cx.background_spawn(async move { client.subscribe(crate::views::script_editor::OUTPUT_PATH) }).await;
            let Some(mut rx) = rx else { return };
            while let Some(b) = rx.recv().await {
                let (text, clear) = b.payload.map(|p| console_message(&p.to_value())).unwrap_or_default();
                if this
                    .update(cx, |this, cx| {
                        if let Some(ed) = this.script_editor.as_mut() {
                            if clear {
                                ed.console.clear();
                            }
                            push_console(&mut ed.console, &text);
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    /// Loads script `id` into the editor.
    fn select_script(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.agent.clone() else { return };
        cx.spawn_in(window, async move |this, cx| {
            let body = json!({ "scriptId": id });
            let resp = cx
                .background_spawn(async move { client.request(Verb::Get, "/script/editor/content", Some(body)) })
                .await;
            let content = resp.payload.map(|p| p.to_value()["content"].as_str().unwrap_or_default().to_owned());
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(ed) = this.script_editor.as_mut() else { return };
                match content {
                    Some(text) => {
                        ed.selected = Some(id);
                        ed.source.update(cx, |s, cx| s.set_value(text, window, cx));
                        ed.dirty = false;
                    }
                    None => this.push_toast(t("BACKEND_SCRIPTING_LUA_EDITOR_ERROR_READING_SCRIPT"), NoticeKind::Warning, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Creates a script ("New script", numbered) and selects it.
    fn new_script(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.agent.clone() else { return };
        cx.spawn_in(window, async move |this, cx| {
            let body = json!({ "name": t("SCRIPTING_NEW_SCRIPT_NAME").to_string() });
            let resp = cx.background_spawn(async move { client.request(Verb::Set, "/script/new", Some(body)) }).await;
            let created = resp.payload.map(|p| p.to_value());
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(s) = created else { return };
                let (Some(id), Some(name)) = (s["scriptId"].as_str(), s["name"].as_str()) else { return };
                if let Some(ed) = this.script_editor.as_mut() {
                    ed.scripts.push((id.to_owned(), name.to_owned()));
                }
                this.select_script(id.to_owned(), window, cx);
            });
        })
        .detach();
    }

    /// Saves the source; the agent runs it again when its profile is active.
    fn save_script(&mut self, cx: &mut Context<Self>) {
        let Some(ed) = self.script_editor.as_mut() else { return };
        let Some(id) = ed.selected.clone() else { return };
        let content = ed.source.read(cx).value().to_string();
        ed.dirty = false;
        self.agent_call(Verb::Set, "/script/editor/content", json!({ "scriptId": id, "content": content }), cx);
        cx.notify();
    }

    /// Links the selected script to the profile, or unlinks (`None`).
    fn link_script(&mut self, script: Option<String>, cx: &mut Context<Self>) {
        let Some(ed) = self.script_editor.as_mut() else { return };
        let id = script.unwrap_or_default();
        ed.linked.clone_from(&id);
        let profile = ed.profile_id.clone();
        self.agent_call(Verb::Set, "/profile/script_id", json!({ "id": profile, "scriptId": id }), cx);
        cx.notify();
    }

    pub fn close_script_editor(&mut self, cx: &mut Context<Self>) {
        self.script_open = false;
        cx.notify();
    }

    /// Deletes script `id` (after confirmation).
    pub fn delete_script(&mut self, id: String, cx: &mut Context<Self>) {
        if let Some(ed) = self.script_editor.as_mut() {
            ed.scripts.retain(|s| s.0 != id);
            if ed.linked == id {
                ed.linked.clear();
            }
            if ed.selected.as_deref() == Some(id.as_str()) {
                ed.selected = None;
            }
        }
        self.agent_call(Verb::Set, "/script/delete", json!({ "scriptId": id }), cx);
        cx.notify();
    }

    pub fn render_script_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let sample = Presence::new("script-editor", self.script_open)
            .transition(Transition::new(motion::PAGE_ENTER).easing(crate::app::easing_enter(cx)))
            .sample(window, cx);
        let ed = self.script_editor.as_ref()?;
        if !sample.should_render() {
            return None;
        }
        let p = sample.progress;
        let selected = ed.selected.clone();
        let linked = ed.linked.clone();
        let dirty = ed.dirty;
        let source = ed.source.clone();
        let console = ed.console.clone();
        // G HUB's "%1 - Script" (Qt placeholder, not `{NAME}`).
        let title: SharedString =
            t("BACKEND_SCRIPTING_LUA_EDITOR_PERCENT_1_SCRIPT").replace("%1", &ed.profile_name).into();
        let rows: Vec<AnyElement> = ed
            .scripts
            .iter()
            .enumerate()
            .map(|(i, (id, name))| {
                let active = selected.as_deref() == Some(id.as_str());
                let is_linked = linked == *id;
                let pick = id.clone();
                div()
                    .id(ElementId::NamedInteger("script-row".into(), i as u64))
                    .flex()
                    .items_center()
                    .gap(space::SM)
                    .px(space::MD)
                    .py(px(8.))
                    .rounded(radius::MD)
                    .cursor_pointer()
                    .focus_ring()
                    .when(active, |d| d.bg(color::accent_soft()))
                    .hover(|s| s.bg(color::surface_2()))
                    .on_click(cx.listener(move |this, _, window, cx| this.select_script(pick.clone(), window, cx)))
                    .child(icon(IconName::FileCode, px(15.), if active { color::accent() } else { color::text_muted() }))
                    .child(div().flex_1().truncate().text_size(text_size::SMALL).child(name.clone()))
                    .when(is_linked, |d| d.child(icon(IconName::Check, px(14.), color::accent())))
                    .into_any_element()
            })
            .collect();
        let sidebar = div()
            .w(px(240.))
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(4.))
            .p(space::LG)
            .border_r_1()
            .border_color(color::border())
            .child(
                div()
                    .text_size(text_size::CAPTION)
                    .font_weight(FontWeight::BOLD)
                    .text_color(color::text_muted())
                    .pb(space::SM)
                    .child(t("APPLICATION_OVERLAY_PROFILE_SCRIPTING_BUTTON_TOOLTIP")),
            )
            .children(rows)
            .child(div().mt(space::SM).child(button(
                "script-new",
                t("SCRIPTING_SCRIPT_CREATE_NEW"),
                ButtonKind::Ghost,
                cx.listener(|this, _, window, cx| this.new_script(window, cx)),
            )));
        let toolbar = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(space::SM)
            .px(space::LG)
            .py(space::MD)
            .border_b_1()
            .border_color(color::border())
            .when_some(selected.clone(), |d, id| {
                let link = id.clone();
                let del = id.clone();
                let is_linked = linked == id;
                d.child(button(
                    "script-save",
                    t("SCRIPTING_LUA_EDITOR_SAVE"),
                    if dirty { ButtonKind::Primary } else { ButtonKind::Ghost },
                    cx.listener(|this, _, _, cx| this.save_script(cx)),
                ))
                .child(button(
                    "script-link",
                    t(if is_linked { "OGH_SCRIPT_UNLINK" } else { "OGH_SCRIPT_LINK" }),
                    ButtonKind::Ghost,
                    cx.listener(move |this, _, _, cx| {
                        this.link_script((!is_linked).then(|| link.clone()), cx)
                    }),
                ))
                .child(div().flex_1())
                .child(button(
                    "script-delete",
                    t("BACKEND_SCRIPTING_LUA_EDITOR_DELETE"),
                    ButtonKind::Danger,
                    cx.listener(move |this, _, _, cx| {
                        this.ask_confirm(
                            t("BACKEND_SCRIPTING_LUA_EDITOR_DELETE"),
                            t("OGH_SCRIPT_DELETE_WARNING"),
                            crate::app::ConfirmAction::DeleteScript(del.clone()),
                            cx,
                        )
                    }),
                ))
            });
        let console_view = div()
            .h(px(150.))
            .flex_none()
            .flex()
            .flex_col()
            .border_t_1()
            .border_color(color::border())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(space::LG)
                    .py(px(6.))
                    .text_size(text_size::CAPTION)
                    .font_weight(FontWeight::BOLD)
                    .text_color(color::text_muted())
                    .child(t("SCRIPTING_LUA_EDITOR_CONSOLE_PLACEHOLDER"))
                    .child(
                        div()
                            .id("script-console-clear")
                            .cursor_pointer()
                            .hover(|s| s.text_color(color::text()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(ed) = this.script_editor.as_mut() {
                                    ed.console.clear();
                                }
                                cx.notify();
                            }))
                            .child(t("BACKEND_SCRIPTING_LUA_EDITOR_CLEAR_OUTPUT")),
                    ),
            )
            .child(
                div()
                    .id("script-console")
                    .flex_1()
                    .overflow_y_scroll()
                    .px(space::LG)
                    .pb(space::SM)
                    .font_family(crate::fonts::mono_family())
                    .text_size(text_size::SMALL)
                    .text_color(color::text_secondary())
                    .children(console.into_iter().map(|l| div().child(l))),
            );
        let main = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .child(toolbar)
            .child(match selected {
                Some(_) => div()
                    .flex_1()
                    .min_h_0()
                    .font_family(crate::fonts::mono_family())
                    .child(Editor::new(&source).h_full().bordered(false))
                    .into_any_element(),
                None => div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(color::text_muted())
                    .child(t("OGH_SCRIPT_PICK"))
                    .into_any_element(),
            })
            .child(console_view);
        Some(
            div()
                .id("script-editor")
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
                        .flex()
                        .items_center()
                        .gap(space::MD)
                        .px(space::XXL)
                        .py(space::LG)
                        .mt(px((1.0 - p) * 36.0))
                        .border_b_1()
                        .border_color(color::border())
                        .child(icon(IconName::FileCode, px(22.), color::accent()))
                        .child(
                            div()
                                .flex_1()
                                .text_size(text_size::TITLE)
                                .font_weight(FontWeight::BOLD)
                                .child(title),
                        )
                        .child(icon_button(
                            "script-close",
                            IconName::X,
                            false,
                            cx.listener(|this, _, _, cx| this.close_script_editor(cx)),
                        )),
                )
                .child(div().flex_1().min_h_0().flex().child(sidebar).child(main))
                .into_any_element(),
        )
    }
}

/// Console broadcast path.
pub const OUTPUT_PATH: &str = "/script/editor/output";

#[cfg(test)]
mod tests {
    use super::{console_message, push_console, script_list, CONSOLE_LINES};
    use serde_json::json;

    #[test]
    fn listing_and_console() {
        let l = script_list(&json!({"scripts": [{"scriptId": "a", "name": "Rapid"}, {"name": "no id"}]}));
        assert_eq!(l, [("a".to_string(), "Rapid".to_string())]);
        assert_eq!(console_message(&json!({"text": "x\n"})), ("x\n".to_string(), false));
        assert_eq!(console_message(&json!({"clear": true})).1, true);
        let mut lines = Vec::new();
        push_console(&mut lines, "one\ntwo\n");
        assert_eq!(lines.len(), 2);
        for i in 0..CONSOLE_LINES {
            push_console(&mut lines, &format!("{i}\n"));
        }
        assert_eq!(lines.len(), CONSOLE_LINES, "bounded");
        assert_eq!(lines.last().unwrap().as_ref(), &format!("{}", CONSOLE_LINES - 1));
    }
}
