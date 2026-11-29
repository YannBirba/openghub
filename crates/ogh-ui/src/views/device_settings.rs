//! On-board memory, webcam image and per-device settings panels.

use gpui_kit::assets::IconName;
use gpui_kit::prelude::*;
use gpui_kit::*;

use gpui_kit::base::spring;

use crate::agent_sync::angle_snapping_payload;
use crate::app::{DragTarget, OpenGHubApp};
use crate::theme::motion;
use crate::views::official_art::{aspect, selected_variant};
use crate::widgets::fit_art;

/// Longest onboard profile name (UTF-16 units), as `ogh_hid` enforces.
const ONBOARD_NAME_MAX: usize = 24;
use crate::i18n::{t, t_args};
use crate::mock::{Device, DeviceConfig, default_config};
use crate::widgets::pill;
use ogh_protocol::Verb;
use serde_json::json;
use crate::widgets::FocusRing;
use crate::theme::{color, radius, space, text_size};
use crate::views::lighting::value_row;
use crate::widgets::{
    ButtonKind, Segment, SliderId, TrackStyle, button, ghost_button, icon, section, segmented_spring, toggle_row,
    value_slider,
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
                        .child(match self.onboard_rename.as_ref().filter(|(d, s, _)| *d == device.id && *s == i + 1) {
                            Some((_, _, field)) => {
                                div()
                                    .id("onboard-rename-field")
                                    .w(px(220.))
                                    .on_click(|_, _, cx| cx.stop_propagation())
                                    .child(gpui_kit::component::input::Input::new(field))
                                    .into_any_element()
                            }
                            None => div()
                                .text_size(text_size::BODY)
                                .child(if info.empty || info.name.is_empty() {
                                    t_args("OGH_ONBOARD_SLOT", &[("N", &(i + 1).to_string())])
                                } else {
                                    // Names written by G HUB are localisation keys.
                                    t(&info.name)
                                })
                                .into_any_element(),
                        })
                        .child(
                            div()
                                .text_size(text_size::CAPTION)
                                .text_color(color::text_muted())
                                .child({
                                    let used = t_args("OGH_ONBOARD_USED", &[("STORAGE", &info.used_percent.to_string())]);
                                    if is_active {
                                        SharedString::from(format!("{used} · {}", t("APPLICATION_BAR_ACTIVE_PROFILE")))
                                    } else {
                                        used
                                    }
                                }),
                        ),
                )
                .when(!info.enabled, |d| d.child(pill(t("OGH_ONBOARD_DISABLED"), color::text_muted())))
                .child(self.onboard_slot_actions(&device.id, i + 1, info.enabled, cx))
        }));
        div()
            .flex()
            .flex_col()
            .gap(space::LG)
            .child(Self::onboard_mode_toggle("onboard-toggle", id_toggle, enabled, cx))
            .child(
                section(t("APPLICATION_OVERLAY_PROFILES_TITLE"))
                    // Memory use as a gauge: a thin track, the used part in
                    // neutral ink (the accent stays for the device's light).
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .child(
                                div()
                                    .font_family(crate::fonts::mono_family())
                                    .font_features(crate::fonts::tabular())
                                    .text_size(text_size::CAPTION)
                                    .text_color(color::text_muted())
                                    .child(t_args("OGH_ONBOARD_USED", &[("STORAGE", &device.onboard_storage.to_string())])),
                            )
                            .child(
                                div().w_full().h(px(4.)).rounded(px(2.)).bg(color::surface_3()).child(
                                    div()
                                        .h_full()
                                        .w(relative((device.onboard_storage as f32 / 100.0).clamp(0.0, 1.0)))
                                        .rounded(px(2.))
                                        .bg(if device.onboard_storage >= 90 { color::warning() } else { color::text_secondary() }),
                                ),
                            ),
                    )
                    .child(slots),
            )
            .when(enabled, |d| {
                // F-ONB-12: while the profile is written (seconds of HID
                // traffic), the button shows it and cannot start another write.
                let saving = self.onboard_saving.contains(&device_id_save);
                let label = if saving { t("OGH_ONBOARD_SAVING") } else { t("OGH_ONBOARD_SAVE_HERE") };
                d.child(div().flex().child(crate::widgets::button_busy(
                    "onboard-save",
                    label,
                    crate::widgets::ButtonKind::Ghost,
                    saving,
                    cx.listener(move |this, _, _, cx| this.save_to_onboard(device_id_save.clone(), cx)),
                )))
            })
            .into_any_element()
    }

    /// F-ONB-05/06/08: per-slot commands (G HUB's slot menu: enable /
    /// disable, restore the default profile; renaming).
    fn onboard_slot_actions(&self, device_id: &str, slot: usize, enabled: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let small = |id: &'static str, label: SharedString| {
            div()
                .id(ElementId::NamedInteger(id.into(), slot as u64))
                .px(space::SM)
                .py(px(3.))
                .rounded(radius::SM)
                .cursor_pointer()
                .focus_ring()
                .text_size(text_size::CAPTION)
                .font_weight(FontWeight::MEDIUM)
                .text_color(color::text_secondary())
                .hover(|s| s.bg(color::surface_2()).text_color(color::text()))
                .child(label)
        };
        let (d1, d2, d3) = (device_id.to_owned(), device_id.to_owned(), device_id.to_owned());
        div()
            .flex()
            .items_center()
            .gap(px(2.))
            .child(
                small(
                    "onboard-slot-enable",
                    t(if enabled { "DEVICE_SETTINGS_ONBOARD_DROPDOWN_MENU_DISABLE" } else { "DEVICE_SETTINGS_ONBOARD_DROPDOWN_MENU_ENABLE" }),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    let route = if enabled { "disable_profile" } else { "enable_profile" };
                    this.onboard_slot_op(&d1, slot, route, serde_json::json!({}), cx);
                })),
            )
            .child(
                div()
                    .id(ElementId::NamedInteger("onboard-slot-rename".into(), slot as u64))
                    .p(px(4.))
                    .rounded(radius::SM)
                    .cursor_pointer()
                    .focus_ring()
                    .hover(|s| s.bg(color::surface_2()))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.start_onboard_rename(d2.clone(), slot, window, cx);
                    }))
                    .child(icon(IconName::Pencil, px(13.), color::text_muted())),
            )
            .child(
                div()
                    .id(ElementId::NamedInteger("onboard-slot-restore".into(), slot as u64))
                    .p(px(4.))
                    .rounded(radius::SM)
                    .cursor_pointer()
                    .focus_ring()
                    .hover(|s| s.bg(color::surface_2()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.ask_confirm_as(
                            t("DEVICE_SETTINGS_ONBOARD_DROPDOWN_RESTORE_DEFAULT"),
                            t_args("OGH_ONBOARD_SLOT", &[("N", &slot.to_string())]),
                            t("DEVICE_SETTINGS_ONBOARD_DROPDOWN_RESTORE_DEFAULT"),
                            crate::app::ConfirmAction::RestoreOnboardSlot(d3.clone(), slot),
                            cx,
                        );
                    }))
                    .child(icon(IconName::RotateCcw, px(13.), color::text_muted())),
            )
    }

    /// Sends a one-slot onboard command (`/onboard_profiles/<id>/<route>`
    /// with `onboardSlotId` and `extra`), then shows the result.
    pub fn onboard_slot_op(&mut self, device_id: &str, slot: usize, route: &str, extra: serde_json::Value, cx: &mut Context<Self>) {
        let mut body = serde_json::json!({ "onboardSlotId": format!("PROFILE_{slot}") });
        if let (Some(b), serde_json::Value::Object(m)) = (body.as_object_mut(), extra) {
            b.extend(m);
        }
        if let Some(d) = self.store.device_mut(device_id) {
            if let Some(s) = d.onboard_slots.get_mut(slot - 1) {
                match route {
                    "enable_profile" => s.enabled = true,
                    "disable_profile" => s.enabled = false,
                    _ => {}
                }
            }
        }
        self.agent_calls(vec![(ogh_protocol::Verb::Set, format!("/onboard_profiles/{device_id}/{route}"), body)], cx);
        self.refresh_later(std::time::Duration::from_millis(600), cx);
        cx.notify();
    }

    /// F-ONB-08: opens the name field of onboard `slot`.
    fn start_onboard_rename(&mut self, device_id: String, slot: usize, window: &mut Window, cx: &mut Context<Self>) {
        use gpui_kit::component::input::{InputEvent, InputState};
        let name = self
            .store
            .devices
            .iter()
            .find(|d| d.id == device_id)
            .and_then(|d| d.onboard_slots.get(slot - 1))
            .map(|s| t(&s.name).to_string())
            .unwrap_or_default();
        let field = cx.new(|cx| InputState::new(window, cx));
        field.update(cx, |s, cx| {
            s.set_value(name, window, cx);
            s.focus(window, cx);
        });
        self.subscriptions.push(cx.subscribe_in(&field, window, |this, state, ev: &InputEvent, _, cx| match ev {
            InputEvent::PressEnter { .. } => {
                let name = state.read(cx).value().trim().to_string();
                if let Some((device, slot, _)) = this.onboard_rename.take() {
                    if !name.is_empty() && name.encode_utf16().count() <= ONBOARD_NAME_MAX {
                        if let Some(s) = this.store.device_mut(&device).and_then(|d| d.onboard_slots.get_mut(slot - 1)) {
                            s.name = name.clone();
                        }
                        this.onboard_slot_op(&device, slot, "edit_profile", serde_json::json!({ "name": name }), cx);
                    }
                }
                cx.notify();
            }
            InputEvent::Blur => {
                this.onboard_rename = None;
                cx.notify();
            }
            _ => {}
        }));
        self.onboard_rename = Some((device_id, slot, field));
        cx.notify();
    }

    /// F-CAM-10: live video of the camera, started when its panel shows
    /// (the capture stops when the panel closes, see `render`).
    fn camera_preview_view(&mut self, device_id: &str, cx: &mut Context<Self>) -> AnyElement {
        // Only for the page shown: the page fading out is still rendered,
        // and `render` drops the preview when the camera panel is gone, so
        // restarting it here would reopen the camera at every frame of the
        // fade (EBUSY bursts, one orientation loop per frame, seen on Linux).
        let shown = matches!(&self.route, crate::app::Route::Device(id)
            if id == device_id && self.device_ui(id).and_then(|u| u.tool) == Some(crate::app::Tool::Camera));
        if shown && self.cam_preview.as_ref().is_none_or(|p| p.device_id != device_id) {
            let name = self.store.device(device_id).map(|d| d.display_name.to_string()).unwrap_or_default();
            self.cam_preview = Some(crate::camera_preview::Preview::start(device_id, &name));
            self.cam_orientation = None;
            // F-CAM-11: the orientation is asked about once a second while
            // the camera reports one.
            let mut client = self.agent.clone();
            let orientation_path = format!("/webcam/{device_id}/orientation");
            // Repaints while frames come; ends with the preview.
            cx.spawn(async move |this, cx| {
                let mut seen = 0;
                let mut tick = 0u64;
                loop {
                    cx.background_executor().timer(std::time::Duration::from_millis(1000 / crate::camera_preview::FPS)).await;
                    tick += 1;
                    if let Some(c) = client.as_ref().filter(|_| tick % crate::camera_preview::FPS == 1).cloned() {
                        let path = orientation_path.clone();
                        let resp = cx.background_spawn(async move { c.get(&path) }).await;
                        if !resp.code().is_success() {
                            client = None;
                        }
                        let mode = resp
                            .payload
                            .as_ref()
                            .and_then(|p| p.to_value()["orientation"].as_str().map(str::to_owned));
                        let _ = this.update(cx, |this, cx| {
                            if this.cam_orientation != mode {
                                if let Some(p) = this.cam_preview.as_ref() {
                                    p.set_quarter_turns(mode.as_deref().map_or(0, crate::camera_preview::quarter_turns));
                                }
                                this.cam_orientation = mode;
                                cx.notify();
                            }
                        });
                    }
                    let alive = this.update(cx, |this, cx| match this.cam_preview.as_ref() {
                        Some(p) => {
                            let (n, _) = p.latest();
                            if n != seen {
                                seen = n;
                                cx.notify();
                            }
                            true
                        }
                        None => false,
                    });
                    if !matches!(alive, Ok(true)) {
                        break;
                    }
                }
            })
            .detach();
        }
        let (frame, error) = self.cam_preview.as_ref().map_or((None, None), |p| (p.latest().1, p.error()));
        let portrait = self.cam_orientation.as_deref().is_some_and(|o| o.starts_with("PORTRAIT"));
        let video = div()
            .flex()
            .items_center()
            .justify_center()
            .w_full()
            .h(px(200.))
            .rounded(radius::LG)
            .overflow_hidden()
            .bg(color::bg())
            .border_1()
            .border_color(color::border())
            .child(match frame {
                Some(image) => img(image).size_full().object_fit(ObjectFit::Contain).into_any_element(),
                None => div()
                    .text_size(text_size::SMALL)
                    .text_color(color::text_muted())
                    .child(if error.is_some() { t("WEBCAM_ERROR_TITLE") } else { t("OGH_CAM_PREVIEW_STARTING") })
                    .into_any_element(),
            });
        // F-CAM-11: G HUB's note on portrait video.
        div()
            .flex()
            .flex_col()
            .gap(space::SM)
            .child(video)
            .when(portrait, |d| {
                d.child(div().text_size(text_size::SMALL).text_color(color::text_muted()).child(t("WEBCAM_ORIENTATION_TEXT")))
            })
            .into_any_element()
    }

    /// F-CAM-02: opens the name field of the user's preset `card`.
    fn start_camera_rename(&mut self, card: String, window: &mut Window, cx: &mut Context<Self>) {
        use gpui_kit::component::input::{InputEvent, InputState};
        let name = self.cam_cards.iter().find(|c| c.id == card).map(|c| c.name.clone()).unwrap_or_default();
        let field = cx.new(|cx| InputState::new(window, cx));
        field.update(cx, |s, cx| {
            s.set_value(name, window, cx);
            s.focus(window, cx);
        });
        self.subscriptions.push(cx.subscribe_in(&field, window, |this, state, ev: &InputEvent, _, cx| match ev {
            InputEvent::PressEnter { .. } => {
                let name = state.read(cx).value().trim().to_string();
                this.commit_camera_rename(name, cx);
            }
            InputEvent::Blur => {
                this.cam_rename = None;
                cx.notify();
            }
            _ => {}
        }));
        self.cam_rename = Some((card, field));
        cx.notify();
    }

    /// Saves the renamed preset card (an empty name keeps the old one).
    fn commit_camera_rename(&mut self, name: String, cx: &mut Context<Self>) {
        let Some((id, _)) = self.cam_rename.take() else { return };
        cx.notify();
        if name.is_empty() {
            return;
        }
        let Some(card) = self.cam_cards.iter_mut().find(|c| c.id == id) else { return };
        if card.name == name {
            return;
        }
        card.name = name.clone();
        let Ok(value) = serde_json::to_value(&*card) else { return };
        for gr in self.cam_presets.values_mut().flatten() {
            if let Some(o) = gr.options.iter_mut().find(|o| o.0 == id) {
                o.1 = name.clone().into();
            }
        }
        self.agent_calls(vec![(ogh_protocol::Verb::Set, "/card".into(), value)], cx);
        self.refresh_later(std::time::Duration::from_millis(400), cx);
    }

    /// F-CAM-02: a new preset of the user's, copied from the group's current
    /// card and named like G HUB's ("NEW VIDEO MODE", "… 2"), then chosen.
    fn duplicate_camera_preset(&mut self, device_id: &str, group: &crate::agent_sync::CamPresetGroup, cx: &mut Context<Self>) {
        let attr = group.slot.rsplit(':').next().unwrap_or_default().to_owned();
        let base = group
            .current
            .as_ref()
            .and_then(|id| self.cam_cards.iter().find(|c| &c.id == id))
            .or_else(|| self.cam_cards.iter().find(|c| c.attribute.as_str() == attr))
            .cloned();
        let Some(mut card) = base else { return };
        let stem = t(if attr == "IMAGE_SETTINGS" { "WEBCAM_NEW_VIDEO_CARD_DEFAULT" } else { "WEBCAM_NEW_CAMERA_CARD_DEFAULT" }).to_string();
        let taken = |n: &str| self.cam_cards.iter().any(|c| c.name == n);
        let name = (1..)
            .map(|i| if i == 1 { stem.clone() } else { format!("{stem} {i}") })
            .find(|n| !taken(n))
            .unwrap_or(stem);
        card.id = self.store.new_id();
        card.name = name;
        card.read_only = false;
        for body in [&mut card.image_settings, &mut card.exposure_settings, &mut card.focus_settings].into_iter().flatten() {
            body.0.remove("manualCard");
        }
        if let Some(crop) = card.crop_settings.as_mut() {
            crop.manual_card = false;
        }
        let Ok(value) = serde_json::to_value(&card) else { return };
        let id = card.id.clone();
        self.cam_cards.push(card);
        if let Some(gr) = self.cam_presets.get_mut(device_id).and_then(|gs| gs.iter_mut().find(|x| x.slot == group.slot)) {
            gr.current = Some(id.clone());
        }
        self.agent_calls(
            vec![
                (ogh_protocol::Verb::Set, "/card".into(), value),
                (
                    ogh_protocol::Verb::Set,
                    "/profiles/persistent_features".into(),
                    serde_json::json!({"assignments": [{"slotId": group.slot, "cardId": id}]}),
                ),
            ],
            cx,
        );
        self.refresh_later(std::time::Duration::from_millis(400), cx);
        cx.notify();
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
                    // F-ONB-11: G HUB's message for an effect that does not
                    // fit, named after its card.
                    let event = resp.payload.as_ref().map(|p| p.to_value()).unwrap_or_default();
                    let message = match crate::agent_sync::effect_too_large(&event) {
                        Some(uid) => {
                            let name = this.store.cards.iter().find(|c| c.id == uid).map(|c| t(&c.name).to_string());
                            t_args("PROGRESS_EFFECT_ERROR", &[("ERROR", name.as_deref().unwrap_or(uid))])
                        }
                        None => t_args("OGH_AGENT_WRITE_FAILED", &[("CODE", resp.code().as_str())]),
                    };
                    this.push_toast(message, crate::app::NoticeKind::Warning, cx);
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
                t(label),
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
        let mut body = div().flex().flex_col().gap(space::LG).child(self.camera_preview_view(device_id, cx));
        // F-CAM-12: in broadcast mode the camera is left to other software:
        // its settings fade out on a spring and take no input.
        let broadcast = self.cam_broadcast.get(device_id).copied().unwrap_or(false);
        if self.cam_broadcast.contains_key(device_id) {
            let dev = device_id.to_owned();
            body = body.child(toggle_row(
                "cam-broadcast",
                t("OGH_CAM_BROADCAST_MODE"),
                Some(t("WEBCAM_BROADCAST_MODE_CONFIG_TEXT")),
                broadcast,
                cx.listener(move |this, checked: &bool, _, cx| {
                    this.cam_broadcast.insert(dev.clone(), *checked);
                    this.agent_call(Verb::Set, format!("/uvc/{dev}/global/settings"), json!({ "value": *checked }), cx);
                    cx.notify();
                }),
            ));
        }
        let mut settings = div().flex().flex_col().gap(space::LG);
        // F-CAM-02: presets of each setting group; choosing one assigns its
        // card to the camera's slot and the agent applies it.
        let groups = self.cam_presets.get(device_id).cloned().unwrap_or_default();
        for (g, group) in groups.into_iter().enumerate() {
            // Wrapping chips (any number of presets, long names); the
            // selection fades between chips on a spring.
            let chips = group.options.iter().enumerate().map(|(o, (card_id, label))| {
                let selected = group.current.as_deref() == Some(card_id.as_str());
                let slot = group.slot.clone();
                let card = card_id.clone();
                let dev = device_id.to_owned();
                self.camera_chip(format!("cam-preset-{device_id}-{g}-{o}"), label.clone(), selected, window, cx, move |this, cx| {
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
                })
            }).collect::<Vec<_>>();
            // Duplicate the current preset into a new one of the user's;
            // delete the current one when it is one of the user's.
            let dup = {
                let dev = device_id.to_owned();
                let group = group.clone();
                ghost_button(
                    ElementId::NamedInteger("cam-preset-dup".into(), g as u64),
                    t("WEBCAM_DUPLICATE_PRESET"),
                    cx.listener(move |this, _, _, cx| this.duplicate_camera_preset(&dev, &group, cx)),
                )
            };
            let deletable = group.current.as_ref().filter(|c| group.custom.contains(c)).cloned();
            let del = deletable.map(|card| {
                let slot = group.slot.clone();
                let fallback = group.fallback.clone();
                let name = group
                    .options
                    .iter()
                    .find(|o| o.0 == card)
                    .map(|o| o.1.to_string())
                    .unwrap_or_default();
                ghost_button(
                    ElementId::NamedInteger("cam-preset-del".into(), g as u64),
                    t("WEBCAM_DELETE_PRESET"),
                    cx.listener(move |this, _, _, cx| {
                        this.ask_confirm(
                            t("WEBCAM_DELETE_PRESET"),
                            t_args("WEBCAM_DELETE_DIALOG_TEXT", &[("NAME", &name)]),
                            crate::app::ConfirmAction::DeleteCameraPreset {
                                slot: slot.clone(),
                                card: card.clone(),
                                fallback: fallback.clone(),
                            },
                            cx,
                        )
                    }),
                )
            });
            let renaming = self
                .cam_rename
                .as_ref()
                .filter(|(card, _)| group.current.as_ref() == Some(card))
                .map(|(_, field)| field.clone());
            let actions = match renaming {
                // Enter keeps the name, Escape drops it.
                Some(field) => div().flex().gap(space::SM).child(
                    div().w(px(260.)).child(gpui_kit::component::input::Input::new(&field)),
                ),
                None => {
                    let ren = group.current.as_ref().filter(|c| group.custom.contains(c)).cloned().map(|card| {
                        ghost_button(
                            ElementId::NamedInteger("cam-preset-ren".into(), g as u64),
                            t("WEBCAM_RENAME_PRESET"),
                            cx.listener(move |this, _, window, cx| this.start_camera_rename(card.clone(), window, cx)),
                        )
                    });
                    div().flex().flex_wrap().gap(space::SM).child(dup).children(ren).children(del)
                }
            };
            settings = settings.child(
                section(t(group.title))
                    .child(div().flex().flex_wrap().gap(px(6.)).children(chips))
                    .child(actions),
            );
        }
        // F-CAM-13: G HUB's filters ("none" first); choosing one puts it in
        // the camera's `VIDEO_SETTINGS` slot and the agent applies it.
        if let Some(group) = self.cam_filters.get(device_id).cloned().filter(|g| g.options.len() > 1) {
            let chips = group.options.iter().enumerate().map(|(o, (card_id, label))| {
                let selected = group.current.as_deref() == Some(card_id.as_str());
                let slot = group.slot.clone();
                let card = card_id.clone();
                let dev = device_id.to_owned();
                self.camera_chip(format!("cam-filter-{device_id}-{o}"), label.clone(), selected, window, cx, move |this, cx| {
                    if let Some(gr) = this.cam_filters.get_mut(&dev) {
                        gr.current = Some(card.clone());
                    }
                    let (verb, assignment) = if card.is_empty() {
                        (Verb::Remove, json!({ "slotId": slot }))
                    } else {
                        (Verb::Set, json!({ "slotId": slot, "cardId": card }))
                    };
                    this.agent_call(verb, "/profiles/persistent_features", json!({ "assignments": [assignment] }), cx);
                    this.refresh_later(std::time::Duration::from_millis(400), cx);
                })
            }).collect::<Vec<_>>();
            settings = settings.child(section(t(group.title)).child(div().flex().flex_wrap().gap(px(6.)).children(chips)));
        }
        for (i, c) in controls.iter().enumerate() {
            let Ok(n) = u8::try_from(i) else { break };
            // F-CAM-18: compensations and tint follow the automatic modes.
            if !c.shown(controls) {
                continue;
            }
            // F-CAM-08 / F-CAM-09: Logitech extension controls.
            match c.name.as_str() {
                "fov" => {
                    // The two choices the agent offers (`min`, `max`).
                    let options = [c.min, c.max]
                        .into_iter()
                        .take(if c.max == c.min { 1 } else { 2 })
                        .map(|v| (v, t_args("WEBCAM_FOV_VALUE", &[("VALUE", &v.to_string())])))
                        .collect();
                    settings = settings.child(self.camera_choice(device_id, c, "WEBCAM_CAMERA_FOV", options, window, cx));
                    continue;
                }
                "audioMode" => {
                    let options = vec![(1, t("MONO")), (2, t("STEREO"))];
                    settings = settings.child(self.camera_choice(device_id, c, "WEBCAM_AUDIO_MODE", options, window, cx));
                    continue;
                }
                "microphoneEnabled" => {
                    settings = settings.child(self.camera_microphone_switch(device_id, c.value != 0, cx));
                    continue;
                }
                _ => {}
            }
            // F-CAM-07: the power line frequency is not offered: the
            // StreamCam reads its writes back unchanged (see webcam.rs).
            if c.name == "powerLineFrequency" {
                continue;
            }
            // On/off controls (exposure priority F-CAM-04, the StreamCam's
            // backlight compensation) are switches, not sliders.
            if c.is_switch() {
                let dev = device_id.to_owned();
                let name = c.name.clone();
                // G HUB's "low light compensation" is the exposure priority.
                let (title, label, help) = if c.name == "exposurePriority" {
                    (
                        "WEBCAM_LOW_LIGHT_COMPENSATION",
                        "WEBCAM_LOW_LIGHT_COMPENSATION",
                        Some(t("WEBCAM_LOW_LIGHT_COMPENSATION_TOOLTIP")),
                    )
                } else {
                    let (label, _) = camera_labels(&c.name);
                    (label, label, None)
                };
                settings = settings.child(section(t(title)).child(toggle_row(
                    ElementId::NamedInteger("cam-switch".into(), i as u64),
                    t(label),
                    help,
                    c.value != c.min,
                    cx.listener(move |this, checked: &bool, _, cx| {
                        let frac = if *checked { 1.0 } else { 0.0 };
                        if let Some(c) = this.cam_controls.get_mut(&dev).and_then(|cs| cs.iter_mut().find(|c| c.name == name)) {
                            c.value = c.value_at(frac);
                        }
                        this.push_camera(&dev, &name, Some(frac), None, cx);
                        cx.notify();
                    }),
                )));
                continue;
            }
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
                t(label),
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
            let row = value_row(slider, c.display());
            sec = sec.child(div().when(auto, |d| d.opacity(0.4).occlude()).child(row));
            settings = settings.child(sec);
        }
        // F-CAM-09: the microphone's input gain (system volume of the
        // camera's capture device).
        if let Some(g) = self.cam_mic.get(device_id).copied() {
            let id = SliderId::CamMic;
            let slider = value_slider(
                id,
                t("WEBCAM_INPUT_GAIN"),
                g,
                drag == Some(DragTarget::Slider(id)),
                TrackStyle::Fill,
                color::text(),
                &self.bounds,
                cx.listener(move |this, ev: &MouseDownEvent, _, cx| this.begin_drag(DragTarget::Slider(id), ev.position, cx)),
                window,
                cx,
            );
            settings = settings.child(
                section(t("WEBCAM_INPUT_GAIN"))
                    .child(
                        div()
                            .text_size(text_size::SMALL)
                            .text_color(color::text_muted())
                            .child(t("WEBCAM_INPUT_GAIN_TOOLTIP")),
                    )
                    .child(value_row(slider, format!("{} %", (g * 100.0).round()))),
            );
        } else if cfg!(target_os = "linux") {
            // No capture device for the camera: on Linux, usually its audio
            // profile is "off" in the sound settings (PipeWire / PulseAudio).
            // Shown under the preview: at the end of the controls it was
            // missed.
            body = body.child(
                section(t("WEBCAM_INPUT_GAIN")).child(
                    div().text_size(text_size::SMALL).text_color(color::text_secondary()).child(t("OGH_CAM_MIC_UNAVAILABLE")),
                ),
            );
        }
        // F-CAM-16: while the camera restarts its settings rest, faded.
        let rebooting = self
            .cam_rebooting
            .get(device_id)
            .is_some_and(|(since, _)| since.elapsed() < crate::agent_sync::CAMERA_REBOOT_TIMEOUT);
        if rebooting {
            let name = self.store.device(device_id).map(|d| d.display_name.clone()).unwrap_or_default();
            body = body.child(
                div()
                    .text_size(text_size::SMALL)
                    .text_color(color::text_secondary())
                    .child(t_args("WEBCAM_MICROPHONE_REBOOTING_TEXT", &[("deviceName", &name)])),
            );
        }
        let off = broadcast || rebooting;
        let dim = spring(
            ElementId::Name(format!("cam-broadcast-{device_id}").into()),
            if off { 0.35 } else { 1.0 },
            motion::spring_control(),
            window,
            cx,
        );
        body.child(settings.opacity(dim.clamp(0.0, 1.0)).when(off, |d| d.occlude()))
            .into_any_element()
    }

    /// A preset or filter chip (F-CAM-02, F-CAM-13) whose selection fades in
    /// and out on a spring; `key` names its spring and element.
    fn camera_chip(
        &mut self,
        key: String,
        label: SharedString,
        selected: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
        on_click: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let k = spring(
            ElementId::Name(key.clone().into()),
            if selected { 1.0 } else { 0.0 },
            motion::spring_control(),
            window,
            cx,
        )
        .clamp(0.0, 1.0);
        div()
            .id(ElementId::Name(format!("{key}-chip").into()))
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
                on_click(this, cx);
                cx.notify();
            }))
            .child(label)
    }

    /// A webcam control with a few values (`options`: value, label), as a
    /// segmented choice whose selection slides on a spring.
    fn camera_choice(
        &mut self,
        device_id: &str,
        control: &crate::agent_sync::WebcamControl,
        title: &'static str,
        options: Vec<(i32, SharedString)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let segments = options
            .into_iter()
            .map(|(value, label)| {
                let dev = device_id.to_owned();
                let name = control.name.clone();
                Segment {
                    label,
                    selected: control.value == value,
                    on_click: Box::new(cx.listener(move |this, _, _, cx| {
                        if let Some(c) = this.cam_controls.get_mut(&dev).and_then(|cs| cs.iter_mut().find(|c| c.name == name)) {
                            c.value = value;
                        }
                        let body = json!({ "name": name, "value": value });
                        this.agent_call(Verb::Set, format!("/webcam/{dev}/controls"), body, cx);
                        cx.notify();
                    })),
                }
            })
            .collect();
        let id = format!("cam-{}-{device_id}", control.name);
        section(t(title)).child(crate::widgets::segmented_spring(id, segments, window, cx))
    }

    /// F-CAM-09: the built-in microphone switch; the camera restarts to
    /// apply it, so the change is confirmed first (G HUB's dialog).
    fn camera_microphone_switch(&mut self, device_id: &str, on: bool, cx: &mut Context<Self>) -> Div {
        let dev = device_id.to_owned();
        section(t("TOOLTIP_WEBCAM_MICROPHONE")).child(toggle_row(
            "cam-microphone",
            t("WEBCAM_MICROPHONE_ENABLED"),
            Some(t("WEBCAM_MICROPHONE_ENABLED_TOOLTIP")),
            on,
            cx.listener(move |this, checked: &bool, _, cx| {
                let (title, text) = if *checked {
                    ("WEBCAM_MICROPHONE_DISABLED_REBOOT_TITLE", "WEBCAM_MICROPHONE_DISABLED_REBOOT_DESCRIPTION")
                } else {
                    ("WEBCAM_MICROPHONE_ENABLED_REBOOT_TITLE", "WEBCAM_MICROPHONE_ENABLED_REBOOT_DESCRIPTION")
                };
                this.ask_confirm_as(
                    t(title),
                    t(text),
                    t("WEBCAM_MICROPHONE_REBOOT_BUTTON"),
                    crate::app::ConfirmAction::CameraMicrophone { device: dev.clone(), on: *checked },
                    cx,
                );
            }),
        ))
    }

    /// F-PAI-05: host in use, Bluetooth host with the names of the paired
    /// Bluetooth hosts, and G HUB's "forget" button (confirmed first;
    /// replaced by G HUB's explanation while connected through it).
    fn hosts_section(&mut self, device: &Device, hosts: &crate::hosts::Hosts, cx: &mut Context<Self>) -> Div {
        let line = |text: SharedString, muted: bool| {
            div()
                .text_size(if muted { text_size::SMALL } else { text_size::BODY })
                .text_color(if muted { color::text_muted() } else { color::text() })
                .child(text)
        };
        let slot_text = |key: &str, h: crate::hosts::HostSlot| {
            let number = h.number().to_string();
            t_args(key, &[("NUMBER", &number), ("CONNECTION", &t(h.bus.label_key()))])
        };
        let mut group = section(t("DEVICE_SETTINGS_BLUETOOTH_PAIRING_HEADER"));
        if let Some(current) = hosts.current {
            group = group.child(line(slot_text("OGH_HOST_CURRENT", current), false));
        }
        let Some(ble) = hosts.paired_ble() else {
            return group.child(line(t("DEVICE_SETTINGS_BLUETOOTH_UNPAIRED"), true));
        };
        group = group
            .child(line(slot_text("OGH_HOST_BLUETOOTH", ble), false))
            .children(hosts.names.iter().map(|n| line(n.clone().into(), true)));
        if !hosts.can_forget() {
            return group.child(line(t("DEVICE_SETTINGS_UNABLE_TO_FORGET_BLUETOOTH_TOOLTIP"), true));
        }
        let (id, name) = (device.id.clone(), device.display_name.to_string());
        group.child(div().flex().child(button(
            "forget-bluetooth-host",
            t("DEVICE_SETTINGS_FORGET_BLUETOOTH_PAIRING_BUTTON"),
            ButtonKind::Danger,
            cx.listener(move |this, _, _, cx| {
                let warning = t_args("DEVICE_SETTINGS_BLUETOOTH_FORGET_DIALOG_WARNING", &[("DEVICE", &name)]);
                let finish = t_args("DEVICE_SETTINGS_BLUETOOTH_FORGET_DIALOG_DESCRIPTION", &[("DEVICE", &name)]);
                this.ask_confirm_as(
                    t("DEVICE_SETTINGS_FORGET_BLUETOOTH_PAIRING_DIALOG_TITLE"),
                    format!("{warning}\n\n{finish}").into(),
                    t("DEVICE_SETTINGS_BLUETOOTH_FORGET_DIALOG_BUTTON"),
                    crate::app::ConfirmAction::ForgetHost { device: id.clone(), host: ble.index },
                    cx,
                );
            }),
        )))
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
                // F-ONB-10: G HUB's explanation when the mode is turned on.
                if *checked && !this.onboard_dialog_hidden && this.confirm.is_none() {
                    this.confirm = Some(crate::app::Confirm {
                        title: t("OMM_DIALOG_TITLE"),
                        message: t("OMM_DIALOG_CONTENT"),
                        action: crate::app::ConfirmAction::Acknowledge,
                        confirm_label: t("OMM_DIALOG_CLOSE_LABLE"),
                        danger: false,
                        alternative: Some((t("OMM_DIALOG_DONT_SHOW"), crate::app::ConfirmAction::HideOnboardMemoryDialog)),
                    });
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

    /// F-HOM-12: G HUB's colour selection: one clickable thumbnail per image
    /// variant of the model; hidden when the model has a single image.
    fn image_variant_picker(&mut self, device: &Device, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        self.open_image_picker(device, cx);
        let picker = self.image_picker.as_ref()?;
        let variants = picker.variants.clone().filter(|v| !v.is_empty())?;
        let thumbs = picker.thumbs.clone();
        // No choice yet: the colour the agent reported (a colour-extension
        // variant names the device's own model).
        let preferred = self
            .preferred_images
            .get(&device.id)
            .map(|p| p.image_key.clone())
            .or_else(|| Some(format!("{}{}", crate::depot::MODEL_VARIANT_PREFIX, device.model_id)));
        let selected = selected_variant(&variants, preferred.as_deref());
        let tiles = variants.into_iter().enumerate().map(|(i, variant)| {
            let on = selected == Some(i);
            let k = spring(
                ElementId::NamedInteger(SharedString::from(format!("variant-{}", device.id)), i as u64),
                if on { 1.0 } else { 0.0 },
                motion::spring_control(),
                window,
                cx,
            );
            let size = 64.0 + 6.0 * k;
            let picture = thumbs.get(&variant.image_key).cloned().map(|t| {
                let (w, h) = fit_art(aspect(&t), size - 12.0, size - 12.0);
                img(t).w(px(w)).h(px(h))
            });
            let dev = device.clone();
            div()
                .id(ElementId::NamedInteger(SharedString::from(format!("variant-tile-{}", device.id)), i as u64))
                .w(px(size))
                .h(px(size))
                .flex()
                .items_center()
                .justify_center()
                .rounded(radius::MD)
                .bg(color::surface_2())
                .border_2()
                .border_color(color::border().blend(color::accent().opacity(k)))
                .cursor_pointer()
                .focus_ring()
                .children(picture)
                .on_click(cx.listener(move |this, _, _, cx| this.set_preferred_image(&dev, &variant, cx)))
        });
        Some(
            section(t("SPLASH_SELECT_DEVICE_COLOR"))
                .child(div().flex().flex_wrap().items_center().gap(space::MD).h(px(76.)).children(tiles)),
        )
    }

    pub fn render_device_settings_panel(&mut self, device: &Device, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let picker = self.image_variant_picker(device, window, cx);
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
        body = body.children(picker);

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

        // F-AUD-04: G HUB's sidetone slider (`hasSidetoneInSettings`), only
        // for a headset that announced it and answered its value.
        if let Some(g) = self.sidetone.get(&device.id).copied() {
            let id = SliderId::Sidetone;
            let slider = value_slider(
                id,
                t("DEVICE_SETTINGS_TITLE_SIDETONE"),
                g,
                self.drag == Some(DragTarget::Slider(id)),
                TrackStyle::Fill,
                color::text(),
                &self.bounds,
                cx.listener(move |this, ev: &MouseDownEvent, _, cx| this.begin_drag(DragTarget::Slider(id), ev.position, cx)),
                window,
                cx,
            );
            body = body.child(
                section(t("DEVICE_SETTINGS_TITLE_SIDETONE"))
                    .child(
                        div()
                            .text_size(text_size::SMALL)
                            .text_color(color::text_muted())
                            .child(t("DEVICE_SETTINGS_TIP_TEXT_SIDETONE")),
                    )
                    .child(value_row(slider, crate::audio::sidetone_label(g))),
            );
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
                    // F-DPI-13: G HUB's `SET /mouse/<id>/angle_snapping {value}`.
                    let path = format!("/mouse/{id}/angle_snapping");
                    this.agent_call(Verb::Set, path, angle_snapping_payload(*checked), cx);
                    cx.notify();
                }),
            ));
        }

        // F-ASG-20: G HUB's "Fn key inversion" switch (`settings-fnInversion`).
        if let Some(inverted) = device.keyboard.fn_inverted {
            let id = device.id.clone();
            body = body.child(
                section(t("DEVICE_SETTINGS_FUNCTION_KEY_INVERSION")).child(toggle_row(
                    "fn-inversion",
                    t("DEVICE_SETTINGS_FUNCTION_KEY_INVERSION_TOGGLE"),
                    None,
                    inverted,
                    cx.listener(move |this, checked: &bool, _, cx| {
                        if let Some(d) = this.store.device_mut(&id) {
                            d.keyboard.fn_inverted = Some(*checked);
                        }
                        let path = format!("/input/{id}/fn_inversion");
                        this.agent_call(Verb::Set, path, crate::keyboard::fn_inversion_payload(*checked), cx);
                        cx.notify();
                    }),
                )),
            );
        }

        // F-ASG-19: game mode and the keys it disables (G HUB's
        // "DISABLED_KEYS" menu, here one switch per key the keyboard offers).
        if let Some(game) = &device.keyboard.game_mode {
            let id = device.id.clone();
            let mut group = section(t("DEVICE_KEYBOARD_DISABLEDKEYS_HEADER")).child(toggle_row(
                "game-mode",
                t("OGH_GAME_MODE_TOGGLE"),
                Some(t("DEVICE_KEYBOARD_DISABLEDKEYS_DESCRIPTION")),
                game.enabled,
                cx.listener(move |this, checked: &bool, _, cx| {
                    if let Some(g) = this.store.device_mut(&id).and_then(|d| d.keyboard.game_mode.as_mut()) {
                        g.enabled = *checked;
                    }
                    let path = format!("/keyboard/{id}/game_mode");
                    this.agent_call(Verb::Set, path, crate::keyboard::game_mode_payload(*checked), cx);
                    cx.notify();
                }),
            ));
            for &usage in &game.available {
                let id = device.id.clone();
                let label: SharedString = match crate::keyboard::key_label(usage) {
                    Some(key) => t(key),
                    None => format!("0x{usage:02X}").into(),
                };
                group = group.child(toggle_row(
                    ("game-mode-key", usage as usize),
                    label,
                    None,
                    game.disables(usage),
                    cx.listener(move |this, checked: &bool, _, cx| {
                        if let Some(g) = this.store.device_mut(&id).and_then(|d| d.keyboard.game_mode.as_mut()) {
                            g.set_key(usage, *checked);
                        }
                        let (route, payload) = crate::keyboard::key_change(usage, *checked);
                        this.agent_call(Verb::Set, format!("/disable_key/{id}/{route}"), payload, cx);
                        cx.notify();
                    }),
                ));
            }
            body = body.child(group);
        }

        // F-PAI-05: G HUB's "Bluetooth pairing" section, with the host in use.
        if let Some(hosts) = &device.hosts {
            body = body.child(self.hosts_section(device, hosts, cx));
        }

        // F-DPI-08/09: G HUB's "DPI lighting" switch (`settings-dpi-always-on`).
        if caps.dpi_lighting {
            let id = device.id.clone();
            body = body.child(
                section(t("DEVICE_SETTINGS_DPI_LIGHTING")).child(toggle_row(
                    "dpi-always-on",
                    t("DEVICE_SETTINGS_DPI_LIGHTING_TOGGLE"),
                    None,
                    device.dpi_always_on,
                    cx.listener(move |this, checked: &bool, _, cx| {
                        if let Some(d) = this.store.device_mut(&id) {
                            d.dpi_always_on = *checked;
                        }
                        let path = format!("/mouse/{id}/dpi_always_on");
                        this.agent_call(Verb::Set, path, json!({ "enabled": *checked }), cx);
                        cx.notify();
                    }),
                )),
            );
        }

        // F-NOT-08: G HUB's per-device desktop notifications switch
        // (`eq-ss-notifications-enable-checkbox`), stored per model.
        {
            let model = device.device_model.clone();
            body = body.child(
                section(t("APPLICATION_SETTINGS_NOTIFICATIONS_HEADER")).child(toggle_row(
                    "device-notifications",
                    t("APPLICATION_SETTINGS_NOTIFICATIONS_TOGGLE"),
                    None,
                    device.notifications,
                    cx.listener(move |this, checked: &bool, _, cx| {
                        for d in this.store.devices.iter_mut().filter(|d| d.device_model == model) {
                            d.notifications = *checked;
                        }
                        this.agent_call(Verb::Set, "/notifications/devices/config", device_notifications_payload(&model, *checked), cx);
                        cx.notify();
                    }),
                )),
            );
        }

        // F-BAT-02: G HUB's sleep timer (`sleepTimer` / `powerOffTimer`),
        // written to `/battery/<id>/sleep_timer` with `shutdown` changed.
        if caps.sleep_timer != crate::sleep_timer::Kind::None {
            let kind = caps.sleep_timer;
            let current = device.sleep_timer;
            let segments = kind
                .options()
                .iter()
                .map(|&m| {
                    let id = device.id.clone();
                    Segment {
                        label: crate::sleep_timer::option_label(m),
                        selected: current.shutdown == m,
                        on_click: Box::new(cx.listener(move |this, _, _, cx| {
                            if let Some(d) = this.store.device_mut(&id) {
                                d.sleep_timer.shutdown = m;
                            }
                            let path = format!("/battery/{id}/sleep_timer");
                            this.agent_call(Verb::Set, path, current.payload(m), cx);
                            cx.notify();
                        })),
                    }
                })
                .collect();
            let caption = |key: &str| {
                div().text_size(text_size::SMALL).text_color(color::text_muted()).child(t(key))
            };
            let mut timer = section(t("DEVICE_SETTINGS_SLEEP_TIMER_HEADER"))
                .child(caption(kind.title_key()))
                .child(segmented_spring("sleep-timer", segments, window, cx));
            if kind == crate::sleep_timer::Kind::Advanced {
                timer = timer.child(caption("DEVICE_SETTINGS_SLEEP_TIMER_AUDIO_DEVICES_ACTION"));
                if current.shutdown != 0 {
                    timer = timer
                        .child(caption("DEVICE_SETTINGS_SLEEP_TIMER_AUDIO_DEVICES_HARD_SLEEP"))
                        .child(caption("DEVICE_SETTINGS_SLEEP_TIMER_AUDIO_DEVICES_HARD_SLEEP_ACTION"));
                }
            }
            body = body.child(timer);
        }

        // F-DEV-06: factory reset of the onboard memory, after confirmation.
        if caps.onboard_profiles.is_some() {
            let id = device.id.clone();
            let name = device.display_name.clone();
            body = body.child(
                section(t("DEVICE_SETTINGS_FACTORY_RESET"))
                    .child(
                        div()
                            .text_size(text_size::SMALL)
                            .text_color(color::text_muted())
                            .child(t("OGH_FACTORY_RESET_HELP")),
                    )
                    .child(div().flex().child(ghost_button(
                        "device-factory-reset",
                        t("DEVICE_SETTINGS_FACTORY_RESET"),
                        cx.listener(move |this, _, _, cx| {
                            let mut c = crate::app::Confirm::delete(
                                t("DEVICE_SETTINGS_DIALOG_FACTORY_RESET_TITLE"),
                                t_args("OGH_FACTORY_RESET_BODY", &[("DEVICE", &name)]),
                                crate::app::ConfirmAction::FactoryReset(id.clone()),
                            );
                            c.confirm_label = t("DEVICE_SETTINGS_DIALOG_FACTORY_RESET_PRIMARY");
                            this.confirm = Some(c);
                            cx.notify();
                        }),
                    ))),
            );
        }

        // F-SET-06: G HUB's support link, opened in the default browser.
        let url = device_support_url(&device.display_name);
        body = body.child(
            section(t("APPLICATION_SETTINGS_GHUB_MANUAL_HEADER")).child(div().flex().child(ghost_button(
                "device-support",
                t("NEW_NAVIGATION_SUPPORT"),
                move |_, _, cx| cx.open_url(&url),
            ))),
        );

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
        // G HUB calls it HDR (its `hdr` card member).
        "backlightCompensation" => ("WEBCAM_PANEL_HDR_CHECKBOX", "OGH_AUTO"),
        "zoom" => ("WEBCAM_CAMERA_ZOOM", "OGH_AUTO"),
        "pan" => ("OGH_CAM_PAN", "OGH_AUTO"),
        "tilt" => ("OGH_CAM_TILT", "OGH_AUTO"),
        "focus" => ("OGH_CAM_FOCUS", "WEBCAM_CAMERA_AUTO_FOCUS"),
        "exposure" => ("OGH_CAM_EXPOSURE", "WEBCAM_AUTO_EXPOSURE"),
        // F-CAM-18: G HUB's "pro" settings.
        "tint" => ("WEBCAM_TINT", "OGH_AUTO"),
        "vibrance" => ("WEBCAM_VIBRANCE", "OGH_AUTO"),
        "exposureCompensation" => ("WEBCAM_EXPOSURE_COMPENSATION", "OGH_AUTO"),
        "temperatureCompensation" => ("WEBCAM_TEMPERATURE_COMPENSATION", "OGH_AUTO"),
        _ => ("OGH_CAM_OTHER", "OGH_AUTO"),
    }
}

