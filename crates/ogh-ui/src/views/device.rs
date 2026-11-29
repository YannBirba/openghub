//! Device page: tool rail, illustration with button hotspots and live
//! lighting preview, and the spring-driven side panel.

use std::sync::Arc;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::base::spring;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::app::{OpenGHubApp, Tool};
use crate::views::assignments::DraggedCard;
use crate::i18n::{t, t_args};
use crate::mock::{Device, DeviceConfig, Effect, Hotspot, Side, ZoneLighting, ZoneSpot, ZoneType};
use ogh_model::lighting_fx::{color_at, SoftEffect};
use crate::theme::{color, glow, layout, led_glow, motion, radius, space, text_size};
use crate::widgets::{device_art, device_art_aspect, fit_art, icon, icon_button, pill};
use crate::widgets::FocusRing;

const LABEL_COL: f32 = 190.0;
const LABEL_GAP: f32 = 30.0;

fn tool_icon(tool: Tool) -> IconName {
    match tool {
        Tool::Assignments => IconName::MousePointerClick,
        Tool::Lighting => IconName::Lightbulb,
        Tool::Sensitivity => IconName::Gauge,
        Tool::Onboard => IconName::MemoryStick,
        Tool::Camera => IconName::Aperture,
        Tool::Wheel => IconName::CircleDot,
        Tool::Settings => IconName::Settings,
    }
}

/// The animation of a zone, with the parameters the agent's engine reads
/// from the same effect (F-LGT-06): `None` for `OFF` and `FIXED`.
pub fn zone_animation(z: &ZoneLighting) -> Option<SoftEffect> {
    let e: ogh_model::LightingEffect = serde_json::from_value(crate::agent_sync::zone_effect(z)).ok()?;
    SoftEffect::of(&e)
}

/// A LED colour as light: hue and saturation of `rgb`, its value as
/// opacity (a dark LED lets the picture show through).
fn light(rgb: [u8; 3]) -> Hsla {
    let v = f32::from(rgb[0].max(rgb[1]).max(rgb[2])) / 255.0;
    if v <= 0.0 {
        return hsla(0.0, 0.0, 0.0, 0.0);
    }
    let unit = |c: u8| f32::from(c) / 255.0 / v;
    let c: Hsla = Rgba { r: unit(rgb[0]), g: unit(rgb[1]), b: unit(rgb[2]), a: 1.0 }.into();
    c.opacity(v)
}

/// The colour a zone shows at `t_ms` (F-LGT-13): a fixed colour, or for an
/// animated effect the agent's own frame ([`color_at`]) for zone `rank` of
/// the `count` animated ones.
pub fn zone_color(z: &ZoneLighting, fx: Option<SoftEffect>, t_ms: u64, rank: usize, count: usize) -> Option<Hsla> {
    match (z.effect, fx) {
        (Effect::Off, _) => None,
        (Effect::Fixed, _) | (_, None) => Some(hsla(z.hue / 360.0, z.sat, z.lum, z.brightness as f32 / 100.0)),
        (_, Some(fx)) => Some(light(color_at(fx, t_ms, rank, count, 100))),
    }
}

/// Lighting zones drawn over (`behind == false`) or under (`behind`, for
/// official images with LED cut-outs) a device picture placed at
/// `(x, y, w, h)`; zone geometry is normalised to the picture.
pub fn zone_lights(
    key: &str,
    spots: &[ZoneSpot],
    lighting: &[ZoneLighting],
    (x0, y0, art_w, art_h): (f32, f32, f32, f32),
    behind: bool,
    reduce: bool,
) -> Vec<AnyElement> {
    let mut out = Vec::new();
    // As the agent: each animated zone's place along the device is its rank
    // among the animated zones.
    let animations: Vec<Option<SoftEffect>> = lighting.iter().map(zone_animation).collect();
    let count = animations.iter().flatten().count();
    for (zi, spot) in spots.iter().enumerate() {
        let Some(li) = lighting.iter().position(|l| l.zone == spot.zone) else {
            continue;
        };
        let z = &lighting[li];
        let fx = animations[li];
        let rank = animations[..li].iter().flatten().count();
        // Still frame (reduced motion / inactive window): the effect lit.
        let still = fx.map_or(0, |f| f.still_ms());
        let Some(base) = zone_color(z, fx, still, rank, count) else {
            continue;
        };
        let w = spot.size.0 * art_w;
        let h = spot.size.1 * art_h;
        let x = x0 + spot.center.0 * art_w - w / 2.0;
        let y = y0 + spot.center.1 * art_h - h / 2.0;
        // Behind a picture only the cut-outs show: full color, no glow.
        // On top, small zones are LEDs (solid core) and large ones are
        // backlights (a translucent wash), so the illustration stays readable.
        let backlight = spot.size.0 * spot.size.1 > 0.08;
        let (fill, glow_k) = match (behind, backlight) {
            (true, _) => (1.0, 0.0),
            (false, true) => (0.22, 0.6),
            (false, false) => (0.8, 1.3),
        };
        let paint = move |el: Div, c: Hsla| {
            let el = el.bg(c.opacity(fill));
            if glow_k > 0.0 { el.shadow(led_glow(c, glow_k)) } else { el }
        };
        let blob = div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(w))
            .h(px(h))
            .when(!behind, |d| d.rounded(if backlight { radius::LG } else { radius::PILL }));
        let blob = paint(blob, base);
        let animated = fx.filter(|_| !reduce);
        if let Some(fx) = animated {
            let anim_key = format!("zone-{key}-{zi}-{behind}-{fx:?}-{rank}-{count}");
            let cycle = fx.cycle_ms();
            out.push(
                blob.with_animation(
                    SharedString::from(anim_key),
                    Animation::new(Duration::from_millis(cycle)).repeat(),
                    move |el, phase| {
                        let t = (f64::from(phase) * cycle as f64) as u64;
                        paint(el, light(color_at(fx, t, rank, count, 100)))
                    },
                )
                .into_any_element(),
            );
        } else {
            out.push(blob.into_any_element());
        }
    }
    out
}

