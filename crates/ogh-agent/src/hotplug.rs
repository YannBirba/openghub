//! Event-driven HID hotplug notification.
//!
//! The monitor only says "the set of HID devices may have changed"; the
//! agent then re-enumerates. Backends:
//! * Linux: kernel uevents on a `NETLINK_KOBJECT_UEVENT` socket (no udev
//!   dependency), filtered on the `hidraw` subsystem;
//! * Windows: `CM_Register_Notification` on the HID device-interface class
//!   and on video capture devices (webcams);
//! * macOS: `IOHIDManager` matching / removal callbacks on a run-loop thread.
//!
//! When registration fails, [`start`] returns `None` and the agent falls back
//! to slow polling.

use tokio::sync::mpsc::UnboundedSender;

/// Keeps the platform registration alive; dropping it unregisters.
pub(crate) struct HotplugMonitor {
    #[allow(dead_code)]
    inner: imp::Guard,
}

/// Starts watching (must run inside the tokio runtime).
pub(crate) fn start(tx: UnboundedSender<()>) -> Option<HotplugMonitor> {
    match imp::start(tx) {
        Ok(inner) => Some(HotplugMonitor { inner }),
        Err(e) => {
            tracing::warn!("hotplug notifications unavailable ({e}), falling back to polling");
            None
        }
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use std::io;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

    use tokio::io::unix::AsyncFd;
    use tokio::io::Interest;
    use tokio::sync::mpsc::UnboundedSender;
    use tokio::task::JoinHandle;

    pub(super) struct Guard(JoinHandle<()>);

    impl Drop for Guard {
        fn drop(&mut self) {
            self.0.abort();
        }
    }

    fn socket() -> io::Result<OwnedFd> {
        // SAFETY: plain socket(2)/bind(2) calls on a fd we own.
        unsafe {
            let fd = libc::socket(
                libc::AF_NETLINK,
                libc::SOCK_DGRAM | libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK,
                libc::NETLINK_KOBJECT_UEVENT,
            );
            if fd < 0 {
                return Err(io::Error::last_os_error());
            }
            let fd = OwnedFd::from_raw_fd(fd);
            let mut addr: libc::sockaddr_nl = std::mem::zeroed();
            addr.nl_family = libc::AF_NETLINK as libc::sa_family_t;
            addr.nl_groups = 1; // kernel uevent multicast group
            let len = std::mem::size_of::<libc::sockaddr_nl>() as libc::socklen_t;
            if libc::bind(
                fd.as_raw_fd(),
                (&addr as *const libc::sockaddr_nl).cast(),
                len,
            ) < 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(fd)
        }
    }

    /// `true` when a uevent message concerns a hidraw node.
    pub(super) fn is_hidraw_event(msg: &[u8]) -> bool {
        msg.split(|b| *b == 0).any(|kv| kv == b"SUBSYSTEM=hidraw")
    }

    pub(super) fn start(tx: UnboundedSender<()>) -> io::Result<Guard> {
        // SAFETY: the OwnedFd stays open (and owned) for the AsyncFd's life.
        let fd = unsafe { AsyncFd::register_with_interest(socket()?, Interest::READABLE) }
            .map_err(io::Error::from)?;
        let task = tokio::spawn(async move {
            let mut buf = vec![0u8; 8192];
            loop {
                let mut guard = match fd.readable().await {
                    Ok(g) => g,
                    Err(e) => {
                        tracing::warn!("uevent socket failed: {e}");
                        return;
                    }
                };
                let mut relevant = false;
                loop {
                    // SAFETY: `buf` is valid for `buf.len()` bytes.
                    let n = unsafe {
                        libc::recv(
                            fd.get_ref().as_raw_fd(),
                            buf.as_mut_ptr().cast(),
                            buf.len(),
                            0,
                        )
                    };
                    if n < 0 {
                        let e = io::Error::last_os_error();
                        if e.kind() == io::ErrorKind::WouldBlock {
                            guard.clear_ready();
                            break;
                        }
                        tracing::warn!("uevent recv failed: {e}");
                        guard.clear_ready();
                        break;
                    }
                    let n = usize::try_from(n).unwrap_or(0);
                    relevant |= buf.get(..n).is_some_and(is_hidraw_event);
                }
                if relevant && tx.send(()).is_err() {
                    return;
                }
            }
        });
        Ok(Guard(task))
    }
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::io;

    use tokio::sync::mpsc::UnboundedSender;
    use windows_sys::core::GUID;
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        CM_Register_Notification, CM_Unregister_Notification, CM_NOTIFY_ACTION,
        CM_NOTIFY_EVENT_DATA, CM_NOTIFY_FILTER, CM_NOTIFY_FILTER_0, CM_NOTIFY_FILTER_0_0,
        CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE, CR_SUCCESS, HCMNOTIFICATION,
    };

    /// `GUID_DEVINTERFACE_HID` {4D1E55B2-F16F-11CF-88CB-001111000030}.
    const GUID_DEVINTERFACE_HID: GUID = GUID::from_u128(0x4d1e55b2_f16f_11cf_88cb_001111000030);
    /// `KSCATEGORY_CAPTURE` {65E8773D-8F56-11D0-A3B9-00A0C9223196}: video
    /// capture interfaces, i.e. webcams.
    const KSCATEGORY_CAPTURE: GUID = GUID::from_u128(0x65e8773d_8f56_11d0_a3b9_00a0c9223196);

    pub(super) struct Guard {
        handles: Vec<HCMNOTIFICATION>,
        context: *mut UnboundedSender<()>,
    }

    // SAFETY: the handle is only used to unregister; the context is only
    // read by the callback until unregistration completes.
    unsafe impl Send for Guard {}
    unsafe impl Sync for Guard {}

    impl Drop for Guard {
        fn drop(&mut self) {
            // SAFETY: unregistering waits for pending callbacks, after which
            // the context can be freed.
            unsafe {
                for h in &self.handles {
                    CM_Unregister_Notification(*h);
                }
                drop(Box::from_raw(self.context));
            }
        }
    }

    unsafe extern "system" fn callback(
        _h: HCMNOTIFICATION,
        context: *const c_void,
        _action: CM_NOTIFY_ACTION,
        _data: *const CM_NOTIFY_EVENT_DATA,
        _size: u32,
    ) -> u32 {
        // SAFETY: `context` is the sender boxed in `start`, alive until
        // unregistration.
        let tx = unsafe { &*(context as *const UnboundedSender<()>) };
        let _ = tx.send(());
        0
    }

    /// Registers `context` for arrivals / removals of `class` interfaces.
    fn register(class: GUID, context: *const c_void) -> Result<HCMNOTIFICATION, u32> {
        let filter = CM_NOTIFY_FILTER {
            cbSize: std::mem::size_of::<CM_NOTIFY_FILTER>() as u32,
            Flags: 0,
            FilterType: CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE,
            Reserved: 0,
            u: CM_NOTIFY_FILTER_0 {
                DeviceInterface: CM_NOTIFY_FILTER_0_0 { ClassGuid: class },
            },
        };
        let mut handle: HCMNOTIFICATION = std::ptr::null_mut();
        // SAFETY: valid filter, context and out pointer.
        let r = unsafe { CM_Register_Notification(&filter, context, Some(callback), &mut handle) };
        if r == CR_SUCCESS {
            Ok(handle)
        } else {
            Err(r)
        }
    }

    pub(super) fn start(tx: UnboundedSender<()>) -> io::Result<Guard> {
        let context = Box::into_raw(Box::new(tx));
        let hid = match register(GUID_DEVINTERFACE_HID, context as *const c_void) {
            Ok(h) => h,
            Err(r) => {
                // SAFETY: registration failed, the context was never shared.
                unsafe { drop(Box::from_raw(context)) };
                return Err(io::Error::other(format!("CM_Register_Notification: {r}")));
            }
        };
        let mut handles = vec![hid];
        match register(KSCATEGORY_CAPTURE, context as *const c_void) {
            Ok(h) => handles.push(h),
            Err(r) => tracing::warn!("webcam hotplug notifications unavailable: {r}"),
        }
        Ok(Guard { handles, context })
    }
}

