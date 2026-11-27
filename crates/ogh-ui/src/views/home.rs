//! Home screen: connected devices as a carousel (default) or a grid.

use gpui_kit::assets::IconName;
use gpui_kit::base::{Presence, Stagger, StaggerOrigin, Transition, spring};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::app::OpenGHubApp;
use crate::i18n::{t, t_args};
use crate::mock::{Device, HomeLayout};
use crate::theme::{color, glow, motion, radius, space, text_size};
use crate::widgets::{device_art, device_art_aspect, fit_art, ghost_button, icon, icon_button, pill};
use crate::widgets::FocusRing;

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// F-HOM-11 / F-DEV-08: whether a device gets a home card. G HUB's home
/// selectors keep neither sub-devices (`isSubdevice`, shown inside their
/// parent's page) nor devices without a panel (`capabilities.nonInteractive`,
/// announced by their notice instead).
pub(crate) fn home_visible(d: &Device) -> bool {
    !d.subdevice && !d.non_interactive
}

/// Longest device name the agent keeps (`maxLength` of `given_name`).
const GIVEN_NAME_MAX: usize = 32;

/// G HUB's four battery words (`HOME_TOOLTIP_BATTERY_LEVEL_*`).
fn battery_level_key(level: u8) -> &'static str {
    match level {
        0..10 => "HOME_TOOLTIP_BATTERY_LEVEL_CRITICAL",
        10..30 => "HOME_TOOLTIP_BATTERY_LEVEL_LOW",
        30..90 => "HOME_TOOLTIP_BATTERY_LEVEL_GOOD",
        _ => "HOME_TOOLTIP_BATTERY_LEVEL_FULL",
    }
}

/// F-HOM-06 tooltip texts of a device card.
fn connection_tip(device: &Device) -> SharedString {
    t_args("HOME_TOOLTIP_CONNECTION_TYPE", &[("TYPE", &t(device.connection.label_key()))])
}

fn battery_tip(level: u8) -> SharedString {
    let word = t(battery_level_key(level));
    t_args("HOME_TOOLTIP_BATTERY_LEVEL", &[("LEVEL", &format!("{word} ({level}%)"))])
}

fn onboard_tip() -> SharedString {
    t_args("HOME_TOOLTIP_ONBAORD_MEMORY_MODE", &[("STATUS", &t("APPLICATION_OVERLAY_APPLICATION_STATUS_ENABLED"))])
}

/// A hover tooltip on element `el`.
fn with_tip(el: Stateful<Div>, text: SharedString) -> Stateful<Div> {
    // Long help texts (F-HOM-14) wrap instead of running off the window.
    el.tooltip(move |window, cx| {
        let text = text.clone();
        gpui_kit::component::tooltip::Tooltip::element(move |_, _| div().max_w(px(360.)).child(text.clone())).build(window, cx)
    })
}

fn battery_icon(level: u8, charging: bool) -> IconName {
    if charging {
        IconName::BatteryCharging
    } else if level < 20 {
        IconName::BatteryLow
    } else if level < 70 {
        IconName::BatteryMedium
    } else {
        IconName::BatteryFull
    }
}

/// Geometry and animation inputs of one device card.
struct CardLook {
    w: f32,
    h: f32,
    /// 0..1 emphasis (hover / carousel focus).
    emphasis: f32,
    /// 0..1 entrance progress.
    entrance: f32,
    dim: f32,
}

impl OpenGHubApp {
    /// The devices with a home card, in the store's order.
    pub(crate) fn home_devices(&self) -> Vec<Device> {
        self.store.devices.iter().filter(|d| home_visible(d)).cloned().collect()
    }

