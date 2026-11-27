//! Form pieces: labelled text fields with validation messages, buttons and
//! the modal dialog frame used by confirmations and small editors.

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::theme::{color, elevation, radius, space, text_size};
use crate::widgets::icon;
use crate::widgets::FocusRing;

/// Visual weight of a button.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    Primary,
    Danger,
    Ghost,
}

/// A text button. Keyboard focusable through `tab_index` by the caller.
pub fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    kind: ButtonKind,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    let base = div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .gap(space::SM)
        .px(space::LG)
        .py(px(8.))
        .rounded(radius::MD)
        .cursor_pointer()
        .focus_ring()
        .text_size(text_size::SMALL)
        .font_weight(FontWeight::BOLD)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(on_click)
        .role(Role::Button)
        .aria_label(label.clone())
        .child(label);
    match kind {
        ButtonKind::Primary => base
            .bg(color::accent())
            .text_color(color::on_accent())
            .hover(|s| s.bg(color::accent().opacity(0.88)))
            .active(|s| s.bg(color::accent().opacity(0.75))),
        ButtonKind::Danger => base
            .bg(color::danger().opacity(0.16))
            .border_1()
            .border_color(color::danger().opacity(0.5))
            .text_color(color::danger())
            .hover(|s| s.bg(color::danger().opacity(0.26))),
        ButtonKind::Ghost => base
            .border_1()
            .border_color(color::border_strong())
            .text_color(color::text_secondary())
            .hover(|s| s.bg(color::surface_2()).text_color(color::text())),
    }
}

/// A labelled single-line field with an optional error and character count.
pub fn text_field(
    label: impl Into<SharedString>,
    state: &Entity<InputState>,
    error: Option<SharedString>,
    counter: Option<(usize, usize)>,
) -> Div {
    let invalid = error.is_some();
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .flex()
                .justify_between()
                .text_size(text_size::CAPTION)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(color::text_muted())
                .child(label.into().to_uppercase())
                .when_some(counter, |d, (n, max)| {
                    d.child(
                        div()
                            .font_features(crate::fonts::tabular())
                            .text_color(if n > max { color::danger() } else { color::text_muted() })
                            .child(format!("{n}/{max}")),
                    )
                }),
        )
        .child(
            div()
                .rounded(radius::MD)
                .border_1()
                .border_color(if invalid { color::danger().opacity(0.7) } else { transparent_black() })
                .child(Input::new(state)),
        )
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
}

/// Centered modal card over a scrim. `p` is the presence progress (0..1).
pub fn modal(id: impl Into<ElementId>, p: f32, width: Pixels, on_dismiss: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static) -> (Stateful<Div>, Div) {
    let scrim = div()
        .id(id)
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(color::scrim().opacity(0.6 * p))
        .on_mouse_down(MouseButton::Left, on_dismiss);
    let card = div()
        .w(width)
        .mt(px((1.0 - p) * 16.0))
        .opacity(p)
        .flex()
        .flex_col()
        .gap(space::LG)
        .p(space::XL)
        .rounded(radius::XL)
        .bg(color::surface())
        .border_1()
        .border_color(color::border_strong())
        .shadow(elevation())
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
    (scrim, card)
}

/// Dialog title row.
pub fn dialog_title(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(text_size::TITLE)
        .font_weight(FontWeight::BOLD)
        .child(text.into())
}
