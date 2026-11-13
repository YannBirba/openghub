//! Open G HUB desktop UI (GPUI + gpui-kit).

mod app;
mod assets;
mod i18n;
mod mock;
mod theme;
mod views;
mod widgets;

use gpui_kit::component::TitleBar;
use gpui_kit::*;

fn main() {
    application().with_assets(assets::AppAssets).run(|cx| {
        init(cx);
        theme::apply(cx);
        let bounds = Bounds::centered(None, size(px(1280.), px(800.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(1024.), px(768.))),
            window_decorations: Some(WindowDecorations::Client),
            app_id: Some("open-g-hub".into()),
            ..TitleBar::window_options()
        };
        let opened = open_window(options, cx, |window, cx| {
            window.set_window_title("Open G HUB");
            cx.new(app::OpenGHubApp::new)
        });
        if let Err(err) = opened {
            eprintln!("open-g-hub: failed to open the main window: {err:#}");
            cx.quit();
        }
    });
}