/// The device as drawn on the page: its official view when G HUB's depots
/// provide one (image, button markers and lighting zones from the depot),
/// otherwise the mock device and the vector illustration.
struct OfficialStage {
    device: Device,
    image: Option<Arc<RenderImage>>,
    aspect: f32,
    views: usize,
}

pub(crate) fn official_zone(name: &str) -> Option<ZoneType> {
    match name {
        "ZONE_PRIMARY" => Some(ZoneType::Primary),
        "ZONE_BRANDING" => Some(ZoneType::Branding),
        _ => None,
    }
}

/// Notice on a panel the device's memory mode disables (F-ONB-09).
fn onboard_banner(text: SharedString) -> Div {
    div()
        .flex()
        .items_center()
        .gap(space::SM)
        .px(space::MD)
        .py(space::SM)
        .rounded(radius::MD)
        .border_1()
        .border_color(color::warning().opacity(0.5))
        .bg(color::warning().opacity(0.08))
        .child(div().flex_none().child(icon(IconName::TriangleAlert, px(16.), color::warning())))
        // min_w_0: long messages wrap inside the banner instead of running
        // past the panel edge.
        .child(div().flex_1().min_w_0().text_size(text_size::SMALL).text_color(color::text_secondary()).child(text))
}

/// A hotspot label positioned next to the illustration.
struct PlacedLabel {
    index: usize,
    marker: (f32, f32),
    label_y: f32,
    side: Side,
}

/// Spreads labels on each side so they never overlap. `col` is the label
/// column width left of the picture (0 when legends are hidden).
fn place_labels(device: &Device, col: f32, art_w: f32, art_h: f32) -> Vec<PlacedLabel> {
    let mut placed = Vec::new();
    for side in [Side::Left, Side::Right] {
        let mut items: Vec<(usize, (f32, f32))> = device
            .hotspots
            .iter()
            .enumerate()
            .filter(|(_, h)| h.side == side)
            .map(|(i, h)| (i, (col + h.marker.0 * art_w, h.marker.1 * art_h)))
            .collect();
        items.sort_by(|a, b| a.1.1.total_cmp(&b.1.1));
        let mut last = f32::MIN;
        for (index, marker) in items {
            let y = marker.1.max(last + LABEL_GAP);
            last = y;
            placed.push(PlacedLabel { index, marker, label_y: y, side });
        }
    }
    placed
}

