//! Application settings (F-SET-01): general (startup, language, animations,
//! home layout, notifications), my gear (each device's settings) and about.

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
        SettingsTab::MyGear => IconName::Mouse,
        SettingsTab::About => IconName::Info,
    }
}

fn tab_label(tab: SettingsTab) -> SharedString {
    match tab {
        SettingsTab::General => t("SETTINGS_GENERAL_TAB"),
        // G HUB's key is upper case; the other tabs are sentence case.
        SettingsTab::MyGear => sentence_case(&t("APPLICATION_SETTINGS_TAB_MY_GEAR")),
        SettingsTab::About => t("SETTINGS_ABOUT_TAB"),
    }
}

/// "MON ÉQUIPEMENT" → "Mon équipement" (scripts without case unchanged).
fn sentence_case(s: &str) -> SharedString {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => format!("{first}{}", chars.as_str().to_lowercase()).into(),
        None => SharedString::default(),
    }
}

fn device_icon(kind: crate::mock::DeviceType) -> IconName {
    use crate::mock::DeviceType;
    match kind {
        DeviceType::Mouse => IconName::Mouse,
        DeviceType::Keyboard => IconName::Keyboard,
        DeviceType::Headset => IconName::Headphones,
        DeviceType::Camera => IconName::Camera,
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
                SettingsTab::ALL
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
            SettingsTab::MyGear => self.settings_my_gear(cx),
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

    /// F-SET-09: every device, opening on its settings.
    fn settings_my_gear(&mut self, cx: &mut Context<Self>) -> Div {
        let rows = self.store.devices.iter().enumerate().map(|(i, d)| {
            let id = d.id.clone();
            let ready = d.is_ready();
            div()
                .id(ElementId::NamedInteger("my-gear".into(), i as u64))
                .flex()
                .items_center()
                .gap(space::MD)
                .px(space::MD)
                .py(px(10.))
                .rounded(radius::MD)
                .when(ready, |r| r.cursor_pointer().hover(|s| s.bg(color::surface_2())))
                .when(!ready, |r| r.opacity(0.5))
                .focus_ring()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.open_device(id.clone(), cx);
                    if let Some(ui) = this.device_ui_mut(&id) {
                        ui.tool = Some(crate::app::Tool::Settings);
                        ui.last_tool = crate::app::Tool::Settings;
                    }
                    cx.notify();
                }))
                .child(icon(device_icon(d.device_type), px(20.), color::text_secondary()))
                .child(div().flex_1().text_size(text_size::BODY).child(d.display_name.clone()))
                .when_some(d.state_label_key(), |r, key| r.child(crate::widgets::pill(t(key), color::warning())))
                .child(crate::widgets::pill(t(d.connection.label_key()), color::text_secondary()))
                .child(icon(IconName::ChevronRight, px(16.), color::text_muted()))
        });
        let empty = self.store.devices.is_empty();
        // F-HOM-10: every device ever seen, named after a connected one of
        // the same model when there is one.
        let known = self.known_devices.iter().map(|k| {
            let connected = self.store.devices.iter().find(|d| d.model_id.split("_ext").next() == Some(k.base_model()));
            let name = connected.map_or_else(|| k.fallback_name(), |d| d.display_name.clone());
            let kind = match k.device_type.as_str() {
                "CAMERA" => crate::mock::DeviceType::Camera,
                "KEYBOARD" => crate::mock::DeviceType::Keyboard,
                "HEADSET" => crate::mock::DeviceType::Headset,
                _ => connected.map_or(crate::mock::DeviceType::Mouse, |d| d.device_type),
            };
            div()
                .flex()
                .items_center()
                .gap(space::MD)
                .px(space::MD)
                .py(px(8.))
                .child(icon(device_icon(kind), px(20.), color::text_muted()))
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .child(div().text_size(text_size::BODY).child(name))
                        .child(
                            div()
                                .text_size(text_size::SMALL)
                                .text_color(color::text_muted())
                                .child(k.first_seen().map_or_else(String::new, |d| t_args("OGH_KNOWN_FIRST_SEEN", &[("DATE", &d)]).to_string())),
                        ),
                )
                .when(connected.is_some(), |r| r.child(crate::widgets::pill(t("OGH_KNOWN_CONNECTED"), color::accent())))
        });
        let known: Vec<_> = known.collect();
        div()
            .flex()
            .flex_col()
            .gap(space::LG)
            .child(
                card()
                    .child(caption(t("APPLICATION_SETTINGS_TAB_MY_GEAR")))
                    .when(empty, |c| {
                        c.child(div().text_size(text_size::SMALL).text_color(color::text_muted()).child(t_args("NO_DEVICES_DETECTED", &[("BRAND", "Logitech G")])))
                    })
                    .children(rows),
            )
            .when(!self.receivers.is_empty(), |d| d.child(self.settings_pairing(cx)))
            .when(!known.is_empty(), |d| d.child(card().child(caption(t("OGH_KNOWN_DEVICES"))).children(known)))
    }

    /// F-PAI-01/04: each receiver, its paired devices (unpair with
    /// confirmation) and a pairing button with the progress of the attempt.
    fn settings_pairing(&mut self, cx: &mut Context<Self>) -> Div {
        let receivers = self.receivers.clone();
        card().child(caption(t("PAIRING_TOOL_TITLE_DEVICE_SELECT"))).children(receivers.into_iter().enumerate().map(|(ri, r)| {
            let searching = matches!(r.pairing_state.as_str(), "BEGIN_PAIRING" | "IN_PROGRESS");
            // F-PAI-03: keyboard or mouse receiver, and the gesture its
            // models need (G HUB's texts).
            let kind = if r.device_type == "KEYBOARD" { "KEYBOARD" } else { "MOUSE" };
            let action = match r.compatible.first().map(|(_, a)| a.as_str()) {
                Some(a) if !a.is_empty() && r.compatible.iter().all(|(_, b)| b == a) => a.to_owned(),
                _ => "ACTION_POWER_CYCLE".to_owned(),
            };
            let compatible_names = r.compatible.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(", ");
            let status: Option<(SharedString, Hsla)> = match r.pairing_state.as_str() {
                "BEGIN_PAIRING" | "IN_PROGRESS" => Some((
                    SharedString::from(format!(
                        "{} {}",
                        t(&format!("PAIRING_TOOL_RECEIVER_STATE_SEARCHING_FOR_{kind}")),
                        t(&format!("PAIRING_TOOL_MESSAGE_INSTRUCTIONS_{kind}_{action}"))
                    )),
                    color::accent(),
                )),
                "SUCCESS" => Some((t("PAIRING_TOOL_PAIRING_SUCCESS"), color::success())),
                "FAILURE_TIMEOUT" => Some((t(&format!("PAIRING_TOOL_MESSAGE_DEVICE_TIMEOUT_{kind}_WARNING")), color::warning())),
                "" => None,
                _ => Some((t("PAIRING_TOOL_PAIRING_FAIL_INCOMPATIBLE"), color::warning())),
            };
            let devices: Vec<String> = r.paired_devices.values().cloned().collect();
            let receiver_name = r.display_name.clone();
            let rows = devices.into_iter().enumerate().map(|(di, id)| {
                let name = self.store.devices.iter().find(|d| d.id == id).map_or_else(|| id.clone(), |d| d.display_name.to_string());
                let (rid, rname, dname) = (r.id.clone(), receiver_name.clone(), name.clone());
                div()
                    .flex()
                    .items_center()
                    .gap(space::MD)
                    .px(space::MD)
                    .py(px(6.))
                    .child(icon(IconName::Mouse, px(18.), color::text_muted()))
                    .child(div().flex_1().text_size(text_size::BODY).child(name))
                    .child(button(
                        ElementId::NamedInteger("unpair".into(), (ri * 8 + di) as u64),
                        t("PAIRING_TOOL_UNPAIR_BUTTON"),
                        ButtonKind::Ghost,
                        cx.listener(move |this, _, _, cx| {
                            this.ask_confirm_as(
                                t("PAIRING_TOOL_UNPAIR_CONFIRMATION_TITLE"),
                                t_args("PAIRING_TOOL_UNPAIR_CONFIRMATION_MESSAGE", &[("DEVICE", &dname), ("RECEIVER", &rname)]),
                                t("PAIRING_TOOL_UNPAIR_BUTTON"),
                                crate::app::ConfirmAction::Unpair { receiver: rid.clone(), device: id.clone() },
                                cx,
                            );
                        }),
                    ))
            });
            let rid = r.id.clone();
            div()
                .flex()
                .flex_col()
                .gap(space::SM)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(space::MD)
                        .child(div().flex_1().text_size(text_size::BODY).font_weight(FontWeight::SEMIBOLD).child(r.display_name.clone()))
                        .child(
                            button(
                                ElementId::NamedInteger("pair".into(), ri as u64),
                                t("PAIRING_TOOL_BEGIN_PAIRING"),
                                ButtonKind::Primary,
                                cx.listener(move |this, _, _, cx| {
                                    if let Some(r) = this.receivers.iter_mut().find(|r| r.id == rid) {
                                        r.pairing_state = "BEGIN_PAIRING".into();
                                    }
                                    this.agent_calls(
                                        vec![(
                                            ogh_protocol::Verb::Set,
                                            "/receivers/pair".into(),
                                            serde_json::json!({ "receiverId": rid, "method": 1 }),
                                        )],
                                        cx,
                                    );
                                    cx.notify();
                                }),
                            )
                            .when(searching, |b| b.opacity(0.5)),
                        ),
                )
                .when(r.paired_devices.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(text_size::SMALL)
                            .text_color(color::text_muted())
                            .child(t("PAIRING_TOOL_RECEIVER_STATE_NO_DEVICE_PAIRED")),
                    )
                })
                .children(rows)
                .when(!compatible_names.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(text_size::CAPTION)
                            .text_color(color::text_muted())
                            .child(SharedString::from(format!("{} {compatible_names}", t("OGH_PAIRING_COMPATIBLE")))),
                    )
                })
                .when_some(status, |d, (text, c)| d.child(div().text_size(text_size::SMALL).text_color(c).child(text)))
        }))
    }

    fn settings_general(&mut self, cx: &mut Context<Self>) -> Div {
        let config = self.store.configuration.clone();
        // 20 languages: equal-width chips wrap into tidy columns instead of a
        // ragged run of text-sized buttons.
        let languages = div().flex().flex_wrap().gap(space::SM).children(LANGUAGES.iter().enumerate().map(|(i, (code, name))| {
            let code = *code;
            let active = config.language == code;
            div()
                .id(ElementId::NamedInteger("lang".into(), i as u64))
                .min_w(px(136.))
                .flex()
                .justify_center()
                .whitespace_nowrap()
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
        let layout_segments = [
            (HomeLayout::Grid, "HOME_CARD_VIEW"),
            (HomeLayout::List, "HOME_LIST_VIEW"),
            (HomeLayout::Carousel, "OGH_HOME_LAYOUT_CAROUSEL"),
        ]
        .into_iter()
        .map(|(l, key)| Segment {
            label: t(key),
            selected: config.home_layout == l,
            on_click: Box::new(cx.listener(move |this, _, _, cx| this.set_home_layout(l, cx))),
        })
        .collect::<Vec<_>>();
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
                    ))
                    .child(toggle_row(
                        "lighting-sleep",
                        t("OGH_LIGHTING_SLEEP"),
                        Some(t("OGH_LIGHTING_SLEEP_DESCRIPTION")),
                        self.lighting_sleep,
                        cx.listener(|this, checked: &bool, _, cx| {
                            this.lighting_sleep = *checked;
                            this.agent_call(
                                ogh_protocol::Verb::Set,
                                "/lighting/turn_off_for_inactivity",
                                serde_json::json!({ "enabled": *checked }),
                                cx,
                            );
                            cx.notify();
                        }),
                    )),
            )
            .child(self.settings_persistent(cx))
            .child(self.settings_notifications(cx))
            .child(card().child(section(t("SETTINGS_LANGUAGE_HEADER")).child(languages)))
            .child(self.settings_config(cx))
            .child(self.settings_logging(cx))
            // F-ONG-06: the coach marks show again.
            .child(
                card()
                    .child(caption(t("APPLICATION_SETTINGS_RESET_COACH_MARKS_HEADER")))
                    .child(div().child(button(
                        "reset-coach-marks",
                        t("APPLICATION_SETTINGS_RESET_COACH_MARKS_BUTTON_TEXT"),
                        ButtonKind::Ghost,
                        cx.listener(|this, _, _, cx| this.reset_coach_marks(cx)),
                    ))),
            )
            .child(card().child(section(t("NEW_NAVIGATON_HOME")).child(segmented("home-layout", layout_segments))))
    }

    /// F-SET-07: detailed logging, then the logs archived on the desktop
    /// (G HUB's texts and steps).
    fn settings_logging(&mut self, cx: &mut Context<Self>) -> Div {
        use crate::app::LoggingState;
        let state = self.logging.clone();
        let (text, action): (SharedString, Option<SharedString>) = match &state {
            LoggingState::Disabled => (
                t("APPLICATION_SETTINGS_GENERAL_LOGGING_DESCRIPTION_DISABLED"),
                Some(t("APPLICATION_SETTINGS_GENERAL_LOGGING_ACTION_START")),
            ),
            LoggingState::Enabled => (
                t("APPLICATION_SETTINGS_GENERAL_LOGGING_DESCRIPTION_ENABLED"),
                Some(t("APPLICATION_SETTINGS_GENERAL_LOGGING_ACTION_STOP")),
            ),
            LoggingState::Archiving => (t("APPLICATION_SETTINGS_GENERAL_LOGGING_DESCRIPTION_ARCHIVING"), None),
            LoggingState::Finished(path) => (
                SharedString::from(format!("{} {path}", t("APPLICATION_SETTINGS_GENERAL_LOGGING_DESCRIPTION_FINISHED"))),
                Some(t("APPLICATION_SETTINGS_GENERAL_LOGGING_ACTION_START")),
            ),
        };
        card()
            .child(caption(t("APPLICATION_SETTINGS_GENERAL_LOGGING_TITLE")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::LG)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .text_size(text_size::SMALL)
                            .text_color(color::text_secondary())
                            .child(text),
                    )
                    .when_some(action, |d, label| {
                        d.child(
                            button(
                                "logging-action",
                                label,
                                ButtonKind::Ghost,
                                cx.listener(move |this, _, _, cx| this.logging_action(cx)),
                            )
                            .flex_none(),
                        )
                    }),
            )
    }

    /// F-SET-07: start detailed logging, or stop it and archive the logs.
    fn logging_action(&mut self, cx: &mut Context<Self>) {
        use crate::app::LoggingState;
        let Some(client) = self.agent.clone() else { return };
        let actions: &'static [&'static str] = match self.logging {
            LoggingState::Disabled | LoggingState::Finished(_) => {
                self.logging = LoggingState::Enabled;
                &["ENABLE"]
            }
            LoggingState::Enabled => {
                self.logging = LoggingState::Archiving;
                &["DISABLE", "SAVE"]
            }
            LoggingState::Archiving => return,
        };
        tracing::info!(?actions, "logging");
        // F-NOT-05: the archive takes a moment (several megabytes).
        let progress = (self.logging == LoggingState::Archiving)
            .then(|| self.push_progress_toast(t("APPLICATION_SETTINGS_GENERAL_LOGGING_DESCRIPTION_ARCHIVING"), cx));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let last = cx
                .background_spawn(async move {
                    let mut last = None;
                    for a in actions {
                        let body = serde_json::json!({ "action": a, "agentLogsArchivePath": "", "agentLogsPaths": [] });
                        last = Some(client.request(ogh_protocol::Verb::Set, "/logging/ghub_backend/trigger", Some(body)));
                    }
                    last
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Some(id) = progress {
                    this.finish_progress_toast(id, cx);
                }
                let Some(resp) = last else { return };
                let code = resp.code();
                if !code.is_success() {
                    this.logging = LoggingState::Disabled;
                    this.push_toast(t_args("OGH_AGENT_WRITE_FAILED", &[("CODE", code.as_str())]), crate::app::NoticeKind::Warning, cx);
                } else if this.logging == LoggingState::Archiving {
                    let path = resp
                        .payload
                        .map(|p| p.to_value())
                        .and_then(|v| v["agentLogsArchivePath"].as_str().map(str::to_owned))
                        .unwrap_or_default();
                    this.logging = LoggingState::Finished(path);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// F-SET-03: the persistent profile, chosen among all profiles, or none.
    fn settings_persistent(&mut self, cx: &mut Context<Self>) -> Div {
        let current = self.store.persistent_profile.clone();
        let mut options: Vec<(Option<String>, SharedString)> =
            vec![(None, t("APPLICATION_SETTINGS_PERSISTENT_PROFILE_NONE"))];
        for p in &self.store.profiles {
            let app = self
                .store
                .application(&p.application_id)
                .map(|a| t(&a.name).to_string())
                .unwrap_or_default();
            let label = if app.is_empty() { t(&p.name).to_string() } else { format!("{app} · {}", t(&p.name)) };
            options.push((Some(p.id.clone()), label.into()));
        }
        let chips = options.into_iter().enumerate().map(|(i, (id, label))| {
            let active = id == current;
            div()
                .id(ElementId::NamedInteger("persistent".into(), i as u64))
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
                .on_click(cx.listener(move |this, _, _, cx| this.set_persistent(id.clone(), cx)))
                .child(label)
        });
        card().child(
            section(t("APPLICATION_SETTINGS_PERSISTENT_PROFILE_HEADER"))
                .child(
                    div()
                        .text_size(text_size::SMALL)
                        .text_color(color::text_muted())
                        .child(t("APPLICATION_SETTINGS_PERSISTENT_PROFILE_HELP")),
                )
                .child(div().flex().flex_wrap().gap(space::SM).children(chips)),
        )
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

#[cfg(test)]
mod tests {
    use super::{SettingsTab, sentence_case};

    /// F-SET-01: General, My gear, About (no cloud updates, no analytics).
    #[test]
    fn settings_tabs_and_labels() {
        assert_eq!(SettingsTab::ALL, [SettingsTab::General, SettingsTab::MyGear, SettingsTab::About]);
        assert_eq!(sentence_case("MON ÉQUIPEMENT").as_ref(), "Mon équipement");
        assert_eq!(sentence_case("我的装备").as_ref(), "我的装备");
        assert_eq!(sentence_case("").as_ref(), "");
    }
}
