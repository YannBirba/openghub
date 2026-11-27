//! macOS backends: CGEvent injection and frontmost-application lookup.
//!
//! Kept deliberately small (raw CoreGraphics FFI + two Objective-C messages)
//! because it is only compiled on macOS CI runners.

use std::ffi::c_void;
use std::path::PathBuf;

use crate::foreground::{ForegroundProcess, ForegroundWatcher};
use crate::keymap::macos_key;
use crate::synth::{InputEvent, InputSynth, MouseButton, WheelAxis};
use crate::{InputError, Result};

type CGEventRef = *mut c_void;
type CGEventSourceRef = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy)]
struct CGPoint {
    x: f64,
    y: f64,
}

const HID_SYSTEM_STATE: i32 = 1; // kCGEventSourceStateHIDSystemState
const HID_EVENT_TAP: u32 = 0; // kCGHIDEventTap
const SCROLL_UNIT_LINE: u32 = 1; // kCGScrollEventUnitLine
const MOUSE_BUTTON_NUMBER_FIELD: u32 = 3; // kCGMouseEventButtonNumber
const LEFT_DOWN: u32 = 1;
/// `kCGEventMouseMoved`.
const MOUSE_MOVED: u32 = 5;
const LEFT_UP: u32 = 2;
const RIGHT_DOWN: u32 = 3;
const RIGHT_UP: u32 = 4;
const OTHER_DOWN: u32 = 25;
const OTHER_UP: u32 = 26;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventSourceCreate(state: i32) -> CGEventSourceRef;
    fn CGEventCreate(source: CGEventSourceRef) -> CGEventRef;
    fn CGEventGetLocation(event: CGEventRef) -> CGPoint;
    fn CGEventCreateKeyboardEvent(source: CGEventSourceRef, key: u16, down: bool) -> CGEventRef;
    fn CGEventCreateMouseEvent(
        source: CGEventSourceRef,
        kind: u32,
        position: CGPoint,
        button: u32,
    ) -> CGEventRef;
    fn CGEventCreateScrollWheelEvent(
        source: CGEventSourceRef,
        units: u32,
        wheel_count: u32,
        wheel1: i32,
        ...
    ) -> CGEventRef;
    fn CGEventSetIntegerValueField(event: CGEventRef, field: u32, value: i64);
    fn CGEventKeyboardSetUnicodeString(event: CGEventRef, length: usize, string: *const u16);
    fn CGEventPost(tap: u32, event: CGEventRef);
    fn CGMainDisplayID() -> u32;
    fn CGDisplayBounds(display: u32) -> CGRect;
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CGRect {
    origin: CGPoint,
    size: CGPoint,
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRelease(cf: *const c_void);
}

/// Injects input with `CGEventPost` (needs the Accessibility permission).
#[derive(Debug)]
pub struct CgEventSynth {
    source: usize,
}

// SAFETY: a CGEventSource may be used from any thread.
unsafe impl Send for CgEventSynth {}

impl CgEventSynth {
    /// Creates the injector.
    pub fn new() -> Self {
        // SAFETY: plain CoreGraphics call; a null source is valid too.
        Self {
            source: unsafe { CGEventSourceCreate(HID_SYSTEM_STATE) } as usize,
        }
    }

    fn src(&self) -> CGEventSourceRef {
        self.source as CGEventSourceRef
    }

    fn post(event: CGEventRef) -> Result<()> {
        if event.is_null() {
            return Err(InputError::Os("CGEvent creation failed".into()));
        }
        // SAFETY: `event` is a valid CGEvent we own.
        unsafe {
            CGEventPost(HID_EVENT_TAP, event);
            CFRelease(event);
        }
        Ok(())
    }

    fn cursor(&self) -> CGPoint {
        // SAFETY: CGEventCreate(NULL-able source) returns an owned event.
        unsafe {
            let e = CGEventCreate(self.src());
            if e.is_null() {
                return CGPoint { x: 0.0, y: 0.0 };
            }
            let p = CGEventGetLocation(e);
            CFRelease(e);
            p
        }
    }
}

