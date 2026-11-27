//! Draggable value tracks.
//!
//! GPUI has no built-in pointer capture for custom widgets, so dragging is
//! coordinated by the root view: a track records its painted bounds in a
//! shared [`BoundsRegistry`], a mouse-down on it starts a drag, and the root
//! view converts every subsequent mouse move into a normalized position with
//! [`frac_at`] until the button is released.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::base::spring;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::theme::{color, glow, motion, radius};

/// Identifies one draggable track on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SliderId {
    DpiTrack,
    ShiftDpi,
    Speed,
    Brightness,
    Hue,
    CamZoom,
    CamBrightness,
    CamContrast,
    CamSaturation,
    /// Webcam control `n` of the agent's list (`/webcam/<id>/controls`).
    CamControl(u8),
    /// Volume of the webcam's microphone (F-CAM-09).
    CamMic,
    /// Overall lighting brightness of the device (F-LGT-15).
    OverallBrightness,
    /// KITT's background hue and overlap (F-LGT-06).
    BgHue,
    Overlap,
    /// Frame rate of an onboard `CUSTOM` effect (F-LGT-19).
    FrameRate,
    /// Starlight's star count (F-LGT-11).
    StarCount,
    /// Screen sampler: colour boost, frequency and region (F-LGT-09).
    ColorBoost,
    SampleRate,
    RegionX,
    RegionY,
    RegionWidth,
    RegionHeight,
    /// Audio visualizer boost (F-LGT-10).
    AudioBoost,
    /// Keyframe editor: the selected frame's hue and length, the speed
    /// (F-LGT-08).
    FrameHue,
    FrameLength,
    KeyframeSpeed,
    /// Headset sidetone (F-AUD-04).
    Sidetone,
    /// Racing wheel: operating range, sensitivity, centering spring
    /// (F-WHL-01).
    WheelRange,
    WheelSensitivity,
    WheelSpring,
}

impl SliderId {
    fn index(self) -> u64 {
        match self {
            Self::DpiTrack => 0,
            Self::ShiftDpi => 1,
            Self::Speed => 2,
            Self::Brightness => 3,
            Self::Hue => 4,
            Self::CamZoom => 5,
            Self::CamBrightness => 6,
            Self::CamContrast => 7,
            Self::CamSaturation => 8,
            Self::CamMic => 9,
            Self::OverallBrightness => 10,
            Self::BgHue => 11,
            Self::Overlap => 12,
            Self::FrameRate => 13,
            Self::StarCount => 14,
            Self::ColorBoost => 15,
            Self::SampleRate => 16,
            Self::RegionX => 17,
            Self::RegionY => 18,
            Self::RegionWidth => 19,
            Self::RegionHeight => 20,
            Self::AudioBoost => 21,
            Self::FrameHue => 22,
            Self::FrameLength => 23,
            Self::KeyframeSpeed => 24,
            Self::Sidetone => 25,
            Self::WheelRange => 26,
            Self::WheelSensitivity => 27,
            Self::WheelSpring => 28,
            Self::CamControl(n) => 100 + u64::from(n),
        }
    }
}

/// Painted bounds of every visible track, refreshed each frame.
pub type BoundsRegistry = Rc<RefCell<HashMap<SliderId, Bounds<Pixels>>>>;

/// An invisible full-size child that records its parent's bounds.
pub fn bounds_probe(id: SliderId, registry: &BoundsRegistry) -> impl IntoElement {
    let registry = registry.clone();
    canvas(
        move |bounds, _, _| {
            registry.borrow_mut().insert(id, bounds);
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// Horizontal position of `position` along track `id`, in `0..=1`.
pub fn frac_at(registry: &BoundsRegistry, id: SliderId, position: Point<Pixels>) -> Option<f32> {
    let bounds = *registry.borrow().get(&id)?;
    let width = f32::from(bounds.size.width);
    if width <= 0.0 {
        return None;
    }
    let x = f32::from(position.x - bounds.origin.x);
    Some((x / width).clamp(0.0, 1.0))
}

/// How the track itself is painted.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TrackStyle {
    /// Neutral rail with an accent fill up to the thumb.
    Fill,
    /// Full hue spectrum (color picker).
    Hue,
}

fn hue_rail() -> Div {
    const STOPS: usize = 12;
    div()
        .flex()
        .size_full()
        .rounded(radius::PILL)
        .overflow_hidden()
        .children((0..STOPS).map(|i| {
            let a = i as f32 / STOPS as f32;
            let b = (i + 1) as f32 / STOPS as f32;
            div().flex_1().h_full().bg(linear_gradient(
                90.,
                linear_color_stop(hsla(a, 0.85, 0.55, 1.0), 0.),
                linear_color_stop(hsla(b, 0.85, 0.55, 1.0), 1.),
            ))
        }))
}

/// A spring-animated slider thumb on a track.
///
/// `frac` is the value in `0..=1`; while `dragging`, the thumb follows the
/// pointer exactly, otherwise it springs to its new position. `label` is
/// the accessible name of the track (AccessKit `Slider`, value in percent).
#[allow(clippy::too_many_arguments)]
pub fn value_slider(
    id: SliderId,
    label: impl Into<SharedString>,
    frac: f32,
    dragging: bool,
    style: TrackStyle,
    thumb_tint: Hsla,
    registry: &BoundsRegistry,
    on_down: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let f = spring(
        ElementId::NamedInteger("slider-thumb".into(), id.index()),
        frac.clamp(0.0, 1.0),
        motion::spring_value().with_travel(!dragging),
        window,
        cx,
    )
    .clamp(0.0, 1.0);
    let rail_h = if style == TrackStyle::Hue { px(10.) } else { px(4.) };
    div()
        .id(ElementId::NamedInteger("value-slider".into(), id.index()))
        .role(Role::Slider)
        .aria_label(label.into())
        .aria_min_numeric_value(0.0)
        .aria_max_numeric_value(100.0)
        .aria_numeric_value((f64::from(frac.clamp(0.0, 1.0)) * 100.0).round())
        .relative()
        .w_full()
        .h(px(28.))
        .cursor(CursorStyle::PointingHand)
        .on_mouse_down(MouseButton::Left, on_down)
        .child(bounds_probe(id, registry))
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(px(14.) - rail_h / 2.)
                .h(rail_h)
                .rounded(radius::PILL)
                .bg(color::surface_3())
                .map(|d| match style {
                    TrackStyle::Hue => d.child(hue_rail()),
                    TrackStyle::Fill => d.child(
                        div()
                            .h_full()
                            .w(relative(f))
                            .rounded(radius::PILL)
                            .bg(color::accent()),
                    ),
                }),
        )
        .child(
            div()
                .absolute()
                .top(px(6.))
                .left(relative(f))
                .ml(px(-8.))
                .size(px(16.))
                .rounded(radius::PILL)
                .bg(thumb_tint)
                .border_2()
                .border_color(color::bg())
                .shadow(glow(
                    if style == TrackStyle::Hue { thumb_tint } else { color::accent() },
                    if dragging { 1.0 } else { 0.45 },
                )),
        )
}
