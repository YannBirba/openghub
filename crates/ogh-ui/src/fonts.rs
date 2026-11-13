//! Bundled typefaces (SIL Open Font License 1.1, see `assets/fonts/*-OFL.txt`).
//!
//! * **Inter** — interface text. Supports tabular figures (`tnum`), used for
//!   values that change in place (DPI, percentages) so digits do not jitter.
//! * **JetBrains Mono** — identifiers, paths, hex codes and timings.
//!
//! Static instances are embedded rather than the variable fonts so weight
//! selection works identically on every text backend (DirectWrite, Core Text,
//! cosmic-text).

use std::borrow::Cow;
use std::sync::Arc;

use gpui_kit::{App, FontFeatures, SharedString};

pub const UI: &str = "Inter";
pub const MONO: &str = "JetBrains Mono";

const FILES: &[&[u8]] = &[
    include_bytes!("../assets/fonts/Inter-Regular.ttf"),
    include_bytes!("../assets/fonts/Inter-Medium.ttf"),
    include_bytes!("../assets/fonts/Inter-SemiBold.ttf"),
    include_bytes!("../assets/fonts/Inter-Bold.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMono-Bold.ttf"),
];

/// Registers the embedded fonts with the text system. Falls back silently to
/// the platform UI font if a backend rejects them.
pub fn register(cx: &App) {
    let fonts = FILES.iter().map(|b| Cow::Borrowed(*b)).collect();
    if let Err(err) = cx.text_system().add_fonts(fonts) {
        tracing::warn!("bundled fonts unavailable: {err:#}");
    }
}

/// OpenType features for numbers that update live: tabular figures.
pub fn tabular() -> FontFeatures {
    FontFeatures(Arc::new(vec![("tnum".into(), 1)]))
}

pub fn ui_family() -> SharedString {
    UI.into()
}

pub fn mono_family() -> SharedString {
    MONO.into()
}
