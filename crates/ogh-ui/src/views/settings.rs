//! Application settings (F-SET-01): general (startup, language, animations,
//! home layout, notifications), my gear (each device's settings) and about.

use gpui_kit::assets::IconName;
use gpui_kit::base::{Presence, Transition};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::agent_sync::ReceiverEntry;
use crate::app::{OpenGHubApp, Route, SettingsTab, Tool};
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
    crate::i18n::ui_case(s)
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

pub(crate) fn card() -> Div {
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

/// F-PAI-01: kind of device the pairing tool pairs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PairKind {
    Mouse,
    Keyboard,
}

impl PairKind {
    pub const ALL: [PairKind; 2] = [PairKind::Mouse, PairKind::Keyboard];

    /// Part of G HUB's `PAIRING_TOOL_*` keys.
    fn key(self) -> &'static str {
        match self {
            PairKind::Mouse => "MOUSE",
            PairKind::Keyboard => "KEYBOARD",
        }
    }

    fn icon(self) -> IconName {
        match self {
            PairKind::Mouse => IconName::Mouse,
            PairKind::Keyboard => IconName::Keyboard,
        }
    }

    /// Kind of devices a receiver takes (anything but a keyboard receiver
    /// is a mouse receiver).
    fn of(receiver: &ReceiverEntry) -> Self {
        if receiver.device_type == "KEYBOARD" { PairKind::Keyboard } else { PairKind::Mouse }
    }
}

/// F-PAI-01: choices made so far in the step-by-step pairing tool.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PairingWizard {
    /// The tool replaces the receiver list.
    pub open: bool,
    pub kind: Option<PairKind>,
    /// Id of the chosen receiver.
    pub receiver: Option<String>,
    /// Pairing was asked of the agent.
    pub launched: bool,
    /// Bumped on every step change, so each step animates in.
    pub transitions: u64,
}

/// Outcome of a pairing attempt, from the agent's `pairingState`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PairingOutcome {
    Searching,
    Success,
    Timeout,
    Failed,
}

impl PairingOutcome {
    pub fn of(state: &str) -> Self {
        match state {
            // Empty until the agent reports the attempt.
            "" | "BEGIN_PAIRING" | "IN_PROGRESS" => PairingOutcome::Searching,
            "SUCCESS" => PairingOutcome::Success,
            "FAILURE_TIMEOUT" => PairingOutcome::Timeout,
            _ => PairingOutcome::Failed,
        }
    }

    fn icon(self) -> IconName {
        match self {
            PairingOutcome::Searching => IconName::LoaderCircle,
            PairingOutcome::Success => IconName::Check,
            PairingOutcome::Timeout | PairingOutcome::Failed => IconName::TriangleAlert,
        }
    }
}

/// The step the pairing tool shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PairingStep {
    Closed,
    DeviceType,
    Receiver(PairKind),
    Instructions { kind: PairKind, receiver: String },
    Progress { kind: PairKind, receiver: String, outcome: PairingOutcome },
}

impl PairingStep {
    /// 1-based position, 0 when closed.
    fn index(&self) -> usize {
        match self {
            PairingStep::Closed => 0,
            PairingStep::DeviceType => 1,
            PairingStep::Receiver(_) => 2,
            PairingStep::Instructions { .. } => 3,
            PairingStep::Progress { .. } => 4,
        }
    }
}

/// Receivers taking devices of `kind`.
fn receivers_for(kind: PairKind, receivers: &[ReceiverEntry]) -> impl Iterator<Item = &ReceiverEntry> {
    receivers.iter().filter(move |r| PairKind::of(r) == kind)
}

/// F-PAI-03: the gesture a receiver's models need to pair (G HUB's
/// `pairingAction`), when they all agree; power cycling otherwise.
fn pairing_action(receiver: &ReceiverEntry) -> &str {
    match receiver.compatible.first().map(|(_, a)| a.as_str()) {
        Some(a) if !a.is_empty() && receiver.compatible.iter().all(|(_, b)| b == a) => a,
        _ => "ACTION_POWER_CYCLE",
    }
}

/// The step to show: a choice that no longer holds (receiver unplugged,
/// or of another kind) sends back to where it is made.
pub fn pairing_step(wizard: &PairingWizard, receivers: &[ReceiverEntry]) -> PairingStep {
    if !wizard.open {
        return PairingStep::Closed;
    }
    let Some(kind) = wizard.kind else {
        return PairingStep::DeviceType;
    };
    let chosen = wizard.receiver.as_deref().and_then(|id| receivers_for(kind, receivers).find(|r| r.id == id));
    let Some(r) = chosen else {
        return PairingStep::Receiver(kind);
    };
    if wizard.launched {
        PairingStep::Progress { kind, receiver: r.id.clone(), outcome: PairingOutcome::of(&r.pairing_state) }
    } else {
        PairingStep::Instructions { kind, receiver: r.id.clone() }
    }
}

