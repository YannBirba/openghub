//! Device illustrations (original vector art) and their geometry.

use gpui_kit::assets::IconName;

use crate::mock::DeviceType;

/// Asset path of the illustration for a device family.
pub fn device_art(kind: DeviceType) -> &'static str {
    match kind {
        DeviceType::Mouse => "art/mouse.svg",
        DeviceType::Keyboard => "art/keyboard.svg",
        DeviceType::Headset => "art/headset.svg",
        DeviceType::Camera => "art/camera.svg",
    }
}

/// Width / height of the illustration's view box.
pub fn device_art_aspect(kind: DeviceType) -> f32 {
    match kind {
        DeviceType::Mouse | DeviceType::Camera => 300.0 / 420.0,
        DeviceType::Keyboard => 640.0 / 260.0,
        DeviceType::Headset => 360.0 / 380.0,
    }
}

/// Small glyph for a device family.
pub fn device_icon(kind: DeviceType) -> IconName {
    match kind {
        DeviceType::Mouse => IconName::Mouse,
        DeviceType::Keyboard => IconName::Keyboard,
        DeviceType::Headset => IconName::Headphones,
        DeviceType::Camera => IconName::Webcam,
    }
}

/// Fits an illustration of `aspect` inside `max_w` × `max_h`.
pub fn fit_art(aspect: f32, max_w: f32, max_h: f32) -> (f32, f32) {
    let w = max_w.min(max_h * aspect);
    (w, w / aspect)
}
