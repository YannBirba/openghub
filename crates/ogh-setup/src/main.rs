//! Open G HUB installer (Windows): one `.exe` carrying the program.
//!
//! * `OpenGHUB-setup.exe` installs (or updates) for the current user, no
//!   administrator rights: `%LOCALAPPDATA%\Programs\OpenGHUB`, a Start menu
//!   shortcut, an entry in Settings › Apps (with this installer kept as
//!   `uninstall.exe`), the `openghub://` links (F-DLK-01), then starts
//!   Open G HUB. `/S`: silently, without starting it.
//! * `uninstall.exe --uninstall` (what Settings › Apps runs) removes the
//!   program, shortcut, entry, links and start-with-Windows value. The settings
//!   (`%LOCALAPPDATA%\OpenGHUB`) are kept, and G HUB's are never touched.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod archive;

/// The packed program (see build.rs).
#[cfg_attr(not(windows), allow(dead_code))]
static PAYLOAD: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/payload.bin"));

/// F-DLK-01: per-user registration of the `openghub://` links (removed
/// with the program).
#[cfg_attr(not(windows), allow(dead_code))]
const SCHEME_KEY: &str = r"Software\Classes\openghub";

/// F-DLK-01: `(key, value name, data)` registering the `openghub` URL
/// scheme for `exe` (empty name: the key's default value). Windows starts
/// `exe` with the link as its argument, as for G HUB's `lghubapp`.
#[cfg_attr(not(windows), allow(dead_code))]
fn url_scheme_entries(exe: &str) -> Vec<(String, &'static str, String)> {
    vec![
        (SCHEME_KEY.to_owned(), "", "URL:Open G HUB".to_owned()),
        (SCHEME_KEY.to_owned(), "URL Protocol", String::new()),
        (format!(r"{SCHEME_KEY}\DefaultIcon"), "", format!("\"{exe}\",0")),
        (format!(r"{SCHEME_KEY}\shell\open\command"), "", format!("\"{exe}\" \"%1\"")),
    ]
}

/// What the command line asks for.
#[derive(Debug, PartialEq, Eq)]
enum Action {
    Install { silent: bool },
    Uninstall { silent: bool },
    /// Second stage of the uninstall, run from a temporary copy so that
    /// the installed `uninstall.exe` can be deleted.
    UninstallFrom { dir: String, silent: bool },
}

fn action(args: &[String]) -> Action {
    let silent = args.iter().any(|a| a.eq_ignore_ascii_case("/S") || a == "--silent");
    if let Some(i) = args.iter().position(|a| a == "--uninstall-from") {
        if let Some(dir) = args.get(i + 1) {
            return Action::UninstallFrom { dir: dir.clone(), silent };
        }
    }
    if args.iter().any(|a| a == "--uninstall") {
        Action::Uninstall { silent }
    } else {
        Action::Install { silent }
    }
}

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(windows)]
    {
        win::run(action(&args))
    }
    #[cfg(not(windows))]
    {
        let _ = action(&args);
        eprintln!("ogh-setup installs Open G HUB on Windows; on Linux use the RPM or install-linux.sh");
        std::process::ExitCode::FAILURE
    }
}

#[cfg(windows)]
mod win {
    use std::path::{Path, PathBuf};
    use std::process::{Command, ExitCode};