/// The choices one step before `step` (closing from the first one).
pub fn pairing_back(wizard: &PairingWizard, step: &PairingStep) -> PairingWizard {
    let w = wizard.clone();
    match step {
        PairingStep::Closed | PairingStep::DeviceType => PairingWizard { transitions: w.transitions, ..Default::default() },
        PairingStep::Receiver(_) => PairingWizard { kind: None, receiver: None, launched: false, ..w },
        PairingStep::Instructions { .. } => PairingWizard { receiver: None, launched: false, ..w },
        PairingStep::Progress { .. } => PairingWizard { launched: false, ..w },
    }
}

fn muted(text: SharedString) -> Div {
    div().text_size(text_size::SMALL).text_color(color::text_muted()).child(text)
}

fn step_title(text: SharedString) -> Div {
    div().text_size(text_size::BODY).font_weight(FontWeight::MEDIUM).child(text)
}

/// Position in the pairing tool: four dots, the current one wide.
fn step_dots(current: usize) -> Div {
    div().flex().items_center().gap(px(6.)).children((1..=4).map(|i| {
        div()
            .h(px(6.))
            .w(px(if i == current { 18. } else { 6. }))
            .rounded(radius::PILL)
            .bg(if i <= current { color::accent() } else { color::border_strong() })
    }))
}

