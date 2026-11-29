//! Games & Applications overlay (G HUB's `APPLICATIONS_OVERLAY`): the
//! application catalogue as a virtualised poster grid, and the profiles of
//! the selected application (create, duplicate, rename, delete, activate),
//! plus the persistent-profile lock and the "add application" dialog.

use gpui_kit::assets::IconName;
use gpui_kit::base::{Presence, Stagger, StaggerOrigin, Transition, spring};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::app::{ConfirmAction, NoticeKind, OpenGHubApp};
use crate::i18n::{t, t_args};
use crate::mock::{Application, DESKTOP_APP};
use crate::theme::{color, glow, layout, motion, radius, space, text_size};
use crate::validate::{self, PROFILE_NAME_MAX};
use crate::widgets::{ButtonKind, button, caption, dialog_title, icon, icon_button, modal, pill, text_field};
use crate::widgets::FocusRing;

const CARD_W: f32 = 140.0;
const POSTER_H: f32 = 168.0;
const ROW_H: f32 = POSTER_H + 64.0;
const GRID_GAP: f32 = 16.0;
const DETAIL_W: f32 = 400.0;

/// Text inputs owned by the overlay (created lazily, they need a window).
pub struct AppsInputs {
    pub search: Entity<InputState>,
    pub rename: Entity<InputState>,
    pub app_name: Entity<InputState>,
    pub app_path: Entity<InputState>,
}

/// UI state of the overlay.
pub struct AppsUi {
    pub open: bool,
    pub seq: u64,
    pub selected: String,
    pub query: String,
    pub hovered: Option<usize>,
    pub renaming: Option<String>,
    pub rename_error: Option<SharedString>,
    pub adding: bool,
    pub add_errors: validate::NewApplicationErrors,
    pub scroll: UniformListScrollHandle,
    pub inputs: Option<AppsInputs>,
    pub scanning: bool,
    /// Tab of the application panel (F-PRO-08), kept across applications
    /// like G HUB's active sub-menu.
    pub tab: AppTab,
    /// Application card under a dragged profile (F-PRO-17).
    pub drop_target: Option<usize>,
}

/// Payload of a profile dragged onto an application card (F-PRO-17, G HUB's
/// `SET_DRAG_PROFILE`): dropping it copies the profile into that
/// application.
#[derive(Clone)]
pub struct DraggedProfile {
    pub profile_id: String,
    pub name: SharedString,
}

impl Render for DraggedProfile {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap(space::SM)
            .px(space::MD)
            .py(px(7.))
            .rounded(radius::MD)
            .bg(color::surface_2())
            .border_1()
            .border_color(color::accent().opacity(0.7))
            .shadow(glow(color::accent(), 0.35))
            .font_family(crate::fonts::ui_family())
            .text_size(text_size::SMALL)
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(color::text())
            .child(icon(IconName::Copy, px(14.), color::accent()))
            .child(self.name.clone())
    }
}

/// Name of a profile copied by drag and drop into an application whose
/// profiles are named `taken`: G HUB keeps the source name; here it is
/// made unique in the target application, like the other profile names.
pub fn dropped_profile_name(source: &str, taken: &[String]) -> String {
    validate::unique_name(source, taken.iter().map(String::as_str), PROFILE_NAME_MAX)
}

/// Drop target after a drag move over card `index`, `inside` its bounds.
pub fn next_drop_target(current: Option<usize>, index: usize, inside: bool) -> Option<usize> {
    match (inside, current) {
        (true, _) => Some(index),
        (false, Some(i)) if i == index => None,
        (false, other) => other,
    }
}

/// Tabs of the application panel (G HUB's: PROFILES, MACROS, INTEGRATIONS,
/// SETTINGS).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AppTab {
    #[default]
    Profiles,
    Macros,
    Integrations,
    Settings,
}

impl AppTab {
    pub const ALL: [AppTab; 4] = [AppTab::Profiles, AppTab::Macros, AppTab::Integrations, AppTab::Settings];

    pub fn label_key(self) -> &'static str {
        match self {
            Self::Profiles => "APPLICATION_OVERLAY_TAB_PROFILES",
            Self::Macros => "APPLICATION_OVERLAY_TAB_MACROS",
            Self::Integrations => "APPLICATION_OVERLAY_TAB_INTEGRATIONS",
            Self::Settings => "APPLICATION_OVERLAY_TAB_SETTINGS",
        }
    }
}

impl Default for AppsUi {
    fn default() -> Self {
        Self {
            open: false,
            seq: 0,
            selected: DESKTOP_APP.into(),
            query: String::new(),
            hovered: None,
            renaming: None,
            rename_error: None,
            adding: false,
            add_errors: Default::default(),
            scroll: UniformListScrollHandle::new(),
            inputs: None,
            scanning: false,
            tab: AppTab::Profiles,
            drop_target: None,
        }
    }
}

/// A deterministic hue pair for a poster, so a title always gets the same art.
fn poster_hues(name: &str) -> (f32, f32) {
    let mut h: u32 = 2166136261;
    for b in name.bytes() {
        h = (h ^ b as u32).wrapping_mul(16777619);
    }
    let a = (h % 360) as f32;
    (a, (a + 38.0 + ((h >> 9) % 50) as f32) % 360.0)
}

/// Up to two initials (`Star Courier` → `SC`).
fn initials(name: &str) -> String {
    let mut out: String = name
        .split_whitespace()
        .filter_map(|w| w.chars().find(|c| c.is_alphanumeric()))
        .take(2)
        .collect();
    if out.is_empty() {
        out.push('?');
    }
    out.to_uppercase()
}

