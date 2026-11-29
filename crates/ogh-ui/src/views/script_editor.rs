//! Lua script editor (F-PRO-16), opened from a profile row: the script
//! library on the left, the Lua source (code editor) in the middle, the
//! console (`/script/editor/output`) below. "Save and run" stores the
//! source; the agent reloads it when its profile is active.

use gpui_kit::assets::IconName;
use gpui_kit::base::{Presence, Transition};
use gpui_kit::component::input::{Editor, EditorState, Input, InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::*;
use ogh_protocol::Verb;
use serde_json::{json, Value};

use crate::app::{NoticeKind, OpenGHubApp};
use crate::i18n::{t, t_args};
use super::lua_highlight;
use crate::theme::{color, layout, motion, radius, space, text_size};
use crate::widgets::{button, icon, icon_button, ButtonKind, FocusRing};

/// F-LUA-03: the scripting API reference shown in the editor.
const API_DOC: &str = include_str!("../../../../docs/lua-api.md");

/// Console lines kept.
const CONSOLE_LINES: usize = 200;
/// G HUB's limits of a script's name and description (characters).
const NAME_MAX: usize = 100;
const DESCRIPTION_MAX: usize = 1000;

/// A script name as typed, checked like G HUB (error: its message key).
fn checked_name(name: &str) -> Result<String, &'static str> {
    let name = name.trim();
    if name.is_empty() {
        Err("SCRIPTING_LUA_EDITOR_ERROR_NAME_IS_EMPTY")
    } else if name.chars().count() > NAME_MAX {
        Err("SCRIPTING_LUA_EDITOR_ERROR_NAME_IS_TOO_LONG")
    } else {
        Ok(name.to_owned())
    }
}

/// A description as typed (error: its message key).
fn checked_description(text: &str) -> Result<String, &'static str> {
    let text = text.trim();
    if text.chars().count() > DESCRIPTION_MAX {
        Err("SCRIPTING_LUA_EDITOR_ERROR_DESCRIPTION_IS_TOO_LONG")
    } else {
        Ok(text.to_owned())
    }
}

/// File name of an exported script: its name with characters that are
/// not allowed in file names replaced, `.lua` added.
fn export_file_name(name: &str) -> String {
    let base: String = name
        .chars()
        .map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c })
        .collect();
    let base = base.trim().trim_end_matches('.');
    format!("{}.lua", if base.is_empty() { "script" } else { base })
}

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
    /// F-LUA-01/02: description of each script.
    pub descriptions: std::collections::HashMap<String, String>,
    /// Name and description fields of the selected script.
    pub name_field: Entity<InputState>,
    pub description_field: Entity<InputState>,
    /// The API reference is shown instead of the source.
    pub api_help: bool,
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

