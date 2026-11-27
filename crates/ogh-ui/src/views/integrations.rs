//! F-INT-01: the INTEGRATIONS tab of the application panel and G HUB's
//! `INTEGRATION_OVERLAY` (tabs GENERAL, LED, ACTION): enable, launch type,
//! installation (Counter-Strike's game state cfg file, in the folder the
//! agent found in Steam's libraries or one chosen here) and the options of
//! the integration's SDK. The overlay and its tab content move on springs.
//!
//! HYPOTHESIS: G HUB lists an application's integrations by
//! `supportedApplicationIds` (G HUB's own application ids); Open G HUB
//! lists its two local integrations under every application.

use gpui_kit::base::spring;
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::*;
use gpui_kit::*;
use ogh_protocol::Verb;
use serde_json::Value;

use crate::app::OpenGHubApp;
use crate::i18n::{t, t_args};
use crate::integrations::{self as int, Integration, OptValue, Sdk};
use crate::theme::{color, motion, space, text_size};
use crate::widgets::{button, caption, color_swatches, dialog_title, modal, section, segmented_spring, text_field, toggle_row, ButtonKind, Segment};

/// Tabs of the overlay.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IntegrationTab {
    #[default]
    General,
    Led,
    Action,
}

impl IntegrationTab {
    pub fn label_key(self) -> &'static str {
        match self {
            Self::General => "INTEGRATION_TAB_NAME_GENERAL",
            Self::Led => "INTEGRATION_TAB_NAME_LIGHTING",
            Self::Action => "INTEGRATION_TAB_NAME_ACTIONS",
        }
    }

    /// GENERAL, then the tab of the integration's SDK.
    pub fn of(sdk: Sdk) -> [Self; 2] {
        match sdk {
            Sdk::Led => [Self::General, Self::Led],
            Sdk::Action => [Self::General, Self::Action],
        }
    }
}

/// Colours offered for colour options (G HUB's CS:GO defaults first).
pub const OPTION_COLORS: [[u8; 3]; 10] = [
    [163, 86, 0],
    [0, 0, 255],
    [255, 255, 255],
    [255, 0, 0],
    [255, 128, 0],
    [255, 215, 0],
    [0, 255, 0],
    [0, 255, 255],
    [128, 0, 255],
    [255, 0, 255],
];

/// What the overlay edits.
pub struct IntegrationOverlay {
    pub guid: String,
    pub tab: IntegrationTab,
    /// Fields of the number and text options: `(fullKey, field)`.
    pub fields: Vec<(String, Entity<InputState>)>,
    /// Folder of a manual installation.
    pub path: Entity<InputState>,
    pub error: Option<SharedString>,
    /// Result of the last installation.
    pub installed: Option<bool>,
}

