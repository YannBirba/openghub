//! Windows tray icon: `Shell_NotifyIconW` on a message-only window.
//!
//! One thread owns the window and sleeps in `GetMessageW`; it wakes only
//! for tray clicks and for the messages posted by [`WinTray::refresh`] and
//! [`Drop`]. The menu is built from the model each time it opens.

use std::cell::RefCell;
use std::sync::{mpsc, Arc};
use std::thread::JoinHandle;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateBitmap, CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_NOSOUND, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon,
    DestroyMenu, DestroyWindow, DispatchMessageW, FindWindowW, GetCursorPos, GetMessageW,
    GetSystemMetrics, IsIconic, LoadImageW, PostMessageW, PostQuitMessage, RegisterClassW,
    RegisterWindowMessageW, SetForegroundWindow, ShowWindow, TrackPopupMenu, TranslateMessage,
    HICON, HMENU, HWND_MESSAGE, ICONINFO, IMAGE_ICON, MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING,
    MSG, SM_CXSMICON, SW_RESTORE, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_APP,
    WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WNDCLASSW,
};

use super::{icon, TrayItem, TrayModel};
use crate::{InputError, Result};

/// Tray callback (`uCallbackMessage`).
const WM_TRAY: u32 = WM_APP + 1;
/// Posted by [`WinTray::refresh`].
const WM_TRAY_REFRESH: u32 = WM_APP + 2;
/// Posted on drop.
const WM_TRAY_QUIT: u32 = WM_APP + 3;
/// Posted by [`WinTray::notify`]; the text waits in [`PENDING`].
const WM_TRAY_NOTIFY: u32 = WM_APP + 4;

/// Posted by [`WinTray::osd`]; the OSD waits in [`super::win_osd::PENDING`].
const WM_TRAY_OSD: u32 = WM_APP + 5;

/// Notification waiting for the tray thread: `(title, text)`.
static PENDING: std::sync::Mutex<Option<(String, String)>> = std::sync::Mutex::new(None);
const ICON_ID: u32 = 1;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

struct State {
    model: Arc<dyn TrayModel>,
    icon: HICON,
    taskbar_created: u32,
}

thread_local! {
    /// State of the tray thread (only that thread touches the window).
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// The tray thread.
pub(super) struct WinTray {
    hwnd: usize,
    thread: Option<JoinHandle<()>>,
}

impl WinTray {
    pub(super) fn spawn(model: Arc<dyn TrayModel>) -> Result<Self> {
        let (tx, rx) = mpsc::channel::<std::result::Result<usize, String>>();
        let thread = std::thread::Builder::new()
            .name("ogh-tray".into())
            .stack_size(256 * 1024)
            .spawn(move || run(model, &tx))
            .map_err(|e| InputError::Os(format!("cannot start the tray thread: {e}")))?;
        match rx.recv() {
            Ok(Ok(hwnd)) => Ok(Self {
                hwnd,
                thread: Some(thread),
            }),
            Ok(Err(e)) => Err(InputError::Os(e)),
            Err(_) => Err(InputError::Os("tray thread died".into())),
        }
    }

    pub(super) fn refresh(&self) {
        // SAFETY: posting to a window owned by another thread is allowed;
        // a stale handle only makes the call fail.
        unsafe { PostMessageW(self.hwnd as HWND, WM_TRAY_REFRESH, 0, 0) };
    }

    /// Balloon of the icon (Windows 10/11 show it as a notification,
    /// without sound); a newer one replaces a pending one.
    pub(super) fn notify(&self, title: &str, text: &str) {
        *PENDING.lock().unwrap_or_else(|e| e.into_inner()) = Some((title.to_owned(), text.to_owned()));
        // SAFETY: see `refresh`.
        unsafe { PostMessageW(self.hwnd as HWND, WM_TRAY_NOTIFY, 0, 0) };
    }
}

impl WinTray {
    /// On-screen display, drawn by the tray thread (see `win_osd`).
    pub(super) fn osd(&self, headline: &str, caption: &str, duration: std::time::Duration) {
        *super::win_osd::PENDING.lock().unwrap_or_else(|e| e.into_inner()) =
            Some((headline.to_owned(), caption.to_owned(), duration));
        // SAFETY: see `refresh`.
        unsafe { PostMessageW(self.hwnd as HWND, WM_TRAY_OSD, 0, 0) };
    }
}

impl Drop for WinTray {
    fn drop(&mut self) {
        // SAFETY: see `refresh`.
        unsafe { PostMessageW(self.hwnd as HWND, WM_TRAY_QUIT, 0, 0) };
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// See [`super::focus_window`].
pub(super) fn focus_window(title: &str) -> bool {
    let t = wide(title);
    // SAFETY: valid NUL-terminated title; the handle is only used for
    // these calls (a window closing meanwhile makes them fail harmlessly).
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), t.as_ptr());
        if hwnd.is_null() {
            return false;
        }
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        }
        SetForegroundWindow(hwnd) != 0
    }
}

