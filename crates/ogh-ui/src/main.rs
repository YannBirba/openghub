//! Open G HUB desktop UI (GPUI + gpui-kit).

mod agent_link;
mod agent_sync;
mod app;
mod assets;
mod depot;
mod fonts;
mod i18n;
mod lighting;
mod macro_card;
mod macros;
mod mock;
mod theme;
mod validate;
mod views;
mod widgets;

use std::time::Instant;

use gpui_kit::component::TitleBar;
use crate::theme::layout;
use gpui_kit::*;

fn init_logging() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn"));
    let _ = tracing_subscriber::fmt().with_env_filter(filter).with_target(false).try_init();
}

/// Client-side decorations where the compositor expects them (Wayland/X11);
/// Windows and macOS keep their native window controls (traffic lights).
fn decorations() -> Option<WindowDecorations> {
    if cfg!(target_os = "linux") || cfg!(target_os = "freebsd") {
        Some(WindowDecorations::Client)
    } else {
        None
    }
}

fn main() {
    let started = Instant::now();
    init_logging();
    application().with_assets(assets::AppAssets).run(move |cx| {
        init(cx);
        fonts::register(cx);
        app::bind_keys(cx);
        theme::apply(cx);
        tracing::debug!(elapsed_ms = started.elapsed().as_millis() as u64, "platform + fonts ready");
        // Closing the window ends the UI process; the agent keeps running.
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let bounds = Bounds::centered(
            None,
            size(layout::WINDOW_DEFAULT_WIDTH, layout::WINDOW_DEFAULT_HEIGHT),
            cx,
        );
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(layout::WINDOW_MIN_WIDTH, layout::WINDOW_MIN_HEIGHT)),
            window_decorations: decorations(),
            app_id: Some("open-g-hub".into()),
            ..TitleBar::window_options()
        };
        let opened = open_window(options, cx, |window, cx| {
            let title = std::env::var("OGH_WINDOW_TITLE").unwrap_or_else(|_| "Open G HUB".into());
            window.set_window_title(&title);
            window.on_next_frame(move |_, _| {
                tracing::debug!(
                    elapsed_ms = started.elapsed().as_millis() as u64,
                    "cold start → first frame"
                );
            });
            cx.new(|cx| app::OpenGHubApp::new(window, cx))
        });
        if let Err(err) = opened {
            tracing::error!("failed to open the main window: {err:#}");
            eprintln!("open-g-hub: failed to open the main window: {err:#}");
            cx.quit();
        }
    });
}
