//! Timing and placement of the on-screen display drawn by the Windows tray
//! thread (F-NOT-09). Pure functions, tested on every OS.

use std::time::Duration;

/// Fade-in and fade-out length.
pub const FADE: Duration = Duration::from_millis(200);
/// Repaint period while fading (a timer runs only while the OSD shows).
pub const FRAME: Duration = Duration::from_millis(16);
/// Opacity at full display (out of 255).
pub const OPACITY: u8 = 230;

/// Opacity of an OSD shown for `total` after `elapsed`: rises over
/// [`FADE`], holds at [`OPACITY`], falls over the last [`FADE`]; `None`
/// once over (the window is hidden and the timer stopped).
pub fn alpha_at(elapsed: Duration, total: Duration) -> Option<u8> {
    if elapsed >= total {
        return None;
    }
    let fade = FADE.min(total / 2).as_secs_f32().max(f32::EPSILON);
    let rising = elapsed.as_secs_f32() / fade;
    let falling = (total - elapsed).as_secs_f32() / fade;
    let k = rising.min(falling).min(1.0);
    // `k` is within 0..=1: the product fits in a u8.
    Some((f32::from(OPACITY) * k).round() as u8)
}

/// Delay before the next opacity update: [`FRAME`] while fading, the
/// whole hold otherwise (no wake-up while the opacity does not change).
pub fn next_tick(elapsed: Duration, total: Duration) -> Duration {
    let fade = FADE.min(total / 2);
    let hold_end = total.saturating_sub(fade);
    if elapsed >= fade && elapsed < hold_end {
        (hold_end - elapsed).max(FRAME)
    } else {
        FRAME
    }
}

/// Top-left corner of a `size` OSD centred horizontally at the bottom of
/// the work area `(left, top, right, bottom)`, `margin` above its bottom
/// edge (clamped inside the area).
pub fn place(work: (i32, i32, i32, i32), size: (i32, i32), margin: i32) -> (i32, i32) {
    let (l, t, r, b) = work;
    let x = l + (r - l - size.0) / 2;
    let y = (b - margin - size.1).max(t);
    (x, y)
}

#[cfg(test)]
mod tests {
    use super::{alpha_at, next_tick, place, Duration, FADE, FRAME, OPACITY};

    #[test]
    fn no_ticks_while_holding() {
        let total = Duration::from_millis(1500);
        let ms = Duration::from_millis;
        assert_eq!(next_tick(ms(0), total), FRAME);
        assert_eq!(next_tick(FADE, total), ms(1100), "one wake-up for the whole hold");
        assert_eq!(next_tick(ms(1400), total), FRAME);
    }

    #[test]
    fn fades_in_holds_and_out() {
        let total = Duration::from_millis(1500);
        let ms = Duration::from_millis;
        assert_eq!(alpha_at(ms(0), total), Some(0));
        assert_eq!(alpha_at(FADE / 2, total), Some(OPACITY / 2));
        assert_eq!(alpha_at(FADE, total), Some(OPACITY));
        assert_eq!(alpha_at(ms(750), total), Some(OPACITY));
        assert!(alpha_at(ms(1450), total).unwrap() < OPACITY);
        assert_eq!(alpha_at(total, total), None);
        assert_eq!(alpha_at(ms(5000), total), None);
        // Very short: still fades, never above the full opacity.
        assert!(alpha_at(ms(50), ms(100)).unwrap() <= OPACITY);
    }

    #[test]
    fn centred_at_the_bottom() {
        // 1920×1040 work area (taskbar below), 300×100 OSD, 80 px margin.
        assert_eq!(place((0, 0, 1920, 1040), (300, 100), 80), (810, 860));
        // Secondary origin and an area too small: kept inside.
        assert_eq!(place((100, 50, 500, 120), (200, 100), 80), (200, 50));
    }
}
