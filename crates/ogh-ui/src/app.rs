//! Root view: navigation, shared UI state, pointer dragging, overlays and
//! toasts. Each screen lives in `views/` as an `impl OpenGHubApp` block.

use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::base::{Presence, Transition};
use gpui_kit::component::window_border;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::i18n::{self, t, t_args};
use crate::mock::{CardCategory, MockStore, frac_to_dpi};
use crate::theme::{color, motion};
use crate::widgets::{BoundsRegistry, SliderId, frac_at};

/// Top-level screens. Overlays (menus, toasts) are separate state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Route {
    Home,
    Device(String),
    Settings,
}

/// Sections of the application settings screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    About,
}

/// Tools of the device page's left rail.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    Assignments,
    Lighting,
    Sensitivity,
    Onboard,
    Camera,
    Settings,
}

impl Tool {
    pub fn label_key(self) -> &'static str {
        match self {
            Self::Assignments => "DEVICE_ASSIGNMENTS_PANEL_HEADER",
            Self::Lighting => "DEVICE_LIGHTING_PANEL_HEADER",
            Self::Sensitivity => "DEVICE_DPI_PANEL_HEADER",
            Self::Onboard => "OGH_ONBOARD_MEMORY",
            Self::Camera => "WEBCAM_IMAGE",
            Self::Settings => "OGH_DEVICE_SETTINGS",
        }
    }
}

/// Per-device-model UI memory (G HUB remembers the last panel per model).
#[derive(Clone, Debug)]
pub struct DeviceUi {
    pub tool: Option<Tool>,
    /// Last opened tool, kept so the panel can animate out with content.
    pub last_tool: Tool,
    pub selected_slot: Option<&'static str>,
    pub zone: usize,
    pub dpi_selected: usize,
    pub assign_tab: CardCategory,
}

/// What the pointer is currently dragging.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragTarget {
    Slider(SliderId),
    DpiLevel(usize),
}

