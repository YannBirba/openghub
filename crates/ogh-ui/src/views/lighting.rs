//! LIGHTSYNC panel: Presets (whole device, optionally synced across
//! devices), Freestyle (per zone) and Animations (prefabs), with colour
//! palettes, rate and brightness.

use gpui_kit::assets::IconName;
use gpui_kit::component::switch::Switch;
use gpui_kit::prelude::*;
use ogh_protocol::Verb;
use gpui_kit::*;

use crate::app::{DragTarget, LightTab, OpenGHubApp};
use crate::i18n::{t, t_args};
use crate::lighting::{self, Hsl, PREFABS, PaletteKind};
use crate::mock::{Device, DeviceConfig, Effect, ZoneLighting, ZoneSpot};
use crate::theme::{color, glow, radius, space, text_size};
use crate::views::device::{official_zone, zone_lights};
use crate::widgets::{Segment, SliderId, TrackStyle, icon, section, segmented_spring, toggle_row, value_slider};
use crate::widgets::FocusRing;

/// Delays offered by G HUB's "turn off all lighting after" list (renderer
/// constant `[0, 1, 2, 5, 10, 15]`; `0`, "never", is the switch here).
pub(crate) const LIGHTS_OFF_MINUTES: [u32; 5] = [1, 2, 5, 10, 15];
/// Delay shown when the switch is turned on without one (the global
/// inactivity setting's).
const LIGHTS_OFF_DEFAULT: u32 = 5;

/// `(switch on, delay in minutes)` shown for a device's lights-off delay
/// (`None`: not set, the global setting applies with its 5 minutes).
pub(crate) fn lights_off_state(minutes: Option<u32>, global: bool) -> (bool, u32) {
    match minutes {
        Some(0) => (false, LIGHTS_OFF_DEFAULT),
        Some(m) => (true, m),
        None => (global, LIGHTS_OFF_DEFAULT),
    }
}

/// `SET /lighting/<id>/power_saving` body (the agent merges it over the
/// rest of the stored `Power.Saving` document).
pub(crate) fn power_saving_payload(minutes: u32) -> serde_json::Value {
    serde_json::json!({ "sleep": { "seconds": u64::from(minutes) * 60 } })
}

/// F-LGT-17: G HUB's "Start after" list of the power-saving effect
/// (`power-saving-timer-dropdown`, renderer constant `[0, 1, 2, 5, 10, 15]`),
/// minutes, `0`: never.
pub(crate) const DIM_AFTER_MINUTES: [u32; 6] = [0, 1, 2, 5, 10, 15];
/// G HUB's brightness list of the "Dim Active Effect" choice
/// (`power-saving-brightness-dropdown`, 75 / 50 / 25 / 0 %).
pub(crate) const DIM_BRIGHTNESS: [u8; 4] = [75, 50, 25, 0];

/// `SET /lighting/<id>/power_saving` body of the power-saving effect: the
/// active effect dimmed to `brightness` % after `minutes` idle (merged by
/// the agent over the rest of the document).
pub(crate) fn dim_payload(minutes: u32, brightness: u8) -> serde_json::Value {
    serde_json::json!({
        "inactivity": { "seconds": u64::from(minutes) * 60 },
        "brightness": f64::from(brightness.min(100)) / 100.0,
    })
}

/// Short label of a delay in minutes ("5 min"): the timer choices are
/// segmented controls, too narrow for G HUB's "5 minutes" (6 choices).
fn minutes_label(m: u32) -> SharedString {
    format!("{m} {}", t("MACRO_EDITOR_DELAY_UNITS_MINUTE")).into()
}

fn hsl_color(c: Hsl) -> Hsla {
    hsla(c.h / 360.0, c.s, c.l, 1.0)
}

fn zone_hsl(z: &ZoneLighting) -> Hsl {
    Hsl { h: z.hue, s: z.sat, l: z.lum }
}

/// Switches `z` to effect `e`; a keyframe animation (F-LGT-08) starts from
/// the zone's own frames, else from its colour then black.
pub fn set_zone_effect(z: &mut ZoneLighting, e: Effect) {
    if e == Effect::Keyframe {
        let c = crate::keyframes::rgb_of_hsl(zone_hsl(z));
        z.keyframes = crate::keyframes::keyframes_for(&z.keyframes, c);
    }
    z.effect = e;
    z.period_ms = lighting::rate_for(e, z.period_ms);
}

fn hex_of(c: Hsla) -> String {
    let rgb = c.to_rgb();
    let to = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02X}{:02X}{:02X}", to(rgb.r), to(rgb.g), to(rgb.b))
}

fn same_color(a: Hsl, b: Hsl) -> bool {
    (a.h - b.h).abs() < 0.5 && (a.s - b.s).abs() < 0.01 && (a.l - b.l).abs() < 0.01
}

impl OpenGHubApp {
    /// The device drawn with its official image: each zone shows its
    /// current colour through the image's LED cut-outs (as in G HUB) and the
    /// zone being edited is outlined.
    fn lighting_preview(
        &mut self,
        device: &Device,
        config: &DeviceConfig,
        zone_index: usize,
        reduce: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let views = self.model_art(device, cx)?.views.clone()?.views;
        let view = views.iter().find(|v| !v.zones.is_empty())?.clone();
        let image = self.depot_image(&view.path, crate::views::official_art::device_px(), cx)?;
        let (ow, oh) = (view.width.max(1.0), view.height.max(1.0));
        // A zone map, not a second hero: at most 220 wide and 200 tall, so
        // the controls stay on the first screen of the panel.
        let k = (220.0 / ow).min(200.0 / oh);
        #[allow(non_snake_case)]
        let W = ow * k;
        let h = oh * k;
        let selected = config.lighting.get(zone_index).map(|z| z.zone);
        let spots: Vec<ZoneSpot> = view
            .zones
            .iter()
            .filter_map(|z| {
                Some(ZoneSpot {
                    zone: official_zone(&z.zone)?,
                    center: ((z.x + z.w / 2.0) / ow, (z.y + z.h / 2.0) / oh),
                    size: (z.w / ow, z.h / oh),
                })
            })
            .collect();
        let lights = zone_lights(
            &format!("panel-{}", device.id),
            &spots,
            &config.lighting,
            (0.0, 0.0, W, h),
            true,
            reduce,
        );
        let outline = spots.iter().find(|s| Some(s.zone) == selected).map(|s| {
            let (w, hh) = (s.size.0 * W, s.size.1 * h);
            div()
                .absolute()
                .left(px(s.center.0 * W - w / 2.0 - 3.0))
                .top(px(s.center.1 * h - hh / 2.0 - 3.0))
                .w(px(w + 6.0))
                .h(px(hh + 6.0))
                .rounded(radius::SM)
                .border_2()
                .border_color(color::accent())
        });
        let stage = div()
            .relative()
            .w(px(W))
            .h(px(h))
            .children(lights)
            .child(img(image).absolute().top_0().left_0().w(px(W)).h(px(h)))
            .children(outline);
        Some(div().flex().justify_center().child(stage).into_any_element())
    }

