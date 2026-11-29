//! F-LGT-08: the keyframe animation editor, an overlay over the lighting
//! panel as G HUB's `EFFECT_EDITOR_OVERLAY`: a timeline of 2 to 27 frames
//! (width = length), the selected frame's colour, length and transition
//! curve (10 presets), the speed (50–1000 ms by 10) and direction (cycle,
//! bounce, random), copy / paste and moves of frames. The preview and the
//! playhead use the agent's own calculation
//! ([`ogh_model::lighting_keyframe::Keyframes::color_at`]).
//!
//! Also F-LGT-21: G HUB's Windows Dynamic Lighting dialog.

use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::prelude::*;
use gpui_kit::*;
use ogh_model::lighting_keyframe::{Curve, Direction, Frame, Keyframes, MAX_FRAMES};

use crate::app::{DragTarget, LightTab, OpenGHubApp};
use crate::i18n::{t, t_args};
use crate::keyframes::{
    curve_label_key, direction_label_key, frac_of_frame_length, frac_of_keyframe_speed, hsla_of_rgb, paste_frame,
    rgb_of_hsl, timeline_tick,
};
use crate::lighting::{Hsl, PaletteKind};
use crate::mock::{Effect, ZoneLighting};
use crate::theme::{color, glow, led_glow, motion, radius, space, text_size};
use crate::views::lighting::{segment_rows, value_row};
use crate::widgets::{button, dialog_title, icon_button, modal, section, value_slider, ButtonKind, FocusRing, Segment, SliderId, TrackStyle};

/// Width of the timeline, px.
const TIMELINE_W: f32 = 520.0;
/// Height of a frame on the timeline, px.
const FRAME_H: f32 = 44.0;

/// The editor's state: which device, which frame, the copied frame.
#[derive(Clone, Debug)]
pub struct KeyframeEditor {
    pub device_id: String,
    /// Selected frame.
    pub frame: usize,
    /// Frame copied (G HUB's `SET_COPIED_FRAME`).
    pub copied: Option<Frame>,
    /// Shown (`false` while it springs away).
    pub open: bool,
}

/// 0..1 colour to a paintable one.
fn paint(c: [f32; 3]) -> Hsla {
    hsla_of_rgb(c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8))
}

/// Where the playhead stands (0..1 of the timeline's frames) at `phase`
/// of the preview loop; `None` for a random order (G HUB shows no playback
/// then).
fn playhead(k: &Keyframes, phase: f32) -> Option<f32> {
    let pass = k.pass_ms() as f32;
    let forward = k.start_ms(k.len() - 1) as f32 / pass;
    match k.direction {
        Direction::Cycle => Some(phase),
        Direction::ReverseCycle => Some(1.0 - phase),
        Direction::Bounce => Some(forward * (1.0 - (2.0 * phase - 1.0).abs())),
        Direction::Random => None,
    }
}

impl OpenGHubApp {
    /// The zone the editor works on: the one shown by the lighting panel.
    fn keyframe_zone(&self, device_id: &str) -> Option<ZoneLighting> {
        let (tab, zone) = self.device_ui(device_id).map(|u| (u.light_tab, u.zone)).unwrap_or((LightTab::Presets, 0));
        let lighting = &self.store.config(device_id)?.lighting;
        let i = if tab == LightTab::Freestyle { zone.min(lighting.len().saturating_sub(1)) } else { 0 };
        lighting.get(i).cloned()
    }

    /// Frame selected in the editor (sliders edit it).
    pub fn keyframe_frame(&self) -> usize {
        self.keyframe_editor.as_ref().map_or(0, |e| e.frame)
    }

    pub fn open_keyframe_editor(&mut self, device_id: &str) {
        let copied = self.keyframe_editor.as_ref().and_then(|e| e.copied);
        self.keyframe_editor = Some(KeyframeEditor { device_id: device_id.to_owned(), frame: 0, copied, open: true });
    }

    pub fn close_keyframe_editor(&mut self) {
        if let Some(e) = self.keyframe_editor.as_mut() {
            e.open = false;
        }
    }

    fn select_frame(&mut self, i: usize) {
        if let Some(e) = self.keyframe_editor.as_mut() {
            e.frame = i;
        }
    }