#[cfg(target_os = "macos")]
mod imp {
    //! Minimal IOKit / CoreFoundation FFI (no extra crate).
    use std::ffi::c_void;
    use std::io;

    use tokio::sync::mpsc::UnboundedSender;

    type CFTypeRef = *const c_void;
    type CFRunLoopRef = *mut c_void;
    type IOHIDManagerRef = *mut c_void;
    type IOReturn = i32;
    type Callback = extern "C" fn(*mut c_void, IOReturn, *mut c_void, *mut c_void);

    #[link(name = "IOKit", kind = "framework")]
    extern "C" {
        fn IOHIDManagerCreate(allocator: CFTypeRef, options: u32) -> IOHIDManagerRef;
        fn IOHIDManagerSetDeviceMatching(manager: IOHIDManagerRef, matching: CFTypeRef);
        fn IOHIDManagerRegisterDeviceMatchingCallback(
            manager: IOHIDManagerRef,
            callback: Callback,
            context: *mut c_void,
        );
        fn IOHIDManagerRegisterDeviceRemovalCallback(
            manager: IOHIDManagerRef,
            callback: Callback,
            context: *mut c_void,
        );
        fn IOHIDManagerScheduleWithRunLoop(
            manager: IOHIDManagerRef,
            run_loop: CFRunLoopRef,
            mode: CFTypeRef,
        );
        fn IOHIDManagerOpen(manager: IOHIDManagerRef, options: u32) -> IOReturn;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        static kCFRunLoopDefaultMode: CFTypeRef;
        fn CFRunLoopGetCurrent() -> CFRunLoopRef;
        fn CFRunLoopRun();
    }

