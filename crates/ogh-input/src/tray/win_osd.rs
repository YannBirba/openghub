//! Windows on-screen display (F-NOT-09): a small layered, topmost,
//! click-through popup painted with GDI, owned by the tray thread (its
//! `GetMessageW` loop serves it). Created on first use, hidden between
//! displays; a timer runs only while it shows (see [`super::osd`]).

use std::cell::RefCell;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateRoundRectRgn, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint,
    FillRect, GetDC, GetDeviceCaps, GetTextExtentPoint32W, InvalidateRect, ReleaseDC, SelectObject,
    SetBkMode, SetTextColor, SetWindowRgn, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
    DEFAULT_PITCH, DT_CENTER, DT_END_ELLIPSIS, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, FW_NORMAL, FW_SEMIBOLD, HBRUSH,
    HDC, HFONT, LOGPIXELSY, OUT_DEFAULT_PRECIS, PAINTSTRUCT, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, KillTimer, RegisterClassW,
    SetLayeredWindowAttributes, SetTimer, SetWindowPos, ShowWindow, SystemParametersInfoW,
    HWND_TOPMOST, LWA_ALPHA, SPI_GETWORKAREA, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, WM_ERASEBKGND,
    WM_NCHITTEST, WM_PAINT, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use super::osd::{alpha_at, next_tick, place};

/// OSD waiting for the tray thread: `(headline, caption, duration)`.
pub(super) static PENDING: Mutex<Option<(String, String, Duration)>> = Mutex::new(None);

const TIMER_ID: usize = 1;
/// `HTTRANSPARENT`: hit tests fall through to the window below.
const HT_TRANSPARENT: LRESULT = -1;
/// Background and text colours (`0x00BBGGRR`).
const BACKGROUND: u32 = 0x0020_1c1c;
const HEADLINE: u32 = 0x00ff_ffff;
const CAPTION: u32 = 0x00c8_c8c8;

struct Osd {
    hwnd: HWND,
    big: HFONT,
    small: HFONT,
    brush: HBRUSH,
    /// Pixels per 96-dpi pixel.
    scale: f32,
    headline: Vec<u16>,
    caption: Vec<u16>,
    headline_rect: RECT,
    caption_rect: RECT,
    /// Window size.
    size: (i32, i32),
    start: Instant,
    duration: Duration,
}

thread_local! {
    /// The OSD of the tray thread (only that thread touches it).
    static OSD: RefCell<Option<Osd>> = const { RefCell::new(None) };
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn px(scale: f32, v: f32) -> i32 {
    (v * scale).round() as i32
}

/// Font of `height` 96-dpi pixels.
///
/// # Safety
/// Plain GDI call; the caller deletes the font.
unsafe fn font(scale: f32, height: f32, weight: u32) -> HFONT {
    let face = wide("Segoe UI");
    CreateFontW(
        -px(scale, height),
        0,
        0,
        0,
        weight as i32,
        0,
        0,
        0,
        u32::from(DEFAULT_CHARSET),
        u32::from(OUT_DEFAULT_PRECIS),
        u32::from(CLIP_DEFAULT_PRECIS),
        u32::from(CLEARTYPE_QUALITY),
        u32::from(DEFAULT_PITCH),
        face.as_ptr(),
    )
}

/// Creates the (hidden) OSD window and its GDI objects.
fn create() -> Option<Osd> {
    // SAFETY: standard Win32 window creation on the tray thread; every
    // pointer passed lives for the duration of the call.
    unsafe {
        let class = wide("OpenGHubOsd");
        let hinstance = GetModuleHandleW(std::ptr::null());
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: hinstance,
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        // Fails harmlessly when already registered.
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class.as_ptr(),
            class.as_ptr(),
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
            tracing::warn!("cannot create the OSD window");
            return None;
        }
        let screen = GetDC(std::ptr::null_mut());
        let dpi = GetDeviceCaps(screen, LOGPIXELSY as i32);
        ReleaseDC(std::ptr::null_mut(), screen);
        let scale = if dpi > 0 { dpi as f32 / 96.0 } else { 1.0 };
        Some(Osd {
            hwnd,
            big: font(scale, 34.0, FW_SEMIBOLD),
            small: font(scale, 15.0, FW_NORMAL),
            brush: CreateSolidBrush(BACKGROUND),
            scale,
            headline: Vec::new(),
            caption: Vec::new(),
            headline_rect: RECT { left: 0, top: 0, right: 0, bottom: 0 },
            caption_rect: RECT { left: 0, top: 0, right: 0, bottom: 0 },
            size: (0, 0),
            start: Instant::now(),
            duration: Duration::ZERO,
        })
    }
}

/// Size of `text` in `font`.
///
/// # Safety
/// `dc` must be a valid device context.
unsafe fn measure(dc: HDC, font: HFONT, text: &[u16]) -> SIZE {
    let old = SelectObject(dc, font);
    let mut size = SIZE { cx: 0, cy: 0 };
    GetTextExtentPoint32W(dc, text.as_ptr(), text.len() as i32, &mut size);
    SelectObject(dc, old);
    size
}

