//! Assignments panel: pick a button (or drag a card onto it), choose the
//! layer (default / G-Shift, M-state), restore a button's default.

use gpui_kit::assets::IconName;
use gpui_kit::prelude::*;
use gpui_kit::*;
use gpui_kit::component::input::{Input, InputEvent, InputState};

use crate::app::{NoticeKind, OpenGHubApp};
use crate::i18n::{t, t_args};
use crate::mock::{CardCategory, Device, Layer};
use crate::theme::{color, elevation, motion, radius, space, text_size};
use crate::widgets::{ButtonKind, Segment, button, icon, segmented_spring};
use crate::widgets::FocusRing;

/// Payload of a card being dragged onto a slot marker.
#[derive(Clone)]
pub struct DraggedCard {
    pub card_id: String,
    pub name: SharedString,
}

impl Render for DraggedCard {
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
            .shadow(elevation())
            .font_family(crate::fonts::ui_family())
            .text_size(text_size::SMALL)
            .font_weight(FontWeight::MEDIUM)
            .text_color(color::text())
            .child(icon(IconName::GripVertical, px(14.), color::accent()))
            .child(self.name.clone())
    }
}

fn category_icon(c: CardCategory) -> IconName {
    match c {
        CardCategory::Commands => IconName::Command,
        CardCategory::Keys => IconName::Keyboard,
        CardCategory::Actions => IconName::Zap,
        CardCategory::Macros => IconName::ListOrdered,
        CardCategory::System => IconName::MousePointerClick,
    }
}

impl OpenGHubApp {
    /// `SET /assignment` on the active profile (empty card = default).
    /// Macros are still local-only, so their assignments are not sent.
    pub fn push_assignment(&mut self, slot_id: String, card_id: String, cx: &mut Context<Self>) {
        let profile = self.store.active_profile.clone();
        self.agent_call(
            ogh_protocol::Verb::Set,
            "/assignment",
            serde_json::json!({ "profileId": profile, "slotId": slot_id, "cardId": card_id }),
            cx,
        );
    }

