//! F-DPI-12 advanced DPI section of the sensitivity panel: Y DPI and
//! lift-off distance per level, level colour, and local presets. Shown only
//! when the sensor announces X/Y or LOD (0x2202).

use gpui_kit::assets::IconName;
use gpui_kit::base::spring;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::app::OpenGHubApp;
use crate::dpi_advanced::{
    self as adv, AdvancedDpiCaps, DpiPreset, PresetNameError, LOD_HIGH, LOD_LOW, LOD_MEDIUM,
};
use crate::i18n::{t, t_args};
use crate::mock::{Device, DpiCaps, MouseSettings, dpi_to_frac};
use crate::theme::{color, motion, radius, space, text_size};
use crate::widgets::{Segment, FocusRing, ghost_button, icon, icon_button, section, segmented_spring, toggle_row};

impl OpenGHubApp {
    /// The advanced table and the presets, below the level list.
    pub fn render_dpi_advanced(
        &mut self,
        device: &Device,
        mouse: &MouseSettings,
        caps: &DpiCaps,
        adv_caps: AdvancedDpiCaps,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (device_id, model) = (device.id.as_str(), device.device_model.as_str());
        let enabled = mouse.advanced.as_ref().is_some_and(|a| a.enabled);
        let id_toggle = device_id.to_owned();
        let toggle = toggle_row(
            "dpi-advanced-toggle",
            t("ADVANCED_DPI_CANVAS_ADVANCED_CHECKBOX"),
            Some(t("ADVANCED_DPI_CANVAS_ADVANCED_LOCKED_TOOLTIP")),
            enabled,
            cx.listener(move |this, on: &bool, _, cx| {
                if let Some(m) = this.store.config_mut(&id_toggle).and_then(|c| c.mouse.as_mut()) {
                    let n = m.dpi_levels.len();
                    let a = m.advanced.get_or_insert_with(Default::default);
                    a.fit(n);
                    a.enabled = *on;
                }
                cx.notify();
            }),
        );

        let mut table = div().flex().flex_col().gap(space::XS);
        if enabled {
            table = table.child(
                div()
                    .text_size(text_size::CAPTION)
                    .text_color(color::text_muted())
                    .child(t_args(
                        "ADVANCED_DPI_CANVAS_ADVANCED_TABLE_HEADER_RANGE",
                        &[("START_VALUE", &caps.min.to_string()), ("END_VALUE", &caps.max.to_string())],
                    )),
            );
            table = table.child(
                div()
                    .flex()
                    .gap(space::SM)
                    .px(space::SM)
                    .text_size(text_size::CAPTION)
                    .text_color(color::text_muted())
                    .child(div().w(px(56.)).child(t("ADVANCED_DPI_CANVAS_TABLE_HEADER_DPI")))
                    .child(div().w(px(64.)).child(t("ADVANCED_DPI_CANVAS_ADVANCED_TABLE_HEADER_X_AXIS")))
                    .when(adv_caps.asymmetric, |d| {
                        d.child(div().w(px(120.)).child(t("ADVANCED_DPI_CANVAS_ADVANCED_TABLE_HEADER_Y_AXIS")))
                    })
                    .when(adv_caps.lod, |d| {
                        d.child(div().flex_1().child(t("ADVANCED_DPI_CANVAS_ADVANCED_TABLE_HEADER_LOD")))
                    }),
            );
            for (i, x) in mouse.dpi_levels.iter().enumerate() {
                let y = adv::level_y(mouse, i);
                let lod = adv::level_lod(mouse, i);
                let hue = adv::level_hue(i);
                // The Y bar glides to its new length.
                let y_frac = spring(
                    ElementId::NamedInteger("dpi-adv-y".into(), i as u64),
                    dpi_to_frac(y, caps),
                    motion::spring_value(),
                    window,
                    cx,
                )
                .clamp(0.0, 1.0);
                let (id_minus, id_plus) = (device_id.to_owned(), device_id.to_owned());
                let (caps_m, caps_p) = (caps.clone(), caps.clone());
                let y_cell = div()
                    .w(px(120.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(2.))
                            .child(small_button(("dpi-adv-y-minus", i), IconName::Minus, cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                if let Some(m) = this.store.config_mut(&id_minus).and_then(|c| c.mouse.as_mut()) {
                                    adv::step_y(m, i, -1, &caps_m);
                                }
                                cx.notify();
                            })))
                            .child(
                                div()
                                    .w(px(56.))
                                    .text_center()
                                    .font_weight(FontWeight::MEDIUM)
                                    .font_features(crate::fonts::tabular())
                                    .text_color(if y == *x { color::text_secondary() } else { color::accent() })
                                    .child(y.to_string()),
                            )
                            .child(small_button(("dpi-adv-y-plus", i), IconName::Plus, cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                if let Some(m) = this.store.config_mut(&id_plus).and_then(|c| c.mouse.as_mut()) {
                                    adv::step_y(m, i, 1, &caps_p);
                                }
                                cx.notify();
                            }))),
                    )
                    .child(
                        div()
                            .h(px(3.))
                            .w_full()
                            .rounded(radius::PILL)
                            .bg(color::surface_3())
                            .child(div().h_full().w(relative(y_frac)).rounded(radius::PILL).bg(hsla(hue / 360.0, 0.7, 0.55, 1.0))),
                    );
                let lod_segments = [(LOD_LOW, 0), (LOD_MEDIUM, 1), (LOD_HIGH, 2)]
                    .into_iter()
                    .map(|(value, key)| {
                        let id = device_id.to_owned();
                        Segment {
                            label: t(&format!("ADVANCED_DPI_CANVAS_ADVANCED_LOD_VALUE_{key}")),
                            selected: lod == value,
                            on_click: Box::new(cx.listener(move |this, _, _, cx| {
                                if let Some(m) = this.store.config_mut(&id).and_then(|c| c.mouse.as_mut()) {
                                    adv::set_lod(m, i, value);
                                }
                                cx.notify();
                            })),
                        }
                    })
                    .collect();
                table = table.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(space::SM)
                        .px(space::SM)
                        .py(px(4.))
                        .rounded(radius::MD)
                        .bg(color::bg_raised())
                        .child(
                            div()
                                .w(px(56.))
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                // Level colour.
                                .child(div().w(px(4.)).h(px(20.)).rounded(radius::PILL).bg(hsla(hue / 360.0, 0.7, 0.55, 1.0)))
                                .child(
                                    div()
                                        .text_size(text_size::SMALL)
                                        .text_color(color::text_secondary())
                                        .child((i + 1).to_string()),
                                ),
                        )
                        .child(
                            div()
                                .w(px(64.))
                                .font_weight(FontWeight::MEDIUM)
                                .font_features(crate::fonts::tabular())
                                .child(x.to_string()),
                        )
                        .when(adv_caps.asymmetric, |d| d.child(y_cell))
                        .when(adv_caps.lod, |d| {
                            d.child(div().flex_1().child(segmented_spring(format!("dpi-adv-lod-{i}"), lod_segments, window, cx)))
                        }),
                );
            }
        }

        div()
            .flex()
            .flex_col()
            .gap(space::LG)
            .child(section(t("ADVANCED_DPI_CANVAS_ADVANCED_CHECKBOX")).child(toggle).child(table))
            .child(self.render_dpi_presets(device_id, model, mouse, cx))
            .into_any_element()
    }

    /// Local presets: list, create, duplicate, rename, delete.
    fn render_dpi_presets(&mut self, device_id: &str, model: &str, mouse: &MouseSettings, cx: &mut Context<Self>) -> AnyElement {
        let presets = self.dpi_presets.get(model).cloned().unwrap_or_default();
        let selected = self.dpi_preset_selected.get(model).copied();
        let renaming = self.dpi_preset_rename.as_ref().filter(|(m, _, _)| m == model).map(|(_, i, f)| (*i, f.clone()));
        let rows = presets.iter().enumerate().map(|(i, p)| {
            let is_sel = selected == Some(i);
            let (id_pick, model_pick) = (device_id.to_owned(), model.to_owned());
            let settings = p.settings.clone();
            div()
                .id(ElementId::NamedInteger("dpi-preset".into(), i as u64))
                .flex()
                .items_center()
                .px(space::SM)
                .py(px(6.))
                .rounded(radius::MD)
                .cursor_pointer()
                .focus_ring()
                .border_1()
                .border_color(if is_sel { color::accent().opacity(0.45) } else { color::border() })
                .bg(if is_sel { color::accent_soft() } else { color::bg_raised() })
                .on_click(cx.listener(move |this, _, _, cx| {
                    // Selecting a preset applies it to the profile's card.
                    if let Some(c) = this.store.config_mut(&id_pick) {
                        c.mouse = Some(settings.clone());
                    }
                    this.dpi_preset_selected.insert(model_pick.clone(), i);
                    cx.notify();
                }))
                .child(match renaming.as_ref().filter(|(r, _)| *r == i) {
                    Some((_, field)) => div()
                        .id("dpi-preset-rename-field")
                        .flex_1()
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(gpui_kit::component::input::Input::new(field))
                        .into_any_element(),
                    None => div().flex_1().text_size(text_size::BODY).child(p.name.clone()).into_any_element(),
                })
        });
        let error = self.dpi_preset_error.map(|e| match e {
            PresetNameError::Empty => t("OGH_PRESET_NAME_EMPTY"),
            PresetNameError::Taken => t("OGH_PRESET_NAME_TAKEN"),
        });

        let (m_add, m_dup, m_ren, m_del) = (model.to_owned(), model.to_owned(), model.to_owned(), model.to_owned());
        let current = mouse.clone();
        let toolbar = div()
            .flex()
            .items_center()
            .gap(px(2.))
            .child(ghost_button(
                "dpi-preset-add",
                t("ADVANCED_DPI_PANEL_TOOLBAR_MENU_ADD_PRESET"),
                cx.listener(move |this, _, _, cx| {
                    let list = this.dpi_presets.entry(m_add.clone()).or_default();
                    let name = adv::new_preset_name(list, &t("ADVANCED_DPI_NEW_PRESET_NAME"));
                    list.push(DpiPreset { name, settings: current.clone() });
                    let n = list.len() - 1;
                    this.dpi_preset_selected.insert(m_add.clone(), n);
                    cx.notify();
                }),
            ))
            .when_some(selected, |d, sel| {
                d.child(icon_button("dpi-preset-dup", IconName::Copy, t("ADVANCED_DPI_CANVAS_TOOLTIP_DUPLICATE_PRESET"), false, cx.listener(move |this, _, _, cx| {
                    let list = this.dpi_presets.entry(m_dup.clone()).or_default();
                    if let Some(p) = list.get(sel).cloned() {
                        let name = adv::copy_preset_name(list, &p.name, &t("ADVANCED_DPI_PRESET_COPY_PREFIX"));
                        list.push(DpiPreset { name, settings: p.settings });
                        let n = list.len() - 1;
                        this.dpi_preset_selected.insert(m_dup.clone(), n);
                    }
                    cx.notify();
                })))
                .child(icon_button("dpi-preset-rename", IconName::Pencil, t("ADVANCED_DPI_CANVAS_TOOLTIP_EDIT_PRESET"), false, cx.listener(move |this, _, window, cx| {
                    this.start_dpi_preset_rename(m_ren.clone(), sel, window, cx);
                })))
                .child(icon_button("dpi-preset-delete", IconName::Trash, t("ADVANCED_DPI_CANVAS_TOOLTIP_DELETE_PRESET"), false, cx.listener(move |this, _, _, cx| {
                    let next = this.dpi_presets.get_mut(&m_del).and_then(|l| adv::delete_preset(l, sel));
                    match next {
                        Some(n) => this.dpi_preset_selected.insert(m_del.clone(), n),
                        None => this.dpi_preset_selected.remove(&m_del),
                    };
                    cx.notify();
                })))
            });

        section(t("ADVANCED_DPI_CUSTOM_PRESET_CATEGORY_NAME"))
            .child(toolbar)
            .child(div().flex().flex_col().gap(space::XS).children(rows))
            .when_some(error, |d, e| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(text_size::SMALL)
                        .text_color(color::danger())
                        .child(icon(IconName::CircleAlert, px(14.), color::danger()))
                        .child(e),
                )
            })
            .into_any_element()
    }

    /// Opens the name field of preset `index` of `model`.
    fn start_dpi_preset_rename(&mut self, model: String, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        use gpui_kit::component::input::{InputEvent, InputState};
        let name = self.dpi_presets.get(&model).and_then(|l| l.get(index)).map(|p| p.name.clone()).unwrap_or_default();
        let field = cx.new(|cx| InputState::new(window, cx));
        field.update(cx, |s, cx| {
            s.set_value(name, window, cx);
            s.focus(window, cx);
        });
        self.subscriptions.push(cx.subscribe_in(&field, window, |this, state, ev: &InputEvent, _, cx| match ev {
            InputEvent::PressEnter { .. } => {
                let name = state.read(cx).value().to_string();
                if let Some((model, i, _)) = this.dpi_preset_rename.take() {
                    let list = this.dpi_presets.entry(model).or_default();
                    this.dpi_preset_error = adv::rename_preset(list, i, &name).err();
                }
                cx.notify();
            }
            InputEvent::Blur => {
                this.dpi_preset_rename = None;
                cx.notify();
            }
            _ => {}
        }));
        self.dpi_preset_error = None;
        self.dpi_preset_rename = Some((model, index, field));
        cx.notify();
    }
}

fn small_button(
    id: (&'static str, usize),
    name: IconName,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(ElementId::NamedInteger(id.0.into(), id.1 as u64))
        .flex()
        .items_center()
        .justify_center()
        .size(px(22.))
        .rounded(radius::SM)
        .cursor_pointer()
        .focus_ring()
        .hover(|s| s.bg(color::surface_3()))
        .on_click(on_click)
        .child(icon(name, px(13.), color::text_secondary()))
}
