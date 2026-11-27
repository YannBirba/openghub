//! Open G HUB desktop UI (GPUI + gpui-kit).
// Release builds are a GUI app on Windows: no console window next to the UI.
// The log goes to %LOCALAPPDATA%\OpenGHUB\ogh-ui.log either way.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod single_instance;
mod agent_link;
mod camera_preview;
mod agent_sync;
mod app;
mod cards;
mod config_sync;
mod assets;
mod depot;
mod fonts;
mod ghub_check;
mod i18n;
mod keys;
mod lighting;
mod lightsync;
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

/// Where the UI writes its log file, so a launch with no console still leaves
/// a trace: `OGH_LOG_FILE` if set, else `%LOCALAPPDATA%\OpenGHUB\ogh-ui.log`
/// (or the same name in the temporary folder when that variable is missing).
fn log_file_path() -> std::path::PathBuf {
    if let Some(p) = std::env::var_os("OGH_LOG_FILE") {
        return p.into();
    }
    // Windows: %LOCALAPPDATA%; elsewhere the user's XDG state folder
    // (not /tmp, shared between users).
    let home = || std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".local/state"));
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("XDG_STATE_HOME"))
        .map(std::path::PathBuf::from)
        .or_else(home)
        .unwrap_or_else(std::env::temp_dir)
        .join("OpenGHUB");
    base.join("ogh-ui.log")
}

/// Appends one line to the log file; failures are ignored (nothing else to do).
fn append_log(path: &std::path::Path, line: &str) {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{line}");
    }
}

fn init_logging() {
    let path = log_file_path();
    append_log(&path, &format!("--- Open G HUB {} started", env!("CARGO_PKG_VERSION")));
    // A panic is written to the file as well as to the console.
    let hook_path = path.clone();
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        append_log(&hook_path, &format!("panic: {info}"));
        default_hook(info);
    }));
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn,ogh_ui=info"));
    // The log file is the only output of the windowed release build.
    let too_big = std::fs::metadata(&path).is_ok_and(|m| m.len() > 4 << 20);
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(!too_big)
        .write(true)
        .truncate(too_big)
        .open(&path);
    let _ = match file {
        Ok(f) => tracing_subscriber::fmt()
            .with_env_filter(filter)
            .with_target(true)
            // GPUI reports Win32 failures through `log` with no module; the
            // source line tells which call failed.
            .with_file(true)
            .with_line_number(true)
            .with_ansi(false)
            .with_writer(std::sync::Mutex::new(f))
            .try_init(),
        Err(_) => tracing_subscriber::fmt().with_env_filter(filter).with_target(false).try_init(),
    };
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
    let title = std::env::var("OGH_WINDOW_TITLE").unwrap_or_else(|_| "Open G HUB".into());
    // F-DLK-03: one UI per user; a second launch shows the first one.
    let single_instance::Instance::First { wake: mut instance_wake } = single_instance::acquire(&title) else {
        tracing::info!("Open G HUB already runs: its window was brought forward");
        return;
    };
    let ms = move || started.elapsed().as_millis() as u64;
    let app = application().with_assets(assets::AppAssets);
    tracing::info!(elapsed_ms = ms(), "platform created");
    app.run(move |cx| {
        tracing::info!(elapsed_ms = ms(), "event loop started");
        init(cx);
        tracing::info!(elapsed_ms = ms(), "components ready");
        fonts::register(cx);
        tracing::info!(elapsed_ms = ms(), "fonts registered");
        app::bind_keys(cx);
        theme::apply(cx);
        tracing::info!(elapsed_ms = started.elapsed().as_millis() as u64, "platform + fonts ready");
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
            window.set_window_title(&title);
            window.on_next_frame(move |_, _| {
                tracing::info!(
                    elapsed_ms = started.elapsed().as_millis() as u64,
                    "cold start → first frame"
                );
            });
            tracing::info!(elapsed_ms = ms(), "window created");
            cx.new(|cx| app::OpenGHubApp::new(window, cx))
        });
        if let Ok((handle, _)) = &opened {
            let handle = *handle;
            cx.spawn(async move |cx| {
                while instance_wake.recv().await.is_some() {
                    let _ = handle.update(cx, |_, window, _| window.activate_window());
                }
            })
            .detach();
        }
        if let Err(err) = opened {
            let msg = format!("failed to open the main window: {err:#}");
            tracing::error!("{msg}");
            append_log(&log_file_path(), &msg);
            eprintln!("open-g-hub: {msg}");
            cx.quit();
        }
    });
}

#[cfg(test)]
mod log_tests {
    use super::{append_log, log_file_path};

    /// The log file is appended to, never overwritten, and created with its
    /// folder when missing.
    #[test]
    fn log_lines_accumulate_in_a_new_folder() {
        let dir = std::env::temp_dir().join(format!("ogh-log-test-{}", std::process::id()));
        let path = dir.join("nested").join("ogh-ui.log");
        append_log(&path, "first");
        append_log(&path, "second");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "first\nsecond\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn log_path_honours_the_override() {
        std::env::set_var("OGH_LOG_FILE", "/tmp/override.log");
        assert_eq!(log_file_path(), std::path::PathBuf::from("/tmp/override.log"));
        std::env::remove_var("OGH_LOG_FILE");
    }
}