/// A selectable tile: icon, title and a muted line.
fn choice_tile(id: ElementId, glyph: IconName, title: SharedString, subtitle: SharedString, enabled: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(space::MD)
        .px(space::LG)
        .py(space::MD)
        .rounded(radius::MD)
        .border_1()
        .border_color(color::border())
        .bg(color::bg_raised())
        .when(enabled, |d| {
            d.cursor_pointer()
                .focus_ring()
                .hover(|s| s.border_color(color::border_strong()).bg(color::surface_2()))
        })
        .when(!enabled, |d| d.opacity(0.5))
        .child(icon(glyph, px(22.), if enabled { color::accent() } else { color::text_muted() }))
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(div().text_size(text_size::BODY).font_weight(FontWeight::MEDIUM).child(title))
                .child(muted(subtitle)),
        )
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
                    .font_weight(FontWeight::MEDIUM)
                    .child(t("SETTINGS")),
            )
            .children(
                SettingsTab::ALL
                    .into_iter()
                    .enumerate()
                    .map(|(i, tab)| {
                        let active = tab == current;
                        let tint = if active { color::text() } else { color::text_secondary() };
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
            SettingsTab::MyGear => self.settings_my_gear(window, cx),
            SettingsTab::About => div().flex().flex_col().gap(space::LG).child(self.settings_about(cx)).child(self.settings_updates(cx)),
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
    fn settings_my_gear(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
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
                    let Some((_, tool)) = this.store.device(&id).and_then(my_gear_target) else { return };
                    this.open_device(id.clone(), cx);
                    if let Some(ui) = this.device_ui_mut(&id) {
                        ui.tool = Some(tool);
                        ui.last_tool = tool;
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
                .when(connected.is_some(), |r| {
                    // Live status: a small dot and quiet text, not a badge.
                    r.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_size(text_size::CAPTION)
                            .text_color(color::text_secondary())
                            .child(div().size(px(6.)).rounded(px(3.)).bg(color::success()))
                            .child(t("OGH_KNOWN_CONNECTED")),
                    )
                })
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
            .when(!self.receivers.is_empty(), |d| d.child(self.settings_pairing(window, cx)))
            .when(!known.is_empty(), |d| d.child(card().child(caption(t("OGH_KNOWN_DEVICES"))).children(known)))
    }

    /// F-PAI-01/04: each receiver and its paired devices (unpair with
    /// confirmation); "begin pairing" turns the card into the step-by-step
    /// pairing tool (device type, receiver, instructions, progress).
    fn settings_pairing(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let step = pairing_step(&self.pairing_wizard, &self.receivers);
        let header = div()
            .flex()
            .items_center()
            .gap(space::MD)
            .child(div().flex_1().child(caption(t("PAIRING_TOOL_TITLE_DEVICE_SELECT"))))
            .when(step == PairingStep::Closed, |d| {
                d.child(button(
                    "pairing-begin",
                    t("PAIRING_TOOL_BEGIN_PAIRING"),
                    ButtonKind::Primary,
                    cx.listener(|this, _, _, cx| {
                        let next = PairingWizard { open: true, ..Default::default() };
                        this.pairing_go(next, cx);
                    }),
                ))
            })
            .when(step != PairingStep::Closed, |d| d.child(step_dots(step.index())));
        if step == PairingStep::Closed {
            return card().child(header).children(self.pairing_receiver_list(cx));
        }
        // Each step slides in and fades (a fresh key per transition).
        let p = Presence::new(SharedString::from(format!("pairing-step-{}", self.pairing_wizard.transitions)), true)
            .transition(Transition::new(motion::OVERLAY))
            .sample(window, cx)
            .progress;
        let body = match step.clone() {
            PairingStep::Closed | PairingStep::DeviceType => self.pairing_kind_step(cx),
            PairingStep::Receiver(kind) => self.pairing_receiver_step(kind, cx),
            PairingStep::Instructions { kind, receiver } => self.pairing_instructions_step(kind, &receiver, cx),
            PairingStep::Progress { kind, receiver, outcome } => self.pairing_progress_step(kind, &receiver, outcome, cx),
        };
        // Back (cancel on the first step), except once paired.
        let show_back = !matches!(step, PairingStep::Progress { outcome: PairingOutcome::Success, .. });
        let back_label = if step == PairingStep::DeviceType { t("BUTTON_CANCEL") } else { t("BACK") };
        let back_step = step.clone();
        card().child(header).child(
            div()
                .ml(px((1.0 - p) * 16.0))
                .opacity(p)
                .flex()
                .flex_col()
                .gap(space::MD)
                .child(body)
                .when(show_back, |d| {
                    d.child(
                        div().flex().child(button(
                            "pairing-back",
                            back_label,
                            ButtonKind::Ghost,
                            cx.listener(move |this, _, _, cx| {
                                // Leaving a search cancels it on the receiver.
                                if let PairingStep::Progress { .. } = &back_step {
                                    if let Some(rid) = this.pairing_wizard.receiver.clone() {
                                        this.agent_call(
                                            ogh_protocol::Verb::Remove,
                                            "/receivers/pair",
                                            serde_json::json!({ "receiverId": rid }),
                                            cx,
                                        );
                                    }
                                }
                                let next = pairing_back(&this.pairing_wizard, &back_step);
                                this.pairing_go(next, cx);
                            }),
                        )),
                    )
                }),
        )
    }

    /// Moves the pairing tool to `next`, animating the new step.
    fn pairing_go(&mut self, next: PairingWizard, cx: &mut Context<Self>) {
        let transitions = self.pairing_wizard.transitions.wrapping_add(1);
        self.pairing_wizard = PairingWizard { transitions, ..next };
        cx.notify();
    }

    /// Starts (or restarts) pairing on `receiver` and shows its progress.
    fn launch_pairing(&mut self, receiver: String, cx: &mut Context<Self>) {
        if let Some(r) = self.receivers.iter_mut().find(|r| r.id == receiver) {
            r.pairing_state = "BEGIN_PAIRING".into();
        }
        self.agent_calls(
            vec![(
                ogh_protocol::Verb::Set,
                "/receivers/pair".into(),
                serde_json::json!({ "receiverId": receiver, "method": 1 }),
            )],
            cx,
        );
        let next = PairingWizard { launched: true, ..self.pairing_wizard.clone() };
        self.pairing_go(next, cx);
    }

    /// Receivers with their paired devices, when the pairing tool is closed.
    fn pairing_receiver_list(&mut self, cx: &mut Context<Self>) -> Vec<Div> {
        let receivers = self.receivers.clone();
        receivers
            .into_iter()
            .enumerate()
            .map(|(ri, r)| {
                let kind = PairKind::of(&r);
                let compatible_names = r.compatible.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(", ");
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
                        .child(icon(kind.icon(), px(18.), color::text_muted()))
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
                div()
                    .flex()
                    .flex_col()
                    .gap(space::SM)
                    .child(div().text_size(text_size::BODY).font_weight(FontWeight::MEDIUM).child(r.display_name.clone()))
                    .when(r.paired_devices.is_empty(), |d| d.child(muted(t("PAIRING_TOOL_RECEIVER_STATE_NO_DEVICE_PAIRED"))))
                    .children(rows)
                    .when(!compatible_names.is_empty(), |d| {
                        d.child(
                            div()
                                .text_size(text_size::CAPTION)
                                .text_color(color::text_muted())
                                .child(SharedString::from(format!("{} {compatible_names}", t("OGH_PAIRING_COMPATIBLE")))),
                        )
                    })
            })
            .collect()
    }

    /// Step 1: mouse or keyboard (a kind without a receiver is disabled).
    fn pairing_kind_step(&mut self, cx: &mut Context<Self>) -> Div {
        let tiles = PairKind::ALL.into_iter().enumerate().map(|(i, kind)| {
            let available = receivers_for(kind, &self.receivers).next().is_some();
            let subtitle = if available {
                t(&format!("PAIRING_TOOL_PAIR_{}_RECEIVER", kind.key()))
            } else {
                t(&format!("PAIRING_TOOL_NO_{}_RECEIVER_CONNECTED", kind.key()))
            };
            choice_tile(ElementId::NamedInteger("pairing-kind".into(), i as u64), kind.icon(), t(&format!("PAIRING_TOOL_PAIR_{}", kind.key())), subtitle, available)
                .flex_1()
                .when(available, |d| {
                    d.on_click(cx.listener(move |this, _, _, cx| {
                        let next = PairingWizard { kind: Some(kind), ..this.pairing_wizard.clone() };
                        this.pairing_go(next, cx);
                    }))
                })
        });
        div().flex().gap(space::MD).children(tiles)
    }

    /// Step 2: the receivers of the chosen kind.
    fn pairing_receiver_step(&mut self, kind: PairKind, cx: &mut Context<Self>) -> Div {
        let receivers: Vec<_> = receivers_for(kind, &self.receivers).cloned().collect();
        let empty = receivers.is_empty();
        let tiles = receivers.into_iter().enumerate().map(|(i, r)| {
            let state = if r.paired_devices.is_empty() {
                t(&format!("PAIRING_TOOL_RECEIVER_STATE_NO_{}_PAIRED", kind.key()))
            } else {
                t("PAIRING_TOOL_RECEIVER_STATE_PAIRED")
            };
            let names = r.compatible.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(", ");
            let subtitle: SharedString = if names.is_empty() {
                state
            } else {
                format!("{state} · {} {names}", t("OGH_PAIRING_COMPATIBLE")).into()
            };
            let rid = r.id.clone();
            choice_tile(ElementId::NamedInteger("pairing-receiver".into(), i as u64), IconName::Usb, r.display_name.clone().into(), subtitle, true)
                .on_click(cx.listener(move |this, _, _, cx| {
                    let next = PairingWizard { receiver: Some(rid.clone()), ..this.pairing_wizard.clone() };
                    this.pairing_go(next, cx);
                }))
        });
        div()
            .flex()
            .flex_col()
            .gap(space::SM)
            .child(step_title(t("PAIRING_TOOL_TITLE_RECEIVER_SELECT")))
            .when(empty, |d| d.child(muted(t(&format!("PAIRING_TOOL_NO_{}_RECEIVER_CONNECTED", kind.key())))))
            .children(tiles)
    }

    /// Step 3: the gesture the receiver's models need, then "pair".
    fn pairing_instructions_step(&mut self, kind: PairKind, receiver: &str, cx: &mut Context<Self>) -> Div {
        let r = self.receivers.iter().find(|r| r.id == receiver);
        let action = r.map_or("ACTION_POWER_CYCLE", pairing_action);
        let name = r.map(|r| r.display_name.clone()).unwrap_or_default();
        let rid = receiver.to_owned();
        div()
            .flex()
            .flex_col()
            .gap(space::SM)
            .child(step_title(t(&format!("PAIRING_TOOL_PAIRING_{}_ENABLE", kind.key()))))
            .child(muted(name.into()))
            .child(div().text_size(text_size::BODY).child(t(&format!("PAIRING_TOOL_MESSAGE_INSTRUCTIONS_{}_{action}", kind.key()))))
            .child(div().flex().child(button(
                "pairing-launch",
                t("PAIRING_TOOL_PAIR"),
                ButtonKind::Primary,
                cx.listener(move |this, _, _, cx| this.launch_pairing(rid.clone(), cx)),
            )))
    }

    /// Step 4: searching, then the outcome (done, or try again).
    fn pairing_progress_step(&mut self, kind: PairKind, receiver: &str, outcome: PairingOutcome, cx: &mut Context<Self>) -> Div {
        let action = self.receivers.iter().find(|r| r.id == receiver).map_or("ACTION_POWER_CYCLE", pairing_action);
        let (title, message, tint): (SharedString, Option<SharedString>, Hsla) = match outcome {
            PairingOutcome::Searching => (
                t(&format!("PAIRING_TOOL_RECEIVER_STATE_SEARCHING_FOR_{}", kind.key())),
                Some(t(&format!("PAIRING_TOOL_MESSAGE_INSTRUCTIONS_{}_{action}", kind.key()))),
                color::accent(),
            ),
            PairingOutcome::Success => (t("PAIRING_TOOL_PAIRING_SUCCESS"), None, color::success()),
            PairingOutcome::Timeout => (
                t("PAIRING_TOOL_PAIRING_FAIL_INCOMPATIBLE"),
                Some(t(&format!("PAIRING_TOOL_MESSAGE_DEVICE_TIMEOUT_{}_WARNING", kind.key()))),
                color::warning(),
            ),
            PairingOutcome::Failed => (
                t("PAIRING_TOOL_PAIRING_FAIL_INCOMPATIBLE"),
                Some(t("PAIRING_TOOL_MESSAGE_TOOLTIP_TRY_FIRMWARE_UPDATE")),
                color::warning(),
            ),
        };
        let rid = receiver.to_owned();
        let action_button = match outcome {
            PairingOutcome::Searching => None,
            PairingOutcome::Success => Some(button(
                "pairing-done",
                t("PAIRING_TOOL_PAIRING_DONE"),
                ButtonKind::Primary,
                cx.listener(|this, _, _, cx| {
                    this.pairing_go(PairingWizard::default(), cx);
                    this.refresh_later(std::time::Duration::from_millis(400), cx);
                }),
            )),
            PairingOutcome::Timeout | PairingOutcome::Failed => Some(button(
                "pairing-retry",
                t("OGH_PAIRING_RETRY"),
                ButtonKind::Primary,
                cx.listener(move |this, _, _, cx| this.launch_pairing(rid.clone(), cx)),
            )),
        };
        div()
            .flex()
            .flex_col()
            .gap(space::SM)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::SM)
                    .child(icon(outcome.icon(), px(18.), tint))
                    .child(step_title(title).text_color(tint)),
            )
            .when_some(message, |d, m| d.child(div().text_size(text_size::BODY).child(m)))
            .when_some(action_button, |d, b| d.child(div().flex().child(b)))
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
                .border_color(if active { color::border_strong() } else { color::border() })
                .bg(if active { color::accent_soft() } else { color::bg_raised() })
                .text_color(if active { color::text() } else { color::text_secondary() })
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
            .child(self.settings_illumination(cx))
            .child(self.settings_persistent(cx))
            .child(self.settings_notifications(cx))
            .child(card().child(section(t("SETTINGS_LANGUAGE_HEADER")).child(languages)))
            .child(self.settings_config(cx))
            .child(self.settings_maintenance(cx))
            .child(self.settings_logging(cx))
            .child(self.settings_support(cx))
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
            // F-ONG-05: G HUB's feature tours.
            .child(card().child(caption(t("OGH_FEATURE_TOURS"))).child(div().flex().flex_wrap().gap(space::SM).children(
                crate::views::feature_tour::TOURS.into_iter().map(|(feature, key)| {
                    button(
                        ElementId::Name(format!("tour-{feature}").into()),
                        crate::views::feature_tour::replay_label(key),
                        ButtonKind::Ghost,
                        cx.listener(move |this, _, _, cx| this.open_feature_tour(feature, cx)),
                    )
                }),
            )))
    }

    /// F-LGT-20: G HUB's `#allow-illumination-toggle` (games and
    /// applications may drive the lighting, `allowLedSdk`), off and
    /// disabled while Windows Dynamic Lighting drives a device (G HUB's
    /// `checked: allowLedSdk && !windowsLighting`).
    fn settings_illumination(&mut self, cx: &mut Context<Self>) -> Div {
        let wdl = !self.windows_lighting.is_empty();
        let description = if wdl { "APPLICATION_SETTINGS_ALLOW_ILLUMINATION_WDL_DISABLED_TOOLTIP" } else { "OGH_LED_SDK_NOTE" };
        card().child(caption(t("SETTINGS_ILLUMINATION"))).child(toggle_row(
            "allow-illumination-toggle",
            t("APPLICATION_SETTINGS_LIGHTING_ALLOW_ILLUMINATION"),
            Some(t(description)),
            self.led_sdk && !wdl,
            cx.listener(move |this, checked: &bool, _, cx| {
                if wdl {
                    return;
                }
                this.led_sdk = *checked;
                this.agent_call(
                    ogh_protocol::Verb::Set,
                    "/integration_manager/settings/led_sdk_enabled",
                    serde_json::json!({ "allowLedSdk": *checked }),
                    cx,
                );
                cx.notify();
            }),
        ))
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

    /// Support: one click writes a report (logs, devices, refused requests)
    /// and shows it in the file manager; « report a problem » also opens a
    /// pre-filled issue with a text summary (the person reviews it and
    /// attaches the archive; nothing is sent without them).
    fn settings_support(&mut self, cx: &mut Context<Self>) -> Div {
        let busy = self.report_busy;
        card()
            .child(caption(t("OGH_SUPPORT_TITLE")))
            .child(div().text_size(text_size::SMALL).text_color(color::text_secondary()).child(t("OGH_SUPPORT_TEXT")))
            .child(
                div()
                    .flex()
                    .gap(space::SM)
                    .child(crate::widgets::button_busy(
                        "support-report",
                        t("OGH_SUPPORT_REPORT"),
                        ButtonKind::Ghost,
                        busy,
                        cx.listener(|this, _, _, cx| this.write_report(false, cx)),
                    ))
                    .child(crate::widgets::button_busy(
                        "support-issue",
                        t("OGH_SUPPORT_ISSUE"),
                        ButtonKind::Ghost,
                        busy,
                        cx.listener(|this, _, _, cx| this.write_report(true, cx)),
                    )),
            )
    }

    fn write_report(&mut self, issue: bool, cx: &mut Context<Self>) {
        let Some(client) = self.agent.clone() else { return };
        self.report_busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (resp, diag) = cx
                .background_spawn(async move {
                    let body = serde_json::json!({ "action": "SAVE", "agentLogsArchivePath": "", "agentLogsPaths": [] });
                    let resp = client.request(ogh_protocol::Verb::Set, "/logging/ghub_backend/trigger", Some(body));
                    let diag = client.get("/agent/diagnostics").payload.map(|p| p.to_value()).unwrap_or_default();
                    (resp, diag)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.report_busy = false;
                if !resp.code().is_success() {
                    this.push_toast(crate::app::write_failed_resp(&resp), crate::app::NoticeKind::Warning, cx);
                    cx.notify();
                    return;
                }
                let path = resp
                    .payload
                    .map(|p| p.to_value())
                    .and_then(|v| v["agentLogsArchivePath"].as_str().map(str::to_owned))
                    .unwrap_or_default();
                let file = std::path::PathBuf::from(&path);
                if let Some(dir) = file.parent() {
                    let _ = crate::crash::open_folder(dir);
                }
                this.push_toast(
                    crate::i18n::t_args("OGH_SUPPORT_DONE", &[("PATH", &path)]),
                    crate::app::NoticeKind::Success,
                    cx,
                );
                if issue {
                    cx.open_url(&issue_url(&diag));
                }
                cx.notify();
            });
        })
        .detach();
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
                    this.push_toast(crate::app::write_failed_resp(&resp), crate::app::NoticeKind::Warning, cx);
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
                .border_color(if active { color::border_strong() } else { color::border() })
                .bg(if active { color::accent_soft() } else { color::bg_raised() })
                .text_color(if active { color::text() } else { color::text_secondary() })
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

    /// F-UPD-07: repair / reset of the configuration, both confirmed.
    fn settings_maintenance(&mut self, cx: &mut Context<Self>) -> Div {
        let connected = self.agent.is_some();
        card().child(
            section(t("OGH_MAINTENANCE_HEADER"))
                .child(
                    div()
                        .text_size(text_size::SMALL)
                        .text_color(color::text_secondary())
                        .child(t("OGH_MAINTENANCE_DESCRIPTION")),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(space::SM)
                        .child(button(
                            "config-repair",
                            t("OGH_REPAIR"),
                            ButtonKind::Ghost,
                            cx.listener(|this, _, _, cx| {
                                this.ask_confirm_as(
                                    t("OGH_REPAIR_TITLE"),
                                    t("OGH_REPAIR_MESSAGE"),
                                    t("OGH_REPAIR"),
                                    crate::app::ConfirmAction::RepairConfiguration,
                                    cx,
                                )
                            }),
                        ))
                        .child(button(
                            "config-reset",
                            t("OGH_RESET_CONFIG"),
                            ButtonKind::Ghost,
                            cx.listener(|this, _, _, cx| {
                                this.ask_confirm_as(
                                    t("OGH_RESET_TITLE"),
                                    t("OGH_RESET_MESSAGE"),
                                    t("OGH_RESET_CONFIG").trim_end_matches('…').to_owned().into(),
                                    crate::app::ConfirmAction::ResetConfiguration,
                                    cx,
                                )
                            }),
                        ))
                        .when(!connected, |d| d.opacity(0.5)),
                ),
        )
    }

    /// F-UPD-08: diagnostics of the debug block, and the log level.
    fn settings_debug(&mut self, cx: &mut Context<Self>) -> Div {
        use crate::app::LoggingState;
        let rows = crate::maintenance::debug_rows(
            self.diagnostics.as_ref(),
            self.store.devices.len(),
            crate::maintenance::process_memory_bytes(),
        );
        let detailed = matches!(self.logging, LoggingState::Enabled | LoggingState::Archiving);
        card()
            .child(caption(t("APPLICATION_SETTINGS_DEBUG_MODE")))
            .children(rows.into_iter().map(|(key, value)| {
                div()
                    .flex()
                    .gap(space::LG)
                    .text_size(text_size::SMALL)
                    .child(div().w(px(200.)).flex_none().text_color(color::text_muted()).child(t(key)))
                    .child(div().flex_1().min_w(px(0.)).text_color(color::text_secondary()).child(value))
            }))
            .child(toggle_row(
                "debug-detailed-logs",
                t("OGH_DEBUG_DETAILED_LOGS"),
                None,
                detailed,
                cx.listener(|this, checked: &bool, _, cx| this.set_detailed_logging(*checked, cx)),
            ))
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

    fn settings_about(&mut self, cx: &mut Context<Self>) -> Div {
        let links = about_links().into_iter().enumerate().map(|(i, link)| {
            let url = link.url.clone();
            crate::widgets::ghost_button(ElementId::NamedInteger("about-link".into(), i as u64), t(link.label_key), move |_, _, cx| {
                cx.open_url(&url)
            })
        });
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
                                    .font_weight(FontWeight::MEDIUM)
                                    .child("Open G HUB"),
                            )
                            // F-UPD-08: Shift+click opens the debug block.
                            .child(
                                div()
                                    .id("about-version")
                                    .text_size(text_size::SMALL)
                                    .text_color(color::text_muted())
                                    .on_click(cx.listener(|this, ev: &ClickEvent, _, cx| {
                                        this.version_clicked(ev.modifiers().shift, cx)
                                    }))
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
            .child(div().flex().flex_wrap().gap(space::SM).children(links))
            .when(self.debug_open, |d| d.child(self.settings_debug(cx)))
    }
}

/// F-SET-09: where a click on a "My gear" row leads: the device page
/// (`device/<id>`) on its settings tool; nothing for an inactive device.
pub fn my_gear_target(device: &crate::mock::Device) -> Option<(Route, Tool)> {
    device.is_ready().then(|| (Route::Device(device.id.clone()), Tool::Settings))
}

/// A link of the About tab, opened in the default browser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AboutLink {
    pub label_key: &'static str,
    pub url: String,
}

