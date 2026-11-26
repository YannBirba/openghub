//! Session and power events: end of the user session (log off, shutdown,
//! restart), system sleep and resume.
//!
//! * Windows ends the processes of a closing session without a console
//!   signal and announces sleep / resume only to top-level windows
//!   (`WM_QUERYENDSESSION` / `WM_ENDSESSION`, `WM_POWERBROADCAST`), which
//!   message-only windows such as the tray's never get. [`watch`] keeps one
//!   hidden top-level window for them.
//! * Linux: systemd-logind's `PrepareForSleep(bool)` D-Bus signal (true
//!   before sleep, false after resume), with the `tray` feature (zbus).
//!   The end of the session is SIGTERM there (handled by the agent).
//!
//! The callback runs on a dedicated thread, which waits for it (the system
//! goes on once it returns: save state there).

/// What happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionEvent {
    /// The session is ending (Windows).
    End,
    /// The system is about to sleep.
    Suspend,
    /// The system woke up.
    Resume,
}

/// Runs `f` on session and power events (see the module docs).
#[allow(unused_variables)]
pub fn watch(f: impl Fn(SessionEvent) + Send + Sync + 'static) -> std::io::Result<()> {
    #[cfg(windows)]
    return windows::spawn(Box::new(f));
    #[cfg(all(target_os = "linux", feature = "tray"))]
    return logind::spawn(Box::new(f));
    #[cfg(not(any(windows, all(target_os = "linux", feature = "tray"))))]
    Ok(())
}

/// Runs `f` when the session ends (Windows only; a no-op elsewhere).
pub fn on_session_end(f: impl Fn() + Send + Sync + 'static) -> std::io::Result<()> {
    watch(move |e| {
        if e == SessionEvent::End {
            f();
        }
    })
}

#[cfg(windows)]
mod windows {
    use std::cell::RefCell;

    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW, TranslateMessage, MSG,
        PBT_APMRESUMEAUTOMATIC, PBT_APMSUSPEND, WM_ENDSESSION, WM_POWERBROADCAST, WM_QUERYENDSESSION, WNDCLASSW,
        WS_POPUP,
    };

    use super::SessionEvent;

    type Callback = Box<dyn Fn(SessionEvent) + Send + Sync>;

    thread_local! {
        static CALLBACK: RefCell<Option<Callback>> = const { RefCell::new(None) };
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn fire(e: SessionEvent) {
        CALLBACK.with(|c| {
            if let Some(f) = c.borrow().as_ref() {
                f(e);
            }
        });
    }

    unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match msg {
            // Agree: nothing to ask the user.
            WM_QUERYENDSESSION => 1,
            WM_ENDSESSION => {
                if wparam != 0 {
                    fire(SessionEvent::End);
                }
                0
            }
            WM_POWERBROADCAST => {
                match u32::try_from(wparam).unwrap_or(0) {
                    PBT_APMSUSPEND => fire(SessionEvent::Suspend),
                    PBT_APMRESUMEAUTOMATIC => fire(SessionEvent::Resume),
                    _ => {}
                }
                1
            }
            // SAFETY: default handling of every other message.
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }

    pub(super) fn spawn(f: Callback) -> std::io::Result<()> {
        std::thread::Builder::new()
            .name("ogh-session".into())
            .stack_size(64 * 1024)
            .spawn(move || {
                CALLBACK.with(|c| *c.borrow_mut() = Some(f));
                // SAFETY: Win32 window creation and message loop on this
                // thread; every pointer passed lives for the call.
                unsafe {
                    let class = wide("OpenGHubSession");
                    let hinstance = GetModuleHandleW(std::ptr::null());
                    let wc = WNDCLASSW {
                        lpfnWndProc: Some(wndproc),
                        hInstance: hinstance,
                        lpszClassName: class.as_ptr(),
                        ..std::mem::zeroed()
                    };
                    RegisterClassW(&wc);
                    let title = wide("Open G HUB session");
                    // Top-level (not message-only) and never shown.
                    let hwnd = CreateWindowExW(
                        0,
                        class.as_ptr(),
                        title.as_ptr(),
                        WS_POPUP,
                        0,
                        0,
                        0,
                        0,
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        hinstance,
                        std::ptr::null(),
                    );
                    if hwnd.is_null() {
                        tracing::warn!("no session window: {}", std::io::Error::last_os_error());
                        return;
                    }
                    let mut msg: MSG = std::mem::zeroed();
                    while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
            })
            .map(|_| ())
    }
}

#[cfg(all(target_os = "linux", feature = "tray"))]
mod logind {
    use super::SessionEvent;

    type Callback = Box<dyn Fn(SessionEvent) + Send + Sync>;

    /// The event of a `PrepareForSleep(start)` signal.
    pub(crate) fn event(start: bool) -> SessionEvent {
        if start { SessionEvent::Suspend } else { SessionEvent::Resume }
    }

    async fn listen(f: &Callback) -> zbus::Result<()> {
        use futures_lite::StreamExt;
        let conn = zbus::Connection::system().await?;
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender("org.freedesktop.login1")?
            .interface("org.freedesktop.login1.Manager")?
            .member("PrepareForSleep")?
            .build();
        let mut stream = zbus::MessageStream::for_match_rule(rule, &conn, None).await?;
        while let Some(msg) = stream.next().await {
            if let Ok(start) = msg?.body().deserialize::<bool>() {
                f(event(start));
            }
        }
        Ok(())
    }

    pub(super) fn spawn(f: Callback) -> std::io::Result<()> {
        std::thread::Builder::new()
            .name("ogh-session".into())
            .stack_size(256 * 1024)
            .spawn(move || {
                let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                    Ok(rt) => rt,
                    Err(e) => return tracing::warn!("no sleep watching: {e}"),
                };
                if let Err(e) = rt.block_on(listen(&f)) {
                    tracing::info!("no sleep watching (systemd-logind): {e}");
                }
            })
            .map(|_| ())
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn prepare_for_sleep() {
            assert_eq!(super::event(true), super::SessionEvent::Suspend);
            assert_eq!(super::event(false), super::SessionEvent::Resume);
        }
    }
}