impl DragTarget {
    fn track(self) -> SliderId {
        match self {
            Self::Slider(id) => id,
            Self::DpiLevel(_) => SliderId::DpiTrack,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeKind {
    Info,
    Success,
    Warning,
}

pub struct Toast {
    pub id: u64,
    pub text: SharedString,
    pub kind: NoticeKind,
    pub visible: bool,
}

/// What a confirmation dialog does when accepted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfirmAction {
    DeleteProfile(String),
    DeleteApplication(String),
}

pub struct Confirm {
    pub title: SharedString,
    pub message: SharedString,
    pub action: ConfirmAction,
}

pub struct Notice {
    pub text: SharedString,
    pub kind: NoticeKind,
}

pub struct OpenGHubApp {
    pub store: MockStore,
    pub route: Route,
    pub route_seq: u64,
    pub leaving: Option<(Route, u64)>,
    pub history: Vec<Route>,
    pub device_ui: HashMap<&'static str, DeviceUi>,
    pub home_focus: usize,
    pub settings_tab: SettingsTab,
    pub hovered_card: Option<usize>,
    pub hovered_hotspot: Option<&'static str>,
    pub profile_menu_open: bool,
    pub notifications_open: bool,
    pub notices: Vec<Notice>,
    pub unread: usize,
    pub toasts: Vec<Toast>,
    next_toast: u64,
    pub drag: Option<DragTarget>,
    pub bounds: BoundsRegistry,
    pub apps: crate::views::applications::AppsUi,
    pub confirm: Option<Confirm>,
    pub subscriptions: Vec<Subscription>,
}

impl OpenGHubApp {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Ambient (infinite) animations pause while the window is inactive or
        // hidden: re-render on those transitions so they stop / resume.
        let subscriptions = vec![
            cx.observe_window_activation(window, |_, _, cx| cx.notify()),
        ];
        let language = i18n::system_language();
        i18n::set_language(&language);
        let mut store = MockStore::new(language);
        store.configuration.animations_enabled = !cx.reduce_motion();
        let mut app = Self {
            store,
            route: Route::Home,
            route_seq: 1,
            leaving: None,
            history: Vec::new(),
            device_ui: HashMap::new(),
            home_focus: 0,
            settings_tab: SettingsTab::General,
            hovered_card: None,
            hovered_hotspot: None,
            profile_menu_open: false,
            notifications_open: false,
            notices: Vec::new(),
            unread: 0,
            toasts: Vec::new(),
            next_toast: 0,
            drag: None,
            bounds: Rc::default(),
            apps: Default::default(),
            confirm: None,
            subscriptions,
        };
        let greetings: Vec<(SharedString, NoticeKind)> = app
            .store
            .devices
            .iter()
            .map(|d| {
                (
                    t_args("OGH_DEVICE_CONNECTED", &[("DEVICE", &d.display_name)]),
                    NoticeKind::Info,
                )
            })
            .chain(app.store.devices.iter().filter_map(|d| {
                d.battery.filter(|b| *b < 20).map(|b| {
                    (
                        t_args(
                            "OGH_BATTERY_LEVEL",
                            &[("DEVICE", &d.display_name), ("LEVEL", &b.to_string())],
                        ),
                        NoticeKind::Warning,
                    )
                })
            }))
            .collect();
        for (text, kind) in greetings {
            app.notices.push(Notice { text, kind });
            app.unread += 1;
        }
        app.apply_start_route();
        app
    }

    /// Developer convenience: `OGH_START=settings`, `OGH_START=device/dev00000000/lighting`
    /// (tools: assignments, lighting, dpi, onboard, camera, settings) or
    /// `OGH_START=grid` opens the app directly on that screen.
    fn apply_start_route(&mut self) {
        let Ok(start) = std::env::var("OGH_START") else {
            return;
        };
        let mut parts = start.split('/');
        match parts.next() {
            Some("settings") => self.route = Route::Settings,
            Some("apps") => {
                self.apps.open = true;
                self.apps.seq = 1;
                if let Some(sel) = parts.next() {
                    if sel == "add" {
                        self.apps.adding = true;
                    } else if let Some(a) = self.store.applications.iter().find(|a| a.name == sel || a.id == sel) {
                        self.apps.selected = a.id.clone();
                    }
                }
            }
            Some("grid") => self.store.configuration.home_layout = crate::mock::HomeLayout::Grid,
            Some("device") => {
                let Some(id) = parts.next().map(str::to_string) else {
                    return;
                };
                let Some(model) = self.store.device(&id).map(|d| d.model_id) else {
                    return;
                };
                let tool = match parts.next() {
                    Some("assignments") => Some(Tool::Assignments),
                    Some("lighting") => Some(Tool::Lighting),
                    Some("dpi") => Some(Tool::Sensitivity),
                    Some("onboard") => Some(Tool::Onboard),
                    Some("camera") => Some(Tool::Camera),
                    Some("settings") => Some(Tool::Settings),
                    _ => self.tools_for(&id).first().copied(),
                };
                let slot = parts.next().and_then(|s| {
                    self.store
                        .device(&id)
                        .and_then(|d| d.hotspots.iter().find(|h| h.slot == s).map(|h| h.slot))
                });
                self.device_ui.insert(
                    model,
                    DeviceUi {
                        tool,
                        last_tool: tool.unwrap_or(Tool::Settings),
                        selected_slot: slot,
                        zone: 0,
                        dpi_selected: 0,
                        assign_tab: CardCategory::System,
                    },
                );
                self.route = Route::Device(id);
            }
            _ => {}
        }
    }

    // ── navigation ────────────────────────────────────────────────────────

    pub fn navigate(&mut self, route: Route, cx: &mut Context<Self>) {
        if route == self.route {
            return;
        }
        let old = std::mem::replace(&mut self.route, route);
        self.history.push(old.clone());
        self.leaving = Some((old, self.route_seq));
        self.route_seq += 1;
        self.profile_menu_open = false;
        self.notifications_open = false;
        self.hovered_card = None;
        self.hovered_hotspot = None;
        cx.notify();
    }

    pub fn back(&mut self, cx: &mut Context<Self>) {
        let target = self.history.pop().unwrap_or(Route::Home);
        let old = std::mem::replace(&mut self.route, target);
        self.leaving = Some((old, self.route_seq));
        self.route_seq += 1;
        cx.notify();
    }

    pub fn open_device(&mut self, device_id: String, cx: &mut Context<Self>) {
        if let Some(device) = self.store.device(&device_id) {
            let first = self.tools_for(device_id.as_str()).first().copied();
            let model = device.model_id;
            self.device_ui.entry(model).or_insert_with(|| DeviceUi {
                tool: first,
                last_tool: first.unwrap_or(Tool::Settings),
                selected_slot: None,
                zone: 0,
                dpi_selected: 0,
                assign_tab: CardCategory::System,
            });
        }
        self.navigate(Route::Device(device_id), cx);
    }

    /// Tools offered for a device, derived from its capabilities.
    pub fn tools_for(&self, device_id: &str) -> Vec<Tool> {
        let Some(d) = self.store.device(device_id) else {
            return vec![];
        };
        let caps = &d.capabilities;
        // Order follows G HUB's menu builder: a mouse leads with DPI, then
        // assignments and lighting; other devices list DPI last.
        let mut tools = Vec::new();
        let dpi_first = d.device_type == crate::mock::DeviceType::Mouse;
        if dpi_first && caps.dpi.is_some() {
            tools.push(Tool::Sensitivity);
        }
        if caps.assignments {
            tools.push(Tool::Assignments);
        }
        if !caps.lighting_zones.is_empty() {
            tools.push(Tool::Lighting);
        }
        if !dpi_first && caps.dpi.is_some() {
            tools.push(Tool::Sensitivity);
        }
        if caps.webcam {
            tools.push(Tool::Camera);
        }
        if caps.onboard_profiles.is_some() {
            tools.push(Tool::Onboard);
        }
        tools.push(Tool::Settings);
        tools
    }

    pub fn device_ui_mut(&mut self, device_id: &str) -> Option<&mut DeviceUi> {
        let model = self.store.device(device_id)?.model_id;
        self.device_ui.get_mut(model)
    }

    pub fn device_ui(&self, device_id: &str) -> Option<&DeviceUi> {
        let model = self.store.device(device_id)?.model_id;
        self.device_ui.get(model)
    }

    pub fn select_tool(&mut self, device_id: &str, tool: Tool, cx: &mut Context<Self>) {
        if let Some(ui) = self.device_ui_mut(device_id) {
            ui.tool = if ui.tool == Some(tool) { None } else { Some(tool) };
            ui.last_tool = tool;
        }
        cx.notify();
    }

    // ── profiles / applications ─────────────────────────────────────────────

    pub fn activate_profile(&mut self, profile_id: String, cx: &mut Context<Self>) {
        self.store.set_active_profile(&profile_id);
        self.profile_menu_open = false;
        if let Some(name) = self.store.active_profile().map(|p| t(&p.name)) {
            self.push_toast(
                t_args("OGH_PROFILE_ACTIVATED", &[("PROFILE", &name)]),
                NoticeKind::Success,
                cx,
            );
        }
        cx.notify();
    }

    // ── confirmations ──────────────────────────────────────────────────────

    pub fn ask_confirm(&mut self, title: SharedString, message: SharedString, action: ConfirmAction, cx: &mut Context<Self>) {
        self.confirm = Some(Confirm { title, message, action });
        cx.notify();
    }

    pub fn accept_confirm(&mut self, cx: &mut Context<Self>) {
        let Some(confirm) = self.confirm.take() else {
            return;
        };
        match confirm.action {
            ConfirmAction::DeleteProfile(id) => {
                let name = self
                    .store
                    .profiles
                    .iter()
                    .find(|p| p.id == id)
                    .map(|p| t(&p.name))
                    .unwrap_or_default();
                if self.store.delete_profile(&id) {
                    self.push_toast(t_args("OGH_PROFILE_DELETED", &[("NAME", &name)]), NoticeKind::Info, cx);
                }
            }
            ConfirmAction::DeleteApplication(id) => {
                let name = self.store.application(&id).map(|a| t(&a.name)).unwrap_or_default();
                if self.store.delete_application(&id) {
                    self.apps.selected = crate::mock::DESKTOP_APP.into();
                    self.push_toast(t_args("OGH_APPLICATION_REMOVED", &[("NAME", &name)]), NoticeKind::Info, cx);
                }
            }
        }
        cx.notify();
    }

    // ── toasts & notifications ──────────────────────────────────────────────

    pub fn push_toast(&mut self, text: SharedString, kind: NoticeKind, cx: &mut Context<Self>) {
        if !self.store.configuration.notifications_enabled {
            return;
        }
        self.next_toast += 1;
        let id = self.next_toast;
        self.notices.insert(0, Notice { text: text.clone(), kind });
        self.unread += 1;
        self.toasts.push(Toast { id, text, kind, visible: true });
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(motion::TOAST_LIFETIME).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(toast) = this.toasts.iter_mut().find(|t| t.id == id) {
                    toast.visible = false;
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ── dragging ────────────────────────────────────────────────────────────

    pub fn begin_drag(&mut self, target: DragTarget, position: Point<Pixels>, cx: &mut Context<Self>) {
        self.drag = Some(target);
        if let Some(f) = frac_at(&self.bounds, target.track(), position) {
            self.apply_drag(target, f);
        }
        cx.notify();
    }

    fn drag_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(target) = self.drag else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
            cx.notify();
            return;
        }
        if let Some(f) = frac_at(&self.bounds, target.track(), event.position) {
            self.apply_drag(target, f);
            cx.notify();
        }
    }

    fn end_drag(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            cx.notify();
        }
    }