/// Builds the HICON of the glyph at the small-icon size of the display.
/// The application icon embedded in the executable (resource 1, the same
/// one the UI window uses), at the small-icon size; null when absent.
fn exe_icon() -> HICON {
    // SAFETY: plain resource lookup in our own module; the icon is not
    // LR_SHARED, so it is owned (and destroyed) like the generated one.
    unsafe {
        let module = GetModuleHandleW(std::ptr::null());
        let size = GetSystemMetrics(SM_CXSMICON);
        LoadImageW(module, 1 as _, IMAGE_ICON, size, size, 0) as HICON
    }
}

fn make_icon() -> HICON {
    let icon = exe_icon();
    if !icon.is_null() {
        return icon;
    }
    // SAFETY: plain GDI calls on locally owned objects; every bitmap is
    // deleted once the icon (which copies them) is created.
    unsafe {
        let size = GetSystemMetrics(SM_CXSMICON).clamp(16, 64);
        let px = icon::to_bgra_premultiplied(&icon::hexagon_rgba(size as u32));
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size,
            biHeight: -size, // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let color = CreateDIBSection(
            std::ptr::null_mut(),
            &bmi,
            DIB_RGB_COLORS,
            &mut bits,
            std::ptr::null_mut(),
            0,
        );
        if color.is_null() || bits.is_null() {
            return std::ptr::null_mut();
        }
        std::ptr::copy_nonoverlapping(px.as_ptr(), bits.cast::<u8>(), px.len());
        // The alpha channel drives transparency; the mask is ignored but
        // must exist.
        let mask = CreateBitmap(size, size, 1, 1, std::ptr::null());
        let info = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: color,
        };
        let icon = CreateIconIndirect(&info);
        DeleteObject(color);
        DeleteObject(mask);
        icon
    }
}

fn notify_data(hwnd: HWND, icon: HICON, tip: &str) -> NOTIFYICONDATAW {
    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: ICON_ID,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        hIcon: icon,
        ..Default::default()
    };
    for (d, s) in nid.szTip.iter_mut().zip(tip.encode_utf16().take(127)) {
        *d = s;
    }
    nid
}

fn add_icon(hwnd: HWND, st: &State) {
    let nid = notify_data(hwnd, st.icon, &st.model.tooltip());
    // SAFETY: `nid` is a fully initialised NOTIFYICONDATAW.
    if unsafe { Shell_NotifyIconW(NIM_ADD, &nid) } == 0 {
        tracing::warn!("Shell_NotifyIconW(NIM_ADD) failed");
    }
}

fn run(model: Arc<dyn TrayModel>, ready: &mpsc::Sender<std::result::Result<usize, String>>) {
    // SAFETY: standard Win32 window creation on this thread; every pointer
    // passed lives for the duration of the call.
    let hwnd = unsafe {
        let class = wide("OpenGHubTray");
        let hinstance = GetModuleHandleW(std::ptr::null());
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: hinstance,
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
        let title = wide("Open G HUB tray");
        CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null(),
        )
    };
    if hwnd.is_null() {
        let _ = ready.send(Err("cannot create the tray window".into()));
        return;
    }
    let taskbar = wide("TaskbarCreated");
    // SAFETY: valid NUL-terminated string.
    let taskbar_created = unsafe { RegisterWindowMessageW(taskbar.as_ptr()) };
    let st = State {
        model,
        icon: make_icon(),
        taskbar_created,
    };
    add_icon(hwnd, &st);
    STATE.with(|s| *s.borrow_mut() = Some(st));
    let _ = ready.send(Ok(hwnd as usize));

    // SAFETY: classic message loop on the thread owning the window.
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    if let Some(st) = STATE.with(|s| s.borrow_mut().take()) {
        if !st.icon.is_null() {
            // SAFETY: icon created by `make_icon`, no longer used.
            unsafe { DestroyIcon(st.icon) };
        }
    }
}