/// F-NOT-08: `SET /notifications/devices/config` body turning the desktop
/// notifications of device `model` on or off (G HUB's settings object;
/// the agent merges it over what it has stored).
fn device_notifications_payload(model: &str, enabled: bool) -> serde_json::Value {
    json!({ "deviceModel": model, "desktopNotifications": { "disabled": !enabled } })
}

/// F-SET-06: support page of a device, from its display name.
///
/// HYPOTHESIS: neither the agent's device model nor G HUB's plain data give a
/// per-device manual URL, so this is the public support site's search for the
/// model name (a plain web page, nothing is sent besides the query).
pub fn device_support_url(model_name: &str) -> String {
    let mut query = String::new();
    for b in model_name.trim().bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => query.push(b as char),
            b' ' => query.push('+'),
            _ => query.push_str(&format!("%{b:02X}")),
        }
    }
    format!("https://support.logi.com/hc/search?query={query}")
}

#[cfg(test)]
mod notification_tests {
    use super::{device_notifications_payload, device_support_url};

    /// F-SET-06: the model name is the encoded search query.
    #[test]
    fn support_url_encodes_model_name() {
        assert_eq!(device_support_url("G502 X PLUS"), "https://support.logi.com/hc/search?query=G502+X+PLUS");
        assert_eq!(device_support_url(" PRO X 2 & co "), "https://support.logi.com/hc/search?query=PRO+X+2+%26+co");
        assert_eq!(device_support_url("Pro é"), "https://support.logi.com/hc/search?query=Pro+%C3%A9");
        assert_eq!(device_support_url(""), "https://support.logi.com/hc/search?query=");
    }
    use crate::agent_sync::muted_models;
    use serde_json::json;

    /// F-NOT-08: the switch sends G HUB's settings object, and a muted
    /// model is read back from `/notifications/config`.
    #[test]
    fn device_notifications_round_trip() {
        let off = device_notifications_payload("g502_wireless", false);
        assert_eq!(off["deviceModel"], "g502_wireless");
        assert_eq!(off["desktopNotifications"]["disabled"], true);
        let config = json!({ "deviceNotificationSettings": {
            "g502_wireless": off,
            "g915": device_notifications_payload("g915", true),
        }});
        let muted = muted_models(&config);
        assert!(muted.contains("g502_wireless"));
        assert!(!muted.contains("g915"));
        assert!(muted_models(&json!({})).is_empty());
    }
}
