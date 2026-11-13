//! Settings (work in progress).
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::app::OpenGHubApp;
use crate::i18n::t;

impl OpenGHubApp {
    pub fn render_settings(&mut self, _seq: u64, _window: &mut Window, _cx: &mut Context<Self>) -> AnyElement {
        div().size_full().p_8().child(t("SETTINGS")).into_any_element()
    }
}
