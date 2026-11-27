//! Racing wheel panel (F-WHL-01): operating range, sensitivity, centering
//! spring and G HUB's "restore defaults", plus the axis monitor
//! (F-WHL-04) when the wheel reports its axes. Shown only for a device
//! whose capabilities announce an operating range.

use gpui_kit::base::spring;
use gpui_kit::prelude::*;
use gpui_kit::*;
use ogh_protocol::Verb;
use serde_json::Value;

use crate::app::{DragTarget, OpenGHubApp};
use crate::i18n::t;
use crate::mock::Device;
use crate::theme::{color, motion, radius, space, text_size};
use crate::views::lighting::value_row;
use crate::wheel::{pct_frac, AXES};

/// Label keys of [`AXES`] (G HUB's `WHEELS_AXIS_*`).
const AXIS_LABELS: [&str; AXES.len()] = [
    "WHEELS_AXIS_WHEEL",
    "WHEELS_AXIS_ACCELERATOR",
    "WHEELS_AXIS_BRAKE",
    "WHEELS_AXIS_CLUTCH",
    "WHEELS_AXIS_HANDBRAKE",
    "WHEELS_AXIS_AXIS_A",
    "WHEELS_AXIS_AXIS_B",
];
use crate::widgets::{ghost_button, section, toggle_row, value_slider, SliderId, TrackStyle};

impl OpenGHubApp {
    /// Sends the wheel settings of `device_id` to the agent.
    pub fn push_wheel(&mut self, device_id: &str, cx: &mut Context<Self>) {
        let Some(body) = self.store.device(device_id).and_then(|d| d.wheel.as_ref()).map(crate::wheel::WheelState::payload) else {
            return;
        };
        self.agent_call(Verb::Set, format!("/wheel/{device_id}/wheel_settings"), body, cx);
    }

    /// `/axis_monitor/event`: readings of each axis' device (`deviceId`,
    /// else the device on screen); redrawn only when one changed.
    pub fn axis_event(&mut self, event: &Value, cx: &mut Context<Self>) {
        let target = event
            .get("axes")
            .and_then(Value::as_array)
            .and_then(|a| a.first())
            .and_then(|a| a.get("deviceId"))
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or_else(|| self.current_device_id());
        let Some(id) = target else { return };
        let changed = self
            .store
            .device_mut(&id)
            .and_then(|d| d.wheel.as_mut())
            .is_some_and(|w| w.has_axes && w.axes.update(event));
        if changed {
            cx.notify();
        }
    }

    pub fn render_wheel_panel(&mut self, device: &Device, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(w) = device.wheel.clone() else {
            return div().into_any_element();
        };
        let drag = self.drag;
        let id = device.id.clone();
        let slider = |sid: SliderId, label: &'static str, frac: f32, this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            value_slider(
                sid,
                t(label),
                frac,
                drag == Some(DragTarget::Slider(sid)),
                TrackStyle::Fill,
                color::text(),
                &this.bounds,
                cx.listener(move |this, ev: &MouseDownEvent, _, cx| this.begin_drag(DragTarget::Slider(sid), ev.position, cx)),
                window,
                cx,
            )
        };
        let range = slider(SliderId::WheelRange, "WHEEL_OPERATING_RANGE", w.range_frac(), self, window, cx);
        let sens = slider(SliderId::WheelSensitivity, "WHEEL_SENSITIVITY", pct_frac(w.sensitivity), self, window, cx);
        let mut body = div()
            .flex()
            .flex_col()
            .gap(space::LG)
            .child(section(t("WHEEL_OPERATING_RANGE")).child(value_row(range, format!("{}°", w.range))))
            .child(section(t("WHEEL_SENSITIVITY")).child(value_row(sens, w.sensitivity.to_string())));
        if w.has_spring {
            let toggle_id = id.clone();
            let mut sec = section(t("WHEEL_CENTERING_SPRING_STRENGTH")).child(toggle_row(
                "wheel-center-spring",
                t("WHEEL_CENTERING_SPRING_OPTION"),
                None,
                w.spring_on,
                cx.listener(move |this, checked: &bool, _, cx| {
                    if let Some(w) = this.store.device_mut(&toggle_id).and_then(|d| d.wheel.as_mut()) {
                        w.spring_on = *checked;
                    }
                    this.push_wheel(&toggle_id, cx);
                    cx.notify();
                }),
            ));
            let strength = slider(SliderId::WheelSpring, "WHEEL_CENTERING_SPRING_STRENGTH", pct_frac(w.spring), self, window, cx);
            sec = sec.child(div().when(!w.spring_on, |d| d.opacity(0.4).occlude()).child(value_row(strength, w.spring.to_string())));
            body = body.child(sec);
        }
        if w.has_axes {
            body = body.child(axis_monitor(&w, window, cx));
        }
        let reset_id = id.clone();
        body.child(ghost_button(
            "wheel-restore-defaults",
            t("WHEEL_SETTINGS_RESTORE_DEFAULTS"),
            cx.listener(move |this, _: &ClickEvent, _, cx| {
                if let Some(w) = this.store.device_mut(&reset_id).and_then(|d| d.wheel.as_mut()) {
                    w.restore_defaults();
                }
                this.push_wheel(&reset_id, cx);
                cx.notify();
            }),
        ))
        .into_any_element()
    }
}

/// Steering angle and pedal bars; each bar springs to its new reading.
fn axis_monitor(w: &crate::wheel::WheelState, window: &mut Window, cx: &mut App) -> Div {
    let mut sec = section(t("WHEELS_AXIS_WHEEL"));
    if let Some(a) = w.axes.get("WHEEL") {
        let f = spring("wheel-axis-angle", a.frac(), motion::spring_value(), window, cx).clamp(0.0, 1.0);
        sec = sec.child(
            div()
                .flex()
                .items_center()
                .gap(space::MD)
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .h(px(6.))
                        .rounded(radius::PILL)
                        .bg(color::surface_3())
                        .child(div().absolute().top(px(-3.)).left(relative(f)).ml(px(-6.)).size(px(12.)).rounded(radius::PILL).bg(color::accent())),
                )
                .child(div().text_size(text_size::SMALL).child(format!("{}°", a.angle(w.range)))),
        );
    }
    for (i, (axis, label)) in AXES.iter().zip(AXIS_LABELS).enumerate().skip(1) {
        let Some(a) = w.axes.get(axis) else { continue };
        let f = spring(ElementId::NamedInteger("wheel-axis".into(), i as u64), a.frac(), motion::spring_value(), window, cx)
            .clamp(0.0, 1.0);
        sec = sec.child(
            div()
                .flex()
                .items_center()
                .gap(space::MD)
                .child(div().w(px(96.)).text_size(text_size::SMALL).text_color(color::text_muted()).child(t(label)))
                .child(
                    div()
                        .flex_1()
                        .h(px(6.))
                        .rounded(radius::PILL)
                        .bg(color::surface_3())
                        .child(div().h_full().w(relative(f)).rounded(radius::PILL).bg(color::accent())),
                ),
        );
    }
    sec
}