/// Appends `items` to `menu` (recursively for submenus).
///
/// # Safety
/// `menu` must be a valid menu handle.
unsafe fn fill_menu(menu: HMENU, items: &[TrayItem]) {
    for item in items {
        match item {
            TrayItem::Action { id, label, enabled } => {
                let flags = if *enabled {
                    MF_STRING
                } else {
                    MF_STRING | MF_GRAYED
                };
                AppendMenuW(menu, flags, *id as usize, wide(label).as_ptr());
            }
            TrayItem::Check { id, label, checked } => {
                let flags = if *checked {
                    MF_STRING | MF_CHECKED
                } else {
                    MF_STRING
                };
                AppendMenuW(menu, flags, *id as usize, wide(label).as_ptr());
            }
            TrayItem::Submenu { label, items } => {
                let sub = CreatePopupMenu();
                fill_menu(sub, items);
                let flags = if items.is_empty() {
                    MF_POPUP | MF_GRAYED
                } else {
                    MF_POPUP
                };
                AppendMenuW(menu, flags, sub as usize, wide(label).as_ptr());
            }
            TrayItem::Separator => {
                AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
            }
        }
    }
}

fn show_menu(hwnd: HWND, model: &Arc<dyn TrayModel>) {
    let items = model.menu();
    // SAFETY: the menu is created, shown and destroyed here; the
    // SetForegroundWindow / WM_NULL dance makes the menu close when the
    // user clicks elsewhere (documented TrackPopupMenu behaviour).
    let cmd = unsafe {
        let menu = CreatePopupMenu();
        fill_menu(menu, &items);
        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
            pt.x,
            pt.y,
            0,
            hwnd,
            std::ptr::null(),
        );
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        cmd
    };
    if let Ok(id) = u32::try_from(cmd) {
        if id != 0 {
            model.activate(id);
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // Clone what is needed so the model runs without the RefCell borrowed.
    let snapshot = STATE.with(|s| {
        s.borrow()
            .as_ref()
            .map(|st| (st.model.clone(), st.icon, st.taskbar_created))
    });
    let Some((model, icon, taskbar_created)) = snapshot else {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    };
    match msg {
        WM_TRAY => {
            match lparam as u32 {
                WM_LBUTTONUP => model.primary_click(),
                WM_RBUTTONUP => show_menu(hwnd, &model),
                _ => {}
            }
            0
        }
        WM_TRAY_REFRESH => {
            let nid = notify_data(hwnd, icon, &model.tooltip());
            Shell_NotifyIconW(NIM_MODIFY, &nid);
            0
        }
        WM_TRAY_NOTIFY => {
            if let Some((title, text)) = PENDING.lock().unwrap_or_else(|e| e.into_inner()).take() {
                let mut nid = notify_data(hwnd, icon, &model.tooltip());
                nid.uFlags |= NIF_INFO;
                nid.dwInfoFlags = NIIF_NOSOUND;
                for (d, s) in nid.szInfo.iter_mut().zip(text.encode_utf16().take(255)) {
                    *d = s;
                }
                for (d, s) in nid.szInfoTitle.iter_mut().zip(title.encode_utf16().take(63)) {
                    *d = s;
                }
                Shell_NotifyIconW(NIM_MODIFY, &nid);
            }
            0
        }
        WM_TRAY_OSD => {
            let pending = super::win_osd::PENDING.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some((headline, caption, duration)) = pending {
                super::win_osd::show(&headline, &caption, duration);
            }
            0
        }
        WM_TRAY_QUIT => {
            super::win_osd::destroy();
            let nid = notify_data(hwnd, icon, "");
            Shell_NotifyIconW(NIM_DELETE, &nid);
            DestroyWindow(hwnd);
            PostQuitMessage(0);
            0
        }
        m if m == taskbar_created && taskbar_created != 0 => {
            // Explorer restarted: the icon must be added again.
            STATE.with(|s| {
                if let Some(st) = s.borrow().as_ref() {
                    add_icon(hwnd, st);
                }
            });
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
