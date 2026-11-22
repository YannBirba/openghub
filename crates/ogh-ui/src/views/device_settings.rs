//! On-board memory, webcam image and per-device settings panels.

use gpui_kit::assets::IconName;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::app::{DragTarget, OpenGHubApp};
use crate::i18n::{t, t_args};
use crate::mock::{Device, DeviceConfig, default_config};
use crate::widgets::pill;
use crate::widgets::FocusRing;
use crate::theme::{color, radius, space, text_size};
use crate::views::lighting::value_row;
use crate::widgets::{
    Segment, SliderId, TrackStyle, ghost_button, icon, section, segmented, toggle_row, value_slider,
};

impl OpenGHubApp {
    pub fn render_onboard_panel(&mut self, device: &Device, cx: &mut Context<Self>) -> AnyElement {
        let count = device.capabilities.onboard_profiles.unwrap_or(0);
        let id_toggle = device.id.clone();
        let device_id_save = device.id.clone();
        let enabled = device.onboard_mode;
        let active = device.onboard_active;
        let slots = div().flex().flex_col().gap(space::XS).children((0..count).map(|i| {
            let id = device.id.clone();
            let is_active = i == active;
            let info = device.onboard_slots.get(i).cloned().unwrap_or_default();
            div()
                .id(ElementId::NamedInteger("onboard-slot".into(), i as u64))
                .flex()
                .items_center()
                .gap(space::MD)
                .px(space::MD)
                .py(px(10.))
                .rounded(radius::MD)
                .border_1()
                .border_color(if is_active && enabled { color::accent().opacity(0.45) } else { color::border() })
                .bg(if is_active && enabled { color::accent_soft() } else { color::bg_raised() })
                .when(enabled, |d| d.cursor_pointer().hover(|s| s.bg(color::surface_2())))
                .when(!enabled, |d| d.opacity(0.5))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let mut selected = false;
                    if let Some(d) = this.store.device_mut(&id) {
                        if d.onboard_mode {
                            d.onboard_active = i;
                            selected = true;
                        }
                    }
                    if selected {
                        this.agent_call(
                            ogh_protocol::Verb::Set,
                            format!("/onboard_profiles/{id}/active_profile"),
                            serde_json::json!({"onboardSlotId": format!("PROFILE_{}", i + 1)}),
                            cx,
                        );
                    }
                    cx.notify();
                }))
                .child(icon(
                    IconName::MemoryStick,
                    px(16.),
                    if is_active && enabled { color::accent() } else { color::text_muted() },
                ))
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(div().text_size(text_size::BODY).child(if info.empty || info.name.is_empty() {
                            t_args("OGH_ONBOARD_SLOT", &[("N", &(i + 1).to_string())])
                        } else {
                            // Names written by G HUB are localisation keys.
                            t(&info.name)
                        }))
                        .child(
                            div()
                                .text_size(text_size::CAPTION)
                                .text_color(color::text_muted())
                                .child(t_args("OGH_ONBOARD_USED", &[("STORAGE", &info.used_percent.to_string())])),
                        ),
                )
                .when(!info.enabled, |d| d.child(pill(t("OGH_ONBOARD_DISABLED"), color::text_muted())))
                .when(is_active, |d| {
                    d.child(
                        div()
                            .text_size(text_size::CAPTION)
                            .text_color(color::text_muted())
                            .child(t("APPLICATION_BAR_ACTIVE_PROFILE")),
                    )
                })
        }));
        div()
            .flex()
            .flex_col()
            .gap(space::LG)
            .child(Self::onboard_mode_toggle("onboard-toggle", id_toggle, enabled, cx))
            .child(
                section(t("APPLICATION_OVERLAY_PROFILES_TITLE"))
                    .child(
                        div()
                            .text_size(text_size::CAPTION)
                            .text_color(color::text_muted())
                            .child(t_args("OGH_ONBOARD_USED", &[("STORAGE", &device.onboard_storage.to_string())])),
                    )
                    .child(slots),
            )
            .when(enabled, |d| {
                // F-ONB-12: while the profile is written (seconds of HID
                // traffic), the button shows it and cannot start another write.
                if self.onboard_saving.contains(&device_id_save) {
                    let spin = icon(IconName::LoaderCircle, px(14.), color::accent()).with_animation(
                        "onboard-saving-spin",
                        Animation::new(std::time::Duration::from_millis(900)).repeat(),
                        |svg, delta| svg.with_transformation(Transformation::rotate(percentage(delta))),
                    );
                    return d.child(
                        div()
                            .id("onboard-saving")
                            .flex()
                            .items_center()
                            .gap(space::SM)
                            .px(space::LG)
                            .py(px(7.))
                            .rounded(radius::MD)
                            .border_1()
                            .border_color(color::accent().opacity(0.45))
                            .bg(color::accent_soft())
                            .text_size(text_size::SMALL)
                            .text_color(color::accent())
                            .child(spin)
                            .child(t("OGH_ONBOARD_SAVING")),
                    );
                }
                d.child(div().flex().child(ghost_button(
                    "onboard-save",
                    t("OGH_ONBOARD_SAVE_HERE"),
                    cx.listener(move |this, _, _, cx| this.save_to_onboard(device_id_save.clone(), cx)),
                )))
            })
            .into_any_element()
    }

    /// Writes the active profile into the selected onboard slot, showing
    /// the write in progress (F-ONB-12) and its outcome.
    fn save_to_onboard(&mut self, device_id: String, cx: &mut Context<Self>) {
        let Some(client) = self.agent.clone() else { return };
        if !self.onboard_saving.insert(device_id.clone()) {
            return;
        }
        let slot = self.store.device(&device_id).map_or(0, |d| d.onboard_active) + 1;
        let profile = self.store.active_profile.clone();
        let profile_name = self
            .store
            .profiles
            .iter()
            .find(|p| p.id == profile)
            .map(|p| t(&p.name).to_string())
            .unwrap_or_default();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let path = format!("/onboard_profiles/{device_id}/profile");
            let body = serde_json::json!({"onboardSlotId": format!("PROFILE_{slot}"), "profileId": profile});
            let resp = cx
                .background_spawn(async move { client.request(ogh_protocol::Verb::Set, &path, Some(body)) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.onboard_saving.remove(&device_id);
                if resp.code().is_success() {
                    this.push_toast(
                        t_args("DEVICE_SETTINGS_ONBOARD_PROFILE_SAVED", &[("PROFILE", &profile_name)]),
                        crate::app::NoticeKind::Success,
                        cx,
                    );
                } else {
                    this.push_toast(
                        t_args("OGH_AGENT_WRITE_FAILED", &[("CODE", resp.code().as_str())]),
                        crate::app::NoticeKind::Warning,
                        cx,
                    );
                }
                this.refresh_from_agent(cx);
            });
        })
        .detach();
    }

    pub fn render_camera_panel(&mut self, config: &DeviceConfig, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(cam) = config.camera.clone() else {
            return div().into_any_element();
        };
        let device_id = self.current_device_id().unwrap_or_default();
        // Real camera: every control it exposes, as read by the agent.
        if let Some(controls) = self.cam_controls.get(&device_id).cloned().filter(|c| !c.is_empty()) {
            return self.render_camera_controls(&device_id, &controls, window, cx);
        }
        let drag = self.drag;
        let mut sliders = div().flex().flex_col().gap(space::LG);
        for (id, label, value) in [
            (SliderId::CamZoom, "WEBCAM_CAMERA_ZOOM", cam.zoom),
            (SliderId::CamBrightness, "WEBCAM_VIDEO_BRIGHTNESS", cam.brightness),
            (SliderId::CamContrast, "WEBCAM_VIDEO_CONTRAST", cam.contrast),
            (SliderId::CamSaturation, "WEBCAM_COLOR_SATURATION", cam.saturation),
        ] {
            let slider = value_slider(
                id,
                value,
                drag == Some(DragTarget::Slider(id)),
                TrackStyle::Fill,
                color::text(),
                &self.bounds,
                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    this.begin_drag(DragTarget::Slider(id), ev.position, cx)
                }),
                window,
                cx,
            );
            sliders = sliders.child(
                section(t(label)).child(value_row(slider, format!("{}%", (value * 100.0).round() as u32))),
            );
        }
        let id_af = device_id.clone();
        let id_ae = device_id.clone();
        let preview = self
            .store
            .device(&device_id)
            .cloned()
            .and_then(|d| self.model_art(&d, cx))
            .and_then(|a| a.views.clone())
            .and_then(|v| v.views.first().map(|view| view.path.clone()))
            .and_then(|path| self.depot_image(&path, crate::views::official_art::device_px(), cx));
        div()
            .flex()
            .flex_col()
            .gap(space::XL)
            .when_some(preview, |d, image| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .h(px(180.))
                        .p(space::MD)
                        .rounded(radius::LG)
                        .bg(color::bg())
                        .border_1()
                        .border_color(color::border())
                        .child(img(image).h_full().w_full().object_fit(ObjectFit::Contain)),
                )
            })
            .child(sliders)
            .child(
                section(t("WEBCAM_CAMERA"))
                    .child(toggle_row(
                        "cam-af",
                        t("WEBCAM_CAMERA_AUTO_FOCUS"),
                        None,
                        cam.auto_focus,
                        cx.listener(move |this, checked: &bool, _, cx| {
                            if let Some(c) = this.store.config_mut(&id_af).and_then(|c| c.camera.as_mut()) {
                                c.auto_focus = *checked;
                            }
                            this.push_camera(&id_af, "focus", None, Some(*checked), cx);
                            cx.notify();
                        }),
                    ))
                    .child(toggle_row(
                        "cam-ae",
                        t("WEBCAM_AUTO_EXPOSURE"),
                        None,
                        cam.auto_exposure,
                        cx.listener(move |this, checked: &bool, _, cx| {
                            if let Some(c) = this.store.config_mut(&id_ae).and_then(|c| c.camera.as_mut()) {
                                c.auto_exposure = *checked;
                            }
                            this.push_camera(&id_ae, "exposure", None, Some(*checked), cx);
                            cx.notify();
                        }),
                    )),
            )
            .into_any_element()
    }

    /// One section per UVC control: an "auto" switch when the camera has an
    /// automatic mode, and a slider (inactive while automatic).
    fn render_camera_controls(
        &mut self,
        device_id: &str,
        controls: &[crate::agent_sync::WebcamControl],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let drag = self.drag;
        let mut body = div().flex().flex_col().gap(space::LG);
        // F-CAM-02: presets of each setting group; choosing one assigns its
        // card to the camera's slot and the agent applies it.
        let groups = self.cam_presets.get(device_id).cloned().unwrap_or_default();
        for (g, group) in groups.into_iter().enumerate() {
            // Wrapping chips (any number of presets, long names); the
            // selection fades between chips on a spring.
            let chips = group.options.iter().enumerate().map(|(o, (card_id, label))| {
                let selected = group.current.as_deref() == Some(card_id.as_str());
                let k = gpui_kit::base::spring(
                    ElementId::Name(format!("cam-preset-{device_id}-{g}-{o}").into()),
                    if selected { 1.0 } else { 0.0 },
                    crate::theme::motion::spring_control(),
                    window,
                    cx,
                )
                .clamp(0.0, 1.0);
                let slot = group.slot.clone();
                let card = card_id.clone();
                let dev = device_id.to_owned();
                div()
                    .id(ElementId::Name(format!("cam-preset-{g}-{o}").into()))
                    .px(space::MD)
                    .py(px(6.))
                    .rounded(radius::PILL)
                    .border_1()
                    .border_color(color::border().blend(color::accent().opacity(0.55 * k)))
                    .bg(color::surface().blend(color::accent_soft().opacity(k)))
                    .text_size(text_size::SMALL)
                    .text_color(color::text_secondary().blend(color::accent().opacity(k)))
                    .cursor_pointer()
                    .focus_ring()
                    .hover(|s| s.bg(color::surface_2()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(gr) = this.cam_presets.get_mut(&dev).and_then(|gs| gs.iter_mut().find(|x| x.slot == slot)) {
                            gr.current = Some(card.clone());
                        }
                        this.agent_call(
                            ogh_protocol::Verb::Set,
                            "/profiles/persistent_features",
                            serde_json::json!({"assignments": [{"slotId": slot, "cardId": card}]}),
                            cx,
                        );
                        this.refresh_later(std::time::Duration::from_millis(400), cx);
                        cx.notify();
                    }))
                    .child(label.clone())
            });
            body = body.child(
                section(t(group.title)).child(div().flex().flex_wrap().gap(px(6.)).children(chips)),
            );
        }
        for (i, c) in controls.iter().enumerate() {
            let Ok(n) = u8::try_from(i) else { break };
            let id = SliderId::CamControl(n);
            let (label, auto_label) = camera_labels(&c.name);
            let mut sec = section(t(label));
            if c.auto_supported {
                let dev = device_id.to_owned();
                let name = c.name.clone();
                sec = sec.child(toggle_row(
                    ElementId::NamedInteger("cam-auto".into(), i as u64),
                    t(auto_label),
                    None,
                    c.auto,
                    cx.listener(move |this, checked: &bool, _, cx| {
                        if let Some(c) = this.cam_controls.get_mut(&dev).and_then(|cs| cs.iter_mut().find(|c| c.name == name)) {
                            c.auto = *checked;
                        }
                        this.push_camera(&dev, &name, None, Some(*checked), cx);
                        cx.notify();
                    }),
                ));
            }
            let auto = c.auto_supported && c.auto;
            let slider = value_slider(
                id,
                c.frac(),
                drag == Some(DragTarget::Slider(id)),
                TrackStyle::Fill,
                color::text(),
                &self.bounds,
                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    this.begin_drag(DragTarget::Slider(id), ev.position, cx)
                }),
                window,
                cx,
            );
            let row = value_row(slider, format!("{}%", (c.frac() * 100.0).round() as u32));
            sec = sec.child(div().when(auto, |d| d.opacity(0.4).occlude()).child(row));
            body = body.child(sec);
        }
        body.into_any_element()
    }

    /// Onboard memory mode switch (memory panel and device settings, F-DEV-05).
    fn onboard_mode_toggle(id: &'static str, device_id: String, enabled: bool, cx: &mut Context<Self>) -> Div {
        toggle_row(
            id,
            t("DEVICE_SETTINGS_ONBOARD_MEMORY_HEADER"),
            Some(t("OGH_ONBOARD_MODE_DESCRIPTION")),
            enabled,
            cx.listener(move |this, checked: &bool, _, cx| {
                if let Some(d) = this.store.device_mut(&device_id) {
                    d.onboard_mode = *checked;
                }
                this.agent_call(
                    ogh_protocol::Verb::Set,
                    format!("/onboard_profiles/{device_id}/onboard_mode"),
                    serde_json::json!({"onboardMode": checked}),
                    cx,
                );
                cx.notify();
            }),
        )
    }

    pub fn render_device_settings_panel(&mut self, device: &Device, cx: &mut Context<Self>) -> AnyElement {
        let caps = &device.capabilities;
        let mut body = div().flex().flex_col().gap(space::XL);

        let info = |label: SharedString, value: String| {
            div()
                .flex()
                .justify_between()
                .py(px(6.))
                .text_size(text_size::SMALL)
                .child(div().text_color(color::text_muted()).child(label))
                .child(div().text_color(color::text()).font_family(crate::fonts::mono_family()).child(value))
        };
        body = body.child(
            section(t("DEVICE_SETTINGS_FIRMWARE_HEADER"))
                .child(info(t("OGH_INFO_MODEL"), device.display_name.clone()))
                .child(info(t("OGH_INFO_CONNECTION"), t(device.connection.label_key()).to_string()))
                .child(info("PID".into(), format!("0x{:04X}", device.pid)))
                .child(info(t("OGH_INFO_FIRMWARE"), device.firmware.to_string()))
                .child(info(t("OGH_INFO_SIGNATURE"), device.signature.clone())),
        );

        // F-DEV-05: like G HUB's device settings, the onboard memory mode
        // is set here too (same switch as the onboard memory panel).
        if caps.onboard_profiles.is_some() {
            body = body.child(Self::onboard_mode_toggle(
                "device-settings-onboard-toggle",
                device.id.clone(),
                device.onboard_mode,
                cx,
            ));
        }

        if caps.angle_snapping {
            let id = device.id.clone();
            body = body.child(toggle_row(
                "angle-snapping",
                t("DEVICE_SETTINGS_ANGLE_SNAPPING"),
                None,
                device.angle_snapping,
                cx.listener(move |this, checked: &bool, _, cx| {
                    if let Some(d) = this.store.device_mut(&id) {
                        d.angle_snapping = *checked;
                    }
                    cx.notify();
                }),
            ));
        }

        if caps.sleep_timer {
            let segments = [1u32, 5, 10, 30]
                .into_iter()
                .map(|m| {
                    let id = device.id.clone();
                    Segment {
                        label: t_args("OGH_MINUTES", &[("N", &m.to_string())]),
                        selected: device.sleep_minutes == m,
                        on_click: Box::new(cx.listener(move |this, _, _, cx| {
                            if let Some(d) = this.store.device_mut(&id) {
                                d.sleep_minutes = m;
                            }
                            cx.notify();
                        })),
                    }
                })
                .collect();
            body = body.child(section(t("DEVICE_SETTINGS_SLEEP_AFTER")).child(segmented("sleep", segments)));
        }

        let id = device.id.clone();
        body = body.child(div().flex().child(ghost_button(
            "device-restore",
            t("DEVICE_DPI_PANEL_RESTORE_DEFAULT_BUTTON"),
            cx.listener(move |this, _, _, cx| {
                let defaults = this.store.device(&id).map(default_config);
                if let (Some(d), Some(c)) = (defaults, this.store.config_mut(&id)) {
                    *c = d;
                }
                cx.notify();
            }),
        )));
        body.into_any_element()
    }
}