/// F-SET-08: links of the About tab: source code, license and third-party
/// notices (public pages only, nothing is sent).
pub fn about_links() -> Vec<AboutLink> {
    let repo = env!("CARGO_PKG_REPOSITORY");
    vec![
        AboutLink { label_key: "OGH_ABOUT_SOURCE", url: repo.to_string() },
        AboutLink { label_key: "OGH_ABOUT_LICENSE_LINK", url: "https://www.apache.org/licenses/LICENSE-2.0".to_string() },
        AboutLink { label_key: "OGH_ABOUT_LUCIDE_LICENSE", url: "https://lucide.dev/license".to_string() },
    ]
}

/// New-issue URL of the project, pre-filled with the diagnostics summary
/// (version, system, devices, last refused requests).
pub fn issue_url(diag: &serde_json::Value) -> String {
    let list = |key: &str| {
        diag[key]
            .as_array()
            .map(|a| a.iter().filter_map(|v| v.as_str()).map(|s| format!("- {s}\n")).collect::<String>())
            .unwrap_or_default()
    };
    let body = format!(
        "**What happened**\n\n\n**Steps**\n\n\n---\nOpen G HUB {} on {}\n\nDevices:\n{}\nLast refused requests:\n```\n{}```\n\n_Attach the report archive (OpenGHUB-logs-*.zip) created next to this window._\n",
        diag["version"].as_str().unwrap_or("?"),
        diag["os"].as_str().unwrap_or("?"),
        list("devices"),
        list("recentErrors").replace("- ", ""),
    );
    let enc = |s: &str| {
        s.bytes()
            .map(|b| match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
                _ => format!("%{b:02X}"),
            })
            .collect::<String>()
    };
    // GitHub refuses very long URLs: the summary is cut (the archive has
    // it all), on a character boundary before encoding.
    let body: String = body.chars().take(2500).collect();
    let body = enc(&body);
    format!("https://github.com/yannbirba/openghub/issues/new?title={}&body={body}", enc("Problem report"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn issue_url_is_prefilled_and_encoded() {
        let diag = serde_json::json!({"version": "0.3.4", "os": "windows x86_64",
            "devices": ["G502 X PLUS (g502_x_plus, pid 4099, wireless, firmware 1.2)"],
            "recentErrors": ["1 Set /onboard RUNTIME_ERROR device refused"]});
        let url = super::issue_url(&diag);
        assert!(url.starts_with("https://github.com/yannbirba/openghub/issues/new?title=Problem%20report&body="));
        assert!(url.contains("G502%20X%20PLUS") && url.contains("RUNTIME_ERROR") && !url.contains(' '));
    }

    use super::{
        AboutLink, PairKind, PairingOutcome, PairingStep, PairingWizard, ReceiverEntry, Route, SettingsTab, Tool,
        about_links, my_gear_target, pairing_action, pairing_back, pairing_step, sentence_case,
    };
    use crate::mock::MockStore;

    /// F-SET-09: a ready device opens on `device/<id>` with its settings
    /// tool; an inactive one does not open.
    #[test]
    fn my_gear_click_opens_device_settings() {
        let mut d = MockStore::new("en-US".into()).devices.remove(0);
        d.id = "dev42".into();
        assert_eq!(my_gear_target(&d), Some((Route::Device("dev42".into()), Tool::Settings)));
        d.state = "ACTIVE".into();
        assert_eq!(my_gear_target(&d), Some((Route::Device("dev42".into()), Tool::Settings)));
        d.state = "NOT_CONNECTED".into();
        assert_eq!(my_gear_target(&d), None);
    }

    /// F-SET-08: source code, license and third-party license links, each
    /// with a translated label and a public https URL.
    #[test]
    fn about_tab_links() {
        let links = about_links();
        let keys: Vec<_> = links.iter().map(|l| l.label_key).collect();
        assert_eq!(keys, ["OGH_ABOUT_SOURCE", "OGH_ABOUT_LICENSE_LINK", "OGH_ABOUT_LUCIDE_LICENSE"]);
        assert_eq!(links[0], AboutLink { label_key: "OGH_ABOUT_SOURCE", url: "https://github.com/YannBirba/openghub".into() });
        assert!(links[1].url.contains("LICENSE-2.0"));
        for link in &links {
            assert!(link.url.starts_with("https://"), "{}", link.url);
            assert_ne!(crate::i18n::t(link.label_key).as_ref(), link.label_key);
        }
    }

    fn receiver(id: &str, kind: &str, state: &str) -> ReceiverEntry {
        ReceiverEntry { id: id.into(), device_type: kind.into(), pairing_state: state.into(), ..Default::default() }
    }

    /// F-PAI-01: device type, receiver of that type, instructions, then the
    /// outcome; going back undoes one choice at a time.
    #[test]
    fn pairing_steps() {
        let receivers = [receiver("m", "MOUSE", ""), receiver("k", "KEYBOARD", "FAILURE_TIMEOUT")];
        let mut w = PairingWizard::default();
        assert_eq!(pairing_step(&w, &receivers), PairingStep::Closed);
        w.open = true;
        assert_eq!(pairing_step(&w, &receivers), PairingStep::DeviceType);
        w.kind = Some(PairKind::Mouse);
        assert_eq!(pairing_step(&w, &receivers), PairingStep::Receiver(PairKind::Mouse));
        // A keyboard receiver does not take a mouse.
        w.receiver = Some("k".into());
        assert_eq!(pairing_step(&w, &receivers), PairingStep::Receiver(PairKind::Mouse));
        w.receiver = Some("m".into());
        let instructions = PairingStep::Instructions { kind: PairKind::Mouse, receiver: "m".into() };
        assert_eq!(pairing_step(&w, &receivers), instructions);
        w.launched = true;
        let progress = pairing_step(&w, &receivers);
        assert_eq!(progress, PairingStep::Progress { kind: PairKind::Mouse, receiver: "m".into(), outcome: PairingOutcome::Searching });
        // Unplugged receiver: back to the receiver choice.
        assert_eq!(pairing_step(&w, &receivers[1..]), PairingStep::Receiver(PairKind::Mouse));

        let back = pairing_back(&w, &progress);
        assert_eq!(pairing_step(&back, &receivers), instructions);
        let back = pairing_back(&back, &instructions);
        assert_eq!(pairing_step(&back, &receivers), PairingStep::Receiver(PairKind::Mouse));
        let back = pairing_back(&back, &PairingStep::Receiver(PairKind::Mouse));
        assert_eq!(pairing_step(&back, &receivers), PairingStep::DeviceType);
        let back = pairing_back(&back, &PairingStep::DeviceType);
        assert_eq!(pairing_step(&back, &receivers), PairingStep::Closed);
    }

    #[test]
    fn pairing_outcomes_and_actions() {
        assert_eq!(PairingOutcome::of("BEGIN_PAIRING"), PairingOutcome::Searching);
        assert_eq!(PairingOutcome::of("IN_PROGRESS"), PairingOutcome::Searching);
        assert_eq!(PairingOutcome::of("SUCCESS"), PairingOutcome::Success);
        assert_eq!(PairingOutcome::of("FAILURE_TIMEOUT"), PairingOutcome::Timeout);
        assert_eq!(PairingOutcome::of("FAILURE_INCOMPATIBLE"), PairingOutcome::Failed);
        assert_eq!(PairingOutcome::of("FAILURE_UNKNOWN"), PairingOutcome::Failed);

        let mut r = receiver("m", "MOUSE", "");
        assert_eq!(pairing_action(&r), "ACTION_POWER_CYCLE");
        r.compatible = vec![("A".into(), "ACTION_LONG_PRESS_LIGHTSPEED".into()), ("B".into(), "ACTION_LONG_PRESS_LIGHTSPEED".into())];
        assert_eq!(pairing_action(&r), "ACTION_LONG_PRESS_LIGHTSPEED");
        r.compatible.push(("C".into(), "ACTION_LONG_PRESS_CONNECTIVITY".into()));
        assert_eq!(pairing_action(&r), "ACTION_POWER_CYCLE");
    }

    /// F-SET-01: General, My gear, About (no cloud updates, no analytics).
    #[test]
    fn settings_tabs_and_labels() {
        assert_eq!(SettingsTab::ALL, [SettingsTab::General, SettingsTab::MyGear, SettingsTab::About]);
        assert_eq!(sentence_case("MON ÉQUIPEMENT").as_ref(), "Mon équipement");
        assert_eq!(sentence_case("我的装备").as_ref(), "我的装备");
        assert_eq!(sentence_case("").as_ref(), "");
    }
}