    pub fn current_device_id(&self) -> Option<String> {
        match &self.route {
            Route::Device(id) => Some(id.clone()),
            _ => None,
        }
    }

    fn apply_drag(&mut self, target: DragTarget, f: f32) {
        let Some(device_id) = self.current_device_id() else {
            return;
        };
        let caps = self
            .store
            .device(&device_id)
            .and_then(|d| d.capabilities.dpi.clone());
        let zone = self.device_ui(&device_id).map(|u| u.zone).unwrap_or(0);
        if let DragTarget::DpiLevel(i) = target {
            if let Some(ui) = self.device_ui_mut(&device_id) {
                ui.dpi_selected = i;
            }
        }
        let Some(config) = self.store.config_mut(&device_id) else {
            return;
        };
        match target {
            DragTarget::DpiLevel(i) => {
                if let (Some(caps), Some(mouse)) = (caps, config.mouse.as_mut()) {
                    if let Some(level) = mouse.dpi_levels.get_mut(i) {
                        *level = frac_to_dpi(f, &caps);
                    }
                }
            }
            DragTarget::Slider(SliderId::ShiftDpi) => {
                if let (Some(caps), Some(mouse)) = (caps, config.mouse.as_mut()) {
                    mouse.shift_dpi = frac_to_dpi(f, &caps);
                }
            }
            DragTarget::Slider(SliderId::DpiTrack) => {}
            DragTarget::Slider(SliderId::Speed) => {
                if let Some(z) = config.lighting.get_mut(zone) {
                    z.period_ms = ((1000.0 + f * 19000.0) / 100.0).round() as u32 * 100;
                }
            }
            DragTarget::Slider(SliderId::Brightness) => {
                if let Some(z) = config.lighting.get_mut(zone) {
                    z.brightness = (1.0 + f * 99.0).round() as u8;
                }
            }
            DragTarget::Slider(SliderId::Hue) => {
                if let Some(z) = config.lighting.get_mut(zone) {
                    z.hue = (f * 360.0).round();
                }
            }
            DragTarget::Slider(id @ (SliderId::CamZoom
            | SliderId::CamBrightness
            | SliderId::CamContrast
            | SliderId::CamSaturation)) => {
                if let Some(cam) = config.camera.as_mut() {
                    let value = (f * 100.0).round() / 100.0;
                    match id {
                        SliderId::CamZoom => cam.zoom = value,
                        SliderId::CamBrightness => cam.brightness = value,
                        SliderId::CamContrast => cam.contrast = value,
                        _ => cam.saturation = value,
                    }
                }
            }
        }
    }