    /// The run-loop thread lives for the whole process.
    pub(super) struct Guard;

    extern "C" fn changed(context: *mut c_void, _r: IOReturn, _s: *mut c_void, _d: *mut c_void) {
        // SAFETY: `context` is the leaked sender of `start`.
        let tx = unsafe { &*(context as *const UnboundedSender<()>) };
        let _ = tx.send(());
    }

    pub(super) fn start(tx: UnboundedSender<()>) -> io::Result<Guard> {
        let context = Box::into_raw(Box::new(tx)) as usize;
        std::thread::Builder::new()
            .name("ogh-hotplug".into())
            .stack_size(128 * 1024)
            .spawn(move || {
                // SAFETY: IOKit calls on objects created and used on this
                // thread; the context outlives the run loop (leaked).
                unsafe {
                    let mgr = IOHIDManagerCreate(std::ptr::null(), 0);
                    if mgr.is_null() {
                        tracing::warn!("IOHIDManagerCreate failed");
                        return;
                    }
                    IOHIDManagerSetDeviceMatching(mgr, std::ptr::null());
                    let ctx = context as *mut c_void;
                    IOHIDManagerRegisterDeviceMatchingCallback(mgr, changed, ctx);
                    IOHIDManagerRegisterDeviceRemovalCallback(mgr, changed, ctx);
                    IOHIDManagerScheduleWithRunLoop(
                        mgr,
                        CFRunLoopGetCurrent(),
                        kCFRunLoopDefaultMode,
                    );
                    IOHIDManagerOpen(mgr, 0);
                    CFRunLoopRun();
                }
            })?;
        Ok(Guard)
    }
}

#[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
mod imp {
    use tokio::sync::mpsc::UnboundedSender;

    pub(super) struct Guard;

    pub(super) fn start(_tx: UnboundedSender<()>) -> std::io::Result<Guard> {
        Err(std::io::Error::other("no hotplug backend on this OS"))
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    #[test]
    fn hidraw_filter() {
        assert!(super::imp::is_hidraw_event(
            b"add@/devices/x/hidraw/hidraw3\0ACTION=add\0SUBSYSTEM=hidraw\0"
        ));
        assert!(!super::imp::is_hidraw_event(
            b"add@/devices/x\0ACTION=add\0SUBSYSTEM=usb\0"
        ));
    }
}