    pub fn render_lighting_panel(
        &mut self,
        device: &Device,
        config: &DeviceConfig,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let device_id = device.id.clone();
        let (tab, zone_index) = self
            .device_ui(&device_id)
            .map(|u| (u.light_tab, u.zone))
            .unwrap_or((LightTab::Presets, 0));
        let zone_index = zone_index.min(config.lighting.len().saturating_sub(1));

        let tabs: Vec<Segment> = [
            (LightTab::Presets, "DEVICE_LIGHTING_TAB_LABEL_PRESETS"),
            (LightTab::Freestyle, "DEVICE_LIGHTING_TAB_LABEL_FREESTYLE"),
            (LightTab::Animations, "DEVICE_LIGHTING_TAB_LABEL_CUSTOM"),
        ]
        .into_iter()
        .map(|(tb, key)| {
            let id = device_id.clone();
            Segment {
                label: t(key),
                selected: tb == tab,
                on_click: Box::new(cx.listener(move |this, _, _, cx| {
                    if let Some(ui) = this.device_ui_mut(&id) {
                        ui.light_tab = tb;
                    }
                    cx.notify();
                })),
            }
        })
        .collect();

        let reduce = !crate::app::ambient_motion(window, cx);
        let preview = self.lighting_preview(device, config, zone_index, reduce, cx);
        // F-LGT-21: while Windows Dynamic Lighting drives the device, its
        // settings are shown disabled, as G HUB's panel.
        let wdl = self.windows_lighting.contains(&device_id);
        let wdl_notice = wdl.then(|| self.wdl_notice(&device_id, cx));
        let body = div()
            .flex()
            .flex_col()
            .gap(space::XL)
            .when_some(preview, |d, p| d.child(p))
            .children(wdl_notice);
        let mut rest = div()
            .flex()
            .flex_col()
            .gap(space::XL)
            .child(self.sync_card(device, cx))
            .child(segmented_spring("light-tabs", tabs, window, cx));

        // The tab's content fades and slides in when the tab changes.
        let mut content = div().flex().flex_col().gap(space::XL);
        match tab {
            LightTab::Presets => {
                if let Some(zone) = config.lighting.first().cloned() {
                    content = content.child(self.effect_controls(&device_id, zone, window, cx));
                }
            }
            LightTab::Freestyle => {
                if config.lighting.len() > 1 {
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
                    content = content.child(section(t("OGH_LIGHTING_ZONE")).child(segmented_spring("zones", zone_segments, window, cx)));
                }
                if let Some(zone) = config.lighting.get(zone_index).cloned() {
                    content = content.child(self.effect_controls(&device_id, zone, window, cx));
                }
            }
            LightTab::Animations => {
                content = content
                    .child(self.custom_animation(&device_id, config, cx))
                    .child(self.animation_list(&device_id, config.animation, cx))
                    .child(self.saved_effects_list(&device_id, cx));
            }
        }
        rest = rest.child(content.with_animation(
            ElementId::Name(format!("light-tab-{tab:?}").into()),
            Animation::new(crate::theme::motion::OVERLAY).with_easing(ease_out_quint()),
            |el, d| el.opacity(d).mt(px((1.0 - d) * 8.0)),
        ));
        rest = rest.child(self.overall_brightness(device, window, cx));
        rest = rest.child(self.lights_off_timer(device, window, cx));
        rest = rest.child(self.dim_when_idle(device, window, cx));
        rest = rest.child(self.power_effects(device, config, window, cx));
        if wdl {
            rest = rest
                .relative()
                .opacity(0.45)
                .child(div().id("wdl-veil").absolute().top_0().left_0().size_full().occlude());
        }
        body.child(rest).into_any_element()
    }

