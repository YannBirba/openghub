//! Small stateless controls: icons, labels, pills, segmented buttons,
//! toggle rows and panel sections.

use gpui_kit::assets::IconName;
use gpui_kit::component::switch::Switch;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::theme::{color, radius, space, text_size};

/// Keyboard focus ring: makes an element a tab stop and draws an accent
/// ring only when it is focused from the keyboard (`:focus-visible`).
pub trait FocusRing: InteractiveElement + Sized {
    fn focus_ring(self) -> Self {
        self.tab_index(0).focus_visible(|s| {
            s.shadow(vec![BoxShadow {
                color: color::accent().opacity(0.9),
                offset: point(px(0.), px(0.)),
                blur_radius: px(0.),
                spread_radius: px(2.),
                inset: false,
            }])
        })
    }
}

impl<T: InteractiveElement> FocusRing for T {}

/// A hover tooltip showing `text`, wrapped past `max_w`.
pub fn text_tooltip(el: Stateful<Div>, text: SharedString, max_w: Pixels) -> Stateful<Div> {
    el.tooltip(move |window, cx| {
        let text = text.clone();
        gpui_kit::component::tooltip::Tooltip::element(move |_, _| div().max_w(max_w).child(text.clone())).build(window, cx)
    })
}

/// A click handler usable from any element.
pub type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// A tinted Lucide icon.
pub fn icon(name: IconName, size: Pixels, tint: Hsla) -> Svg {
    svg().path(name.path()).size(size).flex_none().text_color(tint)
}

/// Section header: sentence case, muted, medium weight (no tracked
/// capitals).
pub fn caption(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(text_size::SMALL)
        .font_weight(FontWeight::MEDIUM)
        .text_color(color::text_muted())
        .child(crate::i18n::ui_case(&text.into()))
}