    pub fn render_home(&mut self, seq: u64, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let layout = self.store.configuration.home_layout;
        let count = self.home_devices().len();
        self.home_focus = self.home_focus.min(count.saturating_sub(1));

        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .px(space::XXL)
            .pt(space::XL)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::MD)
                    .child(
                        div()
                            .text_size(text_size::TITLE)
                            .font_weight(FontWeight::BOLD)
                            .child(t("NEW_NAVIGATON_HOME")),
                    )
                    .when(self.store.devices.iter().any(|d| d.simulated), |d| {
                        d.child(pill(t("OGH_SIMULATED_BACKEND"), color::text_muted()))
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::SM)
                    .child(ghost_button(
                        "home-add-app",
                        t("APPLICATION_OVERLAY_APPLICATIONS_ADD_NEW_APPLICATION"),
                        cx.listener(|this, _, window, cx| this.open_add_application(window, cx)),
                    ))
                    .child(div().w(px(1.)).h(px(24.)).mx(space::SM).bg(color::border()))
                    .children([
                        (HomeLayout::Grid, "layout-grid", IconName::LayoutGrid, "HOME_CARD_VIEW"),
                        (HomeLayout::List, "layout-list", IconName::LayoutList, "HOME_LIST_VIEW"),
                        (HomeLayout::Carousel, "layout-carousel", IconName::GalleryHorizontal, "OGH_HOME_LAYOUT_CAROUSEL"),
                    ]
                    .map(|(l, id, ic, key)| {
                        icon_button(id, ic, t(key), layout == l, cx.listener(move |this, _, _, cx| this.set_home_layout(l, cx)))
                    })),
            );

        let body = if count == 0 {
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(space::LG)
                .child(icon(IconName::Usb, px(48.), color::text_muted()))
                .child(
                    div()
                        .text_size(text_size::TITLE)
                        .text_color(color::text_secondary())
                        .child(t("NO_DEVICES_DETECTED")),
                )
                .into_any_element()
        } else {
            match layout {
                HomeLayout::Carousel => self.render_carousel(seq, window, cx),
                HomeLayout::Grid => self.render_grid(seq, window, cx),
                HomeLayout::List => self.render_list(seq, window, cx),
            }
        };