/// `(label, automatic-mode label)` of a webcam control.
fn camera_labels(name: &str) -> (&'static str, &'static str) {
    match name {
        "brightness" => ("WEBCAM_VIDEO_BRIGHTNESS", "OGH_AUTO"),
        "contrast" => ("WEBCAM_VIDEO_CONTRAST", "OGH_AUTO"),
        "saturation" => ("WEBCAM_COLOR_SATURATION", "OGH_AUTO"),
        "sharpness" => ("WEBCAM_VIDEO_SHARPNESS", "OGH_AUTO"),
        "whiteBalance" => ("WEBCAM_WHITE_BALANCE", "WEBCAM_AUTO_WHITE_BALANCE"),
        "gain" => ("OGH_CAM_GAIN", "OGH_AUTO"),
        "backlightCompensation" => ("OGH_CAM_BACKLIGHT", "OGH_AUTO"),
        "zoom" => ("WEBCAM_CAMERA_ZOOM", "OGH_AUTO"),
        "focus" => ("OGH_CAM_FOCUS", "WEBCAM_CAMERA_AUTO_FOCUS"),
        "exposure" => ("OGH_CAM_EXPOSURE", "WEBCAM_AUTO_EXPOSURE"),
        _ => ("OGH_CAM_OTHER", "OGH_AUTO"),
    }
}