    pub fn set_animations(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.store.configuration.animations_enabled = enabled;
        cx.set_reduce_motion(!enabled);
        cx.notify();
    }

    pub fn set_language(&mut self, code: &str, cx: &mut Context<Self>) {
        i18n::set_language(code);
        self.store.configuration.language = code.to_string();
        cx.notify();
    }

    // ── rendering ───────────────────────────────────────────────────────────

    fn render_route(&mut self, route: &Route, seq: u64, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match route {
            Route::Home => self.render_home(seq, window, cx),
            Route::Device(id) => self.render_device(id.clone(), seq, window, cx),
            Route::Settings => self.render_settings(seq, window, cx),
        }
    }

    /// Renders a page wrapped in its enter / exit presence animation.
    fn page(
        &mut self,
        route: &Route,
        seq: u64,
        present: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let policy = if present {
            Transition::new(motion::PAGE_ENTER).easing(cx_easing_enter(cx))
        } else {
            Transition::new(motion::PAGE_EXIT)
        };
        let sample = Presence::new(ElementId::NamedInteger("page".into(), seq), present)
            .transition(policy)
            .sample(window, cx);
        if !sample.should_render() {
            return None;
        }
        let p = sample.progress;
        let content = self.render_route(route, seq, window, cx);
        let offset = if present { (1.0 - p) * 18.0 } else { (1.0 - p) * -10.0 };
        Some(
            div()
                .absolute()
                .top(px(offset))
                .left_0()
                .size_full()
                .opacity(p)
                .child(content)
                .into_any_element(),
        )
    }
}