        div()
            .id("home")
            .size_full()
            .flex()
            .flex_col()
            .child(header)
            .child(body)
            .into_any_element()
    }

    fn entrance(&self, seq: u64, i: usize, n: usize, window: &mut Window, cx: &mut App) -> f32 {
        let delay = Stagger::new(motion::STAGGER_STEP, StaggerOrigin::First).delay(i, n);
        Presence::new(
            ElementId::NamedInteger(SharedString::from(format!("card-in-{seq}")), i as u64),
            true,
        )
        .transition(Transition::new(motion::PAGE_ENTER).delay(delay + motion::STAGGER_STEP))
        .sample(window, cx)
        .progress
    }

    fn hover_spring(&self, seq: u64, i: usize, window: &mut Window, cx: &mut App) -> f32 {
        let target = if self.hovered_card == Some(i) { 1.0 } else { 0.0 };
        spring(
            ElementId::NamedInteger(SharedString::from(format!("card-hover-{seq}")), i as u64),
            target,
            motion::spring_card(),
            window,
            cx,
        )
    }

    fn render_carousel(&mut self, seq: u64, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let devices: Vec<Device> = self.home_devices();
        let n = devices.len();
        let viewport = window.viewport_size();
        let width = f32::from(viewport.width);
        let stage_h = (f32::from(viewport.height) - 56.0 - 80.0 - 120.0).clamp(360.0, 600.0);
        let offset = spring(
            ElementId::NamedInteger("carousel-offset".into(), seq),
            self.home_focus as f32,
            motion::spring_panel(),
            window,
            cx,
        );
        let spacing = (width * 0.26).clamp(260.0, 360.0);
        let mut cards = Vec::new();
        for (i, device) in devices.iter().enumerate() {
            let d = i as f32 - offset;
            let focus = (1.0 - d.abs()).clamp(0.0, 1.0);
            let hover = self.hover_spring(seq, i, window, cx);
            let entrance = self.entrance(seq, i, n, window, cx);
            let w = lerp(250.0, 330.0, focus);
            let h = lerp(stage_h * 0.72, stage_h * 0.92, focus);
            let look = CardLook {
                w,
                h,
                emphasis: (focus * 0.6 + hover * 0.6).min(1.0),
                entrance,
                dim: lerp(0.45, 1.0, focus.max(hover * 0.8)),
            };
            let x = width / 2.0 + d * spacing - w / 2.0;
            let y = (stage_h - h) / 2.0;
            let id = device.id.clone();
            let card = self
                .device_card(seq, i, device, look, window, cx)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.home_focus == i {
                        this.open_device(id.clone(), cx);
                    } else {
                        this.home_focus = i;
                        cx.notify();
                    }
                }));
            cards.push(div().absolute().left(px(x)).top(px(y)).child(card));
        }

        let focus = self.home_focus;
        let focused_name = devices
            .get(focus)
            .map(|d| d.display_name.clone())
            .unwrap_or_default();
        let dots = div().flex().items_center().gap(space::SM).children((0..n).map(|i| {
            let w = spring(
                ElementId::NamedInteger("carousel-dot".into(), i as u64),
                if i == focus { 22.0 } else { 8.0 },
                motion::spring_control().with_epsilon(0.05),
                window,
                cx,
            );
            div()
                .id(ElementId::NamedInteger("dot".into(), i as u64))
                .h(px(8.))
                .w(px(w))
                .rounded(radius::PILL)
                .cursor_pointer()
                .focus_ring()
                .bg(if i == focus { color::accent() } else { color::surface_3() })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.home_focus = i;
                    cx.notify();
                }))
        }));

        div()
            .flex_1()
            .flex()
            .flex_col()
            .justify_center()
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(stage_h))
                    .overflow_hidden()
                    .children(cards),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(space::XL)
                    .pt(space::LG)
                    .child(icon_button(
                        "carousel-prev",
                        IconName::ChevronLeft,
                        t("ARIA_LABEL_SCROLL_LEFT"),
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.home_focus = this.home_focus.saturating_sub(1);
                            cx.notify();
                        }),
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(space::SM)
                            .min_w(px(220.))
                            .child(
                                div()
                                    .text_size(text_size::SMALL)
                                    .text_color(color::text_secondary())
                                    .child(focused_name),
                            )
                            .child(dots),
                    )
                    .child(icon_button(
                        "carousel-next",
                        IconName::ChevronRight,
                        t("ARIA_LABEL_SCROLL_RIGHT"),
                        false,
                        cx.listener(move |this, _, _, cx| {
                            this.home_focus = (this.home_focus + 1).min(n.saturating_sub(1));
                            cx.notify();
                        }),
                    )),
            )
            .into_any_element()
    }

    fn render_grid(&mut self, seq: u64, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let devices: Vec<Device> = self.home_devices();
        let n = devices.len() + 1;
        let mut tiles: Vec<AnyElement> = Vec::new();
        for (i, device) in devices.iter().enumerate() {
            let hover = self.hover_spring(seq, i, window, cx);
            let entrance = self.entrance(seq, i, n, window, cx);
            let look = CardLook { w: 260.0, h: 320.0, emphasis: hover, entrance, dim: 1.0 };
            let id = device.id.clone();
            tiles.push(
                self.device_card(seq, i, device, look, window, cx)
                    .on_click(cx.listener(move |this, _, _, cx| this.open_device(id.clone(), cx)))
                    .into_any_element(),
            );
        }
        // "Add game or application" tile.
        let i = devices.len();
        let hover = self.hover_spring(seq, i, window, cx);
        let entrance = self.entrance(seq, i, n, window, cx);
        tiles.push(
            div()
                .id("grid-add-app")
                .w(px(260.))
                .h(px(320.))
                .mt(px((1.0 - entrance) * 24.0 - hover * 4.0))
                .opacity(entrance)
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(space::MD)
                .rounded(radius::XL)
                .border_2()
                .border_dashed()
                .border_color(color::border_strong().blend(color::accent().opacity(0.5 * hover)))
                .cursor_pointer()
                .focus_ring()
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                    this.hovered_card = if *hovered { Some(i) } else { None };
                    cx.notify();
                }))
                .on_click(cx.listener(|this, _, window, cx| this.open_add_application(window, cx)))
                .child(icon(IconName::CirclePlus, px(36. + hover * 4.), color::accent().opacity(0.6 + 0.4 * hover)))
                .child(
                    div()
                        .px(space::XL)
                        .text_center()
                        .text_size(text_size::SMALL)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(color::text_secondary())
                        .child(t("APPLICATION_OVERLAY_APPLICATIONS_ADD_NEW_APPLICATION")),
                )
                .into_any_element(),
        );

        div()
            .id("home-grid")
            .flex_1()
            .overflow_y_scroll()
            .px(space::XXL)
            .py(space::XL)
            .child(div().flex().flex_wrap().gap(space::XL).children(tiles))
            .into_any_element()
    }

    /// F-HOM-02 / F-HOM-14: the state label of a device that is not ready,
    /// with G HUB's help text as its tooltip.
    fn status_pill(&self, i: usize, device: &Device) -> Option<AnyElement> {
        let (label, help) = device.status()?;
        let pill_el = div().id(ElementId::NamedInteger("state".into(), i as u64)).child(pill(t(label), color::warning()));
        Some(match help {
            Some(key) => with_tip(pill_el, t_args(key, &[("DEVICE", &device.display_name)])).into_any_element(),
            None => pill_el.into_any_element(),
        })
    }

    /// F-HOM-07: the device name, with a pencil shown on hover that turns
    /// it into a name field (Enter saves, leaving the field cancels).
    fn device_name(&self, i: usize, device: &Device, hover: f32, cx: &mut Context<Self>) -> AnyElement {
        if let Some((_, field)) = self.device_rename.as_ref().filter(|(id, _)| *id == device.id) {
            return div()
                .id(ElementId::NamedInteger("rename-field".into(), i as u64))
                .w(px(200.))
                // Clicks in the field do not open the device.
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(gpui_kit::component::input::Input::new(field))
                .into_any_element();
        }
        let id = device.id.clone();
        let name = device.display_name.clone();
        div()
            .flex()
            .items_center()
            .gap(space::XS)
            .child(
                div()
                    .text_size(text_size::LARGE)
                    .font_weight(FontWeight::BOLD)
                    .text_color(color::text())
                    .child(name.clone()),
            )
            .child(with_tip(
                div()
                    .id(ElementId::NamedInteger("rename".into(), i as u64))
                    .p(px(2.))
                    .rounded(radius::SM)
                    .cursor_pointer()
                    .opacity(hover)
                    .hover(|s| s.bg(color::surface_3()))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.start_device_rename(id.clone(), window, cx);
                    }))
                    .child(icon(IconName::Pencil, px(14.), color::text_secondary())),
                t_args("HOME_TOOLTIP_RENAME_DEVICE", &[("DEVICE_NAME", &name)]),
            ))
            .into_any_element()
    }

    fn start_device_rename(&mut self, device_id: String, window: &mut Window, cx: &mut Context<Self>) {
        use gpui_kit::component::input::{InputEvent, InputState};
        let name = self.store.devices.iter().find(|d| d.id == device_id).map(|d| d.display_name.clone()).unwrap_or_default();
        let field = cx.new(|cx| InputState::new(window, cx));
        field.update(cx, |s, cx| {
            s.set_value(name, window, cx);
            s.focus(window, cx);
        });
        self.subscriptions.push(cx.subscribe_in(&field, window, |this, state, ev: &InputEvent, _, cx| match ev {
            InputEvent::PressEnter { .. } => {
                let name = state.read(cx).value().trim().to_string();
                this.commit_device_rename(name, cx);
            }
            InputEvent::Blur => {
                this.device_rename = None;
                cx.notify();
            }
            _ => {}
        }));
        self.device_rename = Some((device_id, field));
        cx.notify();
    }

    /// Saves the name (the agent keeps it; empty goes back to the model
    /// name, longer than the agent's bound is cut).
    fn commit_device_rename(&mut self, name: String, cx: &mut Context<Self>) {
        let Some((id, _)) = self.device_rename.take() else { return };
        let name: String = name.chars().take(GIVEN_NAME_MAX).collect();
        if let Some(d) = self.store.devices.iter_mut().find(|d| d.id == id) {
            if !name.is_empty() {
                d.display_name.clone_from(&name);
            }
        }
        self.agent_call(
            ogh_protocol::Verb::Set,
            format!("/devices/{id}/given_name"),
            serde_json::json!({ "value": name }),
            cx,
        );
        self.refresh_later(std::time::Duration::from_millis(300), cx);
        cx.notify();
    }

    /// F-HOM-04: saves the home layout (persisted by the agent).
    pub fn set_home_layout(&mut self, layout: HomeLayout, cx: &mut Context<Self>) {
        if self.store.configuration.home_layout != layout {
            self.store.configuration.home_layout = layout;
            self.push_configuration("homeLayout", serde_json::json!(layout.as_str()), cx);
        }
        cx.notify();
    }

    /// F-HOM-04 list view: one row per device (picture, name, connection,
    /// state, battery). Rows enter staggered and lift on a hover spring.
    fn render_list(&mut self, seq: u64, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let devices: Vec<Device> = self.home_devices();
        let n = devices.len();
        let mut rows: Vec<AnyElement> = Vec::with_capacity(n);
        for (i, device) in devices.iter().enumerate() {
            let hover = self.hover_spring(seq, i, window, cx);
            let entrance = self.entrance(seq, i, n, window, cx);
            let thumb = self.model_art(device, cx).and_then(|a| a.thumbnail.clone());
            let picture = match thumb {
                Some(t) => {
                    let (w, h) = fit_art(crate::views::official_art::aspect(&t), 88.0, 56.0);
                    img(t).w(px(w)).h(px(h))
                }
                None => {
                    let (w, h) = fit_art(device_art_aspect(device.device_type), 88.0, 56.0);
                    img(device_art(device.device_type)).w(px(w)).h(px(h))
                }
            };
            let id = device.id.clone();
            let battery = device.battery;
            let charging = device.charging;
            rows.push(
                div()
                    .id(ElementId::NamedInteger(SharedString::from(format!("device-row-{seq}")), i as u64))
                    .w_full()
                    .h(px(80.))
                    .mt(px((1.0 - entrance) * 20.0))
                    .ml(px(hover * 4.0))
                    .opacity(entrance)
                    .flex()
                    .items_center()
                    .gap(space::LG)
                    .px(space::LG)
                    .rounded(radius::LG)
                    .bg(color::surface().blend(color::surface_2().opacity(hover)))
                    .border_1()
                    .border_color(color::border().blend(color::accent().opacity(0.55 * hover)))
                    .cursor_pointer()
                    .focus_ring()
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        if *hovered {
                            this.hovered_card = Some(i);
                        } else if this.hovered_card == Some(i) {
                            this.hovered_card = None;
                        }
                        cx.notify();
                    }))
                    .on_click(cx.listener(move |this, _, _, cx| this.open_device(id.clone(), cx)))
                    .child(
                        div()
                            .w(px(96.))
                            .flex()
                            .justify_center()
                            .when(!device.is_ready(), |d| d.opacity(0.45))
                            .child(picture),
                    )
                    .child(div().flex_1().min_w_0().child(self.device_name(i, device, hover, cx)))
                    .when_some(self.status_pill(i, device), |d, p| d.child(p))
                    .when(device.onboard_mode, |d| {
                        d.child(with_tip(
                            div()
                                .id(ElementId::NamedInteger("row-onboard".into(), i as u64))
                                .child(icon(IconName::MemoryStick, px(16.), color::warning())),
                            onboard_tip(),
                        ))
                    })
                    .child(with_tip(
                        div()
                            .id(ElementId::NamedInteger("row-conn".into(), i as u64))
                            .child(pill(t(device.connection.label_key()), color::text_secondary())),
                        connection_tip(device),
                    ))
                    .when_some(battery, |d, level| {
                        let tint = if level < 20 && !charging { color::warning() } else { color::text_secondary() };
                        d.child(with_tip(
                            div()
                                .id(ElementId::NamedInteger("row-battery".into(), i as u64))
                                .w(px(64.))
                                .flex()
                                .items_center()
                                .gap(space::XS)
                                .text_size(text_size::SMALL)
                                .text_color(tint)
                                .child(icon(battery_icon(level, charging), px(16.), tint))
                                .child(format!("{level}%")),
                            battery_tip(level),
                        ))
                    })
                    .child(icon(IconName::ChevronRight, px(18.), color::text_muted().blend(color::accent().opacity(hover))))
                    .into_any_element(),
            );
        }
        div()
            .id("home-list")
            .flex_1()
            .overflow_y_scroll()
            .px(space::XXL)
            .py(space::XL)
            .child(div().flex().flex_col().gap(space::MD).children(rows))
            .into_any_element()
    }

    /// A device card. Emphasis grows the card inside its slot (a scale
    /// without transforms), lifts it and lights its accent glow.
    fn device_card(&mut self, seq: u64, i: usize, device: &Device, look: CardLook, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let reduce = !crate::app::ambient_motion(window, cx);
        let e = look.emphasis.clamp(0.0, 1.2);
        let inset = (1.0 - e.min(1.0)) * 8.0;
        let (art_w, art_h) = fit_art(
            device_art_aspect(device.device_type),
            (look.w - 2.0 * inset) * 0.72,
            (look.h - 2.0 * inset) * 0.56,
        );
        let art_scale = 0.94 + 0.06 * e.min(1.0);
        let art = self.model_art(device, cx);
        let thumb = art.as_ref().and_then(|a| a.thumbnail.clone());
        let thumb_zones = art.map(|a| a.thumb_zones.clone()).unwrap_or_default();
        let lighting = self.store.config(&device.id).map(|c| c.lighting).unwrap_or_default();
        let thumb_box = ((look.w - 2.0 * inset) * 0.8, (look.h - 2.0 * inset) * 0.6);
        let battery = device.battery;
        let charging = device.charging;
        // F-HOM-06: the profile the device runs (onboard mode: its memory).
        let profile: Option<SharedString> = if device.onboard_mode {
            None
        } else {
            self.store.active_profile().map(|p| t(&p.name))
        };
        div()
            .id(ElementId::NamedInteger(SharedString::from(format!("device-card-{seq}")), i as u64))
            .relative()
            .w(px(look.w))
            .h(px(look.h))
            .mt(px((1.0 - look.entrance) * 28.0))
            .opacity(look.entrance * look.dim)
            .cursor_pointer()
            .focus_ring()
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered {
                    this.hovered_card = Some(i);
                } else if this.hovered_card == Some(i) {
                    this.hovered_card = None;
                }
                cx.notify();
            }))
            .child(
                div()
                    .absolute()
                    .left(px(inset))
                    .top(px(inset - e * 6.0))
                    .w(px(look.w - 2.0 * inset))
                    .h(px(look.h - 2.0 * inset))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_between()
                    .p(space::LG)
                    .rounded(radius::XL)
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(color::surface_2(), 0.),
                        linear_color_stop(color::surface(), 1.),
                    ))
                    .border_1()
                    .border_color(color::border().blend(color::accent().opacity(0.55 * e.min(1.0))))
                    .shadow(glow(color::accent(), 0.7 * e))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(with_tip(
                                div()
                                    .id(ElementId::NamedInteger("card-conn".into(), i as u64))
                                    .child(pill(t(device.connection.label_key()), color::text_secondary())),
                                connection_tip(device),
                            ))
                            .when(device.onboard_mode, |d| {
                                d.child(with_tip(
                                    div()
                                        .id(ElementId::NamedInteger("card-onboard".into(), i as u64))
                                        .child(icon(IconName::MemoryStick, px(16.), color::warning())),
                                    onboard_tip(),
                                ))
                            })
                            // F-HOM-02: "Initializing…", "Inactive"… (not
                            // selectable until active).
                            .when_some(self.status_pill(i, device), |d, p| d.child(p))
                            .when_some(battery, |d, level| {
                                let tint = if level < 20 && !charging { color::warning() } else { color::text_secondary() };
                                d.child(with_tip(
                                    div()
                                        .id(ElementId::NamedInteger("card-battery".into(), i as u64))
                                        .flex()
                                        .items_center()
                                        .gap(space::XS)
                                        .text_size(text_size::SMALL)
                                        .text_color(tint)
                                        .child(icon(battery_icon(level, charging), px(16.), tint))
                                        .child(format!("{level}%")),
                                    battery_tip(level),
                                ))
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(!device.is_ready(), |d| d.opacity(0.45))
                            .map(|d| match thumb {
                                // Official thumbnail (downscaled at load), its
                                // LED cut-outs lit with the current lighting.
                                Some(t) => {
                                    let (w, h) = fit_art(
                                        crate::views::official_art::aspect(&t),
                                        thumb_box.0 * art_scale,
                                        thumb_box.1 * art_scale,
                                    );
                                    // Translucent cards (dimmed, entering) would
                                    // show the zone rectangles through the
                                    // picture: only opaque cards are lit.
                                    let opaque = look.entrance * look.dim > 0.98;
                                    let lights = if !opaque { Vec::new() } else { crate::views::device::zone_lights(
                                        &format!("home-{}", device.id),
                                        &thumb_zones,
                                        &lighting,
                                        (0.0, 0.0, w, h),
                                        true,
                                        reduce,
                                    ) };
                                    d.child(
                                        div()
                                            .relative()
                                            .w(px(w))
                                            .h(px(h))
                                            .children(lights)
                                            .child(img(t).absolute().top_0().left_0().w(px(w)).h(px(h))),
                                    )
                                }
                                None => d.child(
                                    img(device_art(device.device_type))
                                        .w(px(art_w * art_scale))
                                        .h(px(art_h * art_scale)),
                                ),
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(2.))
                            .child(self.device_name(i, device, e.min(1.0), cx))
                            .when_some(profile.clone(), |d, name| {
                                d.child(with_tip(
                                    div()
                                        .id(ElementId::NamedInteger("card-profile".into(), i as u64))
                                        .text_size(text_size::SMALL)
                                        .text_color(color::text_muted())
                                        .child(name),
                                    t("HOME_TOOLTIP_ACTIVE_PROFILE"),
                                ))
                            })
                            .child(
                                div()
                                    .h(px(2.))
                                    .mt(space::SM)
                                    .w(px(24. + 40. * e.min(1.0)))
                                    .rounded(radius::PILL)
                                    .bg(color::accent().opacity(0.25 + 0.75 * e.min(1.0))),
                            ),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{battery_level_key, battery_tip, onboard_tip};

    /// F-HOM-06: G HUB's four battery words.
    #[test]
    fn battery_words() {
        assert_eq!(battery_level_key(0), "HOME_TOOLTIP_BATTERY_LEVEL_CRITICAL");
        assert_eq!(battery_level_key(9), "HOME_TOOLTIP_BATTERY_LEVEL_CRITICAL");
        assert_eq!(battery_level_key(10), "HOME_TOOLTIP_BATTERY_LEVEL_LOW");
        assert_eq!(battery_level_key(29), "HOME_TOOLTIP_BATTERY_LEVEL_LOW");
        assert_eq!(battery_level_key(30), "HOME_TOOLTIP_BATTERY_LEVEL_GOOD");
        assert_eq!(battery_level_key(90), "HOME_TOOLTIP_BATTERY_LEVEL_FULL");
        assert_eq!(battery_level_key(100), "HOME_TOOLTIP_BATTERY_LEVEL_FULL");
    }

    /// Tooltip texts fill G HUB's placeholders.
    #[test]
    fn tooltip_texts() {
        crate::i18n::set_language("en-US");
        assert_eq!(battery_tip(18).as_ref(), "Battery Level: Low (18%)");
        assert!(onboard_tip().starts_with("On-board Memory Mode: "));
        assert!(!onboard_tip().contains('{'));
    }
}