/// A key drawn as a keycap (the interface's signature for key bindings):
/// mono label on a raised cap with a darker bottom edge, after gpui-kit's
/// `Kbd`.
pub fn keycap(label: impl Into<SharedString>) -> Div {
    div()
        .flex_none()
        .h(px(20.))
        .min_w(px(20.))
        .px(px(6.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .bg(color::surface_3())
        .border_1()
        .border_color(color::border())
        .border_b_2()
        .border_color(color::border_strong())
        .font_family(crate::fonts::mono_family())
        .text_size(px(11.))
        .text_color(color::text_secondary())
        .child(label.into())
}

/// A rounded badge.
pub fn pill(text: impl Into<SharedString>, tint: Hsla) -> Div {
    div()
        .flex()
        .items_center()
        .gap(space::XS)
        .h(px(20.))
        .px(px(6.))
        .rounded(px(4.))
        .bg(tint.opacity(0.10))
        .text_size(text_size::CAPTION)
        .font_weight(FontWeight::MEDIUM)
        .text_color(tint)
        .child(text.into())
}

/// One option of a [`segmented`] control.
pub struct Segment {
    pub label: SharedString,
    pub selected: bool,
    pub on_click: ClickHandler,
}

/// A row of mutually exclusive options.
pub fn segmented(id: impl Into<SharedString>, segments: Vec<Segment>) -> Div {
    let id: SharedString = id.into();
    div()
        .flex()
        .w_full()
        .p(px(3.))
        .gap(px(3.))
        .rounded(radius::MD)
        .bg(color::bg())
        .border_1()
        .border_color(color::border())
        .children(segments.into_iter().enumerate().map(|(i, seg)| {
            let selected = seg.selected;
            let on_click = seg.on_click;
            let label = crate::i18n::ui_case(&seg.label);
            div()
                .id(ElementId::NamedInteger(id.clone(), i as u64))
                .flex_1()
                .flex()
                .justify_center()
                .py(px(6.))
                .rounded(radius::SM)
                .cursor_pointer()
                .focus_ring()
                .text_size(text_size::SMALL)
                .font_weight(FontWeight::MEDIUM)
                .text_color(color::text_muted())
                // Selection: a surface step with a hairline, not a fill of
                // the accent (which stays for the device's light).
                .when(selected, |d| {
                    d.bg(color::surface_3()).text_color(color::text()).border_1().border_color(color::border_strong())
                })
                .when(!selected, |d| d.hover(|s| s.text_color(color::text_secondary())))
                .when(!selected, |d| {
                    d.text_color(color::text_secondary())
                        .hover(|s| s.bg(color::surface_2()).text_color(color::text()))
                })
                .role(Role::RadioButton)
                .aria_toggled(if selected { Toggled::True } else { Toggled::False })
                .aria_label(label.clone())
                .on_click(move |ev, window, cx| on_click(ev, window, cx))
                .child(label)
        }))
}

/// [`segmented`] whose selection indicator slides between segments with a
/// spring (G HUB's tab bars and selectors move, they do not jump).
pub fn segmented_spring(id: impl Into<SharedString>, segments: Vec<Segment>, window: &mut Window, cx: &mut App) -> Div {
    let id: SharedString = id.into();
    let n = segments.len().max(1) as f32;
    let selected = segments.iter().position(|s| s.selected);
    let pos = gpui_kit::base::spring(
        ElementId::Name(format!("segmented-indicator-{id}").into()),
        selected.unwrap_or(0) as f32,
        crate::theme::motion::spring_control(),
        window,
        cx,
    );
    let selected_any = selected.is_some();
    let indicator = selected.map(|_| {
        div()
            .absolute()
            .top_0()
            .bottom_0()
            // The spring overshoots; at the first / last segment that would
            // push the pill out of the track.
            .left(relative(pos.clamp(0.0, n - 1.0) / n))
            .w(relative(1.0 / n))
            .rounded(radius::SM)
            .bg(color::surface_3())
            .border_1()
            .border_color(color::border_strong())
    });
    div()
        .w_full()
        .p(px(3.))
        .rounded(radius::MD)
        .bg(color::bg())
        .border_1()
        .border_color(color::border())
        .child(
            div()
                .relative()
                .flex()
                .w_full()
                .children(indicator)
                .children(segments.into_iter().enumerate().map(|(i, seg)| {
                    let selected = seg.selected;
                    let on_click = seg.on_click;
                    div()
                        .id(ElementId::NamedInteger(id.clone(), i as u64))
                        .flex_1()
                        .flex()
                        .justify_center()
                        .py(px(6.))
                        .rounded(radius::SM)
                        .cursor_pointer()
                        .focus_ring()
                        .text_size(text_size::SMALL)
                        .font_weight(FontWeight::MEDIUM)
                        // The label lights up as the pill reaches it.
                        // A row with no selection (rows of one choice) lights
                        // no label.
                        .text_color(color::text_muted().blend(color::text().opacity(if selected_any {
                            (1.0 - (pos - i as f32).abs()).clamp(0.0, 1.0)
                        } else {
                            0.0
                        })))
                        .when(!selected, |d| d.hover(|s| s.text_color(color::text())))
                        .role(Role::RadioButton)
                        .aria_toggled(if selected { Toggled::True } else { Toggled::False })
                        .aria_label(seg.label.clone())
                        .on_click(move |ev, window, cx| on_click(ev, window, cx))
                        .child(crate::i18n::ui_case(&seg.label))
                })),
        )
}

/// A labelled switch with an optional description.
pub fn toggle_row(
    id: impl Into<ElementId>,
    title: impl Into<SharedString>,
    description: Option<SharedString>,
    checked: bool,
    on_change: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> Div {
    let title: SharedString = crate::i18n::ui_case(&title.into());
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(space::LG)
        .py(space::SM)
        .child(
            // flex_1 + min_w_0: long text wraps instead of pushing the
            // switch out of the panel.
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(text_size::BODY)
                        .text_color(color::text())
                        .child(title.clone()),
                )
                .when_some(description, |d, desc| {
                    d.child(
                        div()
                            .text_size(text_size::SMALL)
                            .text_color(color::text_muted())
                            .child(desc),
                    )
                }),
        )
        .child(
            Switch::new(id)
                // The visible title sits outside the switch: announce it.
                .accessibility_label(title)
                .checked(checked)
                .color(color::accent())
                .on_change(on_change),
        )
}

/// A titled block inside a side panel or settings page.
pub fn section(title: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(space::SM)
        .child(caption(title))
}

/// A small square icon button.
///
/// An icon carries no text, so `label` is mandatory: it is the button's
/// accessible name (AccessKit `Button` node) and its hover tooltip.
pub fn icon_button(
    id: impl Into<ElementId>,
    name: IconName,
    label: impl Into<SharedString>,
    active: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    debug_assert!(!label.trim().is_empty(), "icon_button needs a non-empty label");
    let el = div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .size(px(36.))
        .rounded(radius::MD)
        .cursor_pointer()
        .focus_ring()
        .role(Role::Button)
        .aria_label(label.clone())
        .text_color(if active { color::accent() } else { color::text_secondary() })
        .when(active, |d| d.bg(color::accent_soft()))
        .hover(|s| s.bg(color::surface_2()).text_color(color::text()))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(on_click)
        .child(icon(
            name,
            px(18.),
            if active { color::accent() } else { color::text_secondary() },
        ));
    text_tooltip(el, label, px(320.))
}

/// A round colour dot (macro / command category colour).
pub fn color_dot(rgb: [u8; 3], size: Pixels) -> Div {
    div()
        .flex_none()
        .size(size)
        .rounded_full()
        .bg(crate::theme::hex(u32::from_be_bytes([0, rgb[0], rgb[1], rgb[2]])))
        .border_1()
        .border_color(color::border_strong())
}

/// Colour swatches plus a "no colour" choice (F-MAC-12, F-ASG-24). A
/// `current` colour outside `palette` is shown first, so it stays visible.
pub fn color_swatches(
    id: &str,
    palette: &[[u8; 3]],
    current: Option<[u8; 3]>,
    none_label: SharedString,
    on_pick: impl Fn(&Option<[u8; 3]>, &mut Window, &mut App) + 'static,
) -> Div {
    let on_pick = std::rc::Rc::new(on_pick);
    let mut colors: Vec<[u8; 3]> = palette.to_vec();
    if let Some(c) = current.filter(|c| !palette.contains(c)) {
        colors.insert(0, c);
    }
    let ring = |d: Stateful<Div>, on: bool| {
        d.border_2().border_color(if on { color::text() } else { transparent_black() })
    };
    let none = {
        let pick = on_pick.clone();
        ring(
            div()
                .id(SharedString::from(format!("{id}-none")))
                .flex()
                .items_center()
                .justify_center()
                .size(px(22.))
                .rounded_full()
                .cursor_pointer()
                .focus_ring()
                .role(Role::Button)
                .aria_label(none_label.clone())
                .bg(color::surface_2())
                .on_click(move |_, w, cx| pick(&None, w, cx))
                .child(icon(IconName::X, px(12.), color::text_muted())),
            current.is_none(),
        )
    };
    let none = text_tooltip(none, none_label, px(240.));
    div().flex().flex_wrap().items_center().gap(px(6.)).child(none).children(colors.into_iter().enumerate().map(|(i, c)| {
        let pick = on_pick.clone();
        let label: SharedString = crate::macros::hex(c).into();
        ring(
            div()
                .id(ElementId::NamedInteger(SharedString::from(format!("{id}-swatch")), i as u64))
                .size(px(22.))
                .rounded_full()
                .cursor_pointer()
                .focus_ring()
                .role(Role::Button)
                .aria_label(label)
                .bg(crate::theme::hex(u32::from_be_bytes([0, c[0], c[1], c[2]])))
                .on_click(move |_, w, cx| pick(&Some(c), w, cx)),
            current == Some(c),
        )
    }))
}

/// Outline / ghost button.
pub fn ghost_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .gap(space::SM)
        .px(space::LG)
        .py(px(7.))
        .rounded(radius::MD)
        .cursor_pointer()
        .focus_ring()
        .border_1()
        .border_color(color::border_strong())
        .text_color(color::text_secondary())
        .text_size(text_size::SMALL)
        .font_weight(FontWeight::MEDIUM)
        .hover(|s| s.bg(color::surface_2()).text_color(color::text()))
        .on_click(on_click)
        .role(Role::Button)
        .aria_label(label.clone())
        .child(label)
}

#[cfg(test)]
mod tests {
    use gpui_kit::assets::IconName;
    use gpui_kit::{Element, Role, Stateful, Div, accesskit};

    use super::{ghost_button, icon_button};
    use crate::widgets::{ButtonKind, button};

    /// Role and accessible name the element hands to AccessKit.
    fn a11y(el: &Stateful<Div>) -> (Option<Role>, Option<String>) {
        let mut node = accesskit::Node::new(Role::Unknown);
        el.write_a11y_info(&mut node);
        (el.a11y_role(), node.label().map(str::to_owned))
    }

    #[test]
    fn icon_buttons_are_labelled_buttons() {
        for (name, label) in [(IconName::X, "Close"), (IconName::Settings, "Settings"), (IconName::Lock, "Locked")] {
            let el = icon_button("b", name, label, false, |_, _, _| {});
            assert_eq!(a11y(&el), (Some(Role::Button), Some(label.to_owned())));
        }
    }

    #[test]
    #[should_panic(expected = "non-empty label")]
    fn icon_button_rejects_a_blank_label() {
        let _ = icon_button("b", IconName::X, "  ", false, |_, _, _| {});
    }

    #[test]
    fn text_buttons_announce_their_text() {
        let el = ghost_button("g", "Add", |_, _, _| {});
        assert_eq!(a11y(&el), (Some(Role::Button), Some("Add".to_owned())));
        for kind in [ButtonKind::Primary, ButtonKind::Danger, ButtonKind::Ghost] {
            let el = button("p", "Save", kind, |_, _, _| {});
            assert_eq!(a11y(&el), (Some(Role::Button), Some("Save".to_owned())));
        }
    }
}
