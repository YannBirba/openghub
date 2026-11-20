//! Application settings: general (startup, language, animations, home
//! layout), notifications and about.

use gpui_kit::assets::IconName;
use gpui_kit::base::{Presence, Transition};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::app::{OpenGHubApp, SettingsTab};
use crate::i18n::{LANGUAGES, t, t_args};
use crate::mock::HomeLayout;
use crate::theme::{color, motion, radius, space, text_size};
use crate::widgets::{ButtonKind, Segment, button, caption, icon, section, segmented, toggle_row};
use crate::widgets::FocusRing;

fn tab_icon(tab: SettingsTab) -> IconName {
    match tab {
        SettingsTab::General => IconName::SlidersHorizontal,
        SettingsTab::About => IconName::Info,
    }
}

fn tab_label(tab: SettingsTab) -> SharedString {
    match tab {
        SettingsTab::General => t("SETTINGS_GENERAL_TAB"),
        SettingsTab::About => t("SETTINGS_ABOUT_TAB"),
    }
}

fn card() -> Div {
    div()
        .flex()
        .flex_col()
        .gap(space::SM)
        .p(space::XL)
        .rounded(radius::LG)
        .bg(color::surface())
        .border_1()
        .border_color(color::border())
}

impl OpenGHubApp {
    pub fn render_settings(&mut self, seq: u64, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let current = self.settings_tab;
        let nav = div()
            .w(px(240.))
            .flex_none()
            .flex()
            .flex_col()
            .gap(space::XS)
            .child(
                div()
                    .pb(space::LG)
                    .text_size(text_size::TITLE)
                    .font_weight(FontWeight::BOLD)
                    .child(t("SETTINGS")),
            )
            .children(
                [SettingsTab::General, SettingsTab::About]
                    .into_iter()
                    .enumerate()
                    .map(|(i, tab)| {
                        let active = tab == current;
                        let tint = if active { color::accent() } else { color::text_secondary() };
                        div()
                            .id(ElementId::NamedInteger("settings-tab".into(), i as u64))
                            .flex()
                            .items_center()
                            .gap(space::MD)
                            .px(space::MD)
                            .py(px(10.))
                            .rounded(radius::MD)
                            .cursor_pointer()
                            .focus_ring()
                            .text_size(text_size::BODY)
                            .text_color(tint)
                            .when(active, |d| d.bg(color::accent_soft()))
                            .when(!active, |d| d.hover(|s| s.bg(color::surface())))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.settings_tab = tab;
                                cx.notify();
                            }))
                            .child(icon(tab_icon(tab), px(18.), tint))
                            .child(tab_label(tab))
                    }),
            );

        // Cross-fade between tabs.
        let p = Presence::new(
            SharedString::from(format!("settings-{seq}-{current:?}")),
            true,
        )
        .transition(Transition::new(motion::OVERLAY))
        .sample(window, cx)
        .progress;
        let content = match current {
            SettingsTab::General => self.settings_general(cx),
            SettingsTab::About => self.settings_about(),
        };

        div()
            .id("settings")
            .size_full()
            .flex()
            .gap(space::XXL)
            .px(space::XXL)
            .py(space::XL)
            .child(nav)
            .child(
                div()
                    .id("settings-content")
                    .flex_1()
                    .h_full()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .max_w(px(720.))
                            .mt(px((1.0 - p) * 10.0))
                            .opacity(p)
                            .flex()
                            .flex_col()
                            .gap(space::LG)
                            .child(content),
                    ),
            )
            .into_any_element()
    }

    fn settings_general(&mut self, cx: &mut Context<Self>) -> Div {
        let config = self.store.configuration.clone();
        let languages = div().flex().flex_wrap().gap(space::SM).children(LANGUAGES.iter().enumerate().map(|(i, (code, name))| {
            let code = *code;
            let active = config.language == code;
            div()
                .id(ElementId::NamedInteger("lang".into(), i as u64))
                .px(space::MD)
                .py(px(7.))
                .rounded(radius::MD)
                .cursor_pointer()
                .focus_ring()
                .text_size(text_size::SMALL)
                .border_1()
                .border_color(if active { color::accent().opacity(0.5) } else { color::border() })
                .bg(if active { color::accent_soft() } else { color::bg_raised() })
                .text_color(if active { color::accent() } else { color::text_secondary() })
                .hover(|s| s.text_color(color::text()))
                .on_click(cx.listener(move |this, _, _, cx| this.set_language(code, cx)))
                .child(*name)
        }));
        let layout_segments = vec![
            Segment {
                label: t("OGH_HOME_LAYOUT_CAROUSEL"),
                selected: config.home_layout == HomeLayout::Carousel,
                on_click: Box::new(cx.listener(|this, _, _, cx| {
                    this.store.configuration.home_layout = HomeLayout::Carousel;
                    cx.notify();
                })),
            },
            Segment {
                label: t("HOME_CARD_VIEW"),
                selected: config.home_layout == HomeLayout::Grid,
                on_click: Box::new(cx.listener(|this, _, _, cx| {
                    this.store.configuration.home_layout = HomeLayout::Grid;
                    cx.notify();
                })),
            },
        ];
        // Section order follows G HUB: general settings, notifications,
        // language; Open G HUB adds animations and the home layout.
        div()
            .flex()
            .flex_col()
            .gap(space::LG)
            .child(
                card()
                    .child(caption(t("SETTINGS_GENERAL_SETTINGS_HEADER")))
                    .child(toggle_row(
                        "autolaunch",
                        t("APPLICATION_SETTINGS_AUTOSTART_TOGGLE"),
                        None,
                        config.autolaunch,
                        cx.listener(|this, checked: &bool, _, cx| {
                            this.store.configuration.autolaunch = *checked;
                            this.push_configuration("autolaunch", serde_json::json!(*checked), cx);
                            cx.notify();
                        }),
                    ))
                    .child(toggle_row(
                        "animations",
                        t("OGH_ANIMATIONS_TOGGLE"),
                        Some(t("OGH_ANIMATIONS_DESCRIPTION")),
                        config.animations_enabled,
                        cx.listener(|this, checked: &bool, _, cx| this.set_animations(*checked, cx)),
                    )),
            )
            .child(self.settings_notifications(cx))
            .child(card().child(section(t("SETTINGS_LANGUAGE_HEADER")).child(languages)))
            .child(self.settings_config(cx))
            .child(card().child(section(t("NEW_NAVIGATON_HOME")).child(segmented("home-layout", layout_segments))))
    }

    /// Export / import of the whole configuration.
    fn settings_config(&mut self, cx: &mut Context<Self>) -> Div {
        let connected = self.agent.is_some();
        card().child(
            section(t("OGH_CONFIG_HEADER"))
                .child(
                    div()
                        .text_size(text_size::SMALL)
                        .text_color(color::text_secondary())
                        .child(t("OGH_CONFIG_DESCRIPTION")),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(space::SM)
                        .child(button(
                            "config-export",
                            t("OGH_CONFIG_EXPORT"),
                            ButtonKind::Ghost,
                            cx.listener(|this, _, _, cx| this.export_config(cx)),
                        ))
                        .child(button(
                            "config-import",
                            t("OGH_CONFIG_IMPORT"),
                            ButtonKind::Ghost,
                            cx.listener(|this, _, _, cx| this.pick_config_file(cx)),
                        ))
                        .child(button(
                            "config-import-ghub",
                            t("OGH_CONFIG_IMPORT_GHUB"),
                            ButtonKind::Ghost,
                            cx.listener(|this, _, _, cx| this.confirm_ghub_import(cx)),
                        ))
                        .when(!connected, |d| d.opacity(0.5)),
                ),
        )
    }

    fn settings_notifications(&mut self, cx: &mut Context<Self>) -> Div {
        let config = self.store.configuration.clone();
        card()
            .child(caption(t("SETTINGS_NOTIFICATIONS_HEADER")))
            .child(toggle_row(
                "notif-system",
                t("SETTINGS_SYSTEM_NOTIFICATIONS"),
                Some(t("SETTINGS_SYSTEM_NOTIFICATIONS_DESCRIPTION")),
                config.notifications_enabled,
                cx.listener(|this, checked: &bool, _, cx| {
                    this.store.configuration.notifications_enabled = *checked;
                            this.push_configuration("notificationsEnabled", serde_json::json!(*checked), cx);
                    cx.notify();
                }),
            ))
            .child(toggle_row(
                "notif-battery",
                t("OGH_LOW_BATTERY_NOTIFICATIONS"),
                None,
                config.low_battery_notifications_enabled,
                cx.listener(|this, checked: &bool, _, cx| {
                    this.store.configuration.low_battery_notifications_enabled = *checked;
                            this.push_configuration("lowBatteryNotificationsEnabled", serde_json::json!(*checked), cx);
                    cx.notify();
                }),
            ))
            .child(toggle_row(
                "notif-lock",
                t("OGH_LOCK_NOTIFICATIONS"),
                None,
                config.lock_notifications_enabled,
                cx.listener(|this, checked: &bool, _, cx| {
                    this.store.configuration.lock_notifications_enabled = *checked;
                            this.push_configuration("lockNotificationsEnabled", serde_json::json!(*checked), cx);
                    cx.notify();
                }),
            ))
    }

    fn settings_about(&mut self) -> Div {
        card()
            .gap(space::LG)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::LG)
                    .child(img("art/logo.svg").size(px(56.)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(text_size::DISPLAY)
                                    .font_weight(FontWeight::BOLD)
                                    .child("Open G HUB"),
                            )
                            .child(
                                div()
                                    .text_size(text_size::SMALL)
                                    .text_color(color::text_muted())
                                    .child(t_args("APPLICATION_SETTINGS_VERSION", &[("VERSION", env!("CARGO_PKG_VERSION"))])),
                            ),
                    ),
            )
            .child(
                div()
                    .text_size(text_size::BODY)
                    .text_color(color::text_secondary())
                    .child(t("OGH_ABOUT_DESCRIPTION")),
            )
            .child(
                div()
                    .text_size(text_size::SMALL)
                    .text_color(color::text_muted())
                    .child(t("OGH_ABOUT_LICENSE")),
            )
    }
}