/// Original generated poster: diagonal gradient, soft orb and initials.
pub fn poster(app: &Application, display: &str, w: f32, h: f32, emphasis: f32) -> Div {
    let desktop = app.is_desktop();
    let (h1, h2) = if desktop { (196.0, 222.0) } else { poster_hues(display) };
    let c1 = hsla(h1 / 360.0, 0.55, 0.30, 1.0);
    let c2 = hsla(h2 / 360.0, 0.65, 0.14, 1.0);
    let orb = hsla(h1 / 360.0, 0.9, 0.62, 0.22 + 0.12 * emphasis);
    div()
        .relative()
        .w(px(w))
        .h(px(h))
        .flex_none()
        .rounded(radius::LG)
        .overflow_hidden()
        .bg(linear_gradient(150., linear_color_stop(c1, 0.), linear_color_stop(c2, 1.)))
        .child(
            div()
                .absolute()
                .top(px(-h * 0.25))
                .right(px(-w * 0.35))
                .size(px(w * 1.1))
                .rounded(radius::PILL)
                .bg(orb),
        )
        .child(
            div()
                .absolute()
                .bottom(px(-w * 0.45))
                .left(px(-w * 0.3))
                .size(px(w * 0.9))
                .rounded(radius::PILL)
                .bg(hsla(h2 / 360.0, 0.8, 0.5, 0.10)),
        )
        .child(
            div()
                .absolute()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .map(|d| {
                    if desktop {
                        d.child(icon(IconName::Monitor, px(w * 0.34), color::text().opacity(0.92)))
                    } else {
                        d.child(
                            div()
                                .text_size(px((w * 0.3).min(44.0)))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(color::text().opacity(0.92))
                                .child(initials(display)),
                        )
                    }
                }),
        )
}

impl OpenGHubApp {
    /// The official poster when available, else the generated one.
    fn poster_or_art(&mut self, app: &Application, display: &str, w: f32, h: f32, emphasis: f32, cx: &mut Context<Self>) -> Div {
        if !app.is_desktop() {
            if let Some(image) = self.poster_image(app, display, cx) {
                return div()
                    .w(px(w))
                    .h(px(h))
                    .flex_none()
                    .rounded(radius::LG)
                    .overflow_hidden()
                    .bg(color::surface_2())
                    .child(img(image).size_full().object_fit(ObjectFit::Cover));
            }
        }
        poster(app, display, w, h, emphasis)
    }

    // ── state transitions ────────────────────────────────────────────────

    pub fn open_apps_overlay(&mut self, cx: &mut Context<Self>) {
        if !self.apps.open {
            self.apps.open = true;
            self.apps.seq += 1;
            if let Some(app) = self.store.active_profile().map(|p| p.application_id.clone()) {
                self.apps.selected = app;
            }
        }
        self.profile_menu_open = false;
        self.notifications_open = false;
        cx.notify();
    }

    /// "SCAN NOW" (F-PRO-04): the agent reads the Steam, Epic and GOG
    /// records and adds the games it finds; the toast tells how many.
    pub fn scan_applications(&mut self, cx: &mut Context<Self>) {
        if self.apps.scanning {
            return;
        }
        let Some(client) = self.agent.clone() else { return };
        self.apps.scanning = true;
        let before = self.store.applications.len();
        cx.spawn(async move |this, cx| {
            let resp = cx
                .background_spawn(async move {
                    client.request(ogh_protocol::Verb::Set, "/applications/scan", Some(serde_json::json!({})))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.apps.scanning = false;
                let code = resp.code();
                if code.is_success() {
                    let total = resp
                        .payload
                        .as_ref()
                        .and_then(|p| p.to_value().get("applications").and_then(|a| a.as_array()).map(Vec::len))
                        .unwrap_or(before);
                    let added = total.saturating_sub(before);
                    let text = if added == 0 {
                        t("OGH_SCAN_NOTHING_NEW")
                    } else {
                        t_args("OGH_SCAN_FOUND", &[("N", &added.to_string())])
                    };
                    this.push_toast(text, NoticeKind::Info, cx);
                } else {
                    this.push_toast(t_args("OGH_AGENT_WRITE_FAILED", &[("CODE", code.as_str())]), NoticeKind::Warning, cx);
                }
                this.refresh_from_agent(cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn close_apps_overlay(&mut self, cx: &mut Context<Self>) {
        self.apps.open = false;
        self.apps.renaming = None;
        self.apps.adding = false;
        cx.notify();
    }

    /// Creates the overlay's inputs on first use and wires their events.
    pub fn ensure_apps_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.apps.inputs.is_some() {
            return;
        }
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t("APPLICATION_OVERLAY_TAB_SEARCH")));
        let rename = cx.new(|cx| InputState::new(window, cx).placeholder(t("APPLICATION_OVERLAY_PROFILE_NAME_PLACEHOLDER")));
        let app_name = cx.new(|cx| InputState::new(window, cx).placeholder(t("OGH_APP_NAME_PLACEHOLDER")));
        let app_path = cx.new(|cx| InputState::new(window, cx).placeholder(t("OGH_APP_PATH_PLACEHOLDER")));
        self.subscriptions.push(cx.subscribe_in(&search, window, |this, state, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Change) {
                this.apps.query = state.read(cx).value().to_string();
                this.apps.scroll.scroll_to_item(0, ScrollStrategy::Top);
                cx.notify();
            }
        }));
        self.subscriptions.push(cx.subscribe_in(&rename, window, |this, _, ev: &InputEvent, window, cx| match ev {
            InputEvent::Change => {
                this.validate_rename(cx);
                cx.notify();
            }
            InputEvent::PressEnter { .. } => this.commit_rename(window, cx),
            _ => {}
        }));
        for field in [&app_name, &app_path] {
            self.subscriptions.push(cx.subscribe_in(field, window, |this, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change if !this.apps.add_errors.is_empty() => {
                    this.apps.add_errors = this.check_new_application(cx).err().unwrap_or_default();
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => this.submit_new_application(window, cx),
                _ => {}
            }));
        }
        self.apps.inputs = Some(AppsInputs { search, rename, app_name, app_path });
    }

    fn display_name(&self, profile_id: &str) -> String {
        self.store
            .profiles
            .iter()
            .find(|p| p.id == profile_id)
            .map(|p| t(&p.name).to_string())
            .unwrap_or_default()
    }

    fn sibling_names(&self, profile_id: &str) -> Vec<String> {
        let Some(app) = self.store.profiles.iter().find(|p| p.id == profile_id).map(|p| p.application_id.clone()) else {
            return vec![];
        };
        self.store
            .profiles_of(&app)
            .filter(|p| p.id != profile_id)
            .map(|p| t(&p.name).to_string())
            .collect()
    }

    pub fn start_rename(&mut self, profile_id: String, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.display_name(&profile_id);
        self.apps.renaming = Some(profile_id);
        self.apps.rename_error = None;
        if let Some(inputs) = &self.apps.inputs {
            inputs.rename.update(cx, |s, cx| {
                s.set_value(name, window, cx);
                s.focus(window, cx);
            });
        }
        cx.notify();
    }

    fn rename_value(&self, cx: &App) -> String {
        self.apps
            .inputs
            .as_ref()
            .map(|i| i.rename.read(cx).value().to_string())
            .unwrap_or_default()
    }

    fn validate_rename(&mut self, cx: &mut Context<Self>) -> Option<String> {
        let id = self.apps.renaming.clone()?;
        let value = self.rename_value(cx);
        let siblings = self.sibling_names(&id);
        match validate::profile_name(&value, siblings.iter().map(String::as_str), None) {
            Ok(name) => {
                self.apps.rename_error = None;
                Some(name)
            }
            Err(e) => {
                self.apps.rename_error = Some(e.message());
                None
            }
        }
    }

    pub fn commit_rename(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.apps.renaming.clone() else {
            return;
        };
        if let Some(name) = self.validate_rename(cx) {
            if name != self.display_name(&id) {
                self.store.rename_profile(&id, name);
                self.push_profile(&id, cx);
            }
            self.apps.renaming = None;
        }
        cx.notify();
    }

    pub fn cancel_rename(&mut self, cx: &mut Context<Self>) {
        self.apps.renaming = None;
        self.apps.rename_error = None;
        cx.notify();
    }

    pub fn create_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let app = self.apps.selected.clone();
        let taken: Vec<String> = self.store.profiles_of(&app).map(|p| t(&p.name).to_string()).collect();
        let name = validate::unique_name(&t("PROFILE_NAME_NEW"), taken.iter().map(String::as_str), PROFILE_NAME_MAX);
        if let Some(id) = self.store.create_profile(&app, name) {
            self.push_profile(&id, cx);
            self.start_rename(id, window, cx);
        }
    }

