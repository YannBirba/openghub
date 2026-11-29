//! Custom title bar (logo, active profile selector, settings, notifications)
//! plus the overlays it opens and the toast stack.

use gpui_kit::assets::IconName;
use gpui_kit::base::{Presence, Transition};
use gpui_kit::component::TitleBar;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::app::{NoticeKind, OpenGHubApp, Route};
use crate::i18n::t;
use crate::validate::matches_query;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use crate::theme::{color, elevation, layout, motion, radius, space, text_size};
use crate::widgets::{caption, icon, icon_button};
use crate::widgets::FocusRing;

fn kind_tint(kind: NoticeKind) -> Hsla {
    match kind {
        NoticeKind::Info => color::accent(),
        NoticeKind::Success => color::success(),
        NoticeKind::Warning => color::warning(),
    }
}

fn kind_icon(kind: NoticeKind) -> IconName {
    match kind {
        NoticeKind::Info => IconName::Info,
        NoticeKind::Success => IconName::Check,
        NoticeKind::Warning => IconName::TriangleAlert,
    }
}

impl OpenGHubApp {
    pub fn render_top_bar(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (app_name, is_custom, profile_name) = self
            .store
            .active_profile()
            .map(|p| {
                let (app, custom) = self
                    .store
                    .application(&p.application_id)
                    .map(|a| (t(&a.name), a.is_custom))
                    .unwrap_or_default();
                (app, custom, t(&p.name))
            })
            .unwrap_or_default();
        let on_home = self.route == Route::Home;
        let menu_open = self.profile_menu_open;
        let locked = self.store.persistent_profile.is_some();
        let unread = self.unread;
        let nav_toggle = self.render_nav_toggle(cx);

        TitleBar::new()
            .h(layout::TOP_BAR_HEIGHT)
            .bg(color::bg())
            .border_color(color::border())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::MD)
                    .children(nav_toggle)
                    .child(
                        div()
                            .id("brand")
                            .flex()
                            .items_center()
                            .gap(space::SM)
                            .cursor_pointer()
                            .focus_ring()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(|this, _, _, cx| this.navigate(Route::Home, cx)))
                            .child(img("art/logo.svg").size(px(26.)))
                            .child(
                                div()
                                    .text_size(text_size::LARGE)
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(color::text())
                                    .child("Open G HUB"),
                            ),
                    )
                    .when(!on_home, |d| {
                        d.child(icon_button(
                            "nav-back",
                            IconName::ArrowLeft,
                            t("OGH_NAV_BACK"),
                            false,
                            cx.listener(|this, _, _, cx| this.back(cx)),
                        ))
                    }),
            )
            .child(
                div()
                    .id("profile-selector")
                    .flex()
                    .items_center()
                    .gap(space::MD)
                    // Fixed 40 px in the 56 px bar: 8 px of air above and below.
                    .h(px(40.))
                    .px(space::MD)
                    .rounded(radius::LG)
                    .cursor_pointer()
                    .focus_ring()
                    .border_1()
                    .border_color(if menu_open { color::border_strong() } else { color::border() })
                    .bg(if menu_open { color::surface_2() } else { color::surface() })
                    .hover(|s| s.bg(color::surface_2()))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.profile_menu_open = !this.profile_menu_open;
                        this.notifications_open = false;
                        this.nav_open = false;
                        // A fresh search each time the menu opens.
                        this.profile_search = None;
                        this.profile_query.clear();
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(26.))
                            .rounded(radius::MD)
                            .bg(color::accent_soft())
                            .child(icon(
                                if is_custom { IconName::Gamepad2 } else { IconName::Monitor },
                                px(16.),
                                color::accent(),
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w(px(160.))
                            .child(
                                div()
                                    .text_size(text_size::CAPTION)
                                    .line_height(px(14.))
                                    .text_color(if locked { color::warning() } else { color::text_muted() })
                                    .child(if locked {
                                        t("PROFILE_SELECTOR_PERSISTENT_PROFILE_HEADER")
                                    } else {
                                        app_name.clone()
                                    }),
                            )
                            .child(
                                div()
                                    .text_size(text_size::BODY)
                                    .line_height(px(18.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(profile_name),
                            ),
                    )
                    .when(locked, |d| d.child(icon(IconName::Lock, px(14.), color::warning())))
                    .child(icon(
                        if menu_open { IconName::ChevronUp } else { IconName::ChevronDown },
                        px(16.),
                        color::text_secondary(),
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::XS)
                    .pr(space::SM)
                    .child(
                        div()
                            .relative()
                            .child(icon_button(
                                "notifications",
                                IconName::Bell,
                                t("SETTINGS_NOTIFICATIONS_HEADER"),
                                self.notifications_open,
                                cx.listener(|this, _, _, cx| {
                                    this.notifications_open = !this.notifications_open;
                                    this.profile_menu_open = false;
                                    this.nav_open = false;
                                    this.unread = 0;
                                    cx.notify();
                                }),
                            ))
                            .when(unread > 0, |d| {
                                d.child(
                                    div()
                                        .absolute()
                                        .top(px(4.))
                                        .right(px(4.))
                                        .min_w(px(16.))
                                        .h(px(16.))
                                        .px(px(4.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .rounded(radius::PILL)
                                        .bg(color::accent())
                                        .text_color(color::on_accent())
                                        .text_size(px(10.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .child(unread.min(99).to_string()),
                                )
                            }),
                    )
                    .child(icon_button(
                        "app-settings",
                        IconName::Settings,
                        t("SETTINGS"),
                        self.route == Route::Settings,
                        cx.listener(|this, _, _, cx| this.navigate(Route::Settings, cx)),
                    )),
            )
    }

    /// Dropdown menus with a click-away backdrop, animated with presence.
    pub fn render_overlays(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = Vec::new();
        out.extend(self.render_nav_drawer(window, cx));
        if self.profile_menu_open {
            self.ensure_profile_search(window, cx);
        }
        let profile = Presence::new("profile-menu", self.profile_menu_open)
            .transition(Transition::new(motion::OVERLAY))
            .sample(window, cx);
        let notif = Presence::new("notifications-menu", self.notifications_open)
            .transition(Transition::new(motion::OVERLAY))
            .sample(window, cx);
        if self.profile_menu_open || self.notifications_open {
            out.push(
                div()
                    .id("menu-backdrop")
                    .absolute()
                    .top(layout::TOP_BAR_HEIGHT)
                    .left_0()
                    .size_full()
                    .bg(color::scrim())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.profile_menu_open = false;
                            this.notifications_open = false;
                            cx.notify();
                        }),
                    )
                    .into_any_element(),
            );
        }
        if profile.should_render() {
            out.push(self.profile_menu(profile.progress, cx).into_any_element());
        }
        if notif.should_render() {
            out.push(self.notifications_menu(notif.progress, cx).into_any_element());
        }
        out
    }

    /// Creates the search field once per opening of the profile menu.
    fn ensure_profile_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.profile_search.is_some() {
            return;
        }
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(t("OGH_PROFILE_SEARCH")));
        self.subscriptions.push(cx.subscribe_in(&input, window, |this, state, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Change) {
                this.profile_query = state.read(cx).value().to_string();
                cx.notify();
            }
        }));
        self.profile_search = Some(input);
    }

    fn profile_menu(&mut self, p: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let active = self.store.active_profile.clone();
        let query = self.profile_query.clone();
        let search = self.profile_search.clone();
        let apps: Vec<_> = self
            .store
            .applications
            .clone()
            .iter()
            .map(|a| {
                let profiles: Vec<(String, String)> = self
                    .store
                    .profiles_of(&a.id)
                    .map(|p| (p.id.clone(), p.name.clone()))
                    .collect();
                (a.clone(), profiles)
            })
            .collect();
        // Search (F-HOM-08): keep the profiles whose name matches, and the
        // applications that still have one.
        let apps: Vec<_> = apps
            .into_iter()
            .map(|(app, profiles)| {
                let profiles: Vec<_> = profiles
                    .into_iter()
                    .filter(|(_, name)| matches_query(&t(name), &query))
                    .collect();
                (app, profiles)
            })
            .filter(|(_, profiles)| !profiles.is_empty() || query.trim().is_empty())
            .collect();
        let apps: Vec<_> = apps
            .into_iter()
            .map(|(app, profiles)| {
                let display = t(&app.name).to_string();
                let poster = self.poster_image(&app, &display, cx);
                (display, app.is_custom, poster, profiles)
            })
            .collect();
        div()
            .id("profile-menu")
            .absolute()
            .top(layout::TOP_BAR_HEIGHT + px(6. - (1. - p) * 8.))
            .left(relative(0.5))
            .ml(px(-180.))
            .w(px(360.))
            .max_h(px(480.))
            .overflow_y_scroll()
            .opacity(p)
            .p(space::SM)
            .rounded(radius::LG)
            .bg(color::surface())
            .border_1()
            .border_color(color::border_strong())
            .shadow(elevation())
            .child(div().px(space::SM).py(space::SM).child(caption(t("APPLICATION_OVERLAY_APPLICATIONS_TITLE"))))
            .children(search.map(|input| div().px(space::SM).pb(space::SM).child(Input::new(&input))))
            .children(apps.into_iter().map(|(app_name, is_custom, poster, profiles)| {
                div()
                    .flex()
                    .flex_col()
                    .pb(space::SM)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(space::SM)
                            .px(space::SM)
                            .py(px(4.))
                            .text_size(text_size::SMALL)
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(color::text_secondary())
                            .child(match poster {
                                Some(image) => img(image)
                                    .w(px(18.))
                                    .h(px(24.))
                                    .rounded(radius::SM)
                                    .object_fit(ObjectFit::Cover)
                                    .into_any_element(),
                                None => icon(
                                    if is_custom { IconName::Gamepad2 } else { IconName::Monitor },
                                    px(14.),
                                    color::text_muted(),
                                )
                                .into_any_element(),
                            })
                            .child(app_name),
                    )
                    .children(profiles.into_iter().map(|(pid, pname)| {
                        let is_active = pid == active;
                        let id = pid.clone();
                        div()
                            .id(SharedString::from(format!("profile-{pid}")))
                            .flex()
                            .items_center()
                            .justify_between()
                            .ml(px(22.))
                            .px(space::SM)
                            .py(px(6.))
                            .rounded(radius::MD)
                            .cursor_pointer()
                            .focus_ring()
                            .text_size(text_size::BODY)
                            .when(is_active, |d| d.bg(color::accent_soft()).text_color(color::text()))
                            .when(!is_active, |d| d.hover(|s| s.bg(color::surface_2())))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.activate_profile(id.clone(), cx)
                            }))
                            .child(t(&pname))
                            .when(is_active, |d| d.child(icon(IconName::Check, px(14.), color::accent())))
                    }))
            }))
            .child(
                div()
                    .flex()
                    .gap(space::SM)
                    .mt(space::XS)
                    .child(
                        div()
                            .id("manage-profiles")
                            .flex_1()
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(space::SM)
                            .py(px(8.))
                            .rounded(radius::MD)
                            .cursor_pointer()
                            .focus_ring()
                            .bg(color::surface_2())
                            .border_1()
                            .border_color(color::border())
                            .text_size(text_size::SMALL)
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(color::text_secondary())
                            .hover(|s| s.bg(color::surface_3()).text_color(color::text()))
                            .on_click(cx.listener(|this, _, _, cx| this.open_apps_overlay(cx)))
                            .child(icon(IconName::LayoutGrid, px(16.), color::text_muted()))
                            .child(t("HOME_MANAGE_PROFILES")),
                    )
                    .child(
                        div()
                            .id("add-application")
                            .flex()
                            .items_center()
                            .justify_center()
                            .px(space::MD)
                            .rounded(radius::MD)
                            .cursor_pointer()
                            .focus_ring()
                            .border_1()
                            .border_dashed()
                            .border_color(color::border_strong())
                            .hover(|s| s.border_color(color::border_strong()))
                            .on_click(cx.listener(|this, _, window, cx| this.open_add_application(window, cx)))
                            .child(icon(IconName::Plus, px(16.), color::accent())),
                    ),
            )
    }

    fn notifications_menu(&mut self, p: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let empty = self.notices.is_empty();
        div()
            .id("notifications-menu")
            .absolute()
            .top(layout::TOP_BAR_HEIGHT + px(6. - (1. - p) * 8.))
            .right(space::LG)
            .w(px(340.))
            .max_h(px(420.))
            .overflow_y_scroll()
            .opacity(p)
            .p(space::SM)
            .rounded(radius::LG)
            .bg(color::surface())
            .border_1()
            .border_color(color::border_strong())
            .shadow(elevation())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(space::SM)
                    .py(space::SM)
                    .child(caption(t("SETTINGS_NOTIFICATIONS_HEADER")))
                    .when(!empty, |d| {
                        d.child(
                            div()
                                .id("clear-notices")
                                .cursor_pointer()
                                .focus_ring()
                                .text_size(text_size::CAPTION)
                                .text_color(color::text_muted())
                                .hover(|s| s.text_color(color::text()))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.notices.clear();
                                    cx.notify();
                                }))
                                .child(t("OGH_CLEAR_ALL")),
                        )
                    }),
            )
            .when(empty, |d| {
                d.child(
                    div()
                        .px(space::SM)
                        .py(space::LG)
                        .text_size(text_size::SMALL)
                        .text_color(color::text_muted())
                        .child(t("OGH_NO_NOTIFICATIONS")),
                )
            })
            .children(self.notices.iter().map(|n| {
                div()
                    .flex()
                    .items_start()
                    .gap(space::SM)
                    .px(space::SM)
                    .py(space::SM)
                    .rounded(radius::MD)
                    .hover(|s| s.bg(color::surface_2()))
                    .child(icon(kind_icon(n.kind), px(16.), kind_tint(n.kind)))
                    .child(
                        div()
                            .flex_1()
                            .text_size(text_size::SMALL)
                            .text_color(color::text_secondary())
                            .child(n.text.clone()),
                    )
            }))
    }

    /// Bottom-right toast stack; each toast fades/slides in and out.
    pub fn render_toasts(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut gone = Vec::new();
        let mut items = Vec::new();
        let countdown = crate::app::ambient_motion(window, cx);
        let cover = self.banner_cover();
        for toast in &self.toasts {
            // F-NOT-06: a banner already up hides under the splash or the
            // onboarding (its lifetime runs on) and comes back after.
            let shown = toast.visible && !crate::app::banner_hidden(cover, toast.kind);
            let sample = Presence::new(ElementId::NamedInteger("toast".into(), toast.id), shown)
                .transition(Transition::new(motion::TOAST_SLIDE))
                .sample(window, cx);
            if !sample.should_render() {
                if !toast.visible {
                    gone.push(toast.id);
                }
                continue;
            }
            let p = sample.progress;
            let id = toast.id;
            items.push(
                div()
                    .id(ElementId::NamedInteger("toast-card".into(), toast.id))
                    .flex()
                    .items_center()
                    .gap(space::MD)
                    .w(px(360.))
                    .ml(px((1.0 - p) * 12.0))
                    .opacity(p)
                    .px(space::LG)
                    .py(space::MD)
                    .rounded(radius::LG)
                    .bg(color::surface())
                    .border_1()
                    .border_color(kind_tint(toast.kind).opacity(0.35))
                    .shadow(elevation())
                    .cursor_pointer()
                    .focus_ring()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(t) = this.toasts.iter_mut().find(|t| t.id == id) {
                            t.visible = false;
                        }
                        cx.notify();
                    }))
                    .child(icon(kind_icon(toast.kind), px(18.), kind_tint(toast.kind)))
                    .child(
                        div()
                            .flex_1()
                            // The whole message wraps: an error's reason is
                            // after the code and must be readable.
                            .min_w_0()
                            .whitespace_normal()
                            .text_size(text_size::SMALL)
                            .text_color(color::text())
                            .child(toast.text.clone()),
                    )
                    // F-NOT-05: a long operation: a bar sweeping across.
                    .when(toast.progress && toast.visible, |d| {
                        d.relative().overflow_hidden().child(
                            div()
                                .absolute()
                                .bottom_0()
                                .h(px(2.))
                                .w(relative(0.3))
                                .bg(color::accent())
                                .with_animation(
                                    ElementId::NamedInteger("toast-progress".into(), toast.id),
                                    Animation::new(std::time::Duration::from_millis(1200)).repeat(),
                                    |bar, delta| bar.left(relative(delta * 1.3 - 0.3)),
                                ),
                        )
                    })
                    // F-NOT-04: time left before the toast closes.
                    .when(countdown && toast.visible && !toast.progress, |d| {
                        d.relative().overflow_hidden().child(
                            div()
                                .absolute()
                                .bottom_0()
                                .left_0()
                                .h(px(2.))
                                .w_full()
                                .bg(kind_tint(toast.kind).opacity(0.6))
                                .with_animation(
                                    ElementId::NamedInteger("toast-time".into(), toast.id),
                                    Animation::new(motion::TOAST_LIFETIME),
                                    |bar, delta| bar.w(relative(1.0 - delta)),
                                ),
                        )
                    }),
            );
        }
        self.toasts.retain(|t| !gone.contains(&t.id));
        div()
            .absolute()
            .bottom(space::XL)
            .right(space::XL)
            .flex()
            .flex_col()
            .gap(space::SM)
            .children(items)
    }
}