    /// F-LGT-21: "Dynamic Lighting for Windows: ON" and G HUB's text; the
    /// button shows G HUB's dialog, or Windows' settings once the dialog
    /// is hidden.
    fn wdl_notice(&mut self, device_id: &str, cx: &mut Context<Self>) -> Div {
        let id = device_id.to_string();
        div()
            .flex()
            .items_start()
            .gap(space::MD)
            .p(space::MD)
            .rounded(radius::MD)
            .border_1()
            .border_color(color::border())
            .bg(color::surface())
            .child(icon(IconName::Info, px(16.), color::accent()))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(div().text_size(text_size::BODY).font_weight(FontWeight::MEDIUM).child(t("WINDOWS_DYNAMIC_LIGHTING_ON")))
                    .child(
                        div()
                            .text_size(text_size::CAPTION)
                            .text_color(color::text_muted())
                            .child(t("DEVICE_LIGHTING_PANEL_WDL_OVERRIDE_TITLE")),
                    ),
            )
            .child(crate::widgets::ghost_button(
                "wdl-info",
                t("HOME_ARIA_WDL"),
                cx.listener(move |this, _, _, cx| {
                    if this.wdl_dialog_hidden.contains(&id) {
                        cx.open_url("ms-settings:personalization-lighting");
                    } else {
                        this.wdl_dialog = Some(id.clone());
                    }
                    cx.notify();
                }),
            ))
    }

    /// F-LGT-16: G HUB's startup and shutdown effect settings
    /// (`settings-startup-effect`, `settings-shutdown-effect`,
    /// `settings-pcstatesync`), see [`crate::power_effects`].
    fn power_effects(&mut self, device: &Device, config: &DeviceConfig, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use crate::power_effects::{ShutdownChoice, shutdown_requests, startup_request};
        let state = self.power_effects.get(&device.id).copied().unwrap_or_default();
        let id = device.id.clone();
        let startup = toggle_row(
            "startup-effect",
            t("DEVICE_SETTINGS_DEVICE_STARTUP_EFFECT_HEADER"),
            Some(t("OGH_STARTUP_EFFECT_DESCRIPTION")),
            state.startup,
            cx.listener(move |this, checked: &bool, _, cx| {
                this.power_effects.entry(id.clone()).or_default().startup = *checked;
                this.agent_calls(vec![startup_request(&id, *checked)], cx);
                cx.notify();
            }),
        );
        let rgb = config.lighting.first().map_or([1.0; 3], |z| {
            let c = hsl_color(zone_hsl(z)).to_rgb();
            [c.r, c.g, c.b]
        });
        let segments: Vec<Segment> = ShutdownChoice::ALL
            .into_iter()
            .map(|choice| {
                let id = device.id.clone();
                Segment {
                    label: t(choice.label_key()),
                    selected: choice == state.shutdown,
                    on_click: Box::new(cx.listener(move |this, _, _, cx| {
                        this.power_effects.entry(id.clone()).or_default().shutdown = choice;
                        this.agent_calls(shutdown_requests(&id, choice, rgb), cx);
                        cx.notify();
                    })),
                }
            })
            .collect();
        let note = |key: &str| div().text_size(text_size::SMALL).text_color(color::text_muted()).child(t(key));
        section(t("DEVICE_SETTINGS_DEVICE_STARTUP_SHUTDOWN_EFFECT_HEADER"))
            .child(startup)
            .child(
                div()
                    .text_size(text_size::BODY)
                    .text_color(color::text())
                    .child(t("DEVICE_SETTINGS_DEVICE_SHUTDOWN_EFFECT_HEADER")),
            )
            .child(segmented_spring("shutdown-effect", segments, window, cx))
            .child(note(if state.shutdown == ShutdownChoice::LightsOff {
                "DEVICE_SETTINGS_PC_STATE_CENTRIC_TOOLTIP"
            } else {
                "OGH_SHUTDOWN_EFFECT_DESCRIPTION"
            }))
    }

    /// F-LGT-15: G HUB's "overall brightness" slider (1–100 %, "Dim" to
    /// "Bright"), written on release to `/lighting/<id>/brightness`.
    fn overall_brightness(&mut self, device: &Device, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pct = self.overall_brightness.get(&device.id).copied().unwrap_or(crate::lightsync::OVERALL_MAX);
        let slider = value_slider(
            SliderId::OverallBrightness,
            t("DEVICE_LIGHTING_PANEL_OVERALL_BRIGHTNESS_PANEL_HEADER"),
            crate::lightsync::overall_brightness_frac(pct),
            self.drag == Some(DragTarget::Slider(SliderId::OverallBrightness)),
            TrackStyle::Fill,
            color::text(),
            &self.bounds,
            cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                this.begin_drag(DragTarget::Slider(SliderId::OverallBrightness), ev.position, cx)
            }),
            window,
            cx,
        );
        let end = |key: &str| div().text_size(text_size::CAPTION).text_color(color::text_muted()).child(t(key));
        section(t("DEVICE_LIGHTING_PANEL_OVERALL_BRIGHTNESS_PANEL_HEADER"))
            .child(value_row(slider, format!("{pct}%")))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .child(end("DEVICE_ILLUMINATION_LIGHT_BRIGHTNESS_SLIDER_MIN_TITLE"))
                    .child(end("DEVICE_ILLUMINATION_LIGHT_BRIGHTNESS_SLIDER_MAX_TITLE")),
            )
    }

    /// F-LGT-17: G HUB's "turn off all lighting after" setting of the
    /// device (`lights-off-timer-dropdown`), sent as `sleep.seconds` of
    /// `/lighting/<id>/power_saving` (`SET_POWER_SAVING_SETTINGS`).
    fn lights_off_timer(&mut self, device: &Device, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (on, minutes) = lights_off_state(device.lights_off_minutes, self.lighting_sleep);
        let id = device.id.clone();
        let toggle = toggle_row(
            "lights-off-timer",
            t("DEVICE_SETTINGS_LIGHTS_OFF_TIMER"),
            Some(t("OGH_LIGHTS_OFF_DESCRIPTION")),
            on,
            cx.listener(move |this, checked: &bool, _, cx| {
                let m = if *checked { minutes } else { 0 };
                this.set_lights_off(&id, m, cx);
            }),
        );
        let segments: Vec<Segment> = LIGHTS_OFF_MINUTES
            .into_iter()
            .map(|m| {
                let id = device.id.clone();
                Segment {
                    label: minutes_label(m),
                    selected: on && m == minutes,
                    on_click: Box::new(cx.listener(move |this, _, _, cx| this.set_lights_off(&id, m, cx))),
                }
            })
            .collect();
        section(t("DEVICE_SETTINGS_POWER_SAVING_EFFECT_HEADER"))
            .child(toggle)
            .when(on, |s| s.child(segmented_spring("lights-off-minutes", segments, window, cx)))
    }

    /// F-LGT-17: G HUB's power-saving effect "Dim Active Effect": after
    /// "Start after" minutes idle the lighting shows at the chosen
    /// brightness, until the next input (`inactivity`, `brightness` of
    /// `/lighting/<id>/power_saving`).
    fn dim_when_idle(&mut self, device: &Device, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (minutes, brightness) = (device.dim_after_minutes, device.dim_brightness);
        let caption = |key: &str| div().text_size(text_size::SMALL).text_color(color::text_muted()).child(t(key));
        let after: Vec<Segment> = DIM_AFTER_MINUTES
            .into_iter()
            .map(|m| {
                let id = device.id.clone();
                Segment {
                    label: if m == 0 { t("DEVICE_SETTINGS_SLEEP_TIMER_OPTIONS_NEVER") } else { minutes_label(m) },
                    selected: m == minutes,
                    on_click: Box::new(cx.listener(move |this, _, _, cx| this.set_dim(&id, m, brightness, cx))),
                }
            })
            .collect();
        let levels: Vec<Segment> = DIM_BRIGHTNESS
            .into_iter()
            .map(|b| {
                let id = device.id.clone();
                Segment {
                    label: format!("{b}%").into(),
                    selected: b == brightness,
                    on_click: Box::new(cx.listener(move |this, _, _, cx| this.set_dim(&id, minutes, b, cx))),
                }
            })
            .collect();
        let dims = minutes > 0;
        section(t("DEVICE_SETTINGS_POWER_SAVING_EFFECT_DIM_BRIGHTNESS"))
            .child(caption("DEVICE_SETTINGS_POWER_SAVING_EFFECT_TOOLTIP"))
            .child(caption("DEVICE_SETTINGS_POWER_SAVING_TIMER_LABEL"))
            .child(segmented_spring("dim-after-minutes", after, window, cx))
            .when(dims, |s| {
                s.child(caption("DEVICE_SETTINGS_POWER_SAVING_EFFECT_BRIGHTNESS_LABEL"))
                    .child(segmented_spring("dim-brightness", levels, window, cx))
            })
    }

    fn set_dim(&mut self, id: &str, minutes: u32, brightness: u8, cx: &mut Context<Self>) {
        if let Some(d) = self.store.device_mut(id) {
            d.dim_after_minutes = minutes;
            d.dim_brightness = brightness;
        }
        self.agent_call(Verb::Set, format!("/lighting/{id}/power_saving"), dim_payload(minutes, brightness), cx);
        cx.notify();
    }

    fn set_lights_off(&mut self, id: &str, minutes: u32, cx: &mut Context<Self>) {
        if let Some(d) = self.store.device_mut(id) {
            d.lights_off_minutes = Some(minutes);
        }
        self.agent_call(Verb::Set, format!("/lighting/{id}/power_saving"), power_saving_payload(minutes), cx);
        cx.notify();
    }

    /// F-LGT-12: LIGHTSYNC switch, written to the active profile's sync
    /// card like G HUB's renderer (see [`crate::lightsync`]); the agent's
    /// copy is read back on the next snapshot.
    fn set_lighting_sync(&mut self, device_id: &str, on: bool, cx: &mut Context<Self>) {
        let Some(device) = self.store.device(device_id).cloned() else { return };
        let members: Vec<(String, String)> = self
            .store
            .devices
            .iter()
            .filter(|d| !d.capabilities.lighting_zones.is_empty())
            .map(|d| {
                let category = self.lighting_categories.get(&d.signature).cloned().unwrap_or_default();
                (d.signature.clone(), category)
            })
            .collect();
        let effect = self.store.config(device_id).and_then(|c| {
            crate::lightsync::sync_effect(&crate::agent_sync::lighting_effects(&c.lighting))
        });
        let request = crate::lightsync::sync_request(
            self.sync_card.as_ref(),
            &self.store.active_profile,
            &device.signature,
            on,
            &members,
            effect,
        );
        // Shown at once; the agent's state replaces it on the next snapshot.
        let synced = &mut self.store.lighting_synced;
        if on {
            for (sig, _) in &members {
                if !synced.contains(sig) {
                    synced.push(sig.clone());
                }
            }
        } else {
            synced.retain(|s| *s != device.signature);
        }
        if let Some(request) = request {
            self.agent_calls(vec![request], cx);
            self.refresh_later(std::time::Duration::from_millis(400), cx);
        }
    }

    /// LIGHTSYNC toggle: presets apply to every synced device.
    fn sync_card(&mut self, device: &Device, cx: &mut Context<Self>) -> impl IntoElement {
        let synced = self.store.lighting_synced.contains(&device.signature);
        let others: Vec<String> = self
            .store
            .devices
            .iter()
            .filter(|d| d.id != device.id && self.store.lighting_synced.contains(&d.signature))
            .map(|d| d.display_name.clone())
            .collect();
        let device_id = device.id.clone();
        div()
            .flex()
            .flex_col()
            .gap(space::SM)
            .p(space::MD)
            .rounded(radius::LG)
            .border_1()
            .border_color(if synced { color::accent().opacity(0.45) } else { color::border() })
            .bg(if synced { color::accent_soft() } else { color::bg_raised() })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::SM)
                    .child(icon(IconName::RefreshCw, px(16.), if synced { color::accent() } else { color::text_secondary() }))
                    .child(
                        div()
                            .flex_1()
                            // Long translations wrap instead of pushing the
                            // switch out of the card.
                            .min_w_0()
                            .text_size(text_size::SMALL)
                            .font_weight(FontWeight::MEDIUM)
                            .child(t("DEVICE_LIGHTING_SYNC_LIGHTING_BUTTON")),
                    )
                    .child(div().flex_none().child(
                        Switch::new("lighting-sync")
                            .accessibility_label(t("DEVICE_LIGHTING_SYNC_LIGHTING_BUTTON"))
                            .checked(synced)
                            .color(color::accent())
                            .on_change(cx.listener(move |this, on: &bool, _, cx| {
                                this.set_lighting_sync(&device_id, *on, cx);
                                if *on {
                                    // Propagate the current preset to the other devices.
                                    let template = this
                                        .store
                                        .config(&device_id)
                                        .and_then(|c| c.lighting.first().cloned());
                                    if let Some(z) = template {
                                        if let Some(ui) = this.device_ui_mut(&device_id) {
                                            ui.light_tab = LightTab::Presets;
                                        }
                                        this.edit_lighting(&device_id, move |t| {
                                            let zone = t.zone;
                                            *t = z.clone();
                                            t.zone = zone;
                                        });
                                    }
                                }
                                cx.notify();
                            })),
                    )),
            )
            .child(
                div()
                    .text_size(text_size::CAPTION)
                    .text_color(color::text_muted())
                    .child(if synced && !others.is_empty() {
                        t_args("DEVICE_LIGHTING_SYNC_LIGHTING_CURRENTLY_SYNCED", &[("DEVICE_LIST", &others.join(", "))])
                    } else {
                        t("DEVICE_LIGHTING_SYNC_LIGHTING_INFO_TEXT")
                    }),
            )
    }

    /// F-LGT-07 / F-LGT-08: G HUB's ANIMATIONS (`CUSTOM`) tab holds the
    /// keyframe animations: the device's animation and its editor, or a
    /// button starting one from the current colour.
    fn custom_animation(&mut self, device_id: &str, config: &DeviceConfig, cx: &mut Context<Self>) -> AnyElement {
        if let Some(zone) = config.lighting.iter().find(|z| z.effect == Effect::Keyframe).cloned() {
            return self.keyframe_summary(device_id, &zone, cx).into_any_element();
        }
        let id = device_id.to_string();
        section(t("ANIMATION"))
            .child(
                crate::widgets::button(
                    "keyframe-create",
                    t("OGH_KEYFRAME_CREATE"),
                    crate::widgets::ButtonKind::Ghost,
                    cx.listener(move |this, _, _, cx| this.start_keyframe_animation(&id, cx)),
                )
                .child(icon(IconName::Plus, px(14.), color::text_secondary())),
            )
            .into_any_element()
    }

    /// Every zone (of the synced devices) plays a keyframe animation, and
    /// the editor opens on it.
    pub fn start_keyframe_animation(&mut self, device_id: &str, cx: &mut Context<Self>) {
        self.edit_lighting(device_id, |z| set_zone_effect(z, Effect::Keyframe));
        if let Some(c) = self.store.config_mut(device_id) {
            c.animation = None;
        }
        self.open_keyframe_editor(device_id);
        cx.notify();
    }

    fn animation_list(&mut self, device_id: &str, selected: Option<usize>, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .children(PREFABS.iter().enumerate().map(|(i, prefab)| {
                let is_sel = selected == Some(i);
                let swatch = hsl_color(prefab.color);
                let id = device_id.to_string();
                div()
                    .id(ElementId::NamedInteger("prefab".into(), i as u64))
                    .flex()
                    .items_center()
                    .gap(space::MD)
                    .px(space::MD)
                    .py(px(9.))
                    .rounded(radius::MD)
                    .cursor_pointer()
                    .focus_ring()
                    .border_1()
                    .border_color(if is_sel { color::accent().opacity(0.5) } else { color::border() })
                    .bg(if is_sel { color::accent_soft() } else { color::surface() })
                    .hover(|s| s.bg(color::surface_2()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let p = &PREFABS[i];
                        this.edit_lighting(&id, |z| {
                            z.effect = p.effect;
                            z.hue = p.color.h;
                            z.sat = p.color.s;
                            z.lum = p.color.l;
                            z.period_ms = p.period_ms;
                        });
                        let devices: Vec<(String, String)> =
                            this.store.devices.iter().map(|d| (d.id.clone(), d.signature.clone())).collect();
                        let ids = crate::lightsync::sync_targets(&id, &devices, &this.store.lighting_synced);
                        for d in ids {
                            if let Some(c) = this.store.config_mut(&d) {
                                c.animation = Some(i);
                            }
                        }
                        cx.notify();
                    }))
                    .child(
                        div()
                            .size(px(28.))
                            .flex_none()
                            .rounded(radius::MD)
                            .bg(linear_gradient(
                                135.,
                                linear_color_stop(swatch, 0.),
                                linear_color_stop(hsla(((prefab.color.h + 60.0) % 360.0) / 360.0, prefab.color.s, prefab.color.l * 0.6, 1.0), 1.),
                            ))
                            .when(is_sel, |d| d.shadow(glow(swatch, 0.6))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_size(text_size::BODY)
                            .font_weight(if is_sel { FontWeight::MEDIUM } else { FontWeight::NORMAL })
                            .text_color(if is_sel { color::accent() } else { color::text() })
                            .child(t(prefab.key)),
                    )
                    .child(
                        div()
                            .text_size(text_size::CAPTION)
                            .text_color(color::text_muted())
                            .child(t(prefab.effect.label_key())),
                    )
            }))
    }

    /// F-LGT-22: the effects saved in the agent: apply one to the device,
    /// delete it, or save the device's current lighting as a new one.
    fn saved_effects_list(&mut self, device_id: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let id = device_id.to_string();
        let save = crate::widgets::ghost_button(
            "effect-save",
            t("OGH_SAVE_EFFECT"),
            cx.listener(move |this, _, _, cx| {
                let Some(zones) = this.store.config_mut(&id).map(|c| c.lighting.clone()) else { return };
                let name = crate::agent_sync::new_effect_name(&t("OGH_EFFECT_NAME_BASE"), &this.store.saved_effects);
                let body = crate::agent_sync::saved_effect_payload(None, &name, &zones);
                this.write_saved_effect(Verb::Set, body, cx);
            }),
        );
        let rows = self.store.saved_effects.clone().into_iter().enumerate().map(|(i, e)| {
            let (apply_id, del_id, effects) = (device_id.to_string(), e.id.clone(), e.effects.clone());
            div()
                .id(ElementId::NamedInteger("saved-effect".into(), i as u64))
                .flex()
                .items_center()
                .gap(space::MD)
                .px(space::MD)
                .py(px(7.))
                .rounded(radius::MD)
                .cursor_pointer()
                .focus_ring()
                .border_1()
                .border_color(color::border())
                .bg(color::surface())
                .hover(|s| s.bg(color::surface_2()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(c) = this.store.config_mut(&apply_id) {
                        c.lighting = crate::agent_sync::zones_from_effects(&effects, &c.lighting);
                        c.animation = None;
                    }
                    cx.notify();
                }))
                .child(div().flex_1().text_size(text_size::BODY).text_color(color::text()).child(e.name.clone()))
                .child(crate::widgets::icon_button(
                    ElementId::NamedInteger("saved-effect-del".into(), i as u64),
                    IconName::Trash,
                    t_args("DEVICE_LIGHTING_EFFECT_DELETE_CONFIRM_LABEL", &[("EFFECT", &e.name)]),
                    false,
                    cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.write_saved_effect(Verb::Remove, serde_json::json!({ "id": del_id }), cx);
                    }),
                ))
        });
        section(t("OGH_SAVED_EFFECTS")).child(div().flex().flex_col().gap(px(6.)).children(rows)).child(save)
    }

    /// Effect, colour (palettes + hue), rate and brightness for `zone`.
    fn effect_controls(&mut self, device_id: &str, zone: ZoneLighting, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let drag = self.drag;
        let effect_segments: Vec<Segment> = Effect::ALL
            .iter()
            .map(|e| {
                let e = *e;
                let id = device_id.to_string();
                Segment {
                    label: t(e.label_key()),
                    selected: zone.effect == e,
                    on_click: Box::new(cx.listener(move |this, _, _, cx| {
                        this.edit_lighting(&id, |z| set_zone_effect(z, e));
                        cx.notify();
                    })),
                }
            })
            .collect();

        let mut body = div()
            .flex()
            .flex_col()
            .gap(space::XL)
            .child(section(t("DEVICE_LIGHTING_EFFECT_DROPDOWN_HEADER")).child(segment_rows("effects", effect_segments, 2, window, cx)));

        if zone.effect.has_color() {
            let current_hsl = zone_hsl(&zone);
            let current = hsl_color(current_hsl);
            let palette = self.store.palette;
            let colors: Vec<Hsl> = if palette == PaletteKind::Custom {
                self.store.custom_palette.clone()
            } else {
                palette.colors().to_vec()
            };
            let palette_tabs = div().flex().flex_wrap().gap(px(6.)).children(PaletteKind::ALL.iter().enumerate().map(|(i, k)| {
                let k = *k;
                let sel = k == palette;
                div()
                    .id(ElementId::NamedInteger("palette".into(), i as u64))
                    .px(space::SM)
                    .py(px(3.))
                    .rounded(radius::PILL)
                    .cursor_pointer()
                    .focus_ring()
                    .text_size(text_size::CAPTION)
                    .font_weight(FontWeight::MEDIUM)
                    .border_1()
                    .border_color(if sel { color::accent().opacity(0.5) } else { color::border() })
                    .bg(if sel { color::accent_soft() } else { transparent_black() })
                    .text_color(if sel { color::accent() } else { color::text_secondary() })
                    .hover(|s| s.text_color(color::text()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.store.palette = k;
                        cx.notify();
                    }))
                    .child(t(k.label_key()))
            }));
            let mut swatches = div().flex().flex_wrap().gap(space::SM).children(colors.iter().enumerate().map(|(i, c)| {
                let c = *c;
                let id = device_id.to_string();
                let selected = same_color(c, current_hsl);
                let fill = hsl_color(c);
                div()
                    .id(ElementId::NamedInteger("swatch".into(), i as u64))
                    .size(px(28.))
                    .rounded(radius::PILL)
                    .cursor_pointer()
                    .focus_ring()
                    .bg(fill)
                    .border_2()
                    .border_color(if selected { color::text() } else { color::surface() })
                    .when(selected, |d| d.shadow(glow(fill, 0.8)))
                    .hover(|s| s.border_color(color::text_secondary()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.edit_lighting(&id, |z| {
                            z.hue = c.h;
                            z.sat = c.s;
                            z.lum = c.l;
                        });
                        cx.notify();
                    }))
            }));
            if palette == PaletteKind::Custom {
                swatches = swatches.child(crate::widgets::text_tooltip(
                    div()
                        .id("swatch-add")
                        .role(Role::Button)
                        .aria_label(t("OGH_ADD_TO_PALETTE"))
                        .size(px(28.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(radius::PILL)
                        .cursor_pointer()
                        .focus_ring()
                        .border_1()
                        .border_dashed()
                        .border_color(color::border_strong())
                        .hover(|s| s.border_color(color::accent()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            lighting::add_custom(&mut this.store.custom_palette, current_hsl);
                            // F-LGT-05: kept by the agent (survives a restart).
                            let body = crate::agent_sync::palette_payload(&this.store.custom_palette);
                            this.agent_call(Verb::Set, "/lighting/palette/custom", body, cx);
                            cx.notify();
                        }))
                        .child(icon(IconName::Plus, px(14.), color::accent())),
                    t("OGH_ADD_TO_PALETTE"),
                    px(320.),
                ));
            }
            let hue_slider = value_slider(
                SliderId::Hue,
                t("OGH_HUE"),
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
                section(t(color_title(&zone)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(space::MD)
                            .child(div().size(px(44.)).rounded(radius::LG).bg(current).shadow(glow(current, 0.7)))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_size(text_size::LARGE)
                                            .font_weight(FontWeight::MEDIUM)
                                            .font_family(crate::fonts::mono_family())
                                            .child(hex_of(current)),
                                    )
                                    .child(
                                        div()
                                            .text_size(text_size::CAPTION)
                                            .text_color(color::text_muted())
                                            .font_features(crate::fonts::tabular())
                                            .child(format!("{} {}°", t("OGH_HUE"), zone.hue.round() as u32)),
                                    ),
                            ),
                    )
                    .child(palette_tabs)
                    .child(swatches)
                    .when(palette == PaletteKind::Custom && colors.is_empty(), |d| {
                        d.child(
                            div()
                                .text_size(text_size::CAPTION)
                                .text_color(color::text_muted())
                                .child(t("COACH_MARKS_COLOR_PICKER")),
                        )
                    })
                    .child(hue_slider),
            );
        }

        if zone.effect.has_background() {
            body = body.child(self.background_controls(device_id, &zone, window, cx));
        }
        if zone.effect == Effect::Kitt {
            body = body.child(self.kitt_controls(&zone, window, cx));
        }
        body = match zone.effect {
            Effect::Starlight => body.child(self.star_count(&zone, window, cx)),
            Effect::EchoPress => body.child(
                div()
                    .text_size(text_size::CAPTION)
                    .text_color(color::text_muted())
                    .child(t("DEVICE_LIGHTING_EFFECT_ECHO_WARNING")),
            ),
            Effect::ScreenSampler => body.child(self.screen_sampler_controls(device_id, &zone, window, cx)),
            Effect::AudioVisualizer => body.child(self.audio_controls(device_id, &zone, window, cx)),
            Effect::Keyframe => body.child(self.keyframe_summary(device_id, &zone, cx)),
            _ => body,
        };
        if zone.effect != Effect::ScreenSampler && self.screen_preview.is_some() {
            // Not kept once the region editor is gone.
            self.screen_preview = None;
        }

        if zone.effect.is_animated() {
            let header = rate_title(zone.effect);
            let rate = value_slider(
                SliderId::Speed,
                t(header),
                crate::lighting::frac_of_rate(zone.effect, zone.period_ms),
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
            body = body.child(section(t(header)).child(value_row(rate, format!("{} ms", zone.period_ms))));
        }

        // F-LGT-19: G HUB's frame rate of an onboard animation, 50–100 %
        // (`light-sync-frame-rate-slider`).
        if zone.effect == Effect::Custom {
            let pct = ogh_model::lighting::custom_effect::percent_of_frame_rate(zone.custom.frame_rate);
            let rate = value_slider(
                SliderId::FrameRate,
                t("DEVICE_LIGHTING_EFFECT_RATE_HEADER"),
                crate::lighting::frac_of_frame_rate(zone.custom.frame_rate),
                drag == Some(DragTarget::Slider(SliderId::FrameRate)),
                TrackStyle::Fill,
                color::text(),
                &self.bounds,
                cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                    this.begin_drag(DragTarget::Slider(SliderId::FrameRate), ev.position, cx)
                }),
                window,
                cx,
            );
            body = body.child(section(t("DEVICE_LIGHTING_EFFECT_RATE_HEADER")).child(value_row(rate, format!("{pct}%"))));
        }

        if zone.effect.has_brightness() {
            let brightness = value_slider(
                SliderId::Brightness,
                t("DEVICE_LIGHTING_EFFECT_BRIGHTNESS_HEADER"),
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
                section(t("DEVICE_LIGHTING_EFFECT_BRIGHTNESS_HEADER")).child(value_row(brightness, format!("{}%", zone.brightness))),
            );
        }
        body
    }
}

