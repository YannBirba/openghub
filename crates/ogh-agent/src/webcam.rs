//! Logitech webcams (UVC): discovery and image controls.
//!
//! Webcams do not speak HID++; they are standard USB Video Class devices.
//! On Windows they are found through DirectShow's video input category
//! (`ICreateDevEnum`), and their controls are the UVC Processing Unit /
//! Camera Terminal controls exposed by `IAMVideoProcAmp` and
//! `IAMCameraControl` (brightness, contrast, saturation, sharpness, white
//! balance, gain, zoom, focus, exposure, with automatic modes where the
//! camera has them). Other platforms report no webcam yet.
//!
//! COM calls are blocking: callers run them on a blocking thread.

use serde::{Deserialize, Serialize};

/// Logitech's USB vendor id.
pub const LOGITECH_VID: u16 = 0x046D;

/// A webcam found on the system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CameraInfo {
    /// OS device path (stable while plugged in).
    pub path: String,
    /// USB product id.
    pub pid: u16,
    /// Name given by the driver ("Logitech StreamCam").
    pub name: String,
    /// USB serial number (`ABCD0001`), empty when the device has none.
    pub serial: String,
}

/// One control of a webcam.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Control {
    /// `brightness`, `contrast`, `saturation`, `sharpness`, `whiteBalance`,
    /// `gain`, `backlightCompensation`, `zoom`, `focus`, `exposure`.
    pub name: String,
    pub min: i32,
    pub max: i32,
    pub step: i32,
    pub default: i32,
    pub value: i32,
    /// The camera can run this control automatically.
    pub auto_supported: bool,
    /// The control currently runs automatically.
    pub auto: bool,
}

/// `{ "controls": [...] }` of `GET /webcam/<id>/controls`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Controls {
    pub controls: Vec<Control>,
}

/// `SET /webcam/<id>/controls`: one control to change. `value` is ignored
/// when `auto` is `true`; `auto: None` keeps the mode, i.e. a value sets
/// manual mode.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SetControl {
    pub name: String,
    pub value: i32,
    pub auto: Option<bool>,
}

/// `vid_046d&pid_0893` in a device path → `(0x046D, 0x0893)`.
pub fn usb_ids(path: &str) -> Option<(u16, u16)> {
    let lower = path.to_ascii_lowercase();
    let hex = |tag: &str| {
        let at = lower.find(tag)? + tag.len();
        u16::from_str_radix(lower.get(at..at + 4)?, 16).ok()
    };
    Some((hex("vid_")?, hex("pid_")?))
}

/// Model id, slot prefix and display name of a Logitech webcam product id.
/// Unknown models get a generic entry named after the driver.
pub fn model(pid: u16) -> Option<(&'static str, &'static str)> {
    Some(match pid {
        0x0893 => ("streamcam", "StreamCam"),
        0x082D => ("c920", "HD Pro Webcam C920"),
        0x085C => ("c922", "C922 Pro Stream Webcam"),
        0x0892 | 0x08E5 => ("c920s", "C920 HD Pro Webcam"),
        0x085E => ("brio", "BRIO 4K"),
        0x0946 => ("brio_500", "Brio 500"),
        0x0943 => ("brio_300", "Brio 300"),
        0x0919 => ("brio_100", "Brio 100"),
        _ => return None,
    })
}

/// Serial of a USB device instance id (`USB\VID_046D&PID_0893\ABCD0001`):
/// its last segment, unless Windows generated it (contains `&`).
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
pub fn serial_from_instance_id(id: &str) -> Option<String> {
    let last = id.rsplit('\\').next()?;
    (!last.is_empty() && !last.contains('&') && id.to_ascii_uppercase().starts_with("USB\\"))
        .then(|| last.to_owned())
}

/// Logitech webcams currently connected.
pub fn enumerate() -> Vec<CameraInfo> {
    match imp::enumerate() {
        Ok(list) => list
            .into_iter()
            .filter(|c| usb_ids(&c.path).is_some_and(|(vid, _)| vid == LOGITECH_VID))
            .collect(),
        Err(e) => {
            tracing::debug!("webcam enumeration failed: {e}");
            Vec::new()
        }
    }
}

/// Controls of the webcam at `path`.
pub fn read_controls(path: &str) -> Result<Vec<Control>, String> {
    imp::read_controls(path)
}

/// Changes one control of the webcam at `path`.
pub fn set_control(path: &str, set: &SetControl) -> Result<(), String> {
    imp::set_control(path, set)
}

/// `(name, interface, property id)`: `true` = `IAMCameraControl`.
#[cfg_attr(not(windows), allow(dead_code))]
const CONTROLS: &[(&str, bool, i32)] = &[
    ("brightness", false, 0),
    ("contrast", false, 1),
    ("saturation", false, 3),
    ("sharpness", false, 4),
    ("whiteBalance", false, 7),
    ("backlightCompensation", false, 8),
    ("gain", false, 9),
    ("zoom", true, 3),
    ("exposure", true, 4),
    ("focus", true, 6),
];

