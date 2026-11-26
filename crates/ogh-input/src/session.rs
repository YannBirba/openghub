//! End of the user session (log off, shutdown, restart).
//!
//! Windows ends the processes of a closing session without a console
//! signal; only top-level windows are told (`WM_QUERYENDSESSION` /
//! `WM_ENDSESSION`, which message-only windows such as the tray's never
//! get). [`on_session_end`] keeps one hidden top-level window for that and
//! runs the callback before answering, so the caller can save its state.
//! Linux and macOS send SIGTERM instead: nothing to do here.

/// Runs `f` (on a dedicated thread, which waits for it) when the session
/// ends. Windows only; a no-op elsewhere.
#[allow(unused_variables)]
pub fn on_session_end(f: impl Fn() + Send + 'static) -> std::io::Result<()> {
    #[cfg(windows)]
    return windows::spawn(Box::new(f));
    #[cfg(not(windows))]
    Ok(())
}

#[cfg(windows)]
mod windows {
    use std::cell::RefCell;

    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW, TranslateMessage, MSG,
        WM_ENDSESSION, WM_QUERYENDSESSION, WNDCLASSW, WS_POPUP,
    };

    type Callback = Box<dyn Fn() + Send>;

    thread_local! {
        static CALLBACK: RefCell<Option<Callback>> = const { RefCell::new(None) };
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match msg {
            // Agree: nothing to ask the user.
            WM_QUERYENDSESSION => 1,
            WM_ENDSESSION => {
                if wparam != 0 {
                    CALLBACK.with(|c| {
                        if let Some(f) = c.borrow().as_ref() {
                            f();
                        }
                    });
                }
                0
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
                        tracing::warn!("no session-end window: {}", std::io::Error::last_os_error());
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