impl OpenGHubApp {
    pub fn render_device(&mut self, device_id: String, seq: u64, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(device) = self.store.device(&device_id).cloned() else {
            return div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(color::text_muted())
                .child(t("HOME_DEVICE_NOT_CONNECTED"))
                .into_any_element();
        };
        let Some(config) = self.store.config(&device_id) else {
            return div().into_any_element();
        };
        let tools = self.tools_for(&device_id);
        let (tool, last_tool) = self
            .device_ui(&device_id)
            .map(|u| (u.tool, u.last_tool))
            .unwrap_or((None, Tool::Settings));

        // F-DEV-04 full screen: the canvas takes the rail's and the panel's
        // room; both slide away on the panel spring.
        let full = self.canvas_full;
        let tool = if full { None } else { tool };
        // Panel slide: one spring drives the panel offset and the stage inset.
        let open = spring(
            ElementId::NamedInteger("panel-open".into(), seq),
            if tool.is_some() { 1.0 } else { 0.0 },
            motion::spring_panel(),
            window,
            cx,
        );
        let rail_k = spring(
            ElementId::NamedInteger("rail-shown".into(), seq),
            if full { 0.0 } else { 1.0 },
            motion::spring_panel(),
            window,
            cx,
        )
        .clamp(0.0, 1.0);
        let panel_w = f32::from(layout::PANEL_WIDTH);
        let rail_w = f32::from(layout::TOOL_RAIL_WIDTH) * rail_k;

        let rail = div()
            .w(px(rail_w))
            .h_full()
            .flex_none()
            .overflow_hidden()
            .child(self.render_tool_rail(&device_id, &tools, tool, seq, window, cx));
        let stage = self.render_stage(&device, &config, tool, rail_w, open * panel_w, seq, window, cx);
        let panel = if open > 0.002 {
            let content_tool = tool.unwrap_or(last_tool);
            Some(self.render_panel(&device, &config, content_tool, open, window, cx))
        } else {
            None
        };
        // F-HOM-12: the image picker (and its thumbnails) lives only while
        // this device's settings panel is shown.
        let settings_shown = panel.is_some() && tool.unwrap_or(last_tool) == Tool::Settings;
        if !settings_shown || self.image_picker.as_ref().is_some_and(|p| p.device_id != device_id) {
            self.image_picker = None;
        }

        div()
            .size_full()
            .flex()
            .child(rail)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .h_full()
                    .overflow_hidden()
                    .child(stage)
                    .children(panel),
            )
            .into_any_element()
    }

    fn render_tool_rail(
        &mut self,
        device_id: &str,
        tools: &[Tool],
        selected: Option<Tool>,
        seq: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        const SLOT: f32 = 76.0;
        let selected_index = selected.and_then(|s| tools.iter().position(|t| *t == s));
        let indicator_y = spring(
            ElementId::NamedInteger("rail-indicator".into(), seq),
            selected_index.unwrap_or(0) as f32 * SLOT,
            motion::spring_card().with_epsilon(0.2),
            window,
            cx,
        );
        let indicator_alpha = spring(
            ElementId::NamedInteger("rail-indicator-alpha".into(), seq),
            if selected_index.is_some() { 1.0 } else { 0.0 },
            motion::spring_control(),
            window,
            cx,
        );
        div()
            .relative()
            .w(layout::TOOL_RAIL_WIDTH)
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .pt(space::LG)
            .bg(color::bg())
            .border_r_1()
            .border_color(color::border())
            .child(
                div()
                    .absolute()
                    .left(px(0.))
                    .top(px(f32::from(space::LG) + indicator_y + 8.0))
                    .w(px(2.))
                    .h(px(34.))
                    .rounded(px(1.))
                    .bg(color::accent().opacity(indicator_alpha.clamp(0.0, 1.0))),
            )
            .children(tools.iter().enumerate().map(|(i, tool)| {
                let tool = *tool;
                let active = selected == Some(tool);
                let id = device_id.to_string();
                // The icon carries the accent; the label stays text.
                let tint = if active { color::accent() } else { color::text_muted() };
                let label_tint = if active { color::text() } else { color::text_muted() };
                div()
                    .id(ElementId::NamedInteger("tool".into(), i as u64))
                    .w_full()
                    .h(px(SLOT))
                    .flex()
                    .flex_col()
                    .items_center()
                    // Icons on a fixed pitch whatever the label length (one
                    // or two lines): top aligned, not centred as a group.
                    .justify_start()
                    .pt(px(8.))
                    .gap(px(4.))
                    .cursor_pointer()
                    .focus_ring()
                    .text_color(tint)
                    .hover(|s| s.bg(color::surface()).text_color(color::text_secondary()))
                    .on_click(cx.listener(move |this, _, _, cx| this.select_tool(&id, tool, cx)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(34.))
                            .rounded(radius::MD)
                            .when(active, |d| d.bg(color::accent_soft()))
                            .child(icon(tool_icon(tool), px(19.), tint)),
                    )
                    .child(
                        div()
                            .w_full()
                            .px(px(4.))
                            .text_center()
                            .text_size(px(11.))
                            .line_height(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(label_tint)
                            .child(crate::i18n::ui_case(&t(tool.label_key()))),
                    )
            }))
    }

    fn official_stage(&mut self, device: &Device, window: &Window, cx: &mut Context<Self>) -> OfficialStage {
        let views = self
            .model_art(device, cx)
            .and_then(|a| a.views.clone())
            .map(|v| v.views)
            .unwrap_or_default();
        let fallback = OfficialStage {
            device: device.clone(),
            image: None,
            aspect: device_art_aspect(device.device_type),
            views: 0,
        };
        let index = self.device_ui(&device.id).map(|u| u.view).unwrap_or(0).min(views.len().saturating_sub(1));
        // Every view is requested (preloaded) so switching top / side is
        // instant. Until the chosen one is decoded, a view already on screen
        // stays: the stage (and the view selector with its spring) never
        // falls back to the drawing for a frame.
        // Longest side on screen, at most the stage: its height for a tall
        // view (mouse), its width for a wide one (keyboard).
        let viewport = window.viewport_size();
        let tall = views.first().is_none_or(|v| v.height >= v.width);
        let shown = if tall {
            f32::from(viewport.height) - f32::from(layout::TOP_BAR_HEIGHT) - 120.0
        } else {
            f32::from(viewport.width) - f32::from(layout::TOOL_RAIL_WIDTH)
        };
        let px = crate::views::official_art::device_px_for(shown, window.scale_factor());
        let images: Vec<_> = views
            .iter()
            .map(|v| {
                self.depot_image(&v.path, px, cx)
                    // A larger size is decoding (window enlarged): the
                    // smaller one stays on screen meanwhile.
                    .or_else(|| crate::views::official_art::smaller_cached(&v.path, px))
            })
            .collect();
        let Some((view, image)) = std::iter::once(index)
            .chain(0..views.len())
            .find_map(|i| Some((views.get(i)?.clone(), images.get(i)?.clone()?)))
        else {
            return fallback;
        };
        let (w, h) = (view.width.max(1.0), view.height.max(1.0));
        let mut owned = device.clone();
        owned.hotspots = device
            .hotspots
            .iter()
            .filter_map(|hs| {
                let key = format!("{}_{}_m1", device.slot_prefix, hs.slot);
                let m = view.markers.iter().find(|m| m.slot_id == key)?;
                Some(Hotspot {
                    marker: (m.marker.x / w, m.marker.y / h),
                    side: if m.label.x < m.marker.x { Side::Left } else { Side::Right },
                    ..hs.clone()
                })
            })
            .collect();
        owned.capabilities.lighting_zones = view
            .zones
            .iter()
            .filter_map(|z| {
                Some(ZoneSpot {
                    zone: official_zone(&z.zone)?,
                    center: ((z.x + z.w / 2.0) / w, (z.y + z.h / 2.0) / h),
                    size: (z.w / w, z.h / h),
                })
            })
            .collect();
        OfficialStage {
            device: owned,
            image: Some(image),
            aspect: view.width / view.height.max(1.0),
            views: views.len(),
        }
    }

    // The stage needs the layout measured by its caller (rail, inset) and
    // the redraw sequence; a struct for them would only be built here.
    #[allow(clippy::too_many_arguments)]
    fn render_stage(
        &mut self,
        device: &Device,
        config: &DeviceConfig,
        tool: Option<Tool>,
        rail_w: f32,
        inset_right: f32,
        seq: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let viewport = window.viewport_size();
        let stage_w = f32::from(viewport.width) - rail_w - inset_right;
        // Room for the title, the instrument readouts and the zoom bar.
        let stage_h = f32::from(viewport.height) - f32::from(layout::TOP_BAR_HEIGHT) - 250.0;
        let OfficialStage { device: owned, image, aspect, views } = self.official_stage(device, window, cx);
        let device = &owned;
        // F-DEV-04: legends hidden per model; the zoom scales the fitted
        // picture on a spring.
        let legends = self.legends.get(device.model_id).copied().unwrap_or(true);
        let has_slots = !device.hotspots.is_empty() && matches!(tool, None | Some(Tool::Assignments));
        let show_labels = has_slots && legends;
        let zoom_target = self.device_ui(&device.id).map_or(1.0, |u| u.zoom);
        let zoom = spring(
            ElementId::NamedInteger("canvas-zoom".into(), seq),
            zoom_target,
            motion::spring_panel(),
            window,
            cx,
        );
        let side_cols = if show_labels { 2.0 * LABEL_COL } else { 0.0 };
        let (art_w, art_h) = fit_art(
            aspect,
            (stage_w - side_cols - 96.0).max(160.0) * zoom,
            stage_h.clamp(200.0, 560.0) * zoom,
        );
        let col = if show_labels { LABEL_COL } else { 0.0 };
        let stage_layer = self.device_ui(&device.id).map(|u| u.layer).unwrap_or_default();

        let header = div()
            .flex()
            .items_center()
            .gap(space::MD)
            .child(
                div()
                    .text_size(text_size::DISPLAY)
                    .font_weight(FontWeight::MEDIUM)
                    .child(device.display_name.clone()),
            )
            .child(pill(t(device.connection.label_key()), color::text_secondary()))
            .when_some(device.battery, |d, b| {
                d.child(pill(
                    format!("{b}%"),
                    if b < 20 && !device.charging { color::warning() } else { color::text_secondary() },
                ))
            })
            .when(device.onboard_mode, |d| {
                d.child(pill(t("CONFIGURATION_SETTINGS_ONBOARD_MODE"), color::warning()))
            })
            .when(show_labels && stage_layer.mstate > 1, |d| {
                d.child(pill(t_args("OGH_MSTATE", &[("N", &stage_layer.mstate.to_string())]), color::accent()))
            })
            .when(show_labels && stage_layer.shifted, |d| {
                d.child(pill(t("DEVICE_ASSIGNMENTS_TOGGLE_G_SHIFT"), color::warning()))
            })
            .when(views > 1, |d| {
                // Top / side views: the side buttons (G4, G5, G6 on a G502)
                // are only on the side view.
                let current = self.device_ui(&device.id).map(|u| u.view).unwrap_or(0).min(views - 1);
                let segments: Vec<crate::widgets::Segment> = (0..views)
                    .map(|i| {
                        let id = device.id.clone();
                        crate::widgets::Segment {
                            label: match i {
                                0 => t("OGH_VIEW_TOP"),
                                1 => t("OGH_VIEW_SIDE"),
                                n => format!("{}", n + 1).into(),
                            },
                            selected: i == current,
                            on_click: Box::new(cx.listener(move |this, _, _, cx| {
                                if let Some(ui) = this.device_ui_mut(&id) {
                                    ui.view = i;
                                }
                                cx.notify();
                            })),
                        }
                    })
                    .collect();
                // A compact control at the end of the title row, not a bar
                // across the stage.
                d.child(div().flex_1()).child(
                    div().w(px(88.0 * views as f32)).flex_none().child(crate::widgets::segmented_spring("device-view", segments, window, cx)),
                )
            });

        let mut art = div()
            .relative()
            .w(px(art_w + 2.0 * col))
            .h(px(art_h))
            .flex_none();

        // Live lighting preview. Official G HUB images have transparent
        // cut-outs where the LEDs are (G logo, DPI bars): the zone colors
        // are painted behind the picture and show through them, as in G HUB.
        // The vector fallback has no cut-outs, so its zones glow on top.
        let reduce = !crate::app::ambient_motion(window, cx);
        let behind = image.is_some();
        let lights = zone_lights(
            &device.id,
            &device.capabilities.lighting_zones,
            &config.lighting,
            (col, 0.0, art_w, art_h),
            behind,
            reduce,
        );
        let picture = match image {
            Some(official) => img(official),
            None => img(device_art(device.device_type)),
        };
        let picture = picture.absolute().left(px(col)).top_0().w(px(art_w)).h(px(art_h));
        if behind {
            art = art.children(lights).child(picture);
        } else {
            art = art.child(picture).children(lights);
        }

        if has_slots {
            art = self.render_hotspots(device, art, art_w, art_h, col, show_labels, window, cx);
        }

        // F-DEV-04 toolbar: zoom, legends, full screen.
        let toolbar = {
            let (zin, zout, leg) = (device.id.clone(), device.id.clone(), device.id.clone());
            div()
                .flex()
                .items_center()
                .gap(px(2.))
                .p(px(4.))
                .rounded(radius::LG)
                .bg(color::surface().opacity(0.9))
                .border_1()
                .border_color(color::border())
                .child(icon_button(
                    "canvas-zoom-out",
                    IconName::ZoomOut,
                    t("OGH_CANVAS_ZOOM_OUT"),
                    false,
                    cx.listener(move |this, _, _, cx| this.zoom_canvas(&zout, -1, cx)),
                ))
                .child(
                    div()
                        .w(px(44.))
                        .text_center()
                        .text_size(text_size::SMALL)
                        .text_color(color::text_secondary())
                        .child(format!("{}%", (zoom_target * 100.0).round() as u32)),
                )
                .child(icon_button(
                    "canvas-zoom-in",
                    IconName::ZoomIn,
                    t("OGH_CANVAS_ZOOM_IN"),
                    false,
                    cx.listener(move |this, _, _, cx| this.zoom_canvas(&zin, 1, cx)),
                ))
                .when(!device.hotspots.is_empty(), |d| {
                    d.child(icon_button(
                        if legends { "canvas-legends-on" } else { "canvas-legends-off" },
                        if legends { IconName::Captions } else { IconName::CaptionsOff },
                        t(if legends { "OGH_CANVAS_HIDE_LEGENDS" } else { "OGH_CANVAS_SHOW_LEGENDS" }),
                        legends,
                        cx.listener(move |this, _, _, cx| this.toggle_legends(&leg, cx)),
                    ))
                })
                .child(icon_button(
                    "canvas-full",
                    if self.canvas_full { IconName::Minimize2 } else { IconName::Maximize2 },
                    t(if self.canvas_full { "OGH_CANVAS_EXIT_FULL" } else { "OGH_CANVAS_FULL" }),
                    self.canvas_full,
                    cx.listener(|this, _, _, cx| {
                        this.canvas_full = !this.canvas_full;
                        cx.notify();
                    }),
                ))
        };

        div()
            .absolute()
            .top_0()
            .left_0()
            .h_full()
            .w(px(stage_w.max(200.0)))
            .flex()
            .flex_col()
            .px(space::XXL)
            .pt(space::XL)
            .gap(space::LG)
            .child(div().flex().flex_col().gap(space::MD).child(header).children(self.instrument_readouts(device)))
            .child(div().flex_1().min_h_0().flex().items_center().justify_center().child(art))
            // Toolbar in the flow under the device, centred: it never covers
            // the picture nor slides under the side panel.
            .child(div().flex().justify_center().pb(space::LG).child(toolbar))
    }

    #[allow(clippy::too_many_arguments)]
    fn render_hotspots(
        &mut self,
        device: &Device,
        mut art: Div,
        art_w: f32,
        art_h: f32,
        col: f32,
        show_labels: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let selected = self.device_ui(&device.id).and_then(|u| u.selected_slot);
        let layer = self.device_ui(&device.id).map(|u| u.layer).unwrap_or_default();
        let dragging = cx.has_active_drag();
        let placed = place_labels(device, col, art_w, art_h);
        for pl in placed {
            let Some(h) = device.hotspots.get(pl.index).cloned() else {
                continue;
            };
            let slot = h.slot;
            let is_selected = selected == Some(slot);
            let hovered = self.hovered_hotspot == Some(slot);
            let grow = spring(
                SharedString::from(format!("hotspot-{}-{slot}", device.id)),
                if hovered || is_selected || dragging { 1.0 } else { 0.0 },
                motion::spring_control(),
                window,
                cx,
            );
            let (mx, my) = pl.marker;
            let tint = if is_selected { color::accent() } else { color::text_secondary().blend(color::accent().opacity(grow * 0.8)) };

            if show_labels {
                let card = self.store.assigned_card_in(device, &h, layer).map(|c| t(&c.name));
                let empty = card.is_none();
                let card_name = card.unwrap_or_else(|| t("OGH_LAYER_EMPTY"));
                let ly = pl.label_y;
                let (lx0, lx1) = match pl.side {
                    Side::Left => (col - 12.0, mx),
                    Side::Right => (mx, col + art_w + 12.0),
                };
                let line_tint = tint.opacity(0.35 + 0.45 * grow.min(1.0));
                // Leader line: horizontal at label height, then vertical to the marker.
                art = art.child(
                    div()
                        .absolute()
                        .left(px(lx0.min(lx1)))
                        .top(px(ly))
                        .w(px((lx1 - lx0).abs()))
                        .h(px(1.))
                        .bg(line_tint),
                );
                if (ly - my).abs() > 1.0 {
                    art = art.child(
                        div()
                            .absolute()
                            .left(px(mx))
                            .top(px(my.min(ly)))
                            .w(px(1.))
                            .h(px((ly - my).abs()))
                            .bg(line_tint),
                    );
                }
                let device_id = device.id.clone();
                let drop_device = device.id.clone();
                let label = div()
                    .id(SharedString::from(format!("hotspot-label-{slot}")))
                    .absolute()
                    .top(px(ly - 13.0))
                    .w(px(col - 16.0))
                    .h(px(26.))
                    .flex()
                    .items_center()
                    .px(space::SM)
                    .rounded(radius::SM)
                    .cursor_pointer()
                    .focus_ring()
                    .border_1()
                    .border_color(if is_selected { color::accent().opacity(0.6) } else { color::border() })
                    .bg(if is_selected { color::accent_soft() } else { color::surface().opacity(0.85) })
                    .text_size(text_size::SMALL)
                    .text_color(if is_selected {
                        color::accent()
                    } else if empty {
                        color::text_muted()
                    } else {
                        color::text()
                    })
                    .when(dragging && !is_selected, |d| d.border_color(color::accent().opacity(0.45)).border_dashed())
                    .drag_over::<DraggedCard>(|s, _, _, _| s.bg(color::accent_soft()).border_color(color::accent()))
                    .on_drop(cx.listener(move |this, card: &DraggedCard, _, cx| {
                        this.assign_card(&drop_device, slot, card.card_id.clone(), cx)
                    }))
                    .overflow_hidden()
                    .map(|d| match pl.side {
                        Side::Left => d.left(px(0.)).justify_end(),
                        Side::Right => d.left(px(col + art_w + 16.0)),
                    })
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        this.hovered_hotspot = if *hovered { Some(slot) } else { None };
                        cx.notify();
                    }))
                    .on_click(cx.listener(move |this, _, _, cx| this.select_hotspot(&device_id, slot, cx)))
                    .child(div().truncate().child(card_name));
                art = art.child(label);
            }

            // Marker with a breathing halo when selected.
            let size = 12.0 + 6.0 * grow;
            let device_id = device.id.clone();
            let drop_device = device.id.clone();
            let mut marker = div()
                .id(SharedString::from(format!("hotspot-{slot}")))
                .absolute()
                .left(px(mx - size / 2.0))
                .top(px(my - size / 2.0))
                .size(px(size))
                .rounded(radius::PILL)
                .cursor_pointer()
                .focus_ring()
                .bg(if is_selected { color::accent() } else { color::bg() })
                .border_2()
                .border_color(tint)
                .drag_over::<DraggedCard>(|s, _, _, _| s.bg(color::accent()).border_color(color::text()))
                .on_drop(cx.listener(move |this, card: &DraggedCard, _, cx| {
                    this.assign_card(&drop_device, slot, card.card_id.clone(), cx)
                }))
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                    this.hovered_hotspot = if *hovered { Some(slot) } else { None };
                    cx.notify();
                }))
                .on_click(cx.listener(move |this, _, _, cx| this.select_hotspot(&device_id, slot, cx)));
            if !is_selected {
                marker = marker.shadow(glow(color::accent(), 0.5 * grow));
            }
            // The selected marker is outlined, steady (no breathing loop).
            art = art.child(marker.when(is_selected, |m| m.shadow(glow(color::accent(), 1.0))));
        }
        art
    }

    pub fn select_hotspot(&mut self, device_id: &str, slot: &'static str, cx: &mut Context<Self>) {
        if let Some(ui) = self.device_ui_mut(device_id) {
            ui.selected_slot = Some(slot);
            ui.tool = Some(Tool::Assignments);
            ui.last_tool = Tool::Assignments;
        }
        cx.notify();
    }

    fn render_panel(
        &mut self,
        device: &Device,
        config: &DeviceConfig,
        tool: Tool,
        open: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let panel_w = f32::from(layout::PANEL_WIDTH);
        let body: AnyElement = match tool {
            Tool::Assignments => self.render_assignments_panel(device, window, cx),
            Tool::Lighting => self.render_lighting_panel(device, config, window, cx),
            Tool::Sensitivity => self.render_dpi_panel(device, config, window, cx),
            Tool::Onboard => self.render_onboard_panel(device, cx),
            Tool::Camera => self.render_camera_panel(config, window, cx),
            Tool::Wheel => self.render_wheel_panel(device, window, cx),
            Tool::Settings => self.render_device_settings_panel(device, window, cx),
        };
        let body = match tool.onboard_unavailable_key().filter(|_| device.onboard_mode) {
            Some(key) => div()
                .flex()
                .flex_col()
                .gap(space::LG)
                .child(onboard_banner(t(key)))
                .child(div().opacity(0.45).occlude().child(body))
                .into_any_element(),
            None => body,
        };
        let device_id = device.id.clone();
        // F-PRO-14: padlock of the panel's feature (same settings in every
        // profile), with G HUB's explanation as its label and tooltip.
        let lock_button = crate::app::lock_spec(tool, device.slot_prefix).map(|(feature, _, on, off)| {
            let locked = crate::app::is_feature_locked(&self.persistent_features, feature, device.slot_prefix);
            let id = device.id.clone();
            // The id follows the state: a new tooltip, not the old text.
            crate::widgets::icon_button(
                if locked { "panel-lock-on" } else { "panel-lock-off" },
                if locked { IconName::Lock } else { IconName::LockOpen },
                t(if locked { on } else { off }),
                locked,
                cx.listener(move |this, _, _, cx| this.toggle_feature_lock(&id, tool, cx)),
            )
        });
        div()
            .id("tool-panel")
            .absolute()
            .top_0()
            .bottom_0()
            .right(px(-(1.0 - open) * (panel_w + 24.0)))
            .w(px(panel_w))
            .flex()
            .flex_col()
            .bg(color::surface())
            .border_l_1()
            .border_color(color::border())
            .shadow(crate::theme::elevation())
            .opacity(open.clamp(0.0, 1.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(space::XL)
                    .py(space::LG)
                    .border_b_1()
                    .border_color(color::border())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(space::SM)
                            .child(icon(tool_icon(tool), px(18.), color::accent()))
                            .child(
                                div()
                                    .text_size(text_size::LARGE)
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(t(tool.label_key())),
                            ),
                    )
                    .child(div().flex().items_center().gap(px(2.)).children(lock_button).child(crate::widgets::icon_button(
                        "panel-close",
                        IconName::X,
                        t("ARIA_LABEL_CLOSE"),
                        false,
                        cx.listener(move |this, _, _, cx| {
                            if let Some(ui) = this.device_ui_mut(&device_id) {
                                ui.tool = None;
                            }
                            cx.notify();
                        }),
                    ))),
            )
            .child(
                div()
                    .id(ElementId::Name(format!("tool-panel-body-{tool:?}").into()))
                    .flex_1()
                    .overflow_y_scroll()
                    .px(space::XL)
                    .py(space::LG)
                    .child(div().child(body).with_animation(
                        // Switching tools: the new content fades and slides
                        // in instead of replacing the old one in one frame.
                        ElementId::Name(format!("tool-panel-enter-{tool:?}").into()),
                        Animation::new(motion::OVERLAY).with_easing(ease_out_quint()),
                        |el, d| el.opacity(d).mt(px((1.0 - d) * 10.0)),
                    )),
            )
    }
}