    pub fn duplicate_profile(&mut self, profile_id: String, cx: &mut Context<Self>) {
        let source = self.display_name(&profile_id);
        let Some(app) = self.store.profiles.iter().find(|p| p.id == profile_id).map(|p| p.application_id.clone()) else {
            return;
        };
        let taken: Vec<String> = self.store.profiles_of(&app).map(|p| t(&p.name).to_string()).collect();
        let base = t_args("APPLICATION_OVERLAY_PROFILE_DUPLICATE_COPY_NAME", &[("PROFILE", &source)]);
        let name = validate::unique_name(&base, taken.iter().map(String::as_str), PROFILE_NAME_MAX);
        if let Some(id) = self.store.duplicate_profile(&profile_id, name) {
            self.push_profile(&id, cx);
        }
        cx.notify();
    }

    /// F-PRO-17: a profile dropped on an application card is copied into
    /// that application (G HUB: `duplicateProfile(application, profile)`,
    /// then `SET /profile` without id and `activeForApplication: false`).
    pub fn drop_profile_on_app(&mut self, profile_id: String, app_index: usize, cx: &mut Context<Self>) {
        self.apps.drop_target = None;
        let Some(app) = self.store.applications.get(app_index).cloned() else { return };
        let taken: Vec<String> = self.store.profiles_of(&app.id).map(|p| t(&p.name).to_string()).collect();
        let name = dropped_profile_name(&self.display_name(&profile_id), &taken);
        if let Some(id) = self.store.copy_profile_to(&profile_id, &app.id, name.clone()) {
            self.push_profile(&id, cx);
            self.push_toast(
                t_args("OGH_PROFILE_COPIED_TO", &[("PROFILE", &name), ("NAME", &t(&app.name))]),
                NoticeKind::Success,
                cx,
            );
        }
        cx.notify();
    }

    pub fn toggle_persistent(&mut self, on: bool, cx: &mut Context<Self>) {
        self.set_persistent(on.then(|| self.store.active_profile.clone()), cx);
    }

    /// Locks `profile` as the persistent profile (F-PRO-13), or unlocks.
    pub fn set_persistent(&mut self, profile: Option<String>, cx: &mut Context<Self>) {
        let on = profile.is_some();
        self.store.persistent_profile = profile;
        match &self.store.persistent_profile {
            Some(id) => {
                let body = serde_json::json!({ "id": id });
                self.agent_call(ogh_protocol::Verb::Set, "/profile/persistent", body, cx)
            }
            None => self.agent_call(ogh_protocol::Verb::Remove, "/profile/persistent", serde_json::json!({}), cx),
        }
        let named = self.store.persistent_profile.clone().unwrap_or_else(|| self.store.active_profile.clone());
        if let Some(name) = self.store.profiles.iter().find(|p| p.id == named).map(|p| t(&p.name)) {
            let key = if on { "OGH_PROFILE_LOCKED" } else { "OGH_PROFILE_UNLOCKED" };
            self.push_toast(t_args(key, &[("PROFILE", &name)]), NoticeKind::Info, cx);
        }
        cx.notify();
    }

    pub fn open_add_application(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_apps_overlay(cx);
        self.ensure_apps_inputs(window, cx);
        self.apps.adding = true;
        self.apps.add_errors = Default::default();
        if let Some(inputs) = &self.apps.inputs {
            inputs.app_name.update(cx, |s, cx| s.set_value("", window, cx));
            inputs.app_path.update(cx, |s, cx| {
                s.set_value("", window, cx);
                s.focus(window, cx);
            });
        }
        cx.notify();
    }

    fn check_new_application(&self, cx: &App) -> Result<validate::NewApplication, validate::NewApplicationErrors> {
        let Some(inputs) = &self.apps.inputs else {
            return Err(Default::default());
        };
        let name = inputs.app_name.read(cx).value().to_string();
        let path = inputs.app_path.read(cx).value().to_string();
        let existing: Vec<(String, Option<String>)> = self
            .store
            .applications
            .iter()
            .map(|a| (t(&a.name).to_string(), a.exe_path.clone()))
            .collect();
        validate::new_application(&name, &path, existing.iter().map(|(n, p)| (n.as_str(), p.as_deref())))
    }