impl OpenGHubApp {
    /// The second colour of an effect (`has_background`): KITT's
    /// `bgColor`, the starlight sky, the echo's rest colour, the
    /// background of the screen sampler and audio visualizer: black or a
    /// hue, as G HUB's panel.
    fn background_controls(&mut self, device_id: &str, zone: &ZoneLighting, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let drag = self.drag;
        let id = device_id.to_string();
        let title = background_title(zone);
        let bg = hsl_color(zone.bg);
        let dark = zone.bg.l <= 0.0;
        let hue = value_slider(
            SliderId::BgHue,
            t(title),
            zone.bg.h / 360.0,
            drag == Some(DragTarget::Slider(SliderId::BgHue)),
            TrackStyle::Hue,
            bg,
            &self.bounds,
            cx.listener(|this, ev: &MouseDownEvent, _, cx| this.begin_drag(DragTarget::Slider(SliderId::BgHue), ev.position, cx)),
            window,
            cx,
        );
        let black = div()
            .id("kitt-bg-black")
            .role(Role::Button)
            .aria_label(t(title))
            .size(px(28.))
            .flex_none()
            .rounded(radius::PILL)
            .cursor_pointer()
            .focus_ring()
            .bg(hsla(0.0, 0.0, 0.0, 1.0))
            .border_2()
            .border_color(if dark { color::text() } else { color::border() })
            .hover(|s| s.border_color(color::text_secondary()))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.edit_lighting(&id, |z| z.bg = lighting::BLACK);
                cx.notify();
            }));
        section(t(title)).child(div().flex().items_center().gap(space::MD).child(black).child(div().flex_1().child(hue)))
    }

    /// KITT's overlap (1–100 %), as G HUB's panel.
    fn kitt_controls(&mut self, zone: &ZoneLighting, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let drag = self.drag;
        let overlap = value_slider(
            SliderId::Overlap,
            t("DEVICE_LIGHTING_EFFECT_OVERLAP_HEADER"),
            (zone.overlap as f32 - 1.0) / 99.0,
            drag == Some(DragTarget::Slider(SliderId::Overlap)),
            TrackStyle::Fill,
            color::text(),
            &self.bounds,
            cx.listener(|this, ev: &MouseDownEvent, _, cx| this.begin_drag(DragTarget::Slider(SliderId::Overlap), ev.position, cx)),
            window,
            cx,
        );
        section(t("DEVICE_LIGHTING_EFFECT_OVERLAP_HEADER")).child(value_row(overlap, format!("{}%", zone.overlap)))
    }

    /// A 0..1 slider of the lighting panel, with its value.
    fn panel_slider(
        &mut self,
        id: SliderId,
        title: &'static str,
        frac: f32,
        value: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let slider = value_slider(
            id,
            t(title),
            frac,
            self.drag == Some(DragTarget::Slider(id)),
            TrackStyle::Fill,
            color::text(),
            &self.bounds,
            cx.listener(move |this, ev: &MouseDownEvent, _, cx| this.begin_drag(DragTarget::Slider(id), ev.position, cx)),
            window,
            cx,
        );
        section(t(title)).child(value_row(slider, value))
    }

    /// F-LGT-11: starlight's star count (5–100).
    fn star_count(&mut self, zone: &ZoneLighting, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let n = zone.advanced.star_count;
        self.panel_slider(
            SliderId::StarCount,
            "DEVICE_LIGHTING_EFFECT_STAR_COUNT_HEADER",
            lighting::frac_of_star_count(n),
            n.to_string(),
            window,
            cx,
        )
    }

    /// F-LGT-09: the region editor (a screen with the zone's region, the
    /// other zones' regions faint, G HUB's named regions, position and
    /// size), colour boost, smoothing and frequency.
    fn screen_sampler_controls(&mut self, device_id: &str, zone: &ZoneLighting, window: &mut Window, cx: &mut Context<Self>) -> Div {
        const W: f32 = 288.0;
        const H: f32 = W * 9.0 / 16.0;
        let a = zone.advanced;
        let (x, y, w, h) = a.region.rect();
        // The region glides to its new place (spring), like the sliders.
        let spring = |key: &str, v: f32, window: &mut Window, cx: &mut Context<Self>| {
            gpui_kit::base::spring(
                ElementId::Name(format!("region-{key}").into()),
                v,
                crate::theme::motion::spring_value().with_travel(self.drag.is_none()),
                window,
                cx,
            )
        };
        let (sx, sy, sw, sh) = (spring("x", x, window, cx), spring("y", y, window, cx), spring("w", w, window, cx), spring("h", h, window, cx));
        let others: Vec<(f32, f32, f32, f32)> = self
            .store
            .config(device_id)
            .map(|c| {
                c.lighting
                    .iter()
                    .filter(|z| z.zone != zone.zone && z.effect == Effect::ScreenSampler)
                    .map(|z| z.advanced.region.rect())
                    .collect()
            })
            .unwrap_or_default();
        let rect = |(x, y, w, h): (f32, f32, f32, f32)| {
            div().absolute().left(px(x * W)).top(px(y * H)).w(px((w * W).max(2.0))).h(px((h * H).max(2.0)))
        };
        let screen = div()
            .relative()
            .w(px(W))
            .h(px(H))
            .rounded(radius::SM)
            .overflow_hidden()
            .bg(color::surface_3())
            .border_1()
            .border_color(color::border())
            .when_some(self.screen_preview.clone(), |d, image| {
                d.child(img(image).absolute().top_0().left_0().w(px(W)).h(px(H)).opacity(0.55))
            })
            .children(others.into_iter().map(|r| rect(r).border_1().border_dashed().border_color(color::text_muted())))
            .child(
                rect((sx, sy, sw, sh))
                    .rounded(radius::SM)
                    .border_2()
                    .border_color(color::accent())
                    .bg(color::accent().opacity(0.18))
                    .shadow(glow(color::accent(), 0.5)),
            );
        let presets: Vec<Segment> = lighting::region_presets()
            .into_iter()
            .map(|(key, region)| {
                let id = device_id.to_string();
                Segment {
                    label: t(key),
                    selected: a.region == region,
                    on_click: Box::new(cx.listener(move |this, _, _, cx| {
                        this.edit_lighting(&id, |z| z.advanced.region = region);
                        cx.notify();
                    })),
                }
            })
            .collect();
        let refresh = div()
            .id("screen-preview-refresh")
            .role(Role::Button)
            .px(space::SM)
            .py(px(3.))
            .rounded(radius::PILL)
            .cursor_pointer()
            .focus_ring()
            .text_size(text_size::CAPTION)
            .font_weight(FontWeight::MEDIUM)
            .border_1()
            .border_color(color::border())
            .text_color(color::text_secondary())
            .hover(|s| s.text_color(color::text()))
            .on_click(cx.listener(|this, _, _, cx| this.refresh_screen_preview(cx)))
            .child(t("DEVICE_LIGHTING_EFFECT_SCREEN_SAMPLER_SAMPLE_EDITOR_TAKE_SCREENSHOT"));
        let edges = [
            (SliderId::RegionX, "OGH_REGION_X", lighting::RegionEdge::X),
            (SliderId::RegionY, "OGH_REGION_Y", lighting::RegionEdge::Y),
            (SliderId::RegionWidth, "OGH_REGION_WIDTH", lighting::RegionEdge::Width),
            (SliderId::RegionHeight, "OGH_REGION_HEIGHT", lighting::RegionEdge::Height),
        ];
        let mut editor = section(t("DEVICE_LIGHTING_EFFECT_SCREEN_SAMPLER_SAMPLE_EDITOR_HEADER"))
            .child(div().flex().flex_col().items_center().gap(space::SM).child(screen).child(refresh))
            .child(segment_rows("screen-regions", presets, 3, window, cx));
        for (id, key, edge) in edges {
            let f = lighting::region_frac(a.region, edge);
            let shown = match edge {
                lighting::RegionEdge::X | lighting::RegionEdge::Y => f,
                lighting::RegionEdge::Width => w,
                lighting::RegionEdge::Height => h,
            };
            editor = editor.child(self.panel_slider(id, key, f, format!("{}%", (shown * 100.0).round() as u32), window, cx));
        }
        let did = device_id.to_string();
        let smoothing = toggle_row(
            "screen-sampler-smoothing",
            t("DEVICE_LIGHTING_EFFECT_SCREEN_SAMPLER_SMOOTHING"),
            None,
            a.smoothing,
            cx.listener(move |this, checked: &bool, _, cx| {
                let on = *checked;
                this.edit_lighting(&did, |z| z.advanced.smoothing = on);
                cx.notify();
            }),
        );
        div()
            .flex()
            .flex_col()
            .gap(space::XL)
            .child(editor)
            .child(self.panel_slider(
                SliderId::ColorBoost,
                "DEVICE_LIGHTING_EFFECT_SCREEN_SAMPLER_COLOR_BOOST",
                a.color_boost / ogh_model::lighting_adv::COLOR_BOOST_MAX,
                format!("{}%", lighting::percent_of_color_boost(a.color_boost)),
                window,
                cx,
            ))
            .child(self.panel_slider(
                SliderId::SampleRate,
                "DEVICE_LIGHTING_EFFECT_SCREEN_SAMPLER_REFRESH_RATE",
                lighting::frac_of_sample_rate(a.sample_rate_hz),
                format!("{} Hz", a.sample_rate_hz),
                window,
                cx,
            ))
            .child(smoothing)
    }

    /// F-LGT-09: asks the agent for a picture of the screen and shows it
    /// behind the regions.
    fn refresh_screen_preview(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.agent.clone() else { return };
        cx.spawn(async move |this, cx| {
            let picture = cx
                .background_spawn(async move {
                    let resp = client.request(Verb::Set, "/lighting/screen_sampler/refresh_preview", Some(serde_json::json!({})));
                    let url = resp.payload?.to_value()["url"].as_str()?.to_owned();
                    let path = url.strip_prefix("file://")?;
                    // `file:///C:/…` on Windows.
                    let path = if cfg!(windows) { path.trim_start_matches('/') } else { path };
                    std::fs::read(path).ok()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                match picture {
                    Some(bytes) => this.screen_preview = Some(std::sync::Arc::new(Image::from_bytes(ImageFormat::Bmp, bytes))),
                    None => this.push_toast(t("OGH_SCREEN_PREVIEW_FAILED"), crate::app::NoticeKind::Warning, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// F-LGT-10: colour mode (fixed / reactive, G HUB's choice on zonal
    /// devices), bass only and audio boost.
    fn audio_controls(&mut self, device_id: &str, zone: &ZoneLighting, window: &mut Window, cx: &mut Context<Self>) -> Div {
        use crate::mock::AudioMode;
        let a = zone.advanced;
        let modes: Vec<Segment> = [
            (AudioMode::Fixed, "DEVICE_LIGHTING_EFFECT_AUDIO_VISUALIZER_COLOR_MODE_FIXED"),
            (AudioMode::Reactive, "DEVICE_LIGHTING_EFFECT_AUDIO_VISUALIZER_COLOR_MODE_REACTIVE"),
        ]
        .into_iter()
        .map(|(mode, key)| {
            let id = device_id.to_string();
            Segment {
                label: t(key),
                selected: a.audio_mode == mode,
                on_click: Box::new(cx.listener(move |this, _, _, cx| {
                    this.edit_lighting(&id, |z| z.advanced.audio_mode = mode);
                    cx.notify();
                })),
            }
        })
        .collect();
        let did = device_id.to_string();
        let bass = toggle_row(
            "audio-bass-only",
            t("DEVICE_LIGHTING_EFFECT_AUDIO_VISUALIZER_PULSE_ON_BASS_ONLY"),
            None,
            a.bass_only,
            cx.listener(move |this, checked: &bool, _, cx| {
                let on = *checked;
                this.edit_lighting(&did, |z| z.advanced.bass_only = on);
                cx.notify();
            }),
        );
        div()
            .flex()
            .flex_col()
            .gap(space::XL)
            .child(
                section(t("DEVICE_LIGHTING_EFFECT_AUDIO_VISUALIZER_COLOR_MODE_HEADER"))
                    .child(segmented_spring("audio-color-mode", modes, window, cx)),
            )
            .child(bass)
            .child(self.panel_slider(
                SliderId::AudioBoost,
                "DEVICE_LIGHTING_EFFECT_AUDIO_VISUALIZER_AUDIO_BOOST",
                a.audio_boost,
                format!("{}%", (a.audio_boost * 100.0).round() as u32),
                window,
                cx,
            ))
            .when(cfg!(target_os = "linux"), |d| {
                d.child(div().text_size(text_size::CAPTION).text_color(color::text_muted()).child(t("OGH_AUDIO_VISUALIZER_LINUX")))
            })
    }
}

/// `segments` as rows of `per_row` (one choice among them all): long
/// lists stay readable.
pub(crate) fn segment_rows(id: &str, segments: Vec<Segment>, per_row: usize, _window: &mut Window, _cx: &mut App) -> Div {
    // One grid of equal cells (not a stack of separate segmented bars):
    // labels never collide, the selection is a surface step with a hairline,
    // hover a text tint.
    let per_row = per_row.max(1);
    let n = segments.len();
    let mut rows = div().flex().flex_col().gap(px(4.));
    let mut row = div().flex().gap(px(4.));
    for (i, seg) in segments.into_iter().enumerate() {
        let selected = seg.selected;
        let on_click = seg.on_click;
        let label = crate::i18n::ui_case(&seg.label);
        row = row.child(
            div()
                .id(ElementId::NamedInteger(SharedString::from(id.to_string()), i as u64))
                .flex_1()
                .min_w_0()
                .h(px(32.))
                .px(px(8.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(radius::SM)
                .border_1()
                .cursor_pointer()
                .focus_ring()
                .text_size(text_size::SMALL)
                .font_weight(FontWeight::MEDIUM)
                .truncate()
                .map(|d| {
                    if selected {
                        d.bg(color::surface_3()).border_color(color::border_strong()).text_color(color::text())
                    } else {
                        d.bg(color::bg()).border_color(color::border()).text_color(color::text_muted()).hover(|s| {
                            s.text_color(color::text_secondary()).bg(color::surface())
                        })
                    }
                })
                .role(Role::RadioButton)
                .aria_toggled(if selected { Toggled::True } else { Toggled::False })
                .aria_label(label.clone())
                .on_click(move |ev, window, cx| on_click(ev, window, cx))
                .child(label),
        );
        if (i + 1) % per_row == 0 || i + 1 == n {
            // Pad the last row so its cells keep the grid width.
            for _ in 0..(per_row - 1 - i % per_row) {
                row = row.child(div().flex_1());
            }
            rows = rows.child(row);
            row = div().flex().gap(px(4.));
        }
    }
    rows
}

/// Header of the zone colour: the stars, the echo, the loud colour of a
/// reactive audio visualizer, else G HUB's colour picker.
fn color_title(zone: &ZoneLighting) -> &'static str {
    match zone.effect {
        Effect::Starlight => "DEVICE_LIGHTING_EFFECT_STARLIGHT_STARS",
        Effect::EchoPress => "DEVICE_LIGHTING_EFFECT_ECHO_COLOR",
        Effect::AudioVisualizer if zone.advanced.audio_mode == crate::mock::AudioMode::Reactive => {
            "DEVICE_LIGHTING_EFFECT_AUDIO_VISUALIZER_COLOR_MODE_REACTIVE_HIGH_COLOR"
        }
        Effect::AudioVisualizer => "DEVICE_LIGHTING_EFFECT_AUDIO_VISUALIZER_COLOR",
        _ => "DEVICE_LIGHTING_COLOR_PICKER_HEADER",
    }
}

/// Header of the second colour.
fn background_title(zone: &ZoneLighting) -> &'static str {
    match zone.effect {
        Effect::Starlight => "DEVICE_LIGHTING_EFFECT_STARLIGHT_SKY",
        Effect::AudioVisualizer if zone.advanced.audio_mode == crate::mock::AudioMode::Reactive => {
            "DEVICE_LIGHTING_EFFECT_AUDIO_VISUALIZER_COLOR_MODE_REACTIVE_LOW_COLOR"
        }
        _ => "DEVICE_LIGHTING_EFFECT_BACKGROUND_COLOR",
    }
}

/// Header of the rate slider: G HUB's "speed" for the advanced effects.
fn rate_title(e: Effect) -> &'static str {
    match e {
        Effect::Starlight | Effect::EchoPress => "DEVICE_LIGHTING_EFFECT_SPEED_HEADER",
        _ => "DEVICE_LIGHTING_EFFECT_RATE_HEADER",
    }
}

/// A slider with its value printed on the right.
pub fn value_row(slider: impl IntoElement, value: String) -> Div {
    div()
        .flex()
        .items_center()
        .gap(space::MD)
        .child(div().flex_1().child(slider))
        .child(
            // At least the width of "100%", never wrapped: a longer value
            // ("5 × 200 ms = 1000 ms") takes the room it needs.
            div()
                .min_w(px(72.))
                .flex_none()
                .whitespace_nowrap()
                .text_right()
                .text_size(text_size::BODY)
                .font_weight(FontWeight::MEDIUM)
                .font_features(crate::fonts::tabular())
                .child(value),
        )
}

#[cfg(test)]
mod lights_off_tests {
    use super::{DIM_AFTER_MINUTES, DIM_BRIGHTNESS, LIGHTS_OFF_MINUTES, dim_payload, lights_off_state, power_saving_payload};
    use crate::agent_sync::lights_off_minutes;
    use serde_json::json;

    /// F-LGT-17: the switch and delay follow the device's `sleep.seconds`,
    /// else the global setting, and are sent back in G HUB's shape.
    #[test]
    fn lights_off_round_trip() {
        assert_eq!(lights_off_state(None, false), (false, 5));
        assert_eq!(lights_off_state(None, true), (true, 5));
        assert_eq!(lights_off_state(Some(0), true), (false, 5), "never wins over the global setting");
        assert_eq!(lights_off_state(Some(2), false), (true, 2));
        for m in LIGHTS_OFF_MINUTES {
            assert_eq!(lights_off_minutes(&power_saving_payload(m)), Some(m));
        }
        assert_eq!(power_saving_payload(10), json!({"sleep": {"seconds": 600}}));
        assert_eq!(lights_off_minutes(&json!({"sleep": {}})), Some(0), "protobuf zero");
        assert_eq!(lights_off_minutes(&json!({"brightness": 50})), None);
    }

    /// F-LGT-17: the power-saving effect is sent and read back in G HUB's
    /// shape (`inactivity.seconds`, `brightness` 0–1).
    #[test]
    fn dim_round_trip() {
        use crate::agent_sync::dim_after;
        assert_eq!(dim_payload(5, 50), json!({"inactivity": {"seconds": 300}, "brightness": 0.5}));
        for m in DIM_AFTER_MINUTES {
            for b in DIM_BRIGHTNESS {
                assert_eq!(dim_after(&dim_payload(m, b)), (m, b));
            }
        }
        assert_eq!(dim_after(&json!({"sleep": {"seconds": 60}})), (0, 0), "proto3 zeros");
    }
}

#[cfg(test)]
mod animation_tab_tests {
    use super::set_zone_effect;
    use crate::mock::{Effect, ZoneLighting, ZoneType};

    /// F-LGT-07: the ANIMATIONS tab starts a keyframe animation (F-LGT-08)
    /// from the zone's colour, as the effect list does.
    #[test]
    fn keyframe_animation_starts_from_the_zone_colour() {
        let mut z = ZoneLighting {
            zone: ZoneType::Primary,
            effect: Effect::Fixed,
            hue: 0.0,
            sat: 1.0,
            lum: 0.5,
            period_ms: 5000,
            brightness: 100,
            bg: crate::lighting::BLACK,
            overlap: 100,
            custom: crate::mock::CustomEffect::default(),
            advanced: Default::default(),
            keyframes: Default::default(),
        };
        set_zone_effect(&mut z, Effect::Keyframe);
        assert_eq!(z.effect, Effect::Keyframe);
        assert!(z.keyframes.len() >= 2, "colour then black");
        assert_eq!(z.keyframes.frames()[0].color, [255, 0, 0]);
        // Frames already there are kept.
        let frames = z.keyframes;
        set_zone_effect(&mut z, Effect::Fixed);
        set_zone_effect(&mut z, Effect::Keyframe);
        assert_eq!(z.keyframes, frames);
    }
}