/// Descriptions of `GET /scripts`, by script id.
fn script_descriptions(v: &Value) -> std::collections::HashMap<String, String> {
    v["scripts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| Some((s["scriptId"].as_str()?.to_owned(), s["description"].as_str().unwrap_or_default().to_owned())))
        .collect()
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
        let source = cx.new(|cx| {
            let mut state = EditorState::new(window, cx).language(lua_highlight::LANGUAGE).line_number(true);
            // F-LUA-03: built-in Lua lexer (tree-sitter is not compiled in).
            state.set_highlighter_factory(lua_highlight::factory(), cx);
            state
        });
        self.subscriptions.push(cx.subscribe(&source, |this, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                if let Some(ed) = this.script_editor.as_mut() {
                    ed.dirty = true;
                }
                cx.notify();
            }
        }));
        let name_field = cx.new(|cx| InputState::new(window, cx).placeholder(t("SCRIPTING_LUA_EDITOR_NAME_PLACEHOLDER")));
        let description_field =
            cx.new(|cx| InputState::new(window, cx).placeholder(t("SCRIPTING_LUA_EDITOR_DESCRIPTION_PLACEHOLDER")));
        // Enter or leaving the field keeps the text.
        self.subscriptions.push(cx.subscribe_in(&name_field, window, |this, state, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                let text = state.read(cx).value().to_string();
                this.commit_script_name(&text, cx);
            }
        }));
        self.subscriptions.push(cx.subscribe_in(&description_field, window, |this, state, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                let text = state.read(cx).value().to_string();
                this.commit_script_description(&text, cx);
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
            descriptions: std::collections::HashMap::new(),
            name_field,
            description_field,
            api_help: false,
        });
        self.script_open = true;
        self.watch_script_console(cx);
        cx.spawn_in(window, async move |this, cx| {
            let (list, profiles) = cx
                .background_spawn(async move {
                    (client.get("/scripts"), client.get("/profiles"))
                })
                .await;
            let list = list.payload.map(|p| p.to_value()).unwrap_or_default();
            let scripts = script_list(&list);
            let descriptions = script_descriptions(&list);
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
                    ed.descriptions = descriptions;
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
                        let name = ed.scripts.iter().find(|s| s.0 == id).map(|s| s.1.clone()).unwrap_or_default();
                        let description = ed.descriptions.get(&id).cloned().unwrap_or_default();
                        ed.selected = Some(id);
                        ed.source.update(cx, |s, cx| s.set_value(text, window, cx));
                        ed.name_field.update(cx, |s, cx| s.set_value(name, window, cx));
                        ed.description_field.update(cx, |s, cx| s.set_value(description, window, cx));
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

    /// F-LUA-02: renames the selected script (G HUB's checks).
    fn commit_script_name(&mut self, text: &str, cx: &mut Context<Self>) {
        let Some(ed) = self.script_editor.as_mut() else { return };
        let Some(id) = ed.selected.clone() else { return };
        let current = ed.scripts.iter().find(|s| s.0 == id).map(|s| s.1.clone()).unwrap_or_default();
        match checked_name(text) {
            Ok(name) if name == current => {}
            Ok(name) => {
                if let Some(s) = ed.scripts.iter_mut().find(|s| s.0 == id) {
                    s.1.clone_from(&name);
                }
                self.agent_call(Verb::Set, "/script/name", json!({ "scriptId": id, "name": name }), cx);
            }
            Err(key) => self.push_toast(t(key), NoticeKind::Warning, cx),
        }
        cx.notify();
    }

    /// F-LUA-01/02: describes the selected script.
    fn commit_script_description(&mut self, text: &str, cx: &mut Context<Self>) {
        let Some(ed) = self.script_editor.as_mut() else { return };
        let Some(id) = ed.selected.clone() else { return };
        match checked_description(text) {
            Ok(d) if ed.descriptions.get(&id) == Some(&d) => {}
            Ok(d) => {
                ed.descriptions.insert(id.clone(), d.clone());
                self.agent_call(Verb::Set, "/script/description", json!({ "scriptId": id, "description": d }), cx);
            }
            Err(key) => self.push_toast(t(key), NoticeKind::Warning, cx),
        }
    }

    /// F-LUA-02: duplicates the selected script and opens the copy.
    fn duplicate_script(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.agent.clone() else { return };
        let Some(id) = self.script_editor.as_ref().and_then(|e| e.selected.clone()) else { return };
        cx.spawn_in(window, async move |this, cx| {
            let body = json!({ "scriptId": id });
            let resp = cx.background_spawn(async move { client.request(Verb::Set, "/script/duplicate", Some(body)) }).await;
            let copy = resp.payload.map(|p| p.to_value());
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(s) = copy else { return };
                let (Some(id), Some(name)) = (s["scriptId"].as_str(), s["name"].as_str()) else { return };
                if let Some(ed) = this.script_editor.as_mut() {
                    ed.scripts.push((id.to_owned(), name.to_owned()));
                    ed.descriptions.insert(id.to_owned(), s["description"].as_str().unwrap_or_default().to_owned());
                }
                this.select_script(id.to_owned(), window, cx);
            });
        })
        .detach();
    }

    /// F-LUA-03: asks for a `.lua` file; its text replaces the selected
    /// script's source (G HUB's warning first), unsaved until "Save".
    fn import_script(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("BACKEND_SCRIPTING_LUA_EDITOR_IMPORT_LUA_FILE")),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let _ = this.update(cx, |this, cx| {
                this.confirm = Some(crate::app::Confirm {
                    title: t("BACKEND_SCRIPTING_LUA_EDITOR_IMPORT_LUA_FILE"),
                    message: t("BACKEND_SCRIPTING_LUA_EDITOR_WARNING_IMPORTING_WILL_REPLACE"),
                    action: crate::app::ConfirmAction::ImportScript(path),
                    confirm_label: t("SCRIPTING_LUA_EDITOR_IMPORT_ELLIPSIS"),
                    danger: true,
                    alternative: None,
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// Reads `path` into the editor (after the import confirmation).
    pub fn load_script_file(&mut self, path: std::path::PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            let read = cx.background_spawn(async move { std::fs::read(&path).map(|b| (path, b)) }).await;
            let _ = this.update_in(cx, |this, window, cx| match read {
                Ok((path, bytes)) => {
                    let text = String::from_utf8_lossy(&bytes).into_owned();
                    if let Some(ed) = this.script_editor.as_mut() {
                        ed.source.update(cx, |s, cx| s.set_value(text, window, cx));
                        ed.dirty = true;
                    }
                    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    this.push_toast(t_args("OGH_SCRIPT_IMPORTED", &[("FILE", &name)]), NoticeKind::Success, cx);
                }
                Err(e) => this.push_toast(t_args("OGH_SCRIPT_FILE_ERROR", &[("ERROR", &e.to_string())]), NoticeKind::Warning, cx),
            });
        })
        .detach();
    }

    /// F-LUA-03: writes the editor's source to a `.lua` file.
    fn export_script(&mut self, cx: &mut Context<Self>) {
        let Some(ed) = self.script_editor.as_ref() else { return };
        let Some(id) = ed.selected.clone() else { return };
        let name = ed.scripts.iter().find(|s| s.0 == id).map(|s| s.1.clone()).unwrap_or_default();
        let content = ed.source.read(cx).value().to_string();
        let dir = crate::config_sync::dirs_home();
        let picked = cx.prompt_for_new_path(&dir, Some(&export_file_name(&name)));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = picked.await else { return };
            let shown = path.display().to_string();
            let written = cx.background_spawn(async move { std::fs::write(&path, content) }).await;
            let _ = this.update(cx, |this, cx| match written {
                Ok(()) => this.push_toast(t_args("OGH_SCRIPT_EXPORTED", &[("PATH", &shown)]), NoticeKind::Success, cx),
                Err(e) => this.push_toast(t_args("OGH_SCRIPT_FILE_ERROR", &[("ERROR", &e.to_string())]), NoticeKind::Warning, cx),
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
        let (name_field, description_field) = (ed.name_field.clone(), ed.description_field.clone());
        let api_help = ed.api_help;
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
                    .font_weight(FontWeight::MEDIUM)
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
                .child(button(
                    "script-duplicate",
                    t("APPLICATION_OVERLAY_PROFILE_DUPLICATE_BUTTON_TOOLTIP"),
                    ButtonKind::Ghost,
                    cx.listener(|this, _, window, cx| this.duplicate_script(window, cx)),
                ))
                .child(button(
                    "script-import",
                    t("SCRIPTING_LUA_EDITOR_IMPORT_ELLIPSIS"),
                    ButtonKind::Ghost,
                    cx.listener(|this, _, _, cx| this.import_script(cx)),
                ))
                .child(button(
                    "script-export",
                    t("SCRIPTING_LUA_EDITOR_EXPORT_ELLIPSIS"),
                    ButtonKind::Ghost,
                    cx.listener(|this, _, _, cx| this.export_script(cx)),
                ))
                .child(div().flex_1())
                .child(button(
                    "script-api",
                    t("SCRIPTING_LUA_EDITOR_SCRIPTING_API"),
                    if api_help { ButtonKind::Primary } else { ButtonKind::Ghost },
                    cx.listener(|this, _, _, cx| {
                        if let Some(ed) = this.script_editor.as_mut() {
                            ed.api_help = !ed.api_help;
                        }
                        cx.notify();
                    }),
                ))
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
                    .font_weight(FontWeight::MEDIUM)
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
            .when(selected.is_some(), |d| {
                d.child(
                    div()
                        .flex()
                        .gap(space::SM)
                        .px(space::LG)
                        .py(space::SM)
                        .border_b_1()
                        .border_color(color::border())
                        .child(div().w(px(260.)).flex_none().child(Input::new(&name_field)))
                        .child(div().flex_1().min_w_0().child(Input::new(&description_field))),
                )
            })
            .child(match selected {
                Some(_) if api_help => div()
                    .id("script-api-doc")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(space::XL)
                    .py(space::LG)
                    .font_family(crate::fonts::mono_family())
                    .text_size(text_size::SMALL)
                    .text_color(color::text_secondary())
                    .children(API_DOC.lines().map(|l| div().min_h(px(14.)).child(SharedString::from(l))))
                    .into_any_element(),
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
                                .font_weight(FontWeight::MEDIUM)
                                .child(title),
                        )
                        .child(icon_button(
                            "script-close",
                            IconName::X,
                            t("ARIA_LABEL_CLOSE"),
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
    use super::{checked_description, checked_name, console_message, export_file_name, push_console, script_descriptions, script_list, CONSOLE_LINES};
    use serde_json::json;

    #[test]
    fn listing_and_console() {
        let l = script_list(&json!({"scripts": [{"scriptId": "a", "name": "Rapid"}, {"name": "no id"}]}));
        assert_eq!(l, [("a".to_string(), "Rapid".to_string())]);
        let d = script_descriptions(&json!({"scripts": [{"scriptId": "a", "name": "Rapid", "description": "G4"}, {"scriptId": "b"}]}));
        assert_eq!((d["a"].as_str(), d["b"].as_str()), ("G4", ""));
        // G HUB's checks and file names.
        assert_eq!(checked_name("  Rapid  "), Ok("Rapid".into()));
        assert_eq!(checked_name(" "), Err("SCRIPTING_LUA_EDITOR_ERROR_NAME_IS_EMPTY"));
        assert!(checked_name(&"é".repeat(100)).is_ok());
        assert_eq!(checked_name(&"x".repeat(101)), Err("SCRIPTING_LUA_EDITOR_ERROR_NAME_IS_TOO_LONG"));
        assert!(checked_description(&"d".repeat(1000)).is_ok() && checked_description(&"d".repeat(1001)).is_err());
        assert_eq!(export_file_name("Rapid fire"), "Rapid fire.lua");
        assert_eq!(export_file_name("a/b:c?"), "a_b_c_.lua");
        assert_eq!(export_file_name(" . "), "script.lua");
        assert_eq!(console_message(&json!({"text": "x\n"})), ("x\n".to_string(), false));
        assert!(console_message(&json!({"clear": true})).1);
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