    pub fn submit_new_application(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.apps.adding {
            return;
        }
        match self.check_new_application(cx) {
            Ok(app) => {
                let id = self.store.add_application(app.name.clone(), Some(app.path.clone()));
                self.agent_call(
                    ogh_protocol::Verb::Set,
                    "/application",
                    serde_json::json!({
                        "applicationId": id,
                        "databaseId": id,
                        "name": app.name,
                        "isCustom": true,
                        "isInstalled": true,
                        "applicationPath": app.path,
                        "userPaths": [app.path],
                    }),
                    cx,
                );
                self.apps.adding = false;
                self.apps.add_errors = Default::default();
                self.apps.selected = id;
                self.push_toast(t_args("OGH_APPLICATION_ADDED", &[("NAME", &app.name)]), NoticeKind::Success, cx);
            }
            Err(errors) => self.apps.add_errors = errors,
        }
        cx.notify();
    }

    /// Indices into `store.applications`, Desktop first then by name,
    /// filtered by the search query.
    pub fn filtered_apps(&self) -> Vec<usize> {
        let query = self.apps.query.trim().to_lowercase();
        let mut items: Vec<(bool, String, usize)> = self
            .store
            .applications
            .iter()
            .enumerate()
            .map(|(i, a)| (!a.is_desktop(), t(&a.name).to_lowercase(), i))
            .filter(|(_, name, _)| query.is_empty() || name.contains(&query))
            .collect();
        items.sort();
        items.into_iter().map(|(_, _, i)| i).collect()
    }

    // ── rendering ────────────────────────────────────────────────────────

    pub fn render_apps_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let sample = Presence::new("apps-overlay", self.apps.open)
            .transition(Transition::new(motion::PAGE_ENTER).easing(crate::app::easing_enter(cx)))
            .sample(window, cx);
        if !sample.should_render() {
            return None;
        }
        self.ensure_apps_inputs(window, cx);
        let p = sample.progress;
        let viewport = window.viewport_size();
        // Window frame + scrollbar gutter are not part of the usable width.
        let grid_w = f32::from(viewport.width) - DETAIL_W - 2.0 * f32::from(space::XXL) - 32.0;
        let cols = (((grid_w + GRID_GAP) / (CARD_W + GRID_GAP)).floor() as usize).max(1);

        let header = self.apps_header(window, cx);
        let grid = self.apps_grid(cols, cx);
        let detail = self.apps_detail(window, cx);
        let add_dialog = self.add_application_dialog(window, cx);