/// Whether looping, purely decorative animations may run: not with reduced
/// motion, and not while the window is inactive or hidden (no frames are
/// requested then, so an idle background window costs nothing).
pub fn ambient_motion(window: &Window, cx: &App) -> bool {
    !cx.reduce_motion() && window.is_window_active()
}

pub fn easing_enter(cx: &App) -> gpui_kit::base::Easing {
    cx_easing_enter(cx)
}

fn cx_easing_enter(cx: &App) -> gpui_kit::base::Easing {
    use gpui_kit::component::ActiveTheme;
    cx.theme().motion_tokens().easing_enter.clone()
}

impl Render for OpenGHubApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Page transitions: the leaving page keeps rendering until it faded out.
        let route = self.route.clone();
        let seq = self.route_seq;
        let current = self.page(&route, seq, true, window, cx);
        let leaving = match self.leaving.clone() {
            Some((old, old_seq)) => {
                let el = self.page(&old, old_seq, false, window, cx);
                if el.is_none() {
                    self.leaving = None;
                }
                el
            }
            None => None,
        };

        let top_bar = self.render_top_bar(window, cx);
        let apps_overlay = self.render_apps_overlay(window, cx);
        let confirm = self.render_confirm(window, cx);
        let overlays = self.render_overlays(window, cx);
        let toasts = self.render_toasts(window, cx);

        window_border().shadow_size(px(0.)).child(
            div()
                .id("ogh-root")
                .relative()
                .size_full()
                .flex()
                .flex_col()
                .bg(color::bg())
                .font_family(crate::fonts::ui_family())
                .text_color(color::text())
                .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| this.drag_move(ev, cx)))
                .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.end_drag(cx)))
                .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.end_drag(cx)))
                .child(top_bar)
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .w_full()
                        .overflow_hidden()
                        .bg(color::bg_raised())
                        .children(leaving)
                        .children(current),
                )
                .children(apps_overlay)
                .children(overlays)
                .children(confirm)
                .child(toasts),
        )
    }
}