#[cfg(windows)]
mod imp {
    use windows::core::{Interface, GUID, PCWSTR};
    use windows::Win32::Media::DirectShow::{IAMCameraControl, IAMVideoProcAmp, ICreateDevEnum};
    use windows::Win32::System::Com::StructuredStorage::IPropertyBag;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, IMoniker, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
    };
    use windows::Win32::System::Variant::{VariantClear, VARIANT, VT_BSTR};

    use super::{CameraInfo, Control, SetControl, CONTROLS};

    const CLSID_SYSTEM_DEVICE_ENUM: GUID = GUID::from_u128(0x62be5d10_60eb_11d0_bd3b_00a0c911ce86);
    const CLSID_VIDEO_INPUT_DEVICE_CATEGORY: GUID =
        GUID::from_u128(0x860bb310_5d01_11d0_bd3b_00a0c911ce86);
    /// `*_Flags_Auto` / `*_Flags_Manual` (same values for both interfaces).
    const FLAG_AUTO: i32 = 1;
    const FLAG_MANUAL: i32 = 2;

    fn err(e: windows::core::Error) -> String {
        e.message()
    }

    /// COM for this thread (multithreaded apartment; repeated calls are
    /// harmless, `S_FALSE` / `RPC_E_CHANGED_MODE` are fine for our use).
    fn com() {
        // SAFETY: plain COM initialisation of the calling thread.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    }

    fn read_string(bag: &IPropertyBag, name: &str) -> Option<String> {
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        let mut var = VARIANT::default();
        // SAFETY: VARIANT read from the property bag, its BSTR copied out,
        // then cleared.
        unsafe {
            bag.Read(PCWSTR(wide.as_ptr()), &mut var, None).ok()?;
            let inner = &var.Anonymous.Anonymous;
            let out = (inner.vt == VT_BSTR).then(|| inner.Anonymous.bstrVal.to_string());
            let _ = VariantClear(&mut var);
            out
        }
    }

    /// Every video input moniker with its device path and friendly name.
    fn monikers() -> Result<Vec<(IMoniker, String, String)>, String> {
        com();
        // SAFETY: standard DirectShow device enumeration.
        unsafe {
            let devenum: ICreateDevEnum =
                CoCreateInstance(&CLSID_SYSTEM_DEVICE_ENUM, None, CLSCTX_INPROC_SERVER).map_err(err)?;
            let mut list = None;
            devenum
                .CreateClassEnumerator(&CLSID_VIDEO_INPUT_DEVICE_CATEGORY, &mut list, 0)
                .map_err(err)?;
            let Some(list) = list else {
                return Ok(Vec::new()); // S_FALSE: no video device
            };
            let mut out = Vec::new();
            loop {
                let mut one = [None];
                let mut fetched = 0u32;
                let _ = list.Next(&mut one, Some(&mut fetched));
                let Some(moniker) = one[0].take().filter(|_| fetched == 1) else {
                    break;
                };
                let Ok(bag) = moniker.BindToStorage::<_, _, IPropertyBag>(None, None) else {
                    continue;
                };
                let path = read_string(&bag, "DevicePath").unwrap_or_default();
                let name = read_string(&bag, "FriendlyName").unwrap_or_default();
                if !path.is_empty() {
                    out.push((moniker, path, name));
                }
            }
            Ok(out)
        }
    }

    pub fn enumerate() -> Result<Vec<CameraInfo>, String> {
        Ok(monikers()?
            .into_iter()
            .filter_map(|(_, path, name)| {
                let (_, pid) = super::usb_ids(&path)?;
                let serial = usb_serial(&path).unwrap_or_default();
                Some(CameraInfo { path, pid, name, serial })
            })
            .collect())
    }

    /// USB serial number of the device owning interface `path`: the last
    /// segment of its parent's instance id (`USB\VID_046D&PID_0893\ABCD0001`).
    /// Generated instance ids (`7&2bb2…`, no serial) give `None`.
    fn usb_serial(path: &str) -> Option<String> {
        use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
            CM_Get_Device_IDW, CM_Get_Parent, CM_Locate_DevNodeW, CR_SUCCESS,
        };
        // \\?\usb#vid_046d&pid_0893&mi_00#7&2bb2a9b1&0&0000#{guid}\global
        let inner = path.trim_start_matches(r"\\?\");
        let parts: Vec<&str> = inner.split('#').collect();
        if parts.len() < 3 {
            return None;
        }
        let instance = format!("{}\\{}\\{}", parts[0], parts[1], parts[2]);
        let wide: Vec<u16> = instance.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: configuration-manager queries with valid buffers.
        unsafe {
            let mut node = 0u32;
            if CM_Locate_DevNodeW(&mut node, wide.as_ptr(), 0) != CR_SUCCESS {
                return None;
            }
            let mut parent = 0u32;
            if CM_Get_Parent(&mut parent, node, 0) != CR_SUCCESS {
                return None;
            }
            let mut buf = [0u16; 256];
            if CM_Get_Device_IDW(parent, buf.as_mut_ptr(), buf.len() as u32, 0) != CR_SUCCESS {
                return None;
            }
            let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
            let id = String::from_utf16_lossy(&buf[..len]);
            super::serial_from_instance_id(&id)
        }
    }

    /// The two control interfaces of the camera at `path`.
    fn open(path: &str) -> Result<(Option<IAMVideoProcAmp>, Option<IAMCameraControl>), String> {
        let (moniker, _, _) = monikers()?
            .into_iter()
            .find(|(_, p, _)| p.eq_ignore_ascii_case(path))
            .ok_or_else(|| "webcam not connected".to_string())?;
        // SAFETY: binds the capture filter, then queries its interfaces.
        unsafe {
            let amp: windows::core::Result<IAMVideoProcAmp> = moniker.BindToObject(None, None);
            let amp = amp.ok();
            let cam = match &amp {
                Some(a) => a.cast::<IAMCameraControl>().ok(),
                None => moniker.BindToObject::<_, _, IAMCameraControl>(None, None).ok(),
            };
            Ok((amp, cam))
        }
    }

    pub fn read_controls(path: &str) -> Result<Vec<Control>, String> {
        let (amp, cam) = open(path)?;
        let mut out = Vec::new();
        for (name, camera, prop) in CONTROLS {
            let (mut min, mut max, mut step, mut default, mut caps) = (0, 0, 0, 0, 0);
            let (mut value, mut flags) = (0, 0);
            // SAFETY: plain out-parameter calls on live interfaces.
            let ok = unsafe {
                match (camera, &amp, &cam) {
                    (false, Some(a), _) => a
                        .GetRange(*prop, &mut min, &mut max, &mut step, &mut default, &mut caps)
                        .and_then(|()| a.Get(*prop, &mut value, &mut flags))
                        .is_ok(),
                    (true, _, Some(c)) => c
                        .GetRange(*prop, &mut min, &mut max, &mut step, &mut default, &mut caps)
                        .and_then(|()| c.Get(*prop, &mut value, &mut flags))
                        .is_ok(),
                    _ => false,
                }
            };
            if ok && max > min {
                out.push(Control {
                    name: (*name).into(),
                    min,
                    max,
                    step: step.max(1),
                    default,
                    value,
                    auto_supported: caps & FLAG_AUTO != 0,
                    auto: flags & FLAG_AUTO != 0,
                });
            }
        }
        Ok(out)
    }

    pub fn set_control(path: &str, set: &SetControl) -> Result<(), String> {
        let &(_, camera, prop) = CONTROLS
            .iter()
            .find(|(n, _, _)| *n == set.name)
            .ok_or_else(|| format!("unknown control '{}'", set.name))?;
        let (amp, cam) = open(path)?;
        let flags = if set.auto == Some(true) { FLAG_AUTO } else { FLAG_MANUAL };
        // SAFETY: plain calls on live interfaces; the value is clamped to
        // the reported range.
        unsafe {
            match (camera, &amp, &cam) {
                (false, Some(a), _) => {
                    let (mut min, mut max, mut step, mut def, mut caps) = (0, 0, 0, 0, 0);
                    a.GetRange(prop, &mut min, &mut max, &mut step, &mut def, &mut caps).map_err(err)?;
                    a.Set(prop, set.value.clamp(min, max), flags).map_err(err)
                }
                (true, _, Some(c)) => {
                    let (mut min, mut max, mut step, mut def, mut caps) = (0, 0, 0, 0, 0);
                    c.GetRange(prop, &mut min, &mut max, &mut step, &mut def, &mut caps).map_err(err)?;
                    c.Set(prop, set.value.clamp(min, max), flags).map_err(err)
                }
                _ => Err(format!("control '{}' not available", set.name)),
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::{CameraInfo, Control, SetControl};

    pub fn enumerate() -> Result<Vec<CameraInfo>, String> {
        Ok(Vec::new())
    }

    pub fn read_controls(_path: &str) -> Result<Vec<Control>, String> {
        Err("webcam controls are only implemented on Windows".into())
    }

    pub fn set_control(_path: &str, _set: &SetControl) -> Result<(), String> {
        Err("webcam controls are only implemented on Windows".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_from_device_paths() {
        let p = r"\\?\usb#vid_046d&pid_0893&mi_00#7&2bb2a9b1&0&0000#{65e8773d-8f56-11d0-a3b9-00a0c9223196}\global";
        assert_eq!(usb_ids(p), Some((0x046D, 0x0893)));
        assert_eq!(usb_ids("no ids"), None);
    }

    #[test]
    fn serials_from_instance_ids() {
        assert_eq!(serial_from_instance_id(r"USB\VID_046D&PID_0893\ABCD0001").as_deref(), Some("ABCD0001"));
        assert_eq!(serial_from_instance_id(r"USB\VID_046D&PID_0893\7&2BB2A9B1&0&3"), None);
    }

    #[test]
    fn streamcam_model() {
        assert_eq!(model(0x0893), Some(("streamcam", "StreamCam")));
        assert_eq!(model(0x1234), None);
    }
}