/// "Instrument" readouts (unslop direction): the device's live values in
/// the mono face, like gauges: sensitivity with a segmented level gauge,
/// report rate and onboard profile.
/// One instrument readout: a label, then the figure in the mono face with
/// its unit smaller and muted, on one baseline.
fn readout(label: SharedString, value: String, unit: &'static str) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(div().text_size(text_size::SMALL).text_color(color::text_muted()).child(label))
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(px(4.))
                .font_family(crate::fonts::mono_family())
                .font_features(crate::fonts::tabular())
                .child(div().text_size(px(22.)).font_weight(FontWeight::MEDIUM).text_color(color::text()).child(value))
                .when(!unit.is_empty(), |d| d.child(div().text_size(text_size::SMALL).text_color(color::text_muted()).child(unit))),
        )
}

impl OpenGHubApp {
    fn instrument_readouts(&self, device: &crate::mock::Device) -> Option<Div> {
        let mouse = self.store.config(&device.id)?.mouse?;
        let level = mouse.default_index.min(mouse.dpi_levels.len().saturating_sub(1));
        let dpi = *mouse.dpi_levels.get(level)?;
        // Level gauge only when there are levels to step through: one
        // segment per level, the current one in the device's light.
        let levels = mouse.dpi_levels.len();
        let gauge = (levels > 1).then(|| {
            div().flex().gap(px(4.)).mt(px(4.)).children((0..levels).map(|i| {
                div().w(px(16.)).h(px(3.)).rounded(px(1.)).bg(if i == level {
                    color::accent()
                } else if i < level {
                    color::text_muted()
                } else {
                    color::surface_3()
                })
            }))
        });
        Some(
            div()
                .flex()
                .items_start()
                .gap(px(40.))
                .child(readout(t("OGH_READOUT_SENSITIVITY"), dpi.to_string(), "DPI").children(gauge))
                .when(mouse.report_rate > 0, |d| d.child(readout(t("OGH_READOUT_RATE"), mouse.report_rate.to_string(), "Hz")))
                .when_some(device.capabilities.onboard_profiles.filter(|_| device.onboard_mode), |d, n| {
                    d.child(readout(t("OGH_READOUT_ONBOARD"), format!("{}/{n}", device.onboard_active + 1), ""))
                }),
        )
    }
}

