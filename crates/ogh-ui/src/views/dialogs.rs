//! Global confirmation dialog (G HUB's `ene.Dialog` with primary/secondary
//! buttons), rendered above every overlay.

use gpui_kit::base::{Presence, Transition};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::app::OpenGHubApp;
use crate::i18n::t;
use crate::theme::{color, motion, space, text_size};
use crate::widgets::{ButtonKind, button, dialog_title, modal};

impl OpenGHubApp {
    pub fn render_confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let sample = Presence::new("confirm-dialog", self.confirm.is_some())
            .transition(Transition::new(motion::OVERLAY))
            .sample(window, cx);
        if !sample.should_render() {
            return None;
        }
        // While fading out the content is gone; keep the last frame empty.
        let (title, message) = self
            .confirm
            .as_ref()
            .map(|c| (c.title.clone(), c.message.clone()))
            .unwrap_or_default();
        let (scrim, card) = modal(
            "confirm-scrim",
            sample.progress,
            px(420.),
            cx.listener(|this, _, _, cx| {
                this.confirm = None;
                cx.notify();
            }),
        );
        Some(
            scrim
                .child(
                    card.child(dialog_title(title))
                        .child(
                            div()
                                .text_size(text_size::BODY)
                                .text_color(color::text_secondary())
                                .child(message),
                        )
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap(space::SM)
                                .child(button(
                                    "confirm-cancel",
                                    t("BUTTON_CANCEL"),
                                    ButtonKind::Ghost,
                                    cx.listener(|this, _, _, cx| {
                                        this.confirm = None;
                                        cx.notify();
                                    }),
                                ))
                                .child(button(
                                    "confirm-accept",
                                    t("APPLICATION_OVERLAY_DELETE_NOTIFICATION_CONFIRM_BUTTON_TEXT"),
                                    ButtonKind::Danger,
                                    cx.listener(|this, _, _, cx| this.accept_confirm(cx)),
                                )),
                        ),
                )
                .into_any_element(),
        )
    }
}