impl OpenGHubApp {
    /// Reads the integrations from the agent (the tab or the overlay opens).
    pub fn load_integrations(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.agent.clone() else { return };
        cx.spawn(async move |this, cx| {
            let resp = cx.background_spawn(async move { client.request(Verb::Get, "/api/v1/integrations", None) }).await;
            let list = resp.payload.map(|p| int::parse(&p.to_value())).unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                this.integrations = list;
                cx.notify();
            });
        })
        .detach();
    }

    /// Sends an integration write, then reads the list again;
    /// `install`: the result shows in the overlay.
    fn integration_write(&mut self, path: &'static str, payload: Value, install: bool, cx: &mut Context<Self>) {
        let Some(client) = self.agent.clone() else { return };
        cx.spawn(async move |this, cx| {
            let resp = cx
                .background_spawn(async move {
                    let r = client.request(Verb::Set, path, Some(payload));
                    let list = client.request(Verb::Get, "/api/v1/integrations", None);
                    (r, list)
                })
                .await;
            let (r, list) = resp;
            let ok = r.code().is_success();
            if !ok {
                tracing::warn!(%path, code = r.code().as_str(), "integration write refused");
            }
            let list = list.payload.map(|p| int::parse(&p.to_value())).unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                if !list.is_empty() {
                    this.integrations = list;
                }
                if let Some(o) = this.integration_overlay.as_mut() {
                    if install {
                        o.installed = Some(ok);
                    } else if !ok {
                        o.error = Some(t_args("OGH_AGENT_WRITE_FAILED", &[("CODE", r.code().as_str())]));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Opens the overlay of integration `guid`.
    pub fn open_integration(&mut self, guid: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.integrations.iter().find(|i| i.guid == guid) else { return };
        let mut fields = Vec::new();
        for o in i.groups.iter().flat_map(|g| &g.options) {
            let (text, masked) = match &o.value {
                OptValue::Int { value, .. } => (value.to_string(), false),
                OptValue::Text(s) => (s.clone(), o.full_key.ends_with("password")),
                _ => continue,
            };
            let state = cx.new(|cx| InputState::new(window, cx).default_value(text).masked(masked));
            fields.push((o.full_key.clone(), state));
        }
        let path = cx.new(|cx| InputState::new(window, cx).placeholder(t("INTEGRATION_MANUAL_INSTALL_DIALOG_BUTTON_TITLE")));
        self.integration_overlay =
            Some(IntegrationOverlay { guid: guid.to_owned(), tab: IntegrationTab::General, fields, path, error: None, installed: None });
        self.integration_open = true;
        cx.notify();
    }

    fn integration(&self) -> Option<Integration> {
        let o = self.integration_overlay.as_ref()?;
        self.integrations.iter().find(|i| i.guid == o.guid).cloned()
    }

    fn set_integration_enabled(&mut self, guid: &str, sdk: Option<Sdk>, on: bool, cx: &mut Context<Self>) {
        let Some(i) = self.integrations.iter_mut().find(|i| i.guid == guid) else { return };
        match sdk {
            Some(_) => i.sdk_enabled = on,
            None => i.enabled = on,
        }
        let payload = int::enable_payload(i, sdk, on);
        self.integration_write("/api/v1/integration/enable", payload, false, cx);
        cx.notify();
    }

    fn set_integration_option(&mut self, full_key: &str, value: OptValue, cx: &mut Context<Self>) {
        let Some(o) = self.integration_overlay.as_ref() else { return };
        let Some(i) = self.integrations.iter_mut().find(|i| i.guid == o.guid) else { return };
        let Some(opt) = i.option(full_key).cloned() else { return };
        let payload = int::option_payload(i, &opt, &value);
        i.set_option(full_key, value);
        self.integration_write("/api/v1/integration/config_option", payload, false, cx);
        cx.notify();
    }

    /// Sends the number and text fields that changed.
    fn save_integration_fields(&mut self, cx: &mut Context<Self>) {
        let (Some(o), Some(i)) = (self.integration_overlay.as_ref(), self.integration()) else { return };
        let mut changes = Vec::new();
        let mut error = None;
        for (key, field) in &o.fields {
            let Some(opt) = i.option(key) else { continue };
            let text = field.read(cx).value().to_string();
            let value = match &opt.value {
                OptValue::Int { min, max, .. } => match int::parse_int(&text, *min, *max) {
                    Some(v) => OptValue::Int { value: v, min: *min, max: *max },
                    None => {
                        error = Some(t_args("OGH_INTEGRATION_BAD_NUMBER", &[("NAME", &opt.label)]));
                        continue;
                    }
                },
                OptValue::Text(_) => OptValue::Text(text),
                _ => continue,
            };
            if value != opt.value {
                changes.push((key.clone(), value));
            }
        }
        if let Some(o) = self.integration_overlay.as_mut() {
            o.error = error;
        }
        for (key, value) in changes {
            self.set_integration_option(&key, value, cx);
        }
        cx.notify();
    }

    fn install_integration(&mut self, manual: bool, cx: &mut Context<Self>) {
        let (Some(o), Some(i)) = (self.integration_overlay.as_ref(), self.integration()) else { return };
        let path = manual.then(|| o.path.read(cx).value().to_string());
        let payload = int::install_payload(&i, path.as_deref());
        if let Some(o) = self.integration_overlay.as_mut() {
            o.installed = None;
        }
        self.integration_write("/api/v1/integration/install", payload, true, cx);
    }

    /// The INTEGRATIONS tab of the application panel.
    pub fn app_integrations_tab(&mut self, cx: &mut Context<Self>) -> Div {
        let rows = self.integrations.clone().into_iter().map(|i| {
            let guid = i.guid.clone();
            let manage = guid.clone();
            // Two rows: the toggle row (name, description, switch) takes
            // the whole width, the Manage button sits under it.
            div()
                .flex()
                .flex_col()
                .gap(space::SM)
                .p(space::MD)
                .rounded(crate::theme::radius::MD)
                .bg(color::surface())
                .border_1()
                .border_color(color::border())
                .child(toggle_row(
                    SharedString::from(format!("integration-on-{guid}")),
                    t(&i.name),
                    Some(t(&i.description)),
                    i.enabled,
                    cx.listener(move |this, on: &bool, _, cx| this.set_integration_enabled(&guid, None, *on, cx)),
                ))
                .child(div().flex().justify_end().child(button(
                    SharedString::from(format!("integration-manage-{manage}")),
                    t("INTEGRATION_MANAGE"),
                    ButtonKind::Ghost,
                    cx.listener(move |this, _, window, cx| this.open_integration(&manage, window, cx)),
                )))
        });
        let empty = self.integrations.is_empty();
        div()
            .flex()
            .flex_col()
            .gap(space::SM)
            .child(caption(t("APPLICATION_OVERLAY_INTEGRATIONS_TITLE")))
            .child(div().text_size(text_size::SMALL).text_color(color::text_muted()).child(t("APPLICATION_OVERLAY_INTEGRATIONS_TEXT")))
            .when(empty, |d| d.child(div().text_size(text_size::SMALL).text_color(color::text_muted()).child(t("OGH_INTEGRATIONS_NONE"))))
            .children(rows)
    }

    /// G HUB's `INTEGRATION_OVERLAY`.
    pub fn render_integration_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let open = self.integration_open;
        let p = spring("integration-overlay", if open { 1.0 } else { 0.0 }, motion::spring_panel(), window, cx);
        if !open && p < 0.01 {
            return None;
        }
        let i = self.integration()?;
        let tab = self.integration_overlay.as_ref()?.tab;
        let tabs = IntegrationTab::of(i.sdk);
        let index = tabs.iter().position(|x| *x == tab).unwrap_or(0) as f32;
        // The content slides in from the side of the tab chosen.
        let slide = spring("integration-tab", index, motion::spring_control(), window, cx);
        let segments = segmented_spring(
            "integration-tabs",
            tabs.into_iter()
                .map(|x| Segment {
                    label: t(x.label_key()),
                    selected: x == tab,
                    on_click: Box::new(cx.listener(move |this, _, _, cx| {
                        if let Some(o) = this.integration_overlay.as_mut() {
                            o.tab = x;
                        }
                        cx.notify();
                    })),
                })
                .collect(),
            window,
            cx,
        );
        let body = match tab {
            IntegrationTab::General => self.integration_general(&i, cx),
            IntegrationTab::Led | IntegrationTab::Action => self.integration_sdk(&i, cx),
        };
        let error = self.integration_overlay.as_ref().and_then(|o| o.error.clone());
        let (scrim, card) = modal(
            "integration-scrim",
            p.clamp(0.0, 1.0),
            px(560.),
            cx.listener(|this, _, _, cx| {
                this.integration_open = false;
                cx.notify();
            }),
        );
        Some(
            scrim
                .child(
                    card.relative()
                        .top(px((1.0 - p) * 28.0))
                        .child(dialog_title(t(&i.name)))
                        .child(segments)
                        .child(
                            div()
                                .id("integration-body")
                                .relative()
                                .left(px((index - slide) * 48.0))
                                .opacity((1.0 - (index - slide).abs()).clamp(0.0, 1.0))
                                .max_h(px(460.))
                                .overflow_y_scroll()
                                .child(body),
                        )
                        .when_some(error, |d, e| d.child(div().text_size(text_size::SMALL).text_color(color::danger()).child(e)))
                        .child(div().flex().justify_end().child(button(
                            "integration-close",
                            t("BUTTON_CLOSE"),
                            ButtonKind::Ghost,
                            cx.listener(|this, _, _, cx| {
                                this.integration_open = false;
                                cx.notify();
                            }),
                        ))),
                )
                .into_any_element(),
        )
    }

    /// GENERAL: enable, launch options, installation.
    fn integration_general(&mut self, i: &Integration, cx: &mut Context<Self>) -> Div {
        let guid = i.guid.clone();
        let launch = launch_choice(i, cx);
        let mut d = div()
            .flex()
            .flex_col()
            .gap(space::MD)
            .child(div().text_size(text_size::SMALL).text_color(color::text_secondary()).child(t(&i.description)))
            .child(toggle_row(
                "integration-enabled",
                t_args("INTEGRATION_BUTTON_ENABLE_INTEGRATION", &[("INTEGRATION_NAME", &t(&i.name))]),
                None,
                i.enabled,
                cx.listener(move |this, on: &bool, _, cx| this.set_integration_enabled(&guid, None, *on, cx)),
            ))
            .child(section(t("INTEGRATION_LAUNCH_OPTIONS_HEADER")).child(launch));
        if i.has_installation {
            d = d.child(self.integration_install(i, cx));
        }
        if !i.download_message.is_empty() {
            d = d.child(
                div()
                    .text_size(text_size::SMALL)
                    .text_color(color::text_muted())
                    .child(format!("{} {}", t(&i.download_message), i.download_url)),
            );
        }
        d
    }

    /// Installation: the folder found, automatic or manual install.
    fn integration_install(&mut self, i: &Integration, cx: &mut Context<Self>) -> Div {
        let Some(o) = self.integration_overlay.as_ref() else { return div() };
        let found = !i.plugin_path.is_empty();
        let result = o.installed.map(|ok| {
            let (key, tint) = if ok { ("INTEGRATION_INSTALLATION_SUCCESSFUL", color::success()) } else { ("INTEGRATION_INSTALLATION_FAILED", color::danger()) };
            div().text_size(text_size::SMALL).text_color(tint).child(t(key))
        });
        let status = if i.installed { t("INTEGRATION_INSTALLATION_SUCCESSFUL") } else { t("INTEGRATION_STATUS_INACTIVE") };
        section(t("INTEGRATION_INSTALLATION_HEADER"))
            .gap(space::SM)
            .child(div().text_size(text_size::SMALL).text_color(color::text_secondary()).child(status))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(space::XS)
                    .child(caption(t("OGH_INTEGRATION_FOLDER")))
                    .child(
                        div()
                            .text_size(text_size::SMALL)
                            .font_family(crate::fonts::mono_family())
                            .text_color(if found { color::text_secondary() } else { color::text_muted() })
                            .child(if found { SharedString::from(i.plugin_path.clone()) } else { t("OGH_INTEGRATION_FOLDER_NOT_FOUND") }),
                    ),
            )
            .child(div().flex().child(button(
                "integration-auto-install",
                t("INTEGRATION_AUTOMATIC_INSTALL_BUTTON"),
                if found { ButtonKind::Primary } else { ButtonKind::Ghost },
                cx.listener(|this, _, _, cx| this.install_integration(false, cx)),
            )))
            .child(div().text_size(text_size::SMALL).text_color(color::text_muted()).child(t("INTEGRATION_INSTALL_BUTTON_SEPARATOR")))
            .child(text_field(t_args("INTEGRATION_MANUAL_INSTALL_DIALOG_TITLE", &[("APP_NAME", "Counter-Strike")]), &o.path, None, None))
            .child(div().flex().child(button(
                "integration-manual-install",
                t("INTEGRATION_MANUAL_INSTALL_BUTTON"),
                ButtonKind::Ghost,
                cx.listener(|this, _, _, cx| this.install_integration(true, cx)),
            )))
            .child(div().text_size(text_size::SMALL).text_color(color::text_muted()).child(t(&i.installation_message)))
            .children(result)
    }

    /// LED / ACTION: the SDK switch, the actions and the options.
    fn integration_sdk(&mut self, i: &Integration, cx: &mut Context<Self>) -> Div {
        let guid = i.guid.clone();
        let sdk = i.sdk;
        let sdk_name = t(match sdk {
            Sdk::Led => "INTEGRATION_SDK_NAME_LED",
            Sdk::Action => "INTEGRATION_SDK_NAME_ACTIONS",
        });
        let mut d = div().flex().flex_col().gap(space::MD).child(toggle_row(
            "integration-sdk-enabled",
            t_args("INTEGRATION_BUTTON_ENABLE_SDK", &[("SDK_NAME", &sdk_name)]),
            (sdk == Sdk::Led).then(|| t_args("INTEGRATION_SDK_PRIORITY_LIGHTING", &[("INTEGRATION_NAME", &t(&i.name))])),
            i.sdk_enabled,
            cx.listener(move |this, on: &bool, _, cx| this.set_integration_enabled(&guid, Some(sdk), *on, cx)),
        ));
        if !i.actions.is_empty() {
            d = d.child(
                section(t("INTEGRATION_ACTIONS_LIST_HEADER")).child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .text_size(text_size::SMALL)
                        .text_color(color::text_secondary())
                        .children(i.actions.iter().map(|(name, _)| div().child(t(name)))),
                ),
            );
        }
        if i.groups.is_empty() {
            return d.child(div().text_size(text_size::SMALL).text_color(color::text_muted()).child(t("INTEGRATION_NO_OPTIONS")));
        }
        let fields: Vec<(String, Entity<InputState>)> = self.integration_overlay.as_ref().map(|o| o.fields.clone()).unwrap_or_default();
        let mut any_field = false;
        for (gi, g) in i.groups.iter().enumerate() {
            let mut s = section(t(&g.label)).gap(space::SM);
            for (oi, o) in g.options.iter().enumerate() {
                let key = o.full_key.clone();
                s = match &o.value {
                    OptValue::Bool(b) => s.child(toggle_row(
                        SharedString::from(format!("integration-opt-{gi}-{oi}")),
                        t(&o.label),
                        None,
                        *b,
                        cx.listener(move |this, on: &bool, _, cx| this.set_integration_option(&key, OptValue::Bool(*on), cx)),
                    )),
                    OptValue::Color(c) => s.child(
                        div().flex().flex_col().gap(space::XS).child(caption(t(&o.label))).child(color_swatches(
                            &format!("integration-color-{gi}-{oi}"),
                            &OPTION_COLORS,
                            Some(*c),
                            t("DEVICE_ASSIGNMENTS_REMOVE_COLOR"),
                            // "No colour" is black: the zone stays dark.
                            cx.listener(move |this, rgb: &Option<[u8; 3]>, _, cx| {
                                this.set_integration_option(&key, OptValue::Color(rgb.unwrap_or_default()), cx)
                            }),
                        )),
                    ),
                    OptValue::Int { .. } | OptValue::Text(_) => match fields.iter().find(|(k, _)| *k == o.full_key) {
                        Some((_, field)) => {
                            any_field = true;
                            s.child(text_field(t(&o.label), field, None, None))
                        }
                        None => s,
                    },
                };
            }
            d = d.child(s);
        }
        if any_field {
            d = d.child(div().flex().justify_end().child(button(
                "integration-save",
                t("BUTTON_SAVE"),
                ButtonKind::Primary,
                cx.listener(|this, _, _, cx| this.save_integration_fields(cx)),
            )));
        }
        d
    }
}

/// Launch type choice (MANUAL, ON_STARTUP, ON_FOCUS).
fn launch_choice(i: &Integration, cx: &mut Context<OpenGHubApp>) -> Div {
    let segments = int::LAUNCH_TYPES
        .iter()
        .map(|(value, key)| {
            let guid = i.guid.clone();
            let value = *value;
            Segment {
                label: t(key),
                selected: i.launch_type == value,
                on_click: Box::new(cx.listener(move |this, _, _, cx| {
                    if let Some(x) = this.integrations.iter_mut().find(|x| x.guid == guid) {
                        x.launch_type = value.to_owned();
                        let payload = int::launch_payload(x, value);
                        this.integration_write("/api/v1/integration/launch_type", payload, false, cx);
                    }
                    cx.notify();
                })),
            }
        })
        .collect();
    crate::widgets::segmented("integration-launch", segments)
}

#[cfg(test)]
mod tests {
    use super::{IntegrationTab, OPTION_COLORS};
    use crate::integrations::Sdk;

    /// G HUB's tab texts, GENERAL first, then the integration's SDK.
    #[test]
    fn overlay_tabs() {
        assert_eq!(IntegrationTab::of(Sdk::Led), [IntegrationTab::General, IntegrationTab::Led]);
        assert_eq!(IntegrationTab::of(Sdk::Action), [IntegrationTab::General, IntegrationTab::Action]);
        for tab in [IntegrationTab::General, IntegrationTab::Led, IntegrationTab::Action] {
            assert!(crate::i18n::has(tab.label_key()), "{tab:?}");
        }
        for key in [
            "INTEGRATION_MANAGE",
            "INTEGRATION_LAUNCH_OPTIONS_HEADER",
            "INTEGRATION_AUTOMATIC_INSTALL_BUTTON",
            "INTEGRATION_MANUAL_INSTALL_BUTTON",
            "OGH_INTEGRATION_FOLDER",
            "OGH_INTEGRATION_FOLDER_NOT_FOUND",
            "OGH_INTEGRATIONS_NONE",
            "OGH_INTEGRATION_BAD_NUMBER",
        ] {
            assert!(crate::i18n::has(key), "{key}");
        }
        // G HUB's default team colours are offered.
        assert!(OPTION_COLORS.contains(&[163, 86, 0]) && OPTION_COLORS.contains(&[0, 0, 255]));
    }
}