    /// Creates the card search field on first use.
    fn ensure_card_search(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        if let Some(input) = &self.card_search {
            return input.clone();
        }
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(t("OGH_CARD_SEARCH")));
        self.subscriptions.push(cx.subscribe_in(&input, window, |this, state, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Change) {
                this.card_query = state.read(cx).value().to_string();
                cx.notify();
            }
        }));
        self.card_search = Some(input.clone());
        input
    }

    /// `card_id` with the Keys tab modifiers added when it is a plain key
    /// (`F5` + Ctrl → the `Ctrl + F5` card, registered for display).
    fn with_key_mods(&mut self, card_id: &str) -> String {
        use ogh_model::card_id::{BuiltinCardId, BuiltinCategory};
        let Some(b) = BuiltinCardId::decode(card_id) else {
            return card_id.to_owned();
        };
        if b.category != BuiltinCategory::Keystroke || b.modifiers != 0 || self.key_mods == 0 {
            return card_id.to_owned();
        }
        let mods = ogh_model::card_id::modifier_usages(self.key_mods);
        let Some(id) = crate::cards::keystroke_id(u32::from(b.value), &mods) else {
            return card_id.to_owned();
        };
        if self.store.card(&id).is_none() {
            if let Some(card) = crate::cards::card_for_id(&id) {
                self.store.cards.push(card);
            }
        }
        id
    }

    /// "Combine with: Ctrl Shift Alt Win" toggles of the Keys tab.
    fn key_mods_row(&mut self, cx: &mut Context<Self>) -> Div {
        let mods = self.key_mods;
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .child(
                div()
                    .text_size(text_size::CAPTION)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(color::text_muted())
                    .child(t("OGH_KEY_MODIFIERS")),
            )
            .children([("Ctrl", 0u8), ("Shift", 1), ("Alt", 2), ("Win", 3)].into_iter().map(|(label, bit)| {
                let on = mods & (1 << bit) != 0;
                div()
                    .id(ElementId::NamedInteger("key-mod".into(), u64::from(bit)))
                    .px(space::SM)
                    .py(px(3.))
                    .rounded(radius::SM)
                    .cursor_pointer()
                    .focus_ring()
                    .text_size(text_size::SMALL)
                    .font_weight(FontWeight::MEDIUM)
                    .border_1()
                    .border_color(if on { color::accent().opacity(0.6) } else { color::border() })
                    .bg(if on { color::accent_soft() } else { color::bg() })
                    .text_color(if on { color::accent() } else { color::text_secondary() })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.key_mods ^= 1 << bit;
                        cx.notify();
                    }))
                    .child(label)
            }))
    }

    /// Id of the built-in "Disabled" card (the button does nothing).
    fn disabled_card_id(&self) -> Option<String> {
        Some(crate::cards::disabled_id())
    }

    /// Assigns `card_id` to `slot` of `device_id` on the panel's current layer.
    pub fn assign_card(&mut self, device_id: &str, slot: &'static str, card_id: String, cx: &mut Context<Self>) {
        let layer = self.device_ui(device_id).map(|u| u.layer).unwrap_or_default();
        let Some(slot_id) = self.store.device(device_id).map(|d| d.slot_id_in(slot, layer)) else {
            return;
        };
        // F-ASG-15: same rule as the agent (wheel slots).
        if !scroll_allows(&slot_id, &card_id) {
            self.push_toast(t("ASSIGNMENT_LIMITATION_FOR_SCROLL_TOOLTIP"), NoticeKind::Warning, cx);
            return;
        }
        self.store.assign(slot_id.clone(), card_id.clone());
        self.push_assignment(slot_id, card_id, cx);
        if let Some(ui) = self.device_ui_mut(device_id) {
            ui.selected_slot = Some(slot);
        }
        cx.notify();
    }

    pub fn render_assignments_panel(&mut self, device: &Device, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let search = self.ensure_card_search(window, cx);
        let query = self.card_query.clone();
        let disabled_id = self.disabled_card_id();
        let device_id = device.id.clone();
        let (tab, slot, layer) = self
            .device_ui(&device_id)
            .map(|u| (u.assign_tab, u.selected_slot, u.layer))
            .unwrap_or((CardCategory::System, None, Layer::BASE));
        let hotspot = slot.and_then(|s| device.hotspots.iter().find(|h| h.slot == s).cloned());
        let current = hotspot
            .as_ref()
            .and_then(|h| self.store.assigned_card_in(device, h, layer))
            .map(|c| (c.id.clone(), t(&c.name)));
        let slot_id = hotspot.as_ref().map(|h| device.slot_id_in(h.slot, layer));
        let customised = slot_id.as_ref().is_some_and(|s| self.store.explicit_assignment(s).is_some());

        // ── layer selection ──
        let layer_segments: Vec<Segment> = [(false, "DEVICE_ASSIGNMENTS_TOGGLE_G_SHIFT_DEFAULT"), (true, "DEVICE_ASSIGNMENTS_TOGGLE_G_SHIFT")]
            .into_iter()
            .map(|(shifted, key)| {
                let id = device_id.clone();
                Segment {
                    label: t(key),
                    selected: layer.shifted == shifted,
                    on_click: Box::new(cx.listener(move |this, _, _, cx| {
                        if let Some(ui) = this.device_ui_mut(&id) {
                            ui.layer.shifted = shifted;
                        }
                        cx.notify();
                    })),
                }
            })
            .collect();
        let mstates = device.capabilities.mstates;
        let mstate_row = (mstates > 1).then(|| {
            div()
                .flex()
                .items_center()
                .gap(space::SM)
                .child(
                    div()
                        .flex_1()
                        .text_size(text_size::CAPTION)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(color::text_muted())
                        .child(t("OGH_MSTATE_HEADER")),
                )
                .children((1..=mstates).map(|m| {
                    let id = device_id.clone();
                    let sel = layer.mstate == m;
                    div()
                        .id(ElementId::NamedInteger("mstate".into(), m as u64))
                        .px(space::MD)
                        .py(px(4.))
                        .rounded(radius::MD)
                        .cursor_pointer()
                        .focus_ring()
                        .text_size(text_size::SMALL)
                        .font_weight(FontWeight::MEDIUM)
                        .border_1()
                        .border_color(if sel { color::accent().opacity(0.6) } else { color::border() })
                        .bg(if sel { color::accent_soft() } else { color::bg() })
                        .text_color(if sel { color::accent() } else { color::text_secondary() })
                        .hover(|s| s.text_color(color::text()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(ui) = this.device_ui_mut(&id) {
                                ui.layer.mstate = m;
                            }
                            cx.notify();
                        }))
                        .child(t_args("OGH_MSTATE", &[("N", &m.to_string())]))
                }))
        });

        // ── status ──
        let status_key = format!(
            "{}-{}-{}",
            slot_id.clone().unwrap_or_default(),
            current.as_ref().map(|c| c.0.clone()).unwrap_or_default(),
            layer.shifted
        );
        let status = match &hotspot {
            Some(h) => {
                let restore_slot = slot_id.clone();
                let is_disabled = current.as_ref().map(|c| &c.0) == disabled_id.as_ref() || disabled_id.is_none();
                div()
                    .flex()
                    .flex_col()
                    .gap(space::SM)
                    .p(space::MD)
                    .rounded(radius::MD)
                    .bg(color::accent_soft())
                    .border_1()
                    .border_color(color::accent().opacity(0.35))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(space::SM)
                            .text_size(text_size::SMALL)
                            .text_color(color::accent())
                            .child(icon(IconName::MousePointerClick, px(16.), color::accent()))
                            .child(div().flex_1().child(t_args("OGH_ASSIGNED_TO", &[("SLOT", &h.slot.to_uppercase())])))
                            .when(layer.shifted, |d| d.child(crate::widgets::pill(t("DEVICE_ASSIGNMENTS_TOGGLE_G_SHIFT"), color::warning()))),
                    )
                    // Name on its own line (the actions below used to squeeze
                    // it to "…").
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .text_size(text_size::LARGE)
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if current.is_some() { color::text() } else { color::text_muted() })
                            .child(current.as_ref().map(|c| c.1.clone()).unwrap_or_else(|| t("OGH_LAYER_EMPTY"))),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(space::SM)
                            .when(!is_disabled, |d| {
                                let id = device_id.clone();
                                let card = disabled_id.clone();
                                d.child(status_action(
                                    "disable-slot",
                                    IconName::X,
                                    t("DEVICE_ASSIGNMENTS_BUTTON_DISABLE"),
                                    cx.listener(move |this, _, _, cx| {
                                        if let (Some(slot), Some(card)) = (slot, card.clone()) {
                                            this.assign_card(&id, slot, card, cx);
                                        }
                                    }),
                                ))
                            })
                            .when(customised, |d| {
                                d.child(status_action(
                                    "restore-default",
                                    IconName::Undo2,
                                    t("OGH_RESTORE_DEFAULT"),
                                    cx.listener(move |this, _, _, cx| {
                                        if let Some(slot) = &restore_slot {
                                            this.store.unassign(slot);
                                            this.push_assignment(slot.clone(), String::new(), cx);
                                        }
                                        cx.notify();
                                    }),
                                ))
                            }),
                    )
            }
            None => div()
                .flex()
                .items_center()
                .gap(space::SM)
                .p(space::MD)
                .rounded(radius::MD)
                .bg(color::bg_raised())
                .border_1()
                .border_color(color::border())
                .text_size(text_size::SMALL)
                .text_color(color::text_muted())
                .child(icon(IconName::GripVertical, px(16.), color::text_muted()))
                .child(div().flex_1().min_w_0().child(t("OGH_DRAG_HINT"))),
        };

        // ── tabs (compact: five labels must fit the panel) ──
        // The underline slides between tabs on a spring; each label takes the
        // accent as the underline reaches it.
        let n = CardCategory::ALL.len() as f32;
        let tab_pos = gpui_kit::base::spring(
            ElementId::Name(format!("assign-tab-underline-{device_id}").into()),
            CardCategory::ALL.iter().position(|c| *c == tab).unwrap_or(0) as f32,
            motion::spring_control(),
            window,
            cx,
        );
        let underline = div()
            .absolute()
            .bottom(px(-1.))
            .h(px(2.))
            .left(relative(tab_pos.clamp(0.0, n - 1.0) / n))
            .w(relative(1.0 / n))
            .bg(color::accent());
        let tabs = div()
            .relative()
            .flex()
            .w_full()
            .border_b_1()
            .border_color(color::border())
            .child(underline)
            .children(CardCategory::ALL.iter().enumerate().map(|(i, c)| {
                let c = *c;
                let id = device_id.clone();
                let lit = (1.0 - (tab_pos - i as f32).abs()).clamp(0.0, 1.0);
                let tint = color::text_secondary().blend(color::accent().opacity(lit));
                div()
                    .id(SharedString::from(format!("assign-tab-{c:?}")))
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(4.))
                    // 8 px + the 2 px the underline sits on.
                    .pb(px(10.))
                    .cursor_pointer()
                    .focus_ring()
                    .text_size(px(10.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(tint)
                    .hover(|s| s.text_color(color::text()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(ui) = this.device_ui_mut(&id) {
                            ui.assign_tab = c;
                        }
                        cx.notify();
                    }))
                    .child(icon(category_icon(c), px(16.), tint))
                    .child(t(c.label_key()))
            }));

        // ── cards ──
        let macro_app = self.store.active_profile().map(|p| p.application_id.clone()).unwrap_or_default();
        let searching = !query.trim().is_empty();
        // Macros: those of the editor (this application), then the ones the
        // agent holds (imported from G HUB), once each.
        let local_macros: Vec<(String, String)> =
            self.store.macros_of(&macro_app).map(|m| (m.id.clone(), m.name.clone())).collect();
        let editable: std::collections::HashSet<String> = local_macros.iter().map(|m| m.0.clone()).collect();
        // Cards the agent holds for one application (macros, F-PRO-21 game
        // commands) are offered with that application's profiles only.
        let of_app = |c: &&crate::mock::Card| {
            self.macro_apps.get(&c.id).is_none_or(|a| *a == macro_app)
                && crate::cards::offered_on(&c.id, &device.capabilities)
                && crate::cards::listed(&c.group)
        };
        let mut macros = local_macros.clone();
        macros.extend(
            self.store
                .cards
                .iter()
                .filter(|c| c.category == CardCategory::Macros && !editable.contains(&c.id))
                .filter(of_app)
                .map(|c| (c.id.clone(), c.name.clone())),
        );
        let cards: Vec<(String, String)> = if searching {
            // Search spans every category.
            self.store
                .cards
                .iter()
                .filter(|c| c.category != CardCategory::Macros)
                .filter(of_app)
                .map(|c| (c.id.clone(), c.name.clone()))
                .chain(macros.iter().cloned())
                .filter(|(_, name)| crate::validate::matches_query(&t(name), &query))
                .collect()
        } else if tab == CardCategory::Macros {
            macros
        } else {
            self.store
                .cards
                .iter()
                .filter(|c| c.category == tab)
                .filter(of_app)
                .map(|c| (c.id.clone(), c.name.clone()))
                .collect()
        };
        let is_macros = tab == CardCategory::Macros && !searching;
        // F-ASG-24 / F-PRO-21: game commands are listed by category, under
        // a header that carries the category's colour.
        let grouped = matches!(tab, CardCategory::Macros | CardCategory::Commands) && !searching;
        let no_match = (searching && cards.is_empty()).then(|| {
            div()
                .px(space::MD)
                .text_size(text_size::SMALL)
                .text_color(color::text_muted())
                .child(t("OGH_CARD_SEARCH_EMPTY"))
        });
        let macros_header = is_macros.then(|| {
            let target = slot_id.clone();
            div()
                .flex()
                .flex_col()
                .gap(space::SM)
                .child(
                    button(
                        "macro-create",
                        t("DEVICE_ASSIGNMENTS_MACROS_CREATE_NEW_BUTTON"),
                        ButtonKind::Primary,
                        cx.listener(move |this, _, window, cx| this.open_macro_editor(None, target.clone(), window, cx)),
                    )
                    .child(icon(IconName::Plus, px(14.), color::on_accent())),
                )
                .child(
                    div()
                        .text_size(text_size::CAPTION)
                        .text_color(color::text_muted())
                        .child(if cards.is_empty() { t("OGH_NO_MACROS") } else { t("DEVICE_ASSIGNMENTS_MACROS_INSTRUCTIONS") }),
                )
        });
        // F-ASG-11: Actions tab: a "launch application" card is created here.
        let launch_header = (tab == CardCategory::Actions && !searching).then(|| {
            button(
                "launch-create",
                t("MACRO_EDITOR_LAUNCH_APPLICATION"),
                ButtonKind::Ghost,
                cx.listener(|this, _, window, cx| this.open_launch_dialog(window, cx)),
            )
            .child(icon(IconName::Plus, px(14.), color::text_secondary()))
        });
        let current_id = current.as_ref().map(|c| c.0.clone());
        // F-MAC-12: macro colour (editor draft first, then the agent card);
        // F-ASG-24: command category of game command cards.
        let color_of = |id: &str| -> Option<[u8; 3]> {
            self.store
                .macros
                .iter()
                .find(|m| m.id == id)
                .map(|m| m.color)
                .unwrap_or_else(|| self.store.cards.iter().find(|c| c.id == id).and_then(|c| c.color))
        };
        let group_of = |id: &str| self.store.cards.iter().find(|c| c.id == id).map(|c| c.group.clone()).unwrap_or_default();
        let category_colors: Vec<ogh_model::CategoryColor> =
            self.store.application(&macro_app).map(|a| a.category_colors.clone()).unwrap_or_default();
        let rows: Vec<(String, CardRow)> = cards
            .into_iter()
            .map(|(id, name)| {
                let group = if grouped { group_of(&id) } else { String::new() };
                let color = color_of(&id);
                (group, (id, name, color))
            })
            .collect();
        let groups = crate::macros::group_by_category(rows);
        let open_category = self.category_color_open.clone();
        let mut row_index = 0u64;
        let mut items: Vec<AnyElement> = Vec::new();
        for (gi, (group, members)) in groups.into_iter().enumerate() {
            if !group.is_empty() {
                let rgb = crate::macros::category_color(&category_colors, &group);
                let is_open = open_category.as_deref() == Some(group.as_str());
                let toggle_tag = group.clone();
                items.push(
                    div()
                        .id(ElementId::NamedInteger("command-category".into(), gi as u64))
                        .flex()
                        .items_center()
                        .gap(space::SM)
                        .px(space::MD)
                        .pt(space::SM)
                        .pb(px(4.))
                        .cursor_pointer()
                        .focus_ring()
                        .text_size(text_size::CAPTION)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(color::text_muted())
                        .hover(|s| s.text_color(color::text()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.category_color_open =
                                (this.category_color_open.as_deref() != Some(toggle_tag.as_str())).then(|| toggle_tag.clone());
                            cx.notify();
                        }))
                        .child(match rgb {
                            Some(c) => crate::widgets::color_dot(c, px(10.)).into_any_element(),
                            None => div()
                                .flex_none()
                                .size(px(10.))
                                .rounded_full()
                                .border_1()
                                .border_color(color::border_strong())
                                .into_any_element(),
                        })
                        .child(div().flex_1().truncate().child(t(&group)))
                        .into_any_element(),
                );
                if is_open {
                    let app_id = macro_app.clone();
                    let tag = group.clone();
                    items.push(
                        div()
                            .px(space::MD)
                            .pb(space::SM)
                            .child(crate::widgets::color_swatches(
                                &format!("category-color-{gi}"),
                                &crate::macros::MACRO_COLORS,
                                rgb,
                                t("DEVICE_ASSIGNMENTS_REMOVE_COLOR"),
                                cx.listener(move |this, rgb: &Option<[u8; 3]>, _, cx| {
                                    this.set_category_color(&app_id, &tag, *rgb, cx)
                                }),
                            ))
                            .into_any_element(),
                    );
                }
            }
            for (card_id, name, macro_color) in members {
                let i = row_index;
                row_index += 1;
                let is_current = current_id.as_deref() == Some(card_id.as_str());
                let key = self.store.cards.iter().find(|c| c.id == card_id).and_then(|c| c.key.clone());
                let display = t(&name);
                let dragged = DraggedCard { card_id: card_id.clone(), name: display.clone() };
                let edit_id = card_id.clone();
                let edit_target = slot_id.clone();
                let id = device_id.clone();
                items.push(
                    div()
                        .id(ElementId::NamedInteger("card".into(), i))
                        .flex()
                        .items_center()
                        .gap(space::SM)
                        .px(space::MD)
                        .py(px(8.))
                        .rounded(radius::MD)
                        .text_size(text_size::BODY)
                        .cursor_grab()
                        .focus_ring()
                        .hover(|s| s.bg(color::surface_2()))
                        .when(is_current, |d| d.bg(color::accent_soft()).text_color(color::accent()))
                        .on_drag(dragged, |card, _, _, cx| cx.new(|_| card.clone()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(slot) = slot {
                                let card = this.with_key_mods(&card_id);
                                this.assign_card(&id, slot, card, cx);
                            }
                        }))
                        .child(icon(IconName::GripVertical, px(14.), color::text_disabled()))
                        .children(macro_color.map(|c| crate::widgets::color_dot(c, px(10.))))
                        .child(div().flex_1().truncate().child(display))
                        .children(key.map(crate::widgets::keycap))
                        .when(is_current, |d| d.child(icon(IconName::Check, px(14.), color::accent())))
                        .when(is_macros && editable.contains(&edit_id), |d| {
                            d.child(
                                crate::widgets::icon_button(
                                    ElementId::NamedInteger("macro-edit".into(), i),
                                    IconName::Pencil,
                                    t("FKC_EDIT_MACRO"),
                                    false,
                                    cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.open_macro_editor(Some(edit_id.clone()), edit_target.clone(), window, cx)
                                    }),
                                )
                                .size(px(28.)),
                            )
                        })
                        .into_any_element(),
                );
            }
        }
        let list = div().flex().flex_col().gap(px(2.)).children(items);

        div()
            .flex()
            .flex_col()
            .gap(space::LG)
            .child(segmented_spring("assign-layer", layer_segments, window, cx))
            .children(mstate_row)
            .child(status.with_animation(
                // Replays when the selected button or its card changes.
                ElementId::Name(format!("assign-status-{status_key}").into()),
                Animation::new(motion::OVERLAY).with_easing(ease_out_quint()),
                |el, d| el.opacity(0.35 + 0.65 * d).mt(px((1.0 - d) * 4.0)),
            ))
            .child(Input::new(&search).cleanable(true))
            .when(tab == CardCategory::Keys || searching, |d| d.child(self.key_mods_row(cx)))
            .when(!searching, |d| d.child(tabs))
            .children(macros_header)
            .children(launch_header)
            .children(no_match)
            .child(list)
            .into_any_element()
    }
}

