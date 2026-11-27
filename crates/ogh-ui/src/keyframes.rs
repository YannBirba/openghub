//! F-LGT-08: pure helpers of the keyframe editor (sliders, labels,
//! timeline, frame clipboard).

use gpui_kit::{hsla, Hsla, Rgba};
use ogh_model::lighting_keyframe::{self as keyframe, Curve, Direction, Keyframes};

use crate::lighting::Hsl;

/// 0–255 colour of a palette / hue colour.
pub fn rgb_of_hsl(c: Hsl) -> [u8; 3] {
    let rgb = hsla(c.h / 360.0, c.s, c.l, 1.0).to_rgb();
    [rgb.r, rgb.g, rgb.b].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// Colour of a frame, to paint.
pub fn hsla_of_rgb([r, g, b]: [u8; 3]) -> Hsla {
    Rgba { r: f32::from(r) / 255.0, g: f32::from(g) / 255.0, b: f32::from(b) / 255.0, a: 1.0 }.into()
}

/// F-LGT-08: speed (ms per length unit) at the keyframe speed slider
/// position `f`: G HUB's 50–1000 ms by 10, inverted (right is faster).
pub fn keyframe_speed_of_frac(f: f32) -> u16 {
    let (min, max) = keyframe::SPEED_MS;
    let ms = f32::from(max) - f.clamp(0.0, 1.0) * f32::from(max - min);
    Keyframes::speed_of(f64::from(ms))
}

/// Slider position of a keyframe speed.
pub fn frac_of_keyframe_speed(ms: u16) -> f32 {
    let (min, max) = keyframe::SPEED_MS;
    (f32::from(max) - f32::from(ms.clamp(min, max))) / f32::from(max - min)
}

/// Frame length (1–[`keyframe::MAX_LENGTH`]) at slider position `f`.
pub fn frame_length_of_frac(f: f32) -> u16 {
    1 + (f.clamp(0.0, 1.0) * f32::from(keyframe::MAX_LENGTH - 1)).round() as u16
}

/// Slider position of a frame length.
pub fn frac_of_frame_length(length: u16) -> f32 {
    f32::from(length.clamp(1, keyframe::MAX_LENGTH) - 1) / f32::from(keyframe::MAX_LENGTH - 1)
}

/// Label of a curve preset.
pub fn curve_label_key(c: Curve) -> &'static str {
    match c {
        Curve::Linear => "OGH_CURVE_LINEAR",
        Curve::InOutQuad => "OGH_CURVE_INOUTQUAD",
        Curve::OutInQuad => "OGH_CURVE_OUTINQUAD",
        Curve::InOutCubic => "OGH_CURVE_INOUTCUBIC",
        Curve::OutCirc => "OGH_CURVE_OUTCIRC",
        Curve::InCirc => "OGH_CURVE_INCIRC",
        Curve::OutInCubic => "OGH_CURVE_OUTINCUBIC",
        Curve::InOutCirc => "OGH_CURVE_INOUTCIRC",
        Curve::OutInBack => "OGH_CURVE_OUTINBACK",
        Curve::None => "OGH_CURVE_NONE",
    }
}

/// Label of a direction (G HUB's strings).
pub fn direction_label_key(d: Direction) -> &'static str {
    match d {
        Direction::Cycle | Direction::ReverseCycle => "CYCLE",
        Direction::Bounce => "BOUNCE",
        Direction::Random => "RANDOM",
    }
}

/// Width of one length unit on a timeline `width` wide (G HUB's 16 px at
/// 100 %, narrower when the frames do not fit).
pub fn timeline_tick(k: &Keyframes, width: f32) -> f32 {
    let units: u32 = k.frames().iter().map(|f| u32::from(f.length)).sum();
    (width / units.max(1) as f32).min(16.0)
}

/// The animation a zone gets when KEYFRAME is chosen: its frames if it has
/// some of its own, else its colour then black.
pub fn keyframes_for(current: &Keyframes, color: [u8; 3]) -> Keyframes {
    if *current == Keyframes::default() {
        Keyframes::new(color, [0; 3])
    } else {
        *current
    }
}

/// Paste: `copied` inserted after `selected`; the index of the new frame,
/// `None` when the animation is full.
pub fn paste_frame(k: &mut Keyframes, selected: usize, copied: keyframe::Frame) -> Option<usize> {
    let at = (selected + 1).min(k.len());
    k.insert(at, copied).then_some(at)
}

#[cfg(test)]
mod keyframe_tests {
    use super::{
        curve_label_key, frac_of_frame_length, frac_of_keyframe_speed, frame_length_of_frac, keyframe_speed_of_frac,
        keyframes_for, paste_frame, timeline_tick,
    };
    use ogh_model::lighting_keyframe::{Curve, Frame, Keyframes, MAX_FRAMES};

    #[test]
    fn speed_and_length_sliders() {
        assert_eq!((keyframe_speed_of_frac(0.0), keyframe_speed_of_frac(1.0)), (1000, 50), "inverted, G HUB's range");
        assert_eq!(keyframe_speed_of_frac(0.5) % 10, 0, "10 ms steps");
        assert_eq!(keyframe_speed_of_frac(frac_of_keyframe_speed(200)), 200);
        assert_eq!((frame_length_of_frac(0.0), frame_length_of_frac(1.0)), (1, 100));
        assert_eq!(frame_length_of_frac(frac_of_frame_length(5)), 5);
        assert!(Curve::ALL.iter().all(|c| crate::i18n::t(curve_label_key(*c)) != curve_label_key(*c)), "labelled");
    }

    #[test]
    fn frames_choice_paste_and_timeline() {
        let mine = Keyframes::new([1, 2, 3], [4, 5, 6]);
        assert_eq!(keyframes_for(&mine, [9; 3]), mine, "a zone's own frames are kept");
        assert_eq!(keyframes_for(&Keyframes::default(), [9; 3]).frames()[0].color, [9; 3]);

        let mut k = Keyframes::new([1; 3], [2; 3]);
        let copied = Frame::new([7; 3]);
        assert_eq!(paste_frame(&mut k, 0, copied), Some(1));
        assert_eq!(k.frames().iter().map(|f| f.color[0]).collect::<Vec<_>>(), vec![1, 7, 2]);
        while k.len() < MAX_FRAMES {
            paste_frame(&mut k, 0, copied);
        }
        assert_eq!(paste_frame(&mut k, 0, copied), None, "27 frames at most");

        let two = Keyframes::new([0; 3], [0; 3]);
        assert_eq!(timeline_tick(&two, 480.0), 16.0, "G HUB's 16 px per unit");
        assert!((timeline_tick(&k, 480.0) * 27.0 * 5.0 - 480.0).abs() < 0.01, "fits the width");
    }
}
