//! Assignments panel: pick a button on the device, then a command for it.

use gpui_kit::assets::IconName;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::app::OpenGHubApp;
use crate::i18n::{t, t_args};
use crate::mock::{CardCategory, Device};
use crate::theme::{color, radius, space, text_size};
use crate::widgets::{Segment, icon, segmented};

impl OpenGHubApp {
    pub fn render_assignments_panel(&mut self, device: &Device, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let device_id = device.id.clone();
        let (tab, slot) = self
            .device_ui(&device_id)
            .map(|u| (u.assign_tab, u.selected_slot))
            .unwrap_or((CardCategory::System, None));
        let hotspot = slot.and_then(|s| device.hotspots.iter().find(|h| h.slot == s).cloned());
        let current = hotspot
            .as_ref()
            .and_then(|h| self.store.assigned_card(device, h))
            .map(|c| c.id.clone());

        let tabs: Vec<Segment> = CardCategory::ALL
            .iter()
            .map(|c| {
                let c = *c;
                let id = device_id.clone();
                Segment {
                    label: t(c.label_key()),
                    selected: c == tab,
                    on_click: Box::new(cx.listener(move |this, _, _, cx| {
                        if let Some(ui) = this.device_ui_mut(&id) {
                            ui.assign_tab = c;
                        }
                        cx.notify();
                    })),
                }
            })
            .collect();

        let status = match &hotspot {
            Some(h) => div()
                .flex()
                .items_center()
                .gap(space::SM)
                .p(space::MD)
                .rounded(radius::MD)
                .bg(color::accent_soft())
                .border_1()
                .border_color(color::accent().opacity(0.35))
                .text_size(text_size::SMALL)
                .text_color(color::accent())
                .child(icon(IconName::MousePointerClick, px(16.), color::accent()))
                .child(t_args("OGH_ASSIGNED_TO", &[("SLOT", &h.slot.to_uppercase())])),
            None => div()
                .p(space::MD)
                .rounded(radius::MD)
                .bg(color::bg_raised())
                .border_1()
                .border_color(color::border())
                .text_size(text_size::SMALL)
                .text_color(color::text_muted())
                .child(t("OGH_SELECT_BUTTON")),
        };

        let cards: Vec<_> = self
            .store
            .cards
            .iter()
            .filter(|c| c.category == tab)
            .map(|c| (c.id.clone(), c.name.clone()))
            .collect();
        let slot_id = hotspot.as_ref().map(|h| device.slot_id(h.slot));
        let list = div().flex().flex_col().gap(px(2.)).children(cards.into_iter().enumerate().map(|(i, (card_id, name))| {
            let is_current = current.as_deref() == Some(card_id.as_str());
            let slot_id = slot_id.clone();
            let enabled = slot_id.is_some();
            div()
                .id(ElementId::NamedInteger("card".into(), i as u64))
                .flex()
                .items_center()
                .justify_between()
                .px(space::MD)
                .py(px(9.))
                .rounded(radius::MD)
                .text_size(text_size::BODY)
                .when(enabled, |d| d.cursor_pointer().hover(|s| s.bg(color::surface_2())))
                .when(!enabled, |d| d.text_color(color::text_muted()))
                .when(is_current, |d| d.bg(color::accent_soft()).text_color(color::accent()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(slot) = slot_id.clone() {
                        this.store.assign(slot, card_id.clone());
                        cx.notify();
                    }
                }))
                .child(t(&name))
                .when(is_current, |d| d.child(icon(IconName::Check, px(14.), color::accent())))
        }));

        div()
            .flex()
            .flex_col()
            .gap(space::LG)
            .child(status)
            .child(segmented("assign-tabs", tabs))
            .child(list)
            .into_any_element()
    }
}
