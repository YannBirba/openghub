//! Device page (work in progress).
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::app::OpenGHubApp;

impl OpenGHubApp {
    pub fn render_device(&mut self, device_id: String, _seq: u64, _window: &mut Window, _cx: &mut Context<Self>) -> AnyElement {
        div().size_full().p_8().child(device_id).into_any_element()
    }
}