impl OpenGHubApp {
    /// F-ASG-24: sets or removes the colour of a command category of an
    /// application, kept by the agent.
    pub fn set_category_color(&mut self, application_id: &str, tag: &str, rgb: Option<[u8; 3]>, cx: &mut Context<Self>) {
        if !self.store.set_category_color(application_id, tag, rgb) {
            return;
        }
        let color = rgb.map(|c| serde_json::json!({ "hex": crate::macros::hex(c) }));
        self.agent_call(
            ogh_protocol::Verb::Set,
            "/application/category_color",
            serde_json::json!({ "applicationId": application_id, "categoryName": tag, "color": color }),
            cx,
        );
        cx.notify();
    }
}

/// A row of the card list: card id, name, macro colour.
type CardRow = (String, String, Option<[u8; 3]>);

/// Small text action of the assignment status row.
fn status_action(
    id: &'static str,
    glyph: IconName,
    label: SharedString,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(6.))
        .px(space::SM)
        .py(px(4.))
        .rounded(radius::SM)
        .cursor_pointer()
        .focus_ring()
        .text_size(text_size::CAPTION)
        .font_weight(FontWeight::MEDIUM)
        .text_color(color::text_secondary())
        .hover(|s| s.bg(color::surface_2()).text_color(color::text()))
        .on_click(on_click)
        .child(icon(glyph, px(13.), color::text_secondary()))
        .child(crate::i18n::ui_case(&label))
}