impl Default for CgEventSynth {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for CgEventSynth {
    fn drop(&mut self) {
        if self.source != 0 {
            // SAFETY: the source was created by us.
            unsafe { CFRelease(self.src()) };
        }
    }
}

impl InputSynth for CgEventSynth {
    fn send(&mut self, event: InputEvent) -> Result<()> {
        match event {
            InputEvent::Key { usage, down } => {
                let key = macos_key(usage).ok_or(InputError::UnmappedUsage(usage))?;
                // SAFETY: plain CoreGraphics constructor.
                Self::post(unsafe { CGEventCreateKeyboardEvent(self.src(), key, down) })
            }
            InputEvent::Consumer { key, down } => {
                let code = key.macos_key().ok_or_else(|| {
                    InputError::Unsupported(format!("{key:?} has no macOS key code"))
                })?;
                // SAFETY: plain CoreGraphics constructor.
                Self::post(unsafe { CGEventCreateKeyboardEvent(self.src(), code, down) })
            }
            InputEvent::MouseButton { button, down } => {
                let (kind, number) = match (button, down) {
                    (MouseButton::Left, true) => (LEFT_DOWN, 0),
                    (MouseButton::Left, false) => (LEFT_UP, 0),
                    (MouseButton::Right, true) => (RIGHT_DOWN, 1),
                    (MouseButton::Right, false) => (RIGHT_UP, 1),
                    (MouseButton::Middle, d) => (if d { OTHER_DOWN } else { OTHER_UP }, 2),
                    (MouseButton::Back, d) => (if d { OTHER_DOWN } else { OTHER_UP }, 3),
                    (MouseButton::Forward, d) => (if d { OTHER_DOWN } else { OTHER_UP }, 4),
                };
                let pos = self.cursor();
                // SAFETY: plain CoreGraphics calls on an event we own.
                unsafe {
                    let e = CGEventCreateMouseEvent(self.src(), kind, pos, number);
                    if !e.is_null() {
                        CGEventSetIntegerValueField(
                            e,
                            MOUSE_BUTTON_NUMBER_FIELD,
                            i64::from(number),
                        );
                    }
                    Self::post(e)
                }
            }
            InputEvent::Char { ch, down } => {
                let mut units = [0u16; 2];
                let units = ch.encode_utf16(&mut units);
                // SAFETY: plain CoreGraphics calls on an event we own; the
                // string outlives the call.
                unsafe {
                    let e = CGEventCreateKeyboardEvent(self.src(), 0, down);
                    if !e.is_null() {
                        CGEventKeyboardSetUnicodeString(e, units.len(), units.as_ptr());
                    }
                    Self::post(e)
                }
            }
            InputEvent::MouseMove { dx, dy } => {
                let p = self.cursor();
                let to = CGPoint { x: p.x + f64::from(dx), y: p.y + f64::from(dy) };
                // SAFETY: plain CoreGraphics constructor.
                Self::post(unsafe { CGEventCreateMouseEvent(self.src(), MOUSE_MOVED, to, 0) })
            }
            InputEvent::MouseMoveTo { x, y, .. } => {
                // The main display for both variants (other screens are
                // not mapped).
                // SAFETY: plain CoreGraphics queries.
                let b = unsafe { CGDisplayBounds(CGMainDisplayID()) };
                let to = CGPoint {
                    x: b.origin.x + b.size.x * f64::from(x) / 65535.0,
                    y: b.origin.y + b.size.y * f64::from(y) / 65535.0,
                };
                // SAFETY: plain CoreGraphics constructor.
                Self::post(unsafe { CGEventCreateMouseEvent(self.src(), MOUSE_MOVED, to, 0) })
            }
            InputEvent::Wheel { axis, clicks } => {
                // CG wheel 2 is positive to the left.
                let (v, h) = match axis {
                    WheelAxis::Vertical => (clicks, 0),
                    WheelAxis::Horizontal => (0, -clicks),
                };
                // SAFETY: variadic constructor with two wheel values.
                Self::post(unsafe {
                    CGEventCreateScrollWheelEvent(self.src(), SCROLL_UNIT_LINE, 2, v, h)
                })
            }
        }
    }
}

#[link(name = "AppKit", kind = "framework")]
extern "C" {}

/// Frontmost application via `NSWorkspace.sharedWorkspace
/// .frontmostApplication`, executable path via `proc_pidpath`.
#[derive(Debug, Default)]
pub struct MacForegroundWatcher {
    _private: (),
}

impl MacForegroundWatcher {
    /// Creates the watcher.
    pub fn new() -> Self {
        Self::default()
    }
}

fn pid_path(pid: i32) -> Option<PathBuf> {
    let mut buf = vec![0u8; 4096];
    let size = u32::try_from(buf.len()).ok()?;
    // SAFETY: `buf` holds `size` bytes.
    let n = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), size) };
    let n = usize::try_from(n).ok().filter(|n| *n > 0)?;
    buf.truncate(n);
    Some(PathBuf::from(String::from_utf8_lossy(&buf).into_owned()))
}

impl ForegroundWatcher for MacForegroundWatcher {
    fn foreground(&mut self) -> Option<ForegroundProcess> {
        use objc2::runtime::AnyObject;
        use objc2::{class, msg_send};
        objc2::rc::autoreleasepool(|_| {
            // SAFETY: documented NSWorkspace / NSRunningApplication
            // messages; returned objects are autoreleased by the pool.
            let pid: i32 = unsafe {
                let ws: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
                if ws.is_null() {
                    return None;
                }
                let app: *mut AnyObject = msg_send![ws, frontmostApplication];
                if app.is_null() {
                    return None;
                }
                msg_send![app, processIdentifier]
            };
            let exe_path = pid_path(pid)?;
            Some(ForegroundProcess {
                pid: u32::try_from(pid).ok()?,
                exe_path,
            })
        })
    }
}