    /// A summary of the zone's animation in the lighting panel and the
    /// button opening the editor.
    pub fn keyframe_summary(&mut self, device_id: &str, zone: &ZoneLighting, cx: &mut Context<Self>) -> Div {
        let k = zone.keyframes;
        let units: f32 = k.frames().iter().map(|f| f32::from(f.length)).sum();
        let strip = div().flex().h(px(18.)).w_full().rounded(radius::SM).overflow_hidden().children(
            k.frames().iter().enumerate().map(|(i, f)| {
                let next = k.frames()[(i + 1) % k.len()];
                div().w(relative(f32::from(f.length) / units.max(1.0))).h_full().bg(linear_gradient(
                    90.,
                    linear_color_stop(hsla_of_rgb(f.color), 0.),
                    linear_color_stop(hsla_of_rgb(next.color), 1.),
                ))
            }),
        );
        let id = device_id.to_owned();
        let summary = t_args(
            "OGH_KEYFRAME_SUMMARY",
            &[("COUNT", &k.len().to_string()), ("MS", &k.pass_ms().to_string())],
        );
        section(t("ANIMATION"))
            .child(strip)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(space::MD)
                    .child(div().text_size(text_size::CAPTION).text_color(color::text_muted()).child(summary))
                    .child(crate::widgets::ghost_button(
                        "keyframe-edit",
                        t("DEVICE_LIGHTING_EFFECT_EDIT_BUTTON"),
                        cx.listener(move |this, _, _, cx| {
                            this.open_keyframe_editor(&id);
                            cx.notify();
                        }),
                    )),
            )
    }

    /// Edits the zone's frames (the panel's zone, or every zone of the
    /// synced devices on the Presets tab, as the other lighting edits).
    fn edit_keyframes(&mut self, device_id: &str, edit: impl Fn(&mut Keyframes) + 'static) {
        self.edit_lighting(device_id, move |z| {
            if z.effect == Effect::Keyframe {
                edit(&mut z.keyframes);
            }
        });
    }

    pub fn render_keyframe_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let open = self.keyframe_editor.as_ref().is_some_and(|e| e.open);
        // The overlay springs in and out.
        let p = gpui_kit::base::spring(
            ElementId::Name("keyframe-editor".into()),
            if open { 1.0 } else { 0.0 },
            motion::spring_panel(),
            window,
            cx,
        );
        if !open && p <= 0.01 {
            self.keyframe_editor = None;
            return None;
        }
        let ed = self.keyframe_editor.clone()?;
        let zone = self.keyframe_zone(&ed.device_id)?;
        if zone.effect != Effect::Keyframe {
            self.keyframe_editor = None;
            return None;
        }
        let k = zone.keyframes;
        let sel = ed.frame.min(k.len() - 1);
        let reduce = !crate::app::ambient_motion(window, cx);
        let id = ed.device_id.clone();
        let (scrim, card) = modal(
            "keyframe-scrim",
            p.clamp(0.0, 1.0),
            px(TIMELINE_W + 48.0),
            cx.listener(|this, _, _, cx| {
                this.close_keyframe_editor();
                cx.notify();
            }),
        );

        // ------------------------------------------------ preview + timeline
        let preview = {
            let still = paint(k.color_at(0));
            let el = div().size(px(56.)).flex_none().rounded(radius::LG).bg(still).shadow(led_glow(still, 0.6));
            if reduce {
                el.into_any_element()
            } else {
                let cycle = k.cycle_ms().max(1);
                el.with_animation(
                    "keyframe-preview",
                    Animation::new(Duration::from_millis(cycle)).repeat(),
                    move |el, phase| {
                        let c = paint(k.color_at((f64::from(phase) * cycle as f64) as u64));
                        el.bg(c).shadow(led_glow(c, 0.6))
                    },
                )
                .into_any_element()
            }
        };
        let tick = timeline_tick(&k, TIMELINE_W);
        let frames = k.frames().iter().enumerate().map(|(i, f)| {
            let next = k.frames()[(i + 1) % k.len()];
            // Each frame's width follows its length with a spring.
            let w = gpui_kit::base::spring(
                ElementId::NamedInteger("keyframe-w".into(), i as u64),
                f32::from(f.length) * tick,
                motion::spring_value(),
                window,
                cx,
            );
            let selected = i == sel;
            div()
                .id(ElementId::NamedInteger("keyframe".into(), i as u64))
                .role(Role::Button)
                .aria_label(t_args("OGH_KEYFRAME_FRAME", &[("INDEX", &(i + 1).to_string()), ("COUNT", &k.len().to_string())]))
                .relative()
                .flex_none()
                .w(px(w.max(4.0)))
                .h(px(FRAME_H))
                .cursor_pointer()
                .focus_ring()
                .rounded(radius::SM)
                .border_2()
                .border_color(if selected { color::accent() } else { color::surface() })
                .bg(linear_gradient(
                    90.,
                    linear_color_stop(hsla_of_rgb(f.color), 0.),
                    linear_color_stop(hsla_of_rgb(next.color), 1.),
                ))
                .when(selected, |d| d.shadow(glow(color::accent(), 0.5)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.select_frame(i);
                    cx.notify();
                }))
                .child(
                    div()
                        .absolute()
                        .left(px(4.))
                        .bottom(px(2.))
                        .text_size(text_size::CAPTION)
                        .font_features(crate::fonts::tabular())
                        .text_color(color::text())
                        .child((i + 1).to_string()),
                )
        });
        let total_w: f32 = k.frames().iter().map(|f| f32::from(f.length) * tick).sum();
        let head = (!reduce)
            .then(|| playhead(&k, 0.0))
            .flatten()
            .map(|_| {
                let cycle = k.cycle_ms().max(1);
                div()
                    .absolute()
                    .top_0()
                    .w(px(2.))
                    .h(px(FRAME_H))
                    .bg(color::text())
                    .with_animation(
                        "keyframe-playhead",
                        Animation::new(Duration::from_millis(cycle)).repeat(),
                        move |el, phase| {
                            // Over a bounce's / reversed cycle's whole loop.
                            let x = playhead(&k, phase).unwrap_or(0.0);
                            el.left(px(x * total_w))
                        },
                    )
                    .into_any_element()
            });
        let blocker = (k.direction == Direction::Random).then(|| {
            div()
                .text_size(text_size::CAPTION)
                .text_color(color::text_muted())
                .child(t("LIGHTING_EDITOR_TIMELINE_BLOCKER_RANDOM_DIRECTION_TEXT"))
        });
        let timeline = div()
            .relative()
            .flex()
            .gap(px(2.))
            .w(px(TIMELINE_W))
            .children(frames)
            .children(head);

        // ------------------------------------------------- frame tools
        let tool = |name: &'static str, icon: IconName, enabled: bool, f: fn(&mut Self, &str, usize)| {
            let id = id.clone();
            icon_button(
                name,
                icon,
                t(match name {
                    "kf-left" => "OGH_KEYFRAME_MOVE_LEFT",
                    "kf-right" => "OGH_KEYFRAME_MOVE_RIGHT",
                    "kf-copy" => "OGH_KEYFRAME_COPY",
                    "kf-paste" => "OGH_KEYFRAME_PASTE",
                    "kf-add" => "OGH_KEYFRAME_ADD",
                    _ => "OGH_KEYFRAME_DELETE",
                }),
                false,
                cx.listener(move |this, _, _, cx| {
                    if enabled {
                        f(this, &id, sel);
                        cx.notify();
                    }
                }),
            )
            .when(!enabled, |b| b.opacity(0.4))
        };
        let full = k.len() >= MAX_FRAMES;
        let tools = div()
            .flex()
            .items_center()
            .gap(space::SM)
            .child(
                div()
                    .flex_1()
                    .text_size(text_size::BODY)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t_args("OGH_KEYFRAME_FRAME", &[("INDEX", &(sel + 1).to_string()), ("COUNT", &k.len().to_string())])),
            )
            .child(tool("kf-left", IconName::ChevronLeft, sel > 0, |this, id, i| {
                this.edit_keyframes(id, move |k| k.move_frame(i, i - 1));
                this.select_frame(i - 1);
            }))
            .child(tool("kf-right", IconName::ChevronRight, sel + 1 < k.len(), |this, id, i| {
                this.edit_keyframes(id, move |k| k.move_frame(i, i + 1));
                this.select_frame(i + 1);
            }))
            .child(tool("kf-copy", IconName::Copy, true, |this, id, i| {
                let frame = this.keyframe_zone(id).and_then(|z| z.keyframes.frames().get(i).copied());
                if let Some(e) = this.keyframe_editor.as_mut() {
                    e.copied = frame;
                }
            }))
            .child(tool("kf-paste", IconName::CirclePlus, ed.copied.is_some() && !full, |this, id, i| {
                let Some(copied) = this.keyframe_editor.as_ref().and_then(|e| e.copied) else { return };
                this.edit_keyframes(id, move |k| {
                    paste_frame(k, i, copied);
                });
                this.select_frame(i + 1);
            }))
            .child(tool("kf-add", IconName::Plus, !full, |this, id, i| {
                // G HUB adds a frame of the default length after the
                // others; here after the selected one, of its colour.
                this.edit_keyframes(id, move |k| {
                    let color = k.frames().get(i).map_or([0; 3], |f| f.color);
                    k.insert(i + 1, Frame::new(color));
                });
                this.select_frame(i + 1);
            }))
            .child(tool("kf-delete", IconName::Trash, k.len() > 2, |this, id, i| {
                this.edit_keyframes(id, move |k| {
                    k.remove(i);
                });
                this.select_frame(i.saturating_sub(1));
            }));

        // --------------------------------------------- selected frame
        let frame = k.frames()[sel];
        let current = hsla_of_rgb(frame.color);
        let palette = self.store.palette;
        let colors: Vec<Hsl> =
            if palette == PaletteKind::Custom { self.store.custom_palette.clone() } else { palette.colors().to_vec() };
        let swatches = div()
            .flex()
            .flex_wrap()
            .gap(space::SM)
            .children(std::iter::once(crate::lighting::BLACK).chain(colors).enumerate().map(|(n, c)| {
                let rgb = rgb_of_hsl(c);
                let id = id.clone();
                let selected = rgb == frame.color;
                let fill = hsla_of_rgb(rgb);
                div()
                    .id(ElementId::NamedInteger("kf-swatch".into(), n as u64))
                    .size(px(24.))
                    .rounded(radius::PILL)
                    .cursor_pointer()
                    .focus_ring()
                    .bg(fill)
                    .border_2()
                    .border_color(if selected { color::text() } else { color::border() })
                    .hover(|s| s.border_color(color::text_secondary()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.edit_keyframes(&id, move |k| {
                            if let Some(f) = k.frame_mut(sel) {
                                f.color = rgb;
                            }
                        });
                        cx.notify();
                    }))
            }));
        let hue = {
            let h: Hsla = current;
            value_slider(
                SliderId::FrameHue,
                t("OGH_KEYFRAME_COLOR"),
                h.h,
                self.drag == Some(DragTarget::Slider(SliderId::FrameHue)),
                TrackStyle::Hue,
                current,
                &self.bounds,
                cx.listener(|this, ev: &MouseDownEvent, _, cx| this.begin_drag(DragTarget::Slider(SliderId::FrameHue), ev.position, cx)),
                window,
                cx,
            )
        };
        let length = value_slider(
            SliderId::FrameLength,
            t("OGH_KEYFRAME_LENGTH"),
            frac_of_frame_length(frame.length),
            self.drag == Some(DragTarget::Slider(SliderId::FrameLength)),
            TrackStyle::Fill,
            color::text(),
            &self.bounds,
            cx.listener(|this, ev: &MouseDownEvent, _, cx| this.begin_drag(DragTarget::Slider(SliderId::FrameLength), ev.position, cx)),
            window,
            cx,
        );
        let ms = u32::from(frame.length) * u32::from(k.speed_ms);
        let curves: Vec<Segment> = Curve::ALL
            .iter()
            .map(|c| {
                let (c, id) = (*c, id.clone());
                Segment {
                    label: t(curve_label_key(c)),
                    selected: frame.curve == c,
                    on_click: Box::new(cx.listener(move |this, _, _, cx| {
                        this.edit_keyframes(&id, move |k| {
                            if let Some(f) = k.frame_mut(sel) {
                                f.curve = c;
                            }
                        });
                        cx.notify();
                    })),
                }
            })
            .collect();

        // ------------------------------------------------ whole animation
        let speed = value_slider(
            SliderId::KeyframeSpeed,
            t("DEVICE_LIGHTING_EFFECT_SPEED_HEADER"),
            frac_of_keyframe_speed(k.speed_ms),
            self.drag == Some(DragTarget::Slider(SliderId::KeyframeSpeed)),
            TrackStyle::Fill,
            color::text(),
            &self.bounds,
            cx.listener(|this, ev: &MouseDownEvent, _, cx| this.begin_drag(DragTarget::Slider(SliderId::KeyframeSpeed), ev.position, cx)),
            window,
            cx,
        );
        let directions: Vec<Segment> = Direction::OFFERED
            .iter()
            .map(|d| {
                let (d, id) = (*d, id.clone());
                Segment {
                    label: t(direction_label_key(d)),
                    selected: k.direction == d || (d == Direction::Cycle && k.direction == Direction::ReverseCycle),
                    on_click: Box::new(cx.listener(move |this, _, _, cx| {
                        this.edit_keyframes(&id, move |k| k.direction = d);
                        cx.notify();
                    })),
                }
            })
            .collect();

        let body = div()
            .id("keyframe-body")
            .flex()
            .flex_col()
            .gap(space::LG)
            .max_h(px(520.))
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::MD)
                    .child(preview)
                    .child(div().text_size(text_size::CAPTION).text_color(color::text_muted()).child(t("LIGHTING_EDITOR_TIMELINE_HELP_TEXT"))),
            )
            .child(timeline)
            .children(blocker)
            .child(tools)
            .child(section(t("OGH_KEYFRAME_COLOR")).child(swatches).child(hue))
            .child(section(t("OGH_KEYFRAME_LENGTH")).child(value_row(length, format!("{} × {} ms = {ms} ms", frame.length, k.speed_ms))))
            .child(section(t("OGH_KEYFRAME_CURVE")).child(segment_rows("kf-curves", curves, 5, window, cx)))
            .child(section(t("DEVICE_LIGHTING_EFFECT_SPEED_HEADER")).child(value_row(speed, format!("{} ms", k.speed_ms))))
            .child(section(t("RPM_LIGHTING_EDIT_DIRECTION_V2")).child(crate::widgets::segmented_spring("kf-direction", directions, window, cx)));

        Some(
            scrim
                .child(
                    card.child(dialog_title(t("ANIMATION"))).child(body).child(
                        div().flex().justify_end().child(button(
                            "keyframe-done",
                            t("BUTTON_OK"),
                            ButtonKind::Primary,
                            cx.listener(|this, _, _, cx| {
                                this.close_keyframe_editor();
                                cx.notify();
                            }),
                        )),
                    ),
                )
                .into_any_element(),
        )
    }

    /// F-LGT-21: G HUB's dialog about Windows Dynamic Lighting (title,
    /// text, a link to the Windows settings, "don't show it again", "got
    /// it").
    pub fn render_wdl_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let open = self.wdl_dialog.is_some();
        let p = gpui_kit::base::spring(
            ElementId::Name("wdl-dialog".into()),
            if open { 1.0 } else { 0.0 },
            motion::spring_panel(),
            window,
            cx,
        );
        let device_id = self.wdl_dialog.clone()?;
        let hidden = self.wdl_dialog_hidden.contains(&device_id);
        let (scrim, card) = modal(
            "wdl-scrim",
            p.clamp(0.0, 1.0),
            px(440.),
            cx.listener(|this, _, _, cx| {
                this.wdl_dialog = None;
                cx.notify();
            }),
        );
        let toggle_id = device_id.clone();
        Some(
            scrim
                .child(
                    card.child(dialog_title(t("WDL_DIALOG_TITLE")))
                        .child(div().text_size(text_size::BODY).text_color(color::text_secondary()).child(t("WDL_DIALOG_CONTENT")))
                        .child(crate::widgets::ghost_button("windows-dynamic-lighting-link", t("WINDOWS_DYNAMIC_LIGHTING_LINK_TEXT"), |_, _, cx| {
                            // Windows' Dynamic Lighting settings page.
                            cx.open_url("ms-settings:personalization-lighting")
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(crate::widgets::toggle_row(
                                    "wdl-dont-show",
                                    t("WDL_DIALOG_DONT_SHOW"),
                                    None,
                                    hidden,
                                    cx.listener(move |this, checked: &bool, _, cx| {
                                        if *checked {
                                            this.wdl_dialog_hidden.insert(toggle_id.clone());
                                        } else {
                                            this.wdl_dialog_hidden.remove(&toggle_id);
                                        }
                                        let path = format!("/devices/{toggle_id}/persistent_data");
                                        this.agent_call(ogh_protocol::Verb::Set, path, crate::agent_sync::wdl_dialog_payload(!*checked), cx);
                                        cx.notify();
                                    }),
                                ))
                                .child(button(
                                    "wdl-got-it",
                                    t("WDL_DIALOG_BUTTON_PRIMARY"),
                                    ButtonKind::Primary,
                                    cx.listener(|this, _, _, cx| {
                                        this.wdl_dialog = None;
                                        cx.notify();
                                    }),
                                )),
                        ),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::playhead;
    use ogh_model::lighting_keyframe::{Direction, Frame, Keyframes};

    #[test]
    fn playhead_follows_the_direction() {
        let mut k = Keyframes::new([0; 3], [0; 3]);
        k.insert(2, Frame::new([0; 3]));
        assert_eq!(playhead(&k, 0.25), Some(0.25));
        k.direction = Direction::ReverseCycle;
        assert_eq!(playhead(&k, 0.25), Some(0.75));
        k.direction = Direction::Bounce;
        let forward = 2.0 / 3.0;
        assert!((playhead(&k, 0.5).unwrap() - forward).abs() < 1e-6, "the last frame at half the loop");
        assert_eq!(playhead(&k, 0.0), Some(0.0));
        k.direction = Direction::Random;
        assert_eq!(playhead(&k, 0.3), None, "no playback for a random order");
    }
}
