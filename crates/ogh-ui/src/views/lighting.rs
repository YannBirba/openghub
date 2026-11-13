//! LIGHTSYNC panel: zone, effect, color, rate and brightness.

use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::app::{DragTarget, OpenGHubApp};
use crate::i18n::t;
use crate::mock::{Device, DeviceConfig, Effect};
use crate::theme::{color, glow, radius, space, text_size};
use crate::widgets::{Segment, SliderId, TrackStyle, section, segmented, value_slider};

/// Preset hues offered as swatches.
const SWATCHES: [f32; 8] = [172.0, 200.0, 225.0, 265.0, 300.0, 340.0, 20.0, 48.0];

fn hue_color(hue: f32) -> Hsla {
    hsla(hue / 360.0, 0.85, 0.55, 1.0)
}

fn hex_of(c: Hsla) -> String {
    let rgb = c.to_rgb();
    let to = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02X}{:02X}{:02X}", to(rgb.r), to(rgb.g), to(rgb.b))
}

impl OpenGHubApp {
    pub fn render_lighting_panel(
        &mut self,
        device: &Device,
        config: &DeviceConfig,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let device_id = device.id.clone();
        let zone_index = self
            .device_ui(&device_id)
            .map(|u| u.zone)
            .unwrap_or(0)
            .min(config.lighting.len().saturating_sub(1));
        let Some(zone) = config.lighting.get(zone_index).cloned() else {
            return div().into_any_element();
        };
        let drag = self.drag;

        let zone_segments: Vec<Segment> = config
            .lighting
            .iter()
            .enumerate()
            .map(|(i, z)| {
                let id = device_id.clone();
                Segment {
                    label: t(z.zone.label_key()),
                    selected: i == zone_index,
                    on_click: Box::new(cx.listener(move |this, _, _, cx| {
                        if let Some(ui) = this.device_ui_mut(&id) {
                            ui.zone = i;
                        }
                        cx.notify();
                    })),
                }
            })
            .collect();

        let effect_segments: Vec<Segment> = Effect::ALL
            .iter()
            .map(|e| {
                let e = *e;
                let id = device_id.clone();
                Segment {
                    label: t(e.label_key()),
                    selected: zone.effect == e,
                    on_click: Box::new(cx.listener(move |this, _, _, cx| {
                        if let Some(z) = this.store.config_mut(&id).and_then(|c| c.lighting.get_mut(zone_index)) {
                            z.effect = e;
                        }
                        cx.notify();
                    })),
                }
            })
            .collect();

        let mut body = div().flex().flex_col().gap(space::XL);
        if config.lighting.len() > 1 {
            body = body.child(section(t("OGH_LIGHTING_ZONE")).child(segmented("zones", zone_segments)));
        }
        body = body.child(section(t("DEVICE_LIGHTING_EFFECT_DROPDOWN_HEADER")).child(segmented("effects", effect_segments)));

        if matches!(zone.effect, Effect::Fixed | Effect::Breathing) {
            let current = hue_color(zone.hue);
            let swatches = div().flex().gap(space::SM).children(SWATCHES.iter().enumerate().map(|(i, hue)| {
                let hue = *hue;
                let id = device_id.clone();
                let selected = (zone.hue - hue).abs() < 0.5;
                div()
                    .id(ElementId::NamedInteger("swatch".into(), i as u64))
                    .size(px(28.))
                    .rounded(radius::PILL)
                    .cursor_pointer()
                    .bg(hue_color(hue))
                    .border_2()
                    .border_color(if selected { color::text() } else { color::surface() })
                    .when(selected, |d| d.shadow(glow(hue_color(hue), 0.8)))
                    .hover(|s| s.border_color(color::text_secondary()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(z) = this.store.config_mut(&id).and_then(|c| c.lighting.get_mut(zone_index)) {
                            z.hue = hue;
                        }
                        cx.notify();
                    }))
            }));
            let hue_slider = value_slider(
                SliderId::Hue,
                zone.hue / 360.0,
                drag == Some(DragTarget::Slider(SliderId::Hue)),
                TrackStyle::Hue,
                current,
                &self.bounds,
                cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                    this.begin_drag(DragTarget::Slider(SliderId::Hue), ev.position, cx)
                }),
                window,
                cx,
            );
            body = body.child(
                section(t("DEVICE_LIGHTING_COLOR_PICKER_HEADER"))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(space::MD)
                            .child(
                                div()
                                    .size(px(44.))
                                    .rounded(radius::LG)
                                    .bg(current)
                                    .shadow(glow(current, 0.7)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_size(text_size::LARGE)
                                            .font_weight(FontWeight::BOLD)
                                            .font_family(crate::fonts::mono_family())
                                            .child(hex_of(current)),
                                    )
                                    .child(
                                        div()
                                            .text_size(text_size::CAPTION)
                                            .text_color(color::text_muted())
                                            .child(format!("{} {}°", t("OGH_HUE"), zone.hue.round() as u32)),
                                    ),
                            ),
                    )
                    .child(swatches)
                    .child(hue_slider),
            );
        }

        if matches!(zone.effect, Effect::Cycle | Effect::Breathing) {
            let rate = value_slider(
                SliderId::Speed,
                (zone.period_ms as f32 - 1000.0) / 19000.0,
                drag == Some(DragTarget::Slider(SliderId::Speed)),
                TrackStyle::Fill,
                color::text(),
                &self.bounds,
                cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                    this.begin_drag(DragTarget::Slider(SliderId::Speed), ev.position, cx)
                }),
                window,
                cx,
            );
            body = body.child(section(t("DEVICE_LIGHTING_EFFECT_RATE_HEADER")).child(value_row(rate, format!("{} ms", zone.period_ms))));
        }

        if zone.effect != Effect::Off {
            let brightness = value_slider(
                SliderId::Brightness,
                (zone.brightness as f32 - 1.0) / 99.0,
                drag == Some(DragTarget::Slider(SliderId::Brightness)),
                TrackStyle::Fill,
                color::text(),
                &self.bounds,
                cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                    this.begin_drag(DragTarget::Slider(SliderId::Brightness), ev.position, cx)
                }),
                window,
                cx,
            );
            body = body.child(
                section(t("DEVICE_LIGHTING_EFFECT_BRIGHTNESS_HEADER"))
                    .child(value_row(brightness, format!("{}%", zone.brightness))),
            );
        }
        body.into_any_element()
    }
}

/// A slider with its value printed on the right.
pub fn value_row(slider: Div, value: String) -> Div {
    div()
        .flex()
        .items_center()
        .gap(space::MD)
        .child(div().flex_1().child(slider))
        .child(
            div()
                .w(px(72.))
                .text_right()
                .text_size(text_size::BODY)
                .font_weight(FontWeight::BOLD)
                .font_features(crate::fonts::tabular())
                .child(value),
        )
}