    use windows::core::{Interface, HSTRING};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegDeleteKeyValueW, RegDeleteTreeW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
        KEY_WRITE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ,
    };
    use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_ICONINFORMATION, MB_OK};

    use super::Action;
    use std::os::windows::process::CommandExt;

    const NAME: &str = "Open G HUB";
    const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\OpenGHUB";
    const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn message(text: &str, error: bool) {
        let (t, c) = (wide(text), wide(NAME));
        let icon = if error { MB_ICONERROR } else { MB_ICONINFORMATION };
        // SAFETY: two NUL-terminated strings living for the call.
        unsafe { MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(), MB_OK | icon) };
    }

    fn install_dir() -> Option<PathBuf> {
        std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Programs").join("OpenGHUB"))
    }

    fn shortcut_path() -> Option<PathBuf> {
        std::env::var_os("APPDATA")
            .map(|d| PathBuf::from(d).join(r"Microsoft\Windows\Start Menu\Programs").join(format!("{NAME}.lnk")))
    }

    /// Stops a running Open G HUB (its files are locked while it runs).
    fn stop_running() {
        let _ = Command::new("taskkill")
            .args(["/F", "/IM", "ogh-ui.exe", "/IM", "ogh-agent.exe"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        std::thread::sleep(std::time::Duration::from_millis(500));
    }

    fn set_string(key: HKEY, name: &str, value: &str) -> bool {
        let (n, v) = (wide(name), wide(value));
        let bytes = u32::try_from(v.len() * 2).unwrap_or(0);
        // SAFETY: valid key; `v` holds `bytes` bytes.
        unsafe { RegSetValueExW(key, n.as_ptr(), 0, REG_SZ, v.as_ptr().cast(), bytes) == ERROR_SUCCESS }
    }

    fn set_dword(key: HKEY, name: &str, value: u32) -> bool {
        let n = wide(name);
        // SAFETY: valid key; 4 bytes of data.
        unsafe { RegSetValueExW(key, n.as_ptr(), 0, REG_DWORD, (&value as *const u32).cast(), 4) == ERROR_SUCCESS }
    }

    /// Creates (or opens) `HKCU\<path>` for writing; the caller closes it.
    fn create_key(path: &str) -> Result<HKEY, String> {
        let path = wide(path);
        let mut key: HKEY = std::ptr::null_mut();
        // SAFETY: out-pointer to a key handle closed by the caller.
        let r = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                path.as_ptr(),
                0,
                std::ptr::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                std::ptr::null(),
                &mut key,
                std::ptr::null_mut(),
            )
        };
        if r == ERROR_SUCCESS { Ok(key) } else { Err(format!("registry error {r}")) }
    }

    /// F-DLK-01: the `openghub://` links open Open G HUB.
    fn register_scheme(dir: &Path) -> Result<(), String> {
        let exe = dir.join("ogh-ui.exe").display().to_string();
        for (path, name, value) in super::url_scheme_entries(&exe) {
            let key = create_key(&path)?;
            let ok = set_string(key, name, &value);
            // SAFETY: the key opened above.
            unsafe { RegCloseKey(key) };
            if !ok {
                return Err("cannot register the openghub:// links".into());
            }
        }
        Ok(())
    }

    /// Settings › Apps entry (per user).
    fn register(dir: &Path, size_kb: u32) -> Result<(), String> {
        let key = create_key(UNINSTALL_KEY)?;
        let uninstall = dir.join("uninstall.exe");
        let ok = set_string(key, "DisplayName", NAME)
            && set_string(key, "DisplayVersion", env!("CARGO_PKG_VERSION"))
            && set_string(key, "Publisher", "Open G HUB")
            && set_string(key, "DisplayIcon", &dir.join("ogh-ui.exe").display().to_string())
            && set_string(key, "InstallLocation", &dir.display().to_string())
            && set_string(key, "UninstallString", &format!("\"{}\" --uninstall", uninstall.display()))
            && set_string(key, "QuietUninstallString", &format!("\"{}\" --uninstall /S", uninstall.display()))
            && set_string(key, "URLInfoAbout", "https://github.com/YannBirba/openghub")
            && set_dword(key, "NoModify", 1)
            && set_dword(key, "NoRepair", 1)
            && set_dword(key, "EstimatedSize", size_kb);
        // SAFETY: the key opened above.
        unsafe { RegCloseKey(key) };
        if ok { Ok(()) } else { Err("cannot write the uninstall entry".into()) }
    }

    fn unregister() {
        let (k, run, v) = (wide(UNINSTALL_KEY), wide(RUN_KEY), wide(NAME));
        let scheme = wide(super::SCHEME_KEY);
        // SAFETY: NUL-terminated paths; missing keys / values are fine.
        unsafe {
            RegDeleteTreeW(HKEY_CURRENT_USER, k.as_ptr());
            RegDeleteTreeW(HKEY_CURRENT_USER, scheme.as_ptr());
            RegDeleteKeyValueW(HKEY_CURRENT_USER, run.as_ptr(), v.as_ptr());
        }
    }

    fn create_shortcut(target: &Path, dir: &Path, at: &Path) -> windows::core::Result<()> {
        // SAFETY: COM calls on this thread, objects released on drop.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(&HSTRING::from(target.as_os_str()))?;
            link.SetWorkingDirectory(&HSTRING::from(dir.as_os_str()))?;
            link.SetDescription(&HSTRING::from("Configure Logitech G gear"))?;
            link.cast::<IPersistFile>()?.Save(&HSTRING::from(at.as_os_str()), true)
        }
    }

    fn install(silent: bool) -> Result<PathBuf, String> {
        let files = super::archive::unpack(super::PAYLOAD).ok_or("damaged installer")?;
        if files.is_empty() {
            return Err("this installer carries no program (built without OGH_SETUP_PAYLOAD)".into());
        }
        let dir = install_dir().ok_or("LOCALAPPDATA is not set")?;
        stop_running();
        let mut total = 0u64;
        for (rel, bytes) in &files {
            let path = dir.join(rel.replace('/', "\\"));
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
            }
            std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
            total += bytes.len() as u64;
        }
        let me = std::env::current_exe().map_err(|e| e.to_string())?;
        let uninstaller = dir.join("uninstall.exe");
        if me != uninstaller {
            std::fs::copy(&me, &uninstaller).map_err(|e| format!("{}: {e}", uninstaller.display()))?;
        }
        if let Some(lnk) = shortcut_path() {
            if let Some(parent) = lnk.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            create_shortcut(&dir.join("ogh-ui.exe"), &dir, &lnk).map_err(|e| format!("shortcut: {e}"))?;
        }
        register(&dir, u32::try_from(total / 1024).unwrap_or(u32::MAX))?;
        register_scheme(&dir)?;
        if !silent {
            let _ = Command::new(dir.join("ogh-ui.exe")).current_dir(&dir).spawn();
        }
        Ok(dir)
    }

    /// Removes everything installed (not the settings).
    fn remove(dir: &Path) -> Result<(), String> {
        stop_running();
        unregister();
        if let Some(lnk) = shortcut_path() {
            let _ = std::fs::remove_file(lnk);
        }
        // The first stage may still be exiting: retry for a few seconds.
        let mut last = String::new();
        for _ in 0..20 {
            match std::fs::remove_dir_all(dir) {
                Ok(()) => return Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
                Err(e) => last = e.to_string(),
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        Err(format!("{}: {last}", dir.display()))
    }

    pub fn run(action: Action) -> ExitCode {
        match action {
            Action::Install { silent } => match install(silent) {
                Ok(dir) => {
                    if !silent {
                        message(&format!("{NAME} is installed in {}.", dir.display()), false);
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    if !silent {
                        message(&format!("Installation failed: {e}"), true);
                    }
                    ExitCode::FAILURE
                }
            },
            Action::Uninstall { silent } => {
                // Run the removal from a temporary copy: Windows keeps a
                // running .exe locked.
                let Some(dir) = install_dir() else { return ExitCode::FAILURE };
                let tmp = std::env::temp_dir().join(format!("ogh-uninstall-{}.exe", std::process::id()));
                let Ok(me) = std::env::current_exe() else { return ExitCode::FAILURE };
                if std::fs::copy(&me, &tmp).is_err() {
                    return ExitCode::FAILURE;
                }
                let mut cmd = Command::new(&tmp);
                cmd.arg("--uninstall-from").arg(&dir);
                if silent {
                    cmd.arg("/S");
                }
                match cmd.spawn() {
                    Ok(_) => ExitCode::SUCCESS,
                    Err(_) => ExitCode::FAILURE,
                }
            }
            Action::UninstallFrom { dir, silent } => {
                let r = remove(Path::new(&dir));
                if !silent {
                    match &r {
                        Ok(()) => message(&format!("{NAME} is removed. Your settings stay in %LOCALAPPDATA%\\OpenGHUB."), false),
                        Err(e) => message(&format!("Removal incomplete: {e}"), true),
                    }
                }
                // This temporary copy deletes itself after exiting.
                if let Ok(me) = std::env::current_exe() {
                    let _ = Command::new("cmd")
                        .args(["/C", "ping -n 3 127.0.0.1 >nul & del /f /q"])
                        .arg(&me)
                        .creation_flags(CREATE_NO_WINDOW)
                        .spawn();
                }
                if r.is_ok() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn command_lines() {
        assert_eq!(action(&args(&[])), Action::Install { silent: false });
        assert_eq!(action(&args(&["/S"])), Action::Install { silent: true });
        assert_eq!(action(&args(&["--uninstall"])), Action::Uninstall { silent: false });
        assert_eq!(action(&args(&["--uninstall", "/s"])), Action::Uninstall { silent: true });
        assert_eq!(
            action(&args(&["--uninstall-from", r"C:\x"])),
            Action::UninstallFrom { dir: r"C:\x".into(), silent: false }
        );
    }

    /// F-DLK-01: the scheme key is a URL protocol whose open command
    /// passes the link to the UI.
    #[test]
    fn url_scheme_registration() {
        let e = url_scheme_entries(r"C:\Open G HUB\ogh-ui.exe");
        assert_eq!(e[0], (r"Software\Classes\openghub".to_owned(), "", "URL:Open G HUB".to_owned()));
        assert_eq!(e[1], (r"Software\Classes\openghub".to_owned(), "URL Protocol", String::new()));
        assert_eq!(e[2].0, r"Software\Classes\openghub\DefaultIcon");
        assert_eq!(
            e[3],
            (
                r"Software\Classes\openghub\shell\open\command".to_owned(),
                "",
                r#""C:\Open G HUB\ogh-ui.exe" "%1""#.to_owned()
            )
        );
    }

    #[test]
    fn archive_round_trip_and_safety() {
        let files = vec![("ogh-ui.exe".to_owned(), vec![1, 2, 3]), ("locales/fr-FR.json".to_owned(), b"{}".to_vec())];
        assert_eq!(archive::unpack(&archive::pack(&files)), Some(files));
        assert_eq!(archive::unpack(&archive::pack(&[])), Some(vec![]));
        for bad in ["../evil.exe", "/abs", r"a\..\b", "C:x", "a//b"] {
            assert_eq!(archive::unpack(&archive::pack(&[(bad.to_owned(), vec![0])])), None, "{bad}");
        }
        assert_eq!(archive::unpack(b"not deflate"), None);
    }
}
