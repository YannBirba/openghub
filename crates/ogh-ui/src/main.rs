//! Open G HUB desktop UI (GPUI + gpui-kit).
// Release builds are a GUI app on Windows: no console window next to the UI.
// The log goes to %LOCALAPPDATA%\OpenGHUB\ogh-ui.log either way.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod single_instance;
mod agent_link;
mod camera_preview;
mod agent_sync;
mod app;
mod audio;
mod cards;
mod config_sync;
mod crash;
mod assets;
mod depot;
mod dpi_advanced;
mod device_splash;
mod fonts;
mod ghub_check;
mod i18n;
mod integrations;
mod hosts;
mod keyboard;
mod keys;
mod lifecycle;
mod keyframes;
mod lighting;
mod lightsync;
mod macro_card;
mod macros;
mod maintenance;
mod mock;
mod power_effects;
mod sleep_timer;
mod theme;
mod validate;
mod views;
mod wheel;
mod widgets;

use std::time::Instant;

use gpui_kit::component::TitleBar;
use crate::theme::layout;
use gpui_kit::*;

/// Where the UI writes its log file, so a launch with no console still leaves
/// a trace: `OGH_LOG_FILE` if set, else `%LOCALAPPDATA%\OpenGHUB\ogh-ui.log`
/// (or the same name in the temporary folder when that variable is missing).
pub(crate) fn log_file_path() -> std::path::PathBuf {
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

/// Size at which the log file is rotated (G HUB rotates its logs at 10 MB).
const LOG_ROTATE_BYTES: u64 = 10 << 20;

/// The previous log: `ogh-ui.log` → `ogh-ui.log.1` (one old file kept).
fn rotated_log_path(path: &std::path::Path) -> std::path::PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".1");
    name.into()
}

/// Log file writer that rotates at `limit` bytes: the current file becomes
/// `<name>.1` (replacing the older one) and a new file is started. The size
/// is tracked with a byte counter, so a write costs no file-system query.
struct RotatingLog {
    path: std::path::PathBuf,
    file: Option<std::fs::File>,
    written: u64,
    limit: u64,
}

impl RotatingLog {
    fn open(path: std::path::PathBuf, limit: u64) -> std::io::Result<Self> {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let file = std::fs::OpenOptions::new().create(true).append(true).open(&path)?;
        // Read once at start: the file may hold earlier runs.
        let written = file.metadata().map(|m| m.len()).unwrap_or(0);
        let mut log = Self { path, file: Some(file), written, limit };
        if log.written >= log.limit {
            log.rotate();
        }
        Ok(log)
    }

    fn rotate(&mut self) {
        // Closed first: Windows refuses to rename an open file.
        self.file = None;
        let old = rotated_log_path(&self.path);
        let _ = std::fs::remove_file(&old);
        let _ = std::fs::rename(&self.path, &old);
        self.file = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&self.path)
            .ok();
        self.written = 0;
    }
}

impl std::io::Write for RotatingLog {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if self.written > 0 && self.written + buf.len() as u64 > self.limit {
            self.rotate();
        }
        // A file that could not be reopened swallows the lines.
        let Some(file) = self.file.as_mut() else { return Ok(buf.len()) };
        let n = file.write(buf)?;
        self.written += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.file.as_mut().map_or(Ok(()), std::io::Write::flush)
    }
}

fn init_logging() {
    let path = log_file_path();
    append_log(&path, &format!("--- Open G HUB {} started", env!("CARGO_PKG_VERSION")));
    // A panic is written to the file as well as to the console.
    let hook_path = path.clone();
    let marker = crash::ui_marker_path(&path);
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // F-CRA-01: the next start shows the crash dialog; its reference
        // id is logged with the panic.
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        crash::write_ui_marker(&marker, now);
        append_log(&hook_path, &format!("panic (reference {}): {info}", crash::ui_reference_id(now)));
        default_hook(info);
    }));
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn,ogh_ui=info"));
    // The log file is the only output of the windowed release build.
    let file = RotatingLog::open(path, LOG_ROTATE_BYTES);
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
    // `--start <route>` is the command-line spelling of OGH_START (read by
    // the app); set before any other thread starts.
    let route = single_instance::start_route();
    if let Some(r) = &route {
        std::env::set_var("OGH_START", r);
    }
    // F-DLK-03: one UI per user; a second launch shows the first one and
    // hands it its start route.
    let single_instance::Instance::First { wake: mut instance_wake } = single_instance::acquire(&title, route.as_deref())
    else {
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
            let trigger = lifecycle::ExitTrigger::WindowClosed { windows_left: cx.windows().len() };
            if lifecycle::exit_plan(trigger).quit_ui {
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
        if let Ok((handle, view)) = &opened {
            let (handle, view) = (*handle, view.clone());
            cx.spawn(async move |cx| {
                while let Some(route) = instance_wake.recv().await {
                    let _ = handle.update(cx, |_, window, cx| {
                        window.activate_window();
                        if let Some(route) = route {
                            tracing::info!(%route, "route from another launch");
                            view.update(cx, |app, cx| {
                                app.open_route(&route, window, cx);
                                cx.notify();
                            });
                        }
                    });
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
    use super::{append_log, log_file_path, rotated_log_path, RotatingLog};
    use std::io::Write;

    /// Past the limit (10 MB in the app, injected small here) the file moves to `.1` (replacing the older one) and
    /// a fresh file starts; a file already over the limit at start rotates.
    #[test]
    fn log_rotates_past_the_limit() {
        let dir = std::env::temp_dir().join(format!("ogh-log-rotate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("ogh-ui.log");
        let old = rotated_log_path(&path);
        assert_eq!(old, dir.join("ogh-ui.log.1"));
        let mut log = RotatingLog::open(path.clone(), 10).unwrap();
        log.write_all(b"aaaa\n").unwrap();
        log.write_all(b"bbbb\n").unwrap(); // exactly 10 bytes: kept
        assert!(!old.exists());
        log.write_all(b"cccc\n").unwrap(); // 15 > 10: rotated first
        assert_eq!(std::fs::read_to_string(&old).unwrap(), "aaaa\nbbbb\n");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "cccc\n");
        log.write_all(b"dddd\n").unwrap();
        log.write_all(b"eeee\n").unwrap(); // second rotation: one old file
        assert_eq!(std::fs::read_to_string(&old).unwrap(), "cccc\ndddd\n");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "eeee\n");
        drop(log);
        // Restart with an existing file: its size counts.
        let mut log = RotatingLog::open(path.clone(), 10).unwrap();
        log.write_all(b"ffffff\n").unwrap();
        assert_eq!(std::fs::read_to_string(&old).unwrap(), "eeee\n");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "ffffff\n");
        drop(log);
        // Already over the limit at start.
        std::fs::write(&path, "0123456789ab").unwrap();
        let log = RotatingLog::open(path.clone(), 10).unwrap();
        assert_eq!(std::fs::read_to_string(&old).unwrap(), "0123456789ab");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "");
        drop(log);
        let _ = std::fs::remove_dir_all(&dir);
    }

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