/// Shows (or replaces) the OSD. Tray thread only.
pub(super) fn show(headline: &str, caption: &str, duration: Duration) {
    let placed = OSD.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.is_none() {
            *slot = create();
        }
        let osd = slot.as_mut()?;
        osd.headline = headline.encode_utf16().collect();
        osd.caption = caption.encode_utf16().collect();
        osd.start = Instant::now();
        osd.duration = duration;
        let s = osd.scale;
        // SAFETY: screen DC released below; SPI_GETWORKAREA fills a RECT.
        let (head, cap, work) = unsafe {
            let dc = GetDC(std::ptr::null_mut());
            let head = measure(dc, osd.big, &osd.headline);
            let cap = measure(dc, osd.small, &osd.caption);
            ReleaseDC(std::ptr::null_mut(), dc);
            let mut work = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
            SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut work).cast(), 0);
            (head, cap, work)
        };
        let (pad_x, pad_y, gap) = (px(s, 28.0), px(s, 16.0), px(s, 2.0));
        let max_w = (work.right - work.left - 2 * pad_x).max(px(s, 200.0));
        let w = (head.cx.max(cap.cx) + 2 * pad_x).clamp(px(s, 220.0), max_w);
        let cap_h = if osd.caption.is_empty() { 0 } else { cap.cy + gap };
        let h = pad_y + head.cy + cap_h + pad_y;
        osd.headline_rect = RECT { left: 0, top: pad_y, right: w, bottom: pad_y + head.cy };
        osd.caption_rect = RECT { left: pad_x / 2, top: pad_y + head.cy + gap, right: w - pad_x / 2, bottom: h - pad_y };
        osd.size = (w, h);
        let (x, y) = place((work.left, work.top, work.right, work.bottom), (w, h), px(s, 72.0));
        Some((osd.hwnd, x, y, w, h, px(s, 14.0)))
    });
    let Some((hwnd, x, y, w, h, radius)) = placed else { return };
    // SAFETY: window owned by this thread; the region is handed over to
    // the system by SetWindowRgn.
    unsafe {
        SetLayeredWindowAttributes(hwnd, 0, 0, LWA_ALPHA);
        SetWindowRgn(hwnd, CreateRoundRectRgn(0, 0, w + 1, h + 1, radius, radius), 0);
        SetWindowPos(hwnd, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        InvalidateRect(hwnd, std::ptr::null(), 0);
        SetTimer(hwnd, TIMER_ID, super::osd::FRAME.as_millis() as u32, None);
    }
}

/// Destroys the OSD window and its GDI objects (tray thread ending).
pub(super) fn destroy() {
    if let Some(osd) = OSD.with(|s| s.borrow_mut().take()) {
        // SAFETY: objects created by `create`, no longer used.
        unsafe {
            KillTimer(osd.hwnd, TIMER_ID);
            DestroyWindow(osd.hwnd);
            DeleteObject(osd.big);
            DeleteObject(osd.small);
            DeleteObject(osd.brush);
        }
    }
}

/// Opacity step: next opacity and delay, or hide.
fn tick(hwnd: HWND) {
    let step = OSD.with(|s| {
        let s = s.try_borrow().ok()?;
        let osd = s.as_ref()?;
        let elapsed = osd.start.elapsed();
        Some((alpha_at(elapsed, osd.duration), next_tick(elapsed, osd.duration)))
    });
    let Some((alpha, next)) = step else { return };
    // SAFETY: window owned by this thread.
    unsafe {
        match alpha {
            Some(a) => {
                SetLayeredWindowAttributes(hwnd, 0, a, LWA_ALPHA);
                SetTimer(hwnd, TIMER_ID, next.as_millis().min(u128::from(u32::MAX)) as u32, None);
            }
            None => {
                KillTimer(hwnd, TIMER_ID);
                ShowWindow(hwnd, SW_HIDE);
            }
        }
    }
}

/// # Safety
/// `hwnd` must be the OSD window, painted by its own thread.
unsafe fn paint(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let dc = BeginPaint(hwnd, &mut ps);
    OSD.with(|s| {
        let Ok(s) = s.try_borrow() else { return };
        let Some(osd) = s.as_ref() else { return };
        let client = RECT { left: 0, top: 0, right: osd.size.0, bottom: osd.size.1 };
        FillRect(dc, &client, osd.brush);
        SetBkMode(dc, TRANSPARENT as i32);
        let old = SelectObject(dc, osd.big);
        SetTextColor(dc, HEADLINE);
        let mut r = osd.headline_rect;
        let flags = DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX;
        DrawTextW(dc, osd.headline.as_ptr(), osd.headline.len() as i32, &mut r, flags);
        if !osd.caption.is_empty() {
            SelectObject(dc, osd.small);
            SetTextColor(dc, CAPTION);
            let mut r = osd.caption_rect;
            DrawTextW(dc, osd.caption.as_ptr(), osd.caption.len() as i32, &mut r, flags | DT_END_ELLIPSIS);
        }
        SelectObject(dc, old);
    });
    EndPaint(hwnd, &ps);
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER if wparam == TIMER_ID => {
            tick(hwnd);
            0
        }
        WM_PAINT => {
            paint(hwnd);
            0
        }
        // Painted entirely in WM_PAINT.
        WM_ERASEBKGND => 1,
        WM_NCHITTEST => HT_TRANSPARENT,
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