#[cfg(test)]
mod tests {
    use crate::app::Tool;

    /// F-ONB-09: only the DPI and LIGHTSYNC panels are disabled by the
    /// device's memory mode; the others keep working.
    #[test]
    fn only_dpi_and_lighting_need_host_mode() {
        assert!(Tool::Sensitivity.onboard_unavailable_key().is_some());
        assert!(Tool::Lighting.onboard_unavailable_key().is_some());
        for tool in [Tool::Assignments, Tool::Onboard, Tool::Camera, Tool::Wheel, Tool::Settings] {
            assert!(tool.onboard_unavailable_key().is_none(), "{tool:?} stays available");
        }
    }
}

#[cfg(test)]
mod place_tests {
    use super::{place_labels, LABEL_COL};

    /// F-DEV-04: markers sit on the picture whether the legend columns are
    /// shown (picture shifted by one column) or hidden.
    #[test]
    fn markers_follow_the_picture() {
        let device = crate::mock::MockStore::new("en-US".into()).devices.remove(0);
        assert!(!device.hotspots.is_empty());
        let (w, h) = (400.0, 500.0);
        let shown = place_labels(&device, LABEL_COL, w, h);
        let hidden = place_labels(&device, 0.0, w, h);
        assert_eq!(shown.len(), hidden.len());
        for (a, b) in shown.iter().zip(&hidden) {
            assert!((a.marker.0 - b.marker.0 - LABEL_COL).abs() < 1e-3);
            assert!((0.0..=w).contains(&b.marker.0), "on the picture: {}", b.marker.0);
        }
    }
}

