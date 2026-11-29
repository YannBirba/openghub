//! "Launch application" cards (F-ASG-11, G HUB `LAUNCH_APPLICATION`):
//! starts `macro.app.executablePath` with `argumentList`, in the program's
//! folder, without waiting for it. The child is reaped by a short-lived
//! thread (no zombie on Unix).

use std::path::Path;
use std::process::{Command, Stdio};

use ogh_model::macros::AppLaunch;

/// G HUB's limits on arguments.
pub(crate) const MAX_ARGUMENTS: usize = 10;
pub(crate) const MAX_ARGUMENT_LEN: usize = 128;

/// The command a card runs, checked: a program path, G HUB's argument
/// limits.
pub(crate) fn command(app: &AppLaunch) -> Result<Command, String> {
    let path = app.executable_path.trim();
    if path.is_empty() {
        return Err("no program".into());
    }
    if app.argument_list.len() > MAX_ARGUMENTS || app.argument_list.iter().any(|a| a.chars().count() > MAX_ARGUMENT_LEN) {
        return Err("too many or too long arguments".into());
    }
    let mut cmd = Command::new(path);
    cmd.args(&app.argument_list).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if let Some(dir) = Path::new(path).parent().filter(|d| d.is_dir()) {
        cmd.current_dir(dir);
    }
    Ok(cmd)
}

/// Starts the program of `app`.
pub(crate) fn start(app: &AppLaunch) -> Result<(), String> {
    let mut child = command(app)?.spawn().map_err(|e| e.to_string())?;
    std::thread::Builder::new()
        .name("ogh-launch".into())
        .stack_size(64 * 1024)
        .spawn(move || {
            let _ = child.wait();
        })
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(path: &str, args: &[&str]) -> AppLaunch {
        AppLaunch { executable_path: path.into(), argument_list: args.iter().map(|a| (*a).to_owned()).collect() }
    }

    #[test]
    fn commands_are_checked() {
        assert!(command(&app("  ", &[])).is_err());
        assert!(command(&app("x", &["a"; 11])).is_err());
        assert!(command(&app("x", &[&"a".repeat(129)])).is_err());
        let c = command(&app("/bin/echo", &["-n", "hi"])).unwrap();
        assert_eq!(c.get_program(), "/bin/echo");
        assert_eq!(c.get_args().collect::<Vec<_>>(), ["-n", "hi"]);
    }

    /// A real program starts (Unix: `true`, in /bin on Linux, /usr/bin on macOS).
    #[cfg(unix)]
    #[test]
    fn starts_a_program() {
        let t = ["/bin/true", "/usr/bin/true"].into_iter().find(|p| std::path::Path::new(p).exists()).expect("true");
        start(&app(t, &[])).unwrap();
    }
}