        Some(
            div()
                .id("apps-overlay")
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
                        .mt(px((1.0 - p) * 36.0))
                        .child(header)
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .min_h_0()
                                .child(grid)
                                .child(detail),
                        ),
                )
                .children(add_dialog)
                .into_any_element(),
        )
    }

    fn apps_header(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let total = self.store.applications.len();
        let scanning = self.apps.scanning;
        let scan_icon = icon(IconName::RefreshCw, px(14.), color::text_secondary());
        let scan_icon = if scanning && crate::app::ambient_motion(window, cx) {
            scan_icon
                .with_animation(
                    "scan-spin",
                    Animation::new(std::time::Duration::from_millis(900)).repeat(),
                    |svg, delta| svg.with_transformation(Transformation::rotate(percentage(delta))),
                )
                .into_any_element()
        } else {
            scan_icon.into_any_element()
        };
        let search = self.apps.inputs.as_ref().map(|i| i.search.clone());
        let locked = self.store.persistent_profile.is_some();
        div()
            .flex()
            .flex_col()
            .gap(space::LG)
            .px(space::XXL)
            .pt(space::XL)
            .pb(space::LG)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::MD)
                    .child(
                        div()
                            .text_size(text_size::DISPLAY)
                            .font_weight(FontWeight::MEDIUM)
                            .child(t("APPLICATION_OVERLAY_APPLICATIONS_TITLE")),
                    )
                    .child(pill(total.to_string(), color::text_secondary()))
                    .child(div().flex_1())
                    .children(search.map(|s| {
                        div().w(px(280.)).child(
                            Input::new(&s)
                                .prefix(icon(IconName::Search, px(16.), color::text_muted()))
                                .cleanable(true),
                        )
                    }))
                    .child(
                        button(
                            "apps-scan",
                            if scanning {
                                t("APPLICATION_OVERLAY_APPLICATIONS_RESCAN_IN_PROGRESS")
                            } else {
                                t("APPLICATION_OVERLAY_APPLICATIONS_RESCAN_IDLE")
                            },
                            ButtonKind::Ghost,
                            cx.listener(|this, _, _, cx| this.scan_applications(cx)),
                        )
                        .when(scanning, |b| b.opacity(0.8))
                        .child(scan_icon),
                    )
                    .child(
                        button(
                            "apps-add",
                            t("APPLICATION_OVERLAY_APPLICATIONS_ADD_NEW_APPLICATION"),
                            ButtonKind::Primary,
                            cx.listener(|this, _, window, cx| this.open_add_application(window, cx)),
                        )
                        .child(icon(IconName::Plus, px(14.), color::on_accent())),
                    )
                    .child(icon_button(
                        "apps-close",
                        IconName::X,
                        t("ARIA_LABEL_CLOSE"),
                        false,
                        cx.listener(|this, _, _, cx| this.close_apps_overlay(cx)),
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::MD)
                    .px(space::LG)
                    .py(space::MD)
                    .rounded(radius::LG)
                    .bg(if locked { color::warning().opacity(0.08) } else { color::surface() })
                    .border_1()
                    .border_color(if locked { color::warning().opacity(0.4) } else { color::border() })
                    .child(icon(
                        if locked { IconName::Lock } else { IconName::LockOpen },
                        px(18.),
                        if locked { color::warning() } else { color::text_secondary() },
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(text_size::SMALL)
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(t("APPLICATION_SETTINGS_PERSISTENT_PROFILE_HEADER")),
                            )
                            .child(
                                div()
                                    .text_size(text_size::SMALL)
                                    .text_color(color::text_muted())
                                    .child(t("APPLICATION_SETTINGS_PERSISTENT_PROFILE_HELP")),
                            ),
                    )
                    .child(
                        Switch::new("persistent-lock")
                            .accessibility_label(t("APPLICATION_SETTINGS_PERSISTENT_PROFILE_HEADER"))
                            .checked(locked)
                            .color(color::warning())
                            .on_change(cx.listener(|this, on: &bool, _, cx| this.toggle_persistent(*on, cx))),
                    ),
            )
    }

    fn apps_grid(&mut self, cols: usize, cx: &mut Context<Self>) -> AnyElement {
        let items = self.filtered_apps();
        if items.is_empty() {
            return div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(space::MD)
                .child(icon(IconName::Search, px(36.), color::text_muted()))
                .child(
                    div()
                        .text_color(color::text_secondary())
                        .child(t_args("OGH_NO_APPS_MATCH", &[("QUERY", self.apps.query.trim())])),
                )
                .into_any_element();
        }
        let rows = items.len().div_ceil(cols);
        let seq = self.apps.seq;
        uniform_list(
            "apps-grid",
            rows,
            cx.processor(move |this, range: std::ops::Range<usize>, window, cx| {
                let items = this.filtered_apps();
                let first = range.start;
                range
                    .map(|row| {
                        let cells: Vec<AnyElement> = (0..cols)
                            .filter_map(|c| {
                                let pos = row * cols + c;
                                let index = *items.get(pos)?;
                                let order = (row - first) * cols + c;
                                Some(this.app_card(seq, index, order, window, cx).into_any_element())
                            })
                            .collect();
                        div()
                            .h(px(ROW_H))
                            .flex()
                            .gap(px(GRID_GAP))
                            .px(space::XXL)
                            .children(cells)
                    })
                    .collect()
            }),
        )
        .track_scroll(&self.apps.scroll)
        .flex_1()
        .h_full()
        .into_any_element()
    }

    fn app_card(&mut self, seq: u64, index: usize, order: usize, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let app = self.store.applications[index].clone();
        let name = t(&app.name);
        let selected = self.apps.selected == app.id;
        let has_active = self.store.active_profile().is_some_and(|p| p.application_id == app.id);
        let profiles = self.store.profiles_of(&app.id).count();
        let delay = Stagger::new(motion::STAGGER_STEP / 2, StaggerOrigin::First).delay(order.min(24), 25);
        let enter = Presence::new(
            ElementId::NamedInteger(SharedString::from(format!("app-in-{seq}")), index as u64),
            true,
        )
        .transition(Transition::new(motion::PAGE_ENTER).delay(delay))
        .sample(window, cx)
        .progress;
        let hover = spring(
            ElementId::NamedInteger("app-hover".into(), index as u64),
            if self.apps.hovered == Some(index) || selected { 1.0 } else { 0.0 },
            motion::spring_card(),
            window,
            cx,
        );
        // F-PRO-17: lift and glow while a dragged profile is over the card.
        let dragging = cx.has_active_drag();
        let armed = dragging && self.apps.drop_target == Some(index);
        let drop = spring(
            ElementId::NamedInteger("app-drop".into(), index as u64),
            if armed { 1.0 } else { 0.0 },
            motion::spring_card(),
            window,
            cx,
        );
        let id = app.id.clone();
        div()
            .id(ElementId::NamedInteger("app-card".into(), index as u64))
            .w(px(CARD_W))
            .flex()
            .flex_col()
            .gap(px(8.))
            .pt(px(10.0 - 4.0 * hover - 6.0 * drop + (1.0 - enter) * 14.0))
            .opacity(enter)
            .cursor_pointer()
            .focus_ring()
            .on_hover(cx.listener(move |this, h: &bool, _, cx| {
                if *h {
                    this.apps.hovered = Some(index);
                } else if this.apps.hovered == Some(index) {
                    this.apps.hovered = None;
                }
                cx.notify();
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.apps.selected = id.clone();
                this.apps.renaming = None;
                cx.notify();
            }))
            .on_drag_move(cx.listener(move |this, e: &DragMoveEvent<DraggedProfile>, _, cx| {
                let next = next_drop_target(this.apps.drop_target, index, e.bounds.contains(&e.event.position));
                if next != this.apps.drop_target {
                    this.apps.drop_target = next;
                    cx.notify();
                }
            }))
            .on_drop(cx.listener(move |this, p: &DraggedProfile, _, cx| {
                this.drop_profile_on_app(p.profile_id.clone(), index, cx)
            }))
            .child(
                div()
                    .rounded(radius::LG)
                    .border_2()
                    .border_color(if armed || selected {
                        color::accent()
                    } else if dragging {
                        color::accent().opacity(0.3)
                    } else {
                        transparent_black()
                    })
                    .when(dragging && !armed && !selected, |d| d.border_dashed())
                    .when(selected || drop > 0.01, |d| d.shadow(glow(color::accent(), 0.5 + 0.5 * drop)))
                    .child(self.poster_or_art(&app, &name, CARD_W - 4.0, POSTER_H, hover, cx).when(app.disabled, |p| p.opacity(0.45))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .when(has_active, |d| {
                        d.child(div().size(px(7.)).flex_none().rounded(radius::PILL).bg(color::accent()))
                    })
                    .child(
                        div()
                            .truncate()
                            .text_size(text_size::BODY)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if selected { color::accent() } else { color::text() })
                            .child(name),
                    ),
            )
            .child(
                // F-PRO-07: a disabled application says so in place of its
                // profile count (same height: the grid does not move).
                div()
                    .text_size(text_size::CAPTION)
                    .text_color(if app.disabled { color::warning() } else { color::text_muted() })
                    .child(if app.disabled {
                        t("APPLICATION_OVERLAY_APPLICATIONS_APPLICATION_DISABLED")
                    } else {
                        t_args(if profiles == 1 { "OGH_PROFILE_COUNT_ONE" } else { "OGH_PROFILE_COUNT" }, &[("N", &profiles.to_string())])
                    }),
            )
    }

    fn apps_detail(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let app = self
            .store
            .application(&self.apps.selected)
            .or_else(|| self.store.applications.first())
            .cloned();
        let Some(app) = app else {
            return div().w(px(DETAIL_W)).into_any_element();
        };
        let name = t(&app.name);
        let active = self.store.active_profile.clone();
        let persistent = self.store.persistent_profile.clone();
        let profiles: Vec<(String, String)> = self
            .store
            .profiles_of(&app.id)
            .map(|p| (p.id.clone(), t(&p.name).to_string()))
            .collect();
        let renaming = self.apps.renaming.clone();
        let rename_input = self.apps.inputs.as_ref().map(|i| i.rename.clone());
        let rename_error = self.apps.rename_error.clone();
        let rename_len = self.rename_value(cx).trim().chars().count();
        let app_id = app.id.clone();
        let deletable = !app.is_desktop();
        let tab = self.apps.tab;
        let tabs = crate::widgets::segmented_spring(
            "app-tabs",
            AppTab::ALL
                .into_iter()
                .map(|t_| crate::widgets::Segment {
                    label: t(t_.label_key()),
                    selected: t_ == tab,
                    on_click: Box::new(cx.listener(move |this, _, _, cx| {
                        this.apps.tab = t_;
                        // F-INT-01: read when shown (OBS's scenes come with it).
                        if t_ == AppTab::Integrations {
                            this.load_integrations(cx);
                        }
                        cx.notify();
                    })),
                })
                .collect(),
            window,
            cx,
        );
        // F-PRO-08: the application's macros (shown by name and type).
        let macros: Vec<(String, String, &'static str)> = self
            .store
            .macros_of(&app.id)
            .map(|m| (m.id.clone(), m.name.clone(), m.mode.label_key()))
            .collect();

        let macros_tab = (tab == AppTab::Macros).then(|| self.app_macros_tab(&app_id, macros, cx));
        let integrations_tab = (tab == AppTab::Integrations).then(|| self.app_integrations_tab(cx));
        let detail_poster = self.poster_or_art(&app, &name, 92.0, 116.0, 0.0, cx);
        let rows = profiles.into_iter().enumerate().map(|(i, (pid, pname))| {
            let is_active = pid == active;
            let is_persistent = persistent.as_deref() == Some(pid.as_str());
            let is_default = pid == app.id;
            if renaming.as_deref() == Some(pid.as_str()) {
                if let Some(input) = rename_input.clone() {
                    return div()
                        .flex()
                        .flex_col()
                        .gap(space::SM)
                        .p(space::MD)
                        .rounded(radius::MD)
                        .bg(color::surface_2())
                        .border_1()
                        .border_color(color::accent().opacity(0.4))
                        .child(text_field(
                            t("USER_PROFILE_CONTEXT_MENU_RENAME"),
                            &input,
                            rename_error.clone(),
                            Some((rename_len, PROFILE_NAME_MAX)),
                        ))
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap(space::SM)
                                .child(button(
                                    "rename-cancel",
                                    t("BUTTON_CANCEL"),
                                    ButtonKind::Ghost,
                                    cx.listener(|this, _, _, cx| this.cancel_rename(cx)),
                                ))
                                .child(button(
                                    "rename-save",
                                    t("BUTTON_SAVE"),
                                    ButtonKind::Primary,
                                    cx.listener(|this, _, window, cx| this.commit_rename(window, cx)),
                                )),
                        )
                        .into_any_element();
                }
            }
            let activate_id = pid.clone();
            let rename_id = pid.clone();
            let dup_id = pid.clone();
            let del_id = pid.clone();
            let del_name = pname.clone();
            let dragged = DraggedProfile { profile_id: pid.clone(), name: pname.clone().into() };
            div()
                .id(ElementId::NamedInteger("profile-row".into(), i as u64))
                .on_drag(dragged, |p, _, _, cx| cx.new(|_| p.clone()))
                .group("profile-row")
                .flex()
                .items_center()
                .gap(space::SM)
                .pl(space::MD)
                .pr(space::XS)
                .py(px(6.))
                .rounded(radius::MD)
                .cursor_pointer()
                .focus_ring()
                .border_1()
                .border_color(if is_active { color::accent().opacity(0.45) } else { color::border() })
                .bg(if is_active { color::accent_soft() } else { color::surface() })
                .hover(|s| s.bg(color::surface_2()))
                .on_click(cx.listener(move |this, _, _, cx| this.activate_profile(activate_id.clone(), cx)))
                .child(
                    div()
                        .size(px(10.))
                        .flex_none()
                        .rounded(radius::PILL)
                        .border_2()
                        .border_color(if is_active { color::accent() } else { color::text_muted() })
                        .when(is_active, |d| d.bg(color::accent())),
                )
                .child(
                    div()
                        .flex_1()
                        .truncate()
                        .text_size(text_size::BODY)
                        .font_weight(if is_active { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                        .text_color(if is_active { color::accent() } else { color::text() })
                        .child(pname),
                )
                .when(is_persistent, |d| d.child(icon(IconName::Lock, px(14.), color::warning())))
                .child(icon_button(
                    ElementId::NamedInteger("profile-rename".into(), i as u64),
                    IconName::Pencil,
                    t("USER_PROFILE_CONTEXT_MENU_RENAME"),
                    false,
                    cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.start_rename(rename_id.clone(), window, cx)
                    }),
                ))
                .child({
                    // F-PRO-16: the profile's Lua script.
                    let sid = pid.clone();
                    icon_button(
                        ElementId::NamedInteger("profile-script".into(), i as u64),
                        IconName::FileCode,
                        t("APPLICATION_OVERLAY_PROFILE_SCRIPTING_BUTTON_TOOLTIP"),
                        false,
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.open_script_editor(sid.clone(), window, cx)
                        }),
                    )
                })
                .child(icon_button(
                    ElementId::NamedInteger("profile-dup".into(), i as u64),
                    IconName::Copy,
                    t("APPLICATION_OVERLAY_PROFILE_DUPLICATE_BUTTON_TOOLTIP"),
                    false,
                    cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.duplicate_profile(dup_id.clone(), cx)
                    }),
                ))
                .when(!is_default, |d| {
                    d.child(icon_button(
                        ElementId::NamedInteger("profile-del".into(), i as u64),
                        IconName::Trash,
                        t("APPLICATION_OVERLAY_DELETE_BUTTON_TOOLTIP"),
                        false,
                        cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.ask_confirm(
                                t_args("APPLICATION_OVERLAY_DELETE_NOTIFICATION_TITLE", &[("NAME", &del_name)]),
                                t("APPLICATION_OVERLAY_DELETE_PROFILE_NOTIFICATION_WARNING_TEXT"),
                                ConfirmAction::DeleteProfile(del_id.clone()),
                                cx,
                            )
                        }),
                    ))
                })
                .into_any_element()
        }).collect::<Vec<_>>();

        div()
            .id("apps-detail")
            .w(px(DETAIL_W))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .gap(space::LG)
            .px(space::XL)
            .py(space::LG)
            .overflow_y_scroll()
            .bg(color::surface())
            .border_l_1()
            .border_color(color::border())
            .child(
                div()
                    .flex()
                    .gap(space::LG)
                    .child(detail_poster)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(space::XS)
                            .child(
                                div()
                                    .text_size(text_size::TITLE)
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(text_size::SMALL)
                                    .text_color(color::text_muted())
                                    .child(if app.is_desktop() {
                                        t("APPLICATION_OVERLAY_SETTINGS_STATUS_DEFUALT")
                                    } else if app.is_custom {
                                        t("APPLICATION_OVERLAY_SETTINGS_STATUS_CUSTOM")
                                    } else {
                                        t("APPLICATION_OVERLAY_SETTINGS_STATUS_INSTALLED")
                                    }),
                            )
                            .when_some(app.exe_path.clone(), |d, path| {
                                d.child(
                                    div()
                                        .mt(space::XS)
                                        .flex()
                                        .items_center()
                                        .gap(px(6.))
                                        .text_size(text_size::CAPTION)
                                        .text_color(color::text_secondary())
                                        .child(icon(IconName::FolderOpen, px(13.), color::text_muted()))
                                        .child(
                                            div()
                                                .truncate()
                                                .font_family(crate::fonts::mono_family())
                                                .child(path),
                                        ),
                                )
                            }),
                    ),
            )
            .child(tabs)
            .map(|d| match tab {
                AppTab::Profiles => d
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(caption(t("APPLICATION_OVERLAY_PROFILES_TITLE")))
                    .child(
                        div()
                            .id("profile-add")
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .cursor_pointer()
                            .focus_ring()
                            .text_size(text_size::CAPTION)
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(color::accent())
                            .hover(|s| s.text_color(color::text()))
                            .on_click(cx.listener(|this, _, window, cx| this.create_profile(window, cx)))
                            .child(icon(IconName::CirclePlus, px(14.), color::accent()))
                            .child(t("APPLICATION_OVERLAY_ADD_PROFILES")),
                    ),
            )
            .child(div().flex().flex_col().gap(px(6.)).children(rows))
            .child(
                div()
                    .text_size(text_size::SMALL)
                    .text_color(color::text_muted())
                    .child(t("APPLICATION_OVERLAY_PROFILES_DESCRIPTION")),
            )
                ,
                AppTab::Macros => d.children(macros_tab),
                AppTab::Integrations => d.children(integrations_tab),
                AppTab::Settings => d
                    .when(!deletable, |d| {
                        d.child(
                            div()
                                .text_size(text_size::SMALL)
                                .text_color(color::text_muted())
                                .child(t("OGH_APP_DESKTOP_SETTINGS")),
                        )
                    })
                    .when_some(app.exe_path.clone(), |d, path| {
                        d.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(space::XS)
                                .child(caption(t("OGH_APP_PATH")))
                                .child(
                                    div()
                                        .text_size(text_size::SMALL)
                                        .font_family(crate::fonts::mono_family())
                                        .text_color(color::text_secondary())
                                        .child(path),
                                ),
                        )
                    })
            // F-PRO-07: (re-)enable automatic profile switching for it.
            .when(deletable, |d| {
                let disabled = app.disabled;
                let id = app_id.clone();
                d.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(space::XS)
                        .when(disabled, |d| {
                            d.child(
                                div()
                                    .text_size(text_size::SMALL)
                                    .text_color(color::warning())
                                    .child(t("APPLICATION_OVERLAY_APP_DISABLED_TOOLTIP")),
                            )
                        })
                        .child(div().flex().child(button(
                            "app-disable",
                            t(if disabled {
                                "APPLICATION_OVERLAY_DISABLE_APPLICATION_BUTTON_ENABLE"
                            } else {
                                "APPLICATION_OVERLAY_DISABLE_APPLICATION_BUTTON_DISABLE"
                            }),
                            ButtonKind::Ghost,
                            cx.listener(move |this, _, _, cx| {
                                if let Some(a) = this.store.applications.iter_mut().find(|a| a.id == id) {
                                    a.disabled = !disabled;
                                }
                                this.agent_call(
                                    ogh_protocol::Verb::Set,
                                    "/application/disable",
                                    serde_json::json!({"applicationId": id, "isDisabled": !disabled}),
                                    cx,
                                );
                                cx.notify();
                            }),
                        ))),
                )
            })
            .when(deletable, |d| {
                d.child(div().flex_1()).child(
                    button(
                        "app-forget",
                        t("APPLICATION_OVERLAY_DELETE_APPLICATION_BUTTON"),
                        ButtonKind::Danger,
                        cx.listener(move |this, _, _, cx| {
                            let name = this.store.application(&app_id).map(|a| t(&a.name)).unwrap_or_default();
                            this.ask_confirm(
                                t_args("APPLICATION_OVERLAY_DELETE_NOTIFICATION_TITLE", &[("NAME", &name)]),
                                t("APPLICATION_OVERLAY_DELETE_CONFIRM_NOTIFICATION"),
                                ConfirmAction::DeleteApplication(app_id.clone()),
                                cx,
                            )
                        }),
                    )
                    .child(icon(IconName::Trash, px(14.), color::danger())),
                )
            })
                ,
            })
            .into_any_element()
    }

    /// F-PRO-08 Macros tab: the application's macros (opened in the editor)
    /// and a button creating one for this application.
    fn app_macros_tab(&self, app_id: &str, macros: Vec<(String, String, &'static str)>, cx: &mut Context<Self>) -> Div {
        let empty = macros.is_empty();
        let rows = macros.into_iter().enumerate().map(|(i, (id, name, kind))| {
            div()
                .id(ElementId::NamedInteger("app-macro".into(), i as u64))
                .flex()
                .items_center()
                .gap(space::SM)
                .px(space::MD)
                .py(px(10.))
                .rounded(radius::MD)
                .bg(color::surface_2())
                .cursor_pointer()
                .focus_ring()
                .hover(|s| s.bg(color::surface_3()))
                .on_click(cx.listener(move |this, _, window, cx| this.open_macro_editor(Some(id.clone()), None, window, cx)))
                .child(div().flex_1().truncate().child(name))
                .child(div().text_size(text_size::CAPTION).text_color(color::text_muted()).child(t(kind)))
                .child(icon(IconName::Pencil, px(14.), color::text_secondary()))
        });
        let app = app_id.to_owned();
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .when(empty, |d| {
                d.child(div().text_size(text_size::SMALL).text_color(color::text_muted()).child(t("OGH_APP_NO_MACROS")))
            })
            .children(rows)
            .child(div().mt(space::SM).flex().child(button(
                "app-macro-new",
                t("DEVICE_ASSIGNMENTS_MACROS_CREATE_NEW_BUTTON"),
                ButtonKind::Ghost,
                cx.listener(move |this, _, window, cx| {
                    this.open_macro_editor(None, None, window, cx);
                    if let Some(ed) = this.macro_editor.as_mut() {
                        ed.draft.application_id.clone_from(&app);
                    }
                }),
            )))
    }

    fn add_application_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let sample = Presence::new("add-app-dialog", self.apps.adding)
            .transition(Transition::new(motion::OVERLAY))
            .sample(window, cx);
        if !sample.should_render() {
            return None;
        }
        let inputs = self.apps.inputs.as_ref()?;
        let errors = self.apps.add_errors.clone();
        let (scrim, card) = modal(
            "add-app-scrim",
            sample.progress,
            px(460.),
            cx.listener(|this, _, _, cx| {
                this.apps.adding = false;
                cx.notify();
            }),
        );
        Some(
            scrim
                .child(
                    card.child(dialog_title(t("APPLICATION_OVERLAY_ADD_APPS_TITLE")))
                        .child(
                            div()
                                .text_size(text_size::SMALL)
                                .text_color(color::text_muted())
                                .child(t("APPLICATION_OVERLAY_SETTINGS_DESCRIPTION")),
                        )
                        .child(text_field(
                            t("APPLICATION_OVERLAY_SETTINGS_PATH"),
                            &inputs.app_path,
                            errors.path.map(|e| e.message()),
                            None,
                        ))
                        .child(text_field(
                            t("APPLICATION_OVERLAY_COPY_NAME"),
                            &inputs.app_name,
                            errors.name.map(|e| e.message()),
                            None,
                        ))
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap(space::SM)
                                .child(button(
                                    "add-app-cancel",
                                    t("BUTTON_CANCEL"),
                                    ButtonKind::Ghost,
                                    cx.listener(|this, _, _, cx| {
                                        this.apps.adding = false;
                                        cx.notify();
                                    }),
                                ))
                                .child(button(
                                    "add-app-submit",
                                    t("BUTTON_ADD"),
                                    ButtonKind::Primary,
                                    cx.listener(|this, _, window, cx| this.submit_new_application(window, cx)),
                                )),
                        ),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod drag_tests {
    use super::{dropped_profile_name, next_drop_target};
    use crate::mock::MockStore;

    /// F-PRO-17: the copy keeps the source name unless the target
    /// application already has it.
    #[test]
    fn dropped_profile_keeps_its_name_when_free() {
        assert_eq!(dropped_profile_name("Racing", &["Default".into()]), "Racing");
        assert_eq!(dropped_profile_name("Racing", &["racing".into()]), "Racing 2");
    }

    /// The armed card follows the pointer; leaving another card does not
    /// disarm the current one.
    #[test]
    fn drop_target_follows_the_pointer() {
        assert_eq!(next_drop_target(None, 3, true), Some(3));
        assert_eq!(next_drop_target(Some(3), 4, true), Some(4));
        assert_eq!(next_drop_target(Some(4), 3, false), Some(4));
        assert_eq!(next_drop_target(Some(4), 4, false), None);
        assert_eq!(next_drop_target(None, 4, false), None);
    }

    /// The copy lands in the target application, inactive, with the
    /// source's assignments and device settings; the source is untouched.
    #[test]
    fn copy_profile_to_another_application() {
        let mut store = MockStore::new("en-US".into());
        let source = store.profiles[0].clone();
        let target = store
            .applications
            .iter()
            .find(|a| a.id != source.application_id)
            .map(|a| a.id.clone())
            .expect("a second application");
        let configs = store.configs.keys().filter(|(p, _)| *p == source.id).count();
        let id = store.copy_profile_to(&source.id, &target, "Copy".into()).unwrap();
        let copy = store.profiles.iter().find(|p| p.id == id).unwrap();
        assert_eq!(copy.application_id, target);
        assert!(!copy.active_for_application);
        let pairs = |p: &crate::mock::Profile| -> Vec<(String, String)> {
            p.assignments.iter().map(|a| (a.slot_id.clone(), a.card_id.clone())).collect()
        };
        assert_eq!(pairs(copy), pairs(&source));
        assert_eq!(store.configs.keys().filter(|(p, _)| *p == id).count(), configs);
        assert_eq!(store.profiles.iter().find(|p| p.id == source.id).unwrap().application_id, source.application_id);
        assert!(store.copy_profile_to(&source.id, "no-such-app", "x".into()).is_none());
        assert!(store.copy_profile_to("no-such-profile", &target, "x".into()).is_none());
    }
}

#[cfg(test)]
mod tab_tests {
    use super::AppTab;

    /// F-PRO-08 / F-INT-01: G HUB's tabs, all with a text, profiles first.
    #[test]
    fn application_tabs() {
        assert_eq!(AppTab::default(), AppTab::Profiles);
        assert_eq!(AppTab::ALL[0], AppTab::Profiles);
        for tab in AppTab::ALL {
            assert!(crate::i18n::has(tab.label_key()), "{:?}", tab);
        }
        assert!(crate::i18n::has("OGH_APP_NO_MACROS"));
    }
}