#[cfg(test)]
mod preview_tests {
    use super::{light, zone_animation, zone_color};
    use crate::mock::{Effect, ZoneLighting, ZoneType};
    use ogh_model::lighting_fx::{color_at, SoftEffect};

    fn zone(effect: Effect, period_ms: u32) -> ZoneLighting {
        ZoneLighting {
            zone: ZoneType::Primary,
            effect,
            hue: 0.0,
            sat: 1.0,
            lum: 0.5,
            period_ms,
            brightness: 100,
            bg: crate::lighting::BLACK,
            overlap: 100,
            custom: crate::mock::CustomEffect::default(),
            advanced: Default::default(), keyframes: Default::default(),
        }
    }

    /// F-LGT-13: the preview reads the effect with the agent's parameters
    /// and shows the agent's frame (`color_at`) as light over the picture.
    #[test]
    fn preview_shows_the_agent_frame() {
        assert_eq!(zone_animation(&zone(Effect::Fixed, 5000)), None);
        assert_eq!(zone_color(&zone(Effect::Off, 5000), None, 0, 0, 1), None);
        let kitt = zone(Effect::Kitt, 1000);
        let fx = zone_animation(&kitt).unwrap();
        assert!(matches!(fx, SoftEffect::Kitt { color: [255, 0, 0], bg_color: [0, 0, 0], period_ms: 1000, .. }));
        assert_eq!(fx.cycle_ms(), 6000);
        let decomp = zone_animation(&zone(Effect::Decomposition, 2000)).unwrap();
        assert_eq!(decomp.cycle_ms(), 18_000);
        for t in [0, 700, 1500, 2600] {
            let want = light(color_at(fx, t, 1, 3, 100));
            assert_eq!(zone_color(&kitt, Some(fx), t, 1, 3), Some(want), "t = {t}");
        }
    }

    #[test]
    fn dark_leds_let_the_picture_through() {
        assert_eq!(light([0, 0, 0]).a, 0.0);
        let half_green = light([0, 128, 0]);
        assert!((half_green.h - 1.0 / 3.0).abs() < 1e-3, "{half_green:?}");
        assert!((half_green.a - 128.0 / 255.0).abs() < 1e-3);
        assert!((light([255, 255, 255]).a - 1.0).abs() < 1e-6);
    }
}
