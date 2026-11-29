//! Sensitivity (DPI) panel: up to five levels on one draggable track,
//! default level, DPI shift and report rate.

use gpui_kit::assets::IconName;
use gpui_kit::base::spring;
use gpui_kit::prelude::*;
use gpui_kit::*;
use ogh_protocol::Verb;

use crate::agent_sync::wireless_rate_payload;
use crate::app::{DragTarget, OpenGHubApp};
use crate::i18n::{t, t_args};
use crate::mock::{Device, DeviceConfig, default_config, dpi_to_frac, frac_to_dpi, snap_dpi};
use crate::theme::{color, glow, motion, radius, space, text_size};
use crate::widgets::{
    Segment, SliderId, TrackStyle, bounds_probe, caption, ghost_button, icon, section, segmented_spring,
    value_slider,
};
use crate::widgets::FocusRing;

/// Exit of a removed DPI level.
const DPI_REMOVE: std::time::Duration = std::time::Duration::from_millis(160);
/// Height of the "add a level" button (its room opens to it).
const DPI_ADD_H: f32 = 35.0;
/// Height of a DPI level row (its collapse starts from it).
const DPI_ROW_H: f32 = 38.0;

impl OpenGHubApp {
    pub fn render_dpi_panel(
        &mut self,
        device: &Device,
        config: &DeviceConfig,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (Some(caps), Some(mouse)) = (device.capabilities.dpi.clone(), config.mouse.clone()) else {
            return div().into_any_element();
        };
        let device_id = device.id.clone();
        let selected = self
            .device_ui(&device_id)
            .map(|u| u.dpi_selected)
            .unwrap_or(0)
            .min(mouse.dpi_levels.len().saturating_sub(1));
        let frac = |v: u32| dpi_to_frac(v, &caps);
        let drag = self.drag;

        // ── the shared track with one marker per level ──
        let mut track = div()
            .relative()
            .w_full()
            .h(px(64.))
            .cursor(CursorStyle::PointingHand)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    this.begin_drag(DragTarget::DpiLevel(selected), ev.position, cx)
                }),
            )
            .child(bounds_probe(SliderId::DpiTrack, &self.bounds))
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(35.))
                    .h(px(4.))
                    .rounded(radius::PILL)
                    .bg(color::surface_3()),
            );
        for (i, value) in mouse.dpi_levels.iter().enumerate() {
            let dragging = drag == Some(DragTarget::DpiLevel(i));
            let f = spring(
                ElementId::NamedInteger("dpi-marker".into(), i as u64),
                frac(*value),
                motion::spring_value().with_travel(!dragging),
                window,
                cx,
            )
            .clamp(0.0, 1.0);
            let is_sel = i == selected;
            let is_default = i == mouse.default_index;
            let value = *value;
            track = track.child(
                div()
                    .id(ElementId::NamedInteger("dpi-marker-hit".into(), i as u64))
                    .absolute()
                    .left(relative(f))
                    .ml(px(-9.))
                    .top(px(22.))
                    .w(px(18.))
                    .h(px(36.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .cursor(CursorStyle::ResizeLeftRight)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.begin_drag(DragTarget::DpiLevel(i), ev.position, cx)
                        }),
                    )
                    .child(
                        div()
                            .mt(px(if is_sel { 8. } else { 11. }))
                            .size(px(if is_sel { 14. } else { 8. }))
                            .rounded(radius::PILL)
                            .bg(if is_sel { color::accent() } else { color::text_secondary() })
                            .border_2()
                            .border_color(color::surface())
                            .shadow(glow(color::accent(), if dragging { 1.0 } else if is_sel { 0.5 } else { 0.0 })),
                    )
                    .when(is_default, |d| {
                        d.child(div().mt(px(3.)).size(px(4.)).rounded(radius::PILL).bg(color::accent()))
                    }),
            );
            if is_sel {
                // Value bubble above the selected level.
                track = track.child(
                    div()
                        .absolute()
                        .left(relative(f))
                        .ml(px(-36.))
                        .top(px(0.))
                        .w(px(72.))
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .px(space::SM)
                                .py(px(1.))
                                .rounded(radius::SM)
                                .bg(color::accent())
                                .text_color(color::on_accent())
                                .text_size(text_size::CAPTION)
                                .font_weight(FontWeight::MEDIUM)
                                .font_features(crate::fonts::tabular())
                                .child(format!("{value} DPI")),
                        ),
                );
            }
        }
        let scale = div()
            .flex()
            .justify_between()
            .text_size(text_size::CAPTION)
            .text_color(color::text_muted())
            .font_features(crate::fonts::tabular())
            .children(
                [0.0, 0.25, 0.5, 0.75, 1.0]
                    .into_iter()
                    .map(|f| div().child(frac_to_dpi(f, &caps).to_string())),
            );

        // ── level list ──
        let levels = mouse.dpi_levels.clone();
        let can_remove = levels.len() > 1;
        let added = self.device_ui(&device_id).and_then(|u| u.dpi_added);
        let removing = self.device_ui(&device_id).and_then(|u| u.dpi_removing);
        let list = div().flex().flex_col().gap(space::XS).children(levels.iter().enumerate().map(|(i, v)| {
            let is_sel = i == selected;
            let is_default = i == mouse.default_index;
            let id_sel = device_id.clone();
            let id_def = device_id.clone();
            let id_minus = device_id.clone();
            let id_plus = device_id.clone();
            let id_del = device_id.clone();
            let caps_m = caps.clone();
            let caps_p = caps.clone();
            let row = div()
                .id(ElementId::NamedInteger("dpi-row".into(), i as u64))
                .flex()
                .items_center()
                .gap(space::SM)
                .px(space::SM)
                .py(px(6.))
                .rounded(radius::MD)
                .cursor_pointer()
                .focus_ring()
                .border_1()
                .border_color(if is_sel { color::accent().opacity(0.45) } else { color::border() })
                .bg(if is_sel { color::accent_soft() } else { color::bg_raised() })
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(ui) = this.device_ui_mut(&id_sel) {
                        ui.dpi_selected = i;
                    }
                    cx.notify();
                }))
                .child(
                    div()
                        .id(ElementId::NamedInteger("dpi-default".into(), i as u64))
                        .cursor_pointer()
                        .focus_ring()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            if let Some(m) = this.store.config_mut(&id_def).and_then(|c| c.mouse.as_mut()) {
                                m.default_index = i;
                            }
                            cx.notify();
                        }))
                        .child(icon(
                            IconName::Star,
                            px(14.),
                            if is_default { color::accent() } else { color::text_disabled() },
                        )),
                )
                .child(
                    div()
                        .flex_1()
                        .text_size(text_size::SMALL)
                        .text_color(color::text_secondary())
                        .child(t_args("OGH_DPI_LEVEL", &[("N", &(i + 1).to_string())])),
                )
                .child(stepper_button(("dpi-minus", i), IconName::Minus, cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    let mut selected = this.device_ui(&id_minus).map(|u| u.dpi_selected).unwrap_or(i);
                    if let Some(m) = this.store.config_mut(&id_minus).and_then(|c| c.mouse.as_mut()) {
                        if let Some(v) = crate::mock::step_level_unique(&m.dpi_levels, i, -1, &caps_m) {
                            m.dpi_levels[i] = v;
                            selected = i;
                            crate::mock::sort_levels(m, &mut selected);
                        }
                    }
                    if let Some(ui) = this.device_ui_mut(&id_minus) {
                        ui.dpi_selected = selected;
                    }
                    cx.notify();
                })))
                .child(
                    div()
                        .w(px(64.))
                        .text_center()
                        .text_size(text_size::BODY)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if is_sel { color::accent() } else { color::text() })
                        .font_features(crate::fonts::tabular())
                        .child(v.to_string()),
                )
                .child(stepper_button(("dpi-plus", i), IconName::Plus, cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    let mut selected = this.device_ui(&id_plus).map(|u| u.dpi_selected).unwrap_or(i);
                    if let Some(m) = this.store.config_mut(&id_plus).and_then(|c| c.mouse.as_mut()) {
                        if let Some(v) = crate::mock::step_level_unique(&m.dpi_levels, i, 1, &caps_p) {
                            m.dpi_levels[i] = v;
                            selected = i;
                            crate::mock::sort_levels(m, &mut selected);
                        }
                    }
                    if let Some(ui) = this.device_ui_mut(&id_plus) {
                        ui.dpi_selected = selected;
                    }
                    cx.notify();
                })))
                .when(can_remove, |d| {
                    d.child(stepper_button(("dpi-del", i), IconName::X, cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        // The row collapses and fades first; the level goes
                        // (and is written) once it is out of sight.
                        let busy = this.device_ui(&id_del).is_some_and(|u| u.dpi_removing.is_some());
                        if busy {
                            return;
                        }
                        if let Some(ui) = this.device_ui_mut(&id_del) {
                            ui.dpi_removing = Some(i);
                        }
                        cx.notify();
                        let id_del = id_del.clone();
                        cx.spawn(async move |this, cx| {
                            cx.background_executor().timer(DPI_REMOVE).await;
                            let _ = this.update(cx, |this, cx| {
                                if let Some(ui) = this.device_ui_mut(&id_del) {
                                    ui.dpi_removing = None;
                                }
                                if let Some(m) = this.store.config_mut(&id_del).and_then(|c| c.mouse.as_mut()) {
                                    if m.dpi_levels.len() > 1 && i < m.dpi_levels.len() {
                                        m.dpi_levels.remove(i);
                                        crate::dpi_advanced::on_level_removed(m, i);
                                        if m.default_index >= m.dpi_levels.len() || m.default_index > i {
                                            m.default_index = m.default_index.saturating_sub(1).min(m.dpi_levels.len() - 1);
                                        }
                                    }
                                }
                                if let Some(ui) = this.device_ui_mut(&id_del) {
                                    ui.dpi_selected = ui.dpi_selected.saturating_sub(1);
                                }
                                cx.notify();
                            });
                        })
                        .detach();
                    })))
                });
            if removing == Some(i) {
                // Leaving: height and opacity go to zero together, so the
                // rows below glide up instead of jumping.
                return div()
                    .overflow_hidden()
                    .child(row)
                    .with_animation(
                        ElementId::NamedInteger("dpi-removing".into(), i as u64),
                        Animation::new(DPI_REMOVE).with_easing(ease_out_quint()),
                        // min_h(0): a flex item never shrinks below its content
                        // otherwise; the negative margin takes the list gap too.
                        |el, d| {
                            el.h(px(DPI_ROW_H * (1.0 - d)))
                                .min_h(px(0.))
                                .mb(-space::XS * d)
                                .opacity(1.0 - d)
                        },
                    )
                    .into_any_element();
            }
            match added.filter(|(n, _)| *n == i) {
                // The level just added fades and slides in.
                Some((_, key)) => row
                    .with_animation(
                        ElementId::NamedInteger("dpi-added".into(), key),
                        Animation::new(motion::PAGE_ENTER).with_easing(ease_out_quint()),
                        |el, d| el.opacity(d).mt(px((1.0 - d) * -8.0)),
                    )
                    .into_any_element(),
                None => row.into_any_element(),
            }
        }));
        let id_add = device_id.clone();
        let caps_add = caps.clone();
        // The button fades in when a level is removed below the maximum, and
        // out when the last free level is used.
        let add_presence = gpui_kit::base::Presence::new(
            ElementId::Name(format!("dpi-add-{device_id}").into()),
            levels.len() < caps.max_levels,
        )
        .transition(gpui_kit::base::Transition::new(motion::OVERLAY))
        .sample(window, cx);
        let add_p = add_presence.progress;
        let add = add_presence.should_render().then(|| {
            // Its room opens with it (height and the list gap), so the
            // controls below glide down instead of jumping.
            div()
                .h(px(DPI_ADD_H * add_p))
                .min_h(px(0.))
                .mt(-space::SM * (1.0 - add_p))
                .overflow_hidden()
                .opacity(add_p)
                .child(
            ghost_button("dpi-add", t("OGH_ADD_LEVEL"), cx.listener(move |this, _, _, cx| {
                let mut new_index = None;
                if let Some(m) = this
                    .store
                    .config_mut(&id_add)
                    .and_then(|c| c.mouse.as_mut())
                    // Still fading out once full: clicks do nothing then.
                    .filter(|m| m.dpi_levels.len() < caps_add.max_levels)
                {
                    let last = m.dpi_levels.iter().copied().max().unwrap_or(caps_add.default_dpi);
                    m.dpi_levels.push(snap_dpi(last as f32 + 800.0, &caps_add));
                    crate::dpi_advanced::on_level_added(m);
                    new_index = Some(m.dpi_levels.len() - 1);
                }
                if let (Some(n), Some(ui)) = (new_index, this.device_ui_mut(&id_add)) {
                    ui.dpi_selected = n;
                    let key = ui.dpi_added.map_or(1, |(_, k)| k + 1);
                    ui.dpi_added = Some((n, key));
                }
                cx.notify();
            })))
        });

        // ── F-DPI-12: X/Y, LOD and presets, only with 0x2202 ──
        let advanced = caps.advanced.map(|adv_caps| {
            self.render_dpi_advanced(device, &mouse, &caps, adv_caps, window, cx)
        });

        // ── DPI shift ──
        let shift_frac = frac(mouse.shift_dpi);
        let shift = value_slider(
            SliderId::ShiftDpi,
            t("DEVICE_DPI_PANEL_DPI_SHIFT"),
            shift_frac,
            drag == Some(DragTarget::Slider(SliderId::ShiftDpi)),
            TrackStyle::Fill,
            color::text(),
            &self.bounds,
            cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                this.begin_drag(DragTarget::Slider(SliderId::ShiftDpi), ev.position, cx)
            }),
            window,
            cx,
        );

        // ── report rate ──
        let rates = caps.report_rates.clone();
        let rate_segments = rates
            .iter()
            .map(|r| {
                let r = *r;
                let id = device_id.clone();
                Segment {
                    label: format!("{r} Hz").into(),
                    selected: mouse.report_rate == r,
                    on_click: Box::new(cx.listener(move |this, _, _, cx| {
                        if let Some(m) = this.store.config_mut(&id).and_then(|c| c.mouse.as_mut()) {
                            m.report_rate = r;
                        }
                        cx.notify();
                    })),
                }
            })
            .collect();

        // ── wireless report rate (F-DPI-11) ──
        let wireless = device.wireless_rate.clone().map(|w| {
            let segments = w
                .offered()
                .into_iter()
                .map(|r| {
                    let id = device_id.clone();
                    Segment {
                        label: format!("{r} Hz").into(),
                        selected: w.rate == r,
                        on_click: Box::new(cx.listener(move |this, _, _, cx| {
                            if let Some(w) = this.store.device_mut(&id).and_then(|d| d.wireless_rate.as_mut()) {
                                w.rate = r;
                            }
                            // G HUB's `SET /wireless/<id>/report_rate {reportRate}`.
                            let path = format!("/wireless/{id}/report_rate");
                            this.agent_call(Verb::Set, path, wireless_rate_payload(r), cx);
                            cx.notify();
                        })),
                    }
                })
                .collect();
            section(t("ADVANCED_DPI_CANVAS_WIRELESS_REPORT_RATE"))
                .child(segmented_spring("wireless-report-rate", segments, window, cx))
                // The receiver stops at 1 kHz: G HUB's warning.
                .children(w.warns().then(|| caption(t("ADVANCED_DPI_CANVAS_2KHZ_WARNING"))))
        });

        let id_reset = device_id.clone();
        div()
            .flex()
            .flex_col()
            .gap(space::XL)
            .child(
                div()
                    .text_size(text_size::SMALL)
                    .text_color(color::text_muted())
                    .child(t("DEVICE_DPI_PANEL_INTRODUCTION")),
            )
            .child(
                section(t("DEVICE_DPI_LEVELS_HEADER"))
                    .child(track)
                    .child(scale)
                    .child(
                        div()
                            .text_size(text_size::CAPTION)
                            .text_color(color::text_muted())
                            .child(t_args(
                                "OGH_DPI_RANGE",
                                &[
                                    ("MIN", &caps.min.to_string()),
                                    ("MAX", &caps.max.to_string()),
                                    ("STEP", &caps.step.to_string()),
                                ],
                            )),
                    )
                    .child(list)
                    .children(add),
            )
            .children(advanced)
            .child(
                section(t("DEVICE_DPI_PANEL_DPI_SHIFT"))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(space::MD)
                            .child(div().flex_1().child(shift))
                            .child(
                                div()
                                    .w(px(64.))
                                    .text_right()
                                    .font_weight(FontWeight::MEDIUM)
                                    .font_features(crate::fonts::tabular())
                                    .child(mouse.shift_dpi.to_string()),
                            ),
                    ),
            )
            .child(section(t("DEVICE_SETTINGS_ONBOARD_REPORT_RATE")).child(segmented_spring("report-rate", rate_segments, window, cx)))
            .children(wireless)
            .child(
                div().flex().child(ghost_button(
                    "dpi-restore",
                    t("DEVICE_DPI_PANEL_RESTORE_DEFAULT_BUTTON"),
                    cx.listener(move |this, _, _, cx| {
                        let defaults = this.store.device(&id_reset).map(default_config);
                        if let (Some(d), Some(c)) = (defaults, this.store.config_mut(&id_reset)) {
                            c.mouse = d.mouse;
                        }
                        cx.notify();
                    }),
                )),
            )
            .child(caption(""))
            .into_any_element()
    }
}

fn stepper_button(
    id: (&'static str, usize),
    name: IconName,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(ElementId::NamedInteger(id.0.into(), id.1 as u64))
        .flex()
        .items_center()
        .justify_center()
        .size(px(24.))
        .rounded(radius::SM)
        .cursor_pointer()
        .focus_ring()
        .hover(|s| s.bg(color::surface_3()))
        .on_click(on_click)
        .child(icon(name, px(14.), color::text_secondary()))
}