/// F-ASG-15: whether `card_id` may go on `slot_id` (G HUB's wheel-slot
/// rule, `ogh_model::macros::allowed_on_slot`). Built-in cards are judged
/// by their macro; user cards (macros, launches) are refused on wheel
/// slots.
pub fn scroll_allows(slot_id: &str, card_id: &str) -> bool {
    if !slot_id.contains("scroll") {
        return true;
    }
    let builtin = ogh_model::card_id::BuiltinCardId::decode(card_id).and_then(|b| ogh_model::card_id::builtin_card(&b));
    match builtin {
        Some(card) => ogh_model::macros::allowed_on_slot(slot_id, card.macro_.as_ref()),
        None => card_id.is_empty(),
    }
}

#[cfg(test)]
mod scroll_tests {
    use super::scroll_allows;

    #[test]
    fn wheel_slots() {
        let slot = "g903_scroll_up_m1";
        assert!(scroll_allows(slot, "0f82f693-5b78-4cf5-867e-010400000000"), "key A");
        assert!(scroll_allows(slot, "0f82f693-5b78-4cf5-867e-040900000000"), "wheel up");
        assert!(!scroll_allows(slot, "0f82f693-5b78-4cf5-867e-040100000000"), "DPI up");
        assert!(!scroll_allows(slot, "4d5b7ee6-1ca1-47f3-9f1a-2ef0cf9b5ac2"), "user macro");
        assert!(scroll_allows("g502hero_g4_m1", "4d5b7ee6-1ca1-47f3-9f1a-2ef0cf9b5ac2"));
    }
}
