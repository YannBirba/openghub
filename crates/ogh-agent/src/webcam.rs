//! Logitech webcams (UVC): discovery and image controls.
//!
//! Webcams do not speak HID++; they are standard USB Video Class devices.
//! On Windows they are found through DirectShow's video input category
//! (`ICreateDevEnum`), and their controls are the UVC Processing Unit /
//! Camera Terminal controls exposed by `IAMVideoProcAmp` and
//! `IAMCameraControl` (brightness, contrast, saturation, sharpness, white
//! balance, gain, zoom, focus, exposure, with automatic modes where the
//! camera has them). On Linux they are the `uvcvideo` V4L2 nodes
//! (`/dev/videoN`, found through sysfs) and the same controls are V4L2
//! controls (`VIDIOC_QUERYCTRL` / `G_CTRL` / `S_CTRL`).
//!
//! Exposure is in UVC units (100 µs) on every platform, like G HUB's
//! cards; DirectShow's log2-seconds value is converted.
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
    /// USB vendor id.
    pub vid: u16,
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
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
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
            .filter(|c| c.vid == LOGITECH_VID)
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

/// `(name, interface, property id)`: `true` = `IAMCameraControl` (whose
/// ids are `KSPROPERTY_CAMERACONTROL_*`, passed through to the UVC driver).
#[cfg_attr(not(windows), allow(dead_code))]
const CONTROLS: &[(&str, bool, i32)] = &[
    ("brightness", false, 0),
    ("contrast", false, 1),
    ("saturation", false, 3),
    ("sharpness", false, 4),
    ("whiteBalance", false, 7),
    ("backlightCompensation", false, 8),
    ("gain", false, 9),
    ("pan", true, 0),
    ("tilt", true, 1),
    ("zoom", true, 3),
    ("exposure", true, 4),
    ("focus", true, 6),
    // UVC CT_AE_PRIORITY: 0 constant frame rate, 1 exposure priority.
    ("exposurePriority", true, 19),
    // F-CAM-07: UVC PU_POWER_LINE_FREQUENCY (anti-flicker): 0 off, 1 50 Hz,
    // 2 60 Hz, 3 auto (same values for KS and V4L2).
    ("powerLineFrequency", false, 13),
];

/// G HUB's `antiFlicker` (Hz) of a power line frequency control value.
pub fn anti_flicker_hz(value: i32) -> Option<u32> {
    match value {
        1 => Some(50),
        2 => Some(60),
        _ => None,
    }
}

/// Power line frequency control value of G HUB's `antiFlicker` (Hz).
pub fn power_line_value(hz: u32) -> Option<i32> {
    match hz {
        50 => Some(1),
        60 => Some(2),
        _ => None,
    }
}

/// G HUB's exposure table (`webcam_support.exposure.exposure.valueMap` of
/// every Logitech webcam in its device depot): `(card value = 1/s
/// denominator, UVC 100 µs units, DirectShow log2 seconds)`.
pub const EXPOSURE_TABLE: [(i32, i32, i32); 10] = [
    (2000, 5, -11),
    (800, 10, -10),
    (400, 20, -9),
    (200, 39, -8),
    (120, 78, -7),
    (60, 156, -6),
    (30, 312, -5),
    (24, 625, -4),
    (20, 1250, -3),
    (17, 2047, -2),
];

/// DirectShow exposure (log2 seconds) → UVC units (100 µs): −7 → 78.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn exposure_to_uvc(log2_s: i32) -> i32 {
    EXPOSURE_TABLE
        .iter()
        .find(|e| e.2 == log2_s)
        .map_or_else(|| (10_000.0 * 2f64.powi(log2_s)).round() as i32, |e| e.1)
}

/// UVC exposure (100 µs) → nearest DirectShow log2-seconds step.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn exposure_from_uvc(units: i32) -> i32 {
    (f64::from(units.max(1)) / 10_000.0).log2().round() as i32
}

#[cfg(windows)]
mod imp {
    use windows::core::{Interface, GUID, PCWSTR};
    use windows::Win32::Media::DirectShow::{IAMCameraControl, IAMVideoProcAmp, ICreateDevEnum};
    use windows::Win32::Media::KernelStreaming::{
        IKsControl, KSIDENTIFIER, KSIDENTIFIER_0, KSIDENTIFIER_0_0, KSPROPERTY_CAMERACONTROL_AUTO_EXPOSURE_PRIORITY,
        IKsTopologyInfo, KSNODETYPE_VIDEO_PROCESSING, KSPROPERTY_CAMERACONTROL_S, KSPROPERTY_TYPE_GET, KSPROPERTY_TYPE_SET,
        KSPROPERTY_TYPE_TOPOLOGY, KSPROPERTY_VIDEOPROCAMP_NODE_S, KSPROPERTY_VIDEOPROCAMP_POWERLINE_FREQUENCY, KSP_NODE,
        PROPSETID_VIDCAP_CAMERACONTROL, PROPSETID_VIDCAP_VIDEOPROCAMP,
    };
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
                let (vid, pid) = super::usb_ids(&path)?;
                let serial = usb_serial(&path).unwrap_or_default();
                Some(CameraInfo { path, vid, pid, name, serial })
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

    /// Controls read through the kernel-streaming property sets (the
    /// DirectShow interfaces only pass their own ids through): `(name,
    /// property set, id, max)`. `KSPROPERTY_VIDEOPROCAMP_S` has the
    /// layout of `KSPROPERTY_CAMERACONTROL_S`.
    fn ks_control(name: &str) -> Option<(GUID, u32, i32)> {
        match name {
            "exposurePriority" => {
                Some((PROPSETID_VIDCAP_CAMERACONTROL, KSPROPERTY_CAMERACONTROL_AUTO_EXPOSURE_PRIORITY.0 as u32, 1))
            }
            "powerLineFrequency" => {
                Some((PROPSETID_VIDCAP_VIDEOPROCAMP, KSPROPERTY_VIDEOPROCAMP_POWERLINE_FREQUENCY.0 as u32, 2))
            }
            _ => None,
        }
    }

    /// Id of the filter's UVC processing unit node (`KSNODETYPE_VIDEO_PROCESSING`).
    fn processing_node(ks: &IKsControl) -> Option<u32> {
        let topo = ks.cast::<IKsTopologyInfo>().ok()?;
        // SAFETY: plain calls on a live interface.
        unsafe {
            let n = topo.NumNodes().ok()?;
            (0..n).find(|i| topo.get_NodeType(*i).is_ok_and(|t| t == KSNODETYPE_VIDEO_PROCESSING))
        }
    }

    /// A processing unit control addressed to its node, as G HUB does
    /// (`ProcessingUnitImpl`, "Unit=0x%x"; flags 0 as in its log). On the
    /// StreamCam the power line frequency reads back unchanged after a
    /// write, at filter or node level, streaming or not (uvc_probe).
    fn ks_node_value(ks: &IKsControl, node: u32, id: u32, set: Option<i32>) -> Result<i32, String> {
        let kind = if set.is_some() { KSPROPERTY_TYPE_SET } else { KSPROPERTY_TYPE_GET } | KSPROPERTY_TYPE_TOPOLOGY;
        let prop = KSPROPERTY_VIDEOPROCAMP_NODE_S {
            NodeProperty: KSP_NODE {
                Property: KSIDENTIFIER {
                    Anonymous: KSIDENTIFIER_0 {
                        Anonymous: KSIDENTIFIER_0_0 { Set: PROPSETID_VIDCAP_VIDEOPROCAMP, Id: id, Flags: kind },
                    },
                },
                NodeId: node,
                Reserved: 0,
            },
            Value: set.unwrap_or(0),
            Flags: 0,
            Capabilities: 0,
        };
        let size = std::mem::size_of::<KSPROPERTY_VIDEOPROCAMP_NODE_S>() as u32;
        let mut data = prop;
        let mut returned = 0u32;
        // SAFETY: the property and its data are both a live
        // KSPROPERTY_VIDEOPROCAMP_NODE_S of the stated size.
        unsafe {
            ks.KsProperty(
                &raw const prop.NodeProperty.Property,
                size,
                (&raw mut data).cast(),
                size,
                &mut returned,
            )
            .map_err(err)?;
        }
        Ok(data.Value)
    }

    /// Reads (`set: None`) or writes a kernel-streaming control; processing
    /// unit controls go to the processing unit node when there is one.
    fn ks_value(ks: &IKsControl, property_set: GUID, id: u32, set: Option<i32>) -> Result<i32, String> {
        if property_set == PROPSETID_VIDCAP_VIDEOPROCAMP {
            if let Some(node) = processing_node(ks) {
                return ks_node_value(ks, node, id, set);
            }
        }
        let prop = KSPROPERTY_CAMERACONTROL_S {
            Property: KSIDENTIFIER {
                Anonymous: KSIDENTIFIER_0 {
                    Anonymous: KSIDENTIFIER_0_0 {
                        Set: property_set,
                        Id: id,
                        Flags: if set.is_some() { KSPROPERTY_TYPE_SET } else { KSPROPERTY_TYPE_GET },
                    },
                },
            },
            Value: set.unwrap_or(0),
            Flags: FLAG_MANUAL as u32,
            Capabilities: 0,
        };
        let size = std::mem::size_of::<KSPROPERTY_CAMERACONTROL_S>() as u32;
        let mut data = prop;
        let mut returned = 0u32;
        // SAFETY: the property and its data are both a live
        // KSPROPERTY_CAMERACONTROL_S of the stated size.
        unsafe {
            ks.KsProperty(
                &prop.Property,
                size,
                (&raw mut data).cast(),
                size,
                &mut returned,
            )
            .map_err(err)?;
        }
        Ok(data.Value)
    }

    pub fn read_controls(path: &str) -> Result<Vec<Control>, String> {
        let (amp, cam) = open(path)?;
        let mut out = Vec::new();
        for (name, camera, prop) in CONTROLS {
            if let Some((property_set, id, max)) = ks_control(name) {
                let ks = amp.as_ref().and_then(|a| a.cast::<IKsControl>().ok());
                if let Some(value) = ks.and_then(|k| ks_value(&k, property_set, id, None).ok()) {
                    out.push(Control {
                        name: (*name).into(),
                        min: 0,
                        max,
                        step: 1,
                        default: 0,
                        value: value.clamp(0, max),
                        auto_supported: false,
                        auto: false,
                    });
                }
                continue;
            }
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
                let mut c = Control {
                    name: (*name).into(),
                    min,
                    max,
                    step: step.max(1),
                    default,
                    value,
                    auto_supported: caps & FLAG_AUTO != 0,
                    auto: flags & FLAG_AUTO != 0,
                };
                if *name == "exposure" {
                    c.min = super::exposure_to_uvc(min);
                    c.max = super::exposure_to_uvc(max);
                    c.default = super::exposure_to_uvc(default);
                    c.value = super::exposure_to_uvc(value);
                    c.step = 1;
                }
                out.push(c);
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
        if let Some((property_set, id, max)) = ks_control(&set.name) {
            let ks = amp
                .as_ref()
                .and_then(|a| a.cast::<IKsControl>().ok())
                .ok_or_else(|| format!("control '{}' not available", set.name))?;
            return ks_value(&ks, property_set, id, Some(set.value.clamp(0, max))).map(|_| ());
        }
        let flags = if set.auto == Some(true) { FLAG_AUTO } else { FLAG_MANUAL };
        let value = if set.name == "exposure" { super::exposure_from_uvc(set.value) } else { set.value };
        // SAFETY: plain calls on live interfaces; the value is clamped to
        // the reported range.
        unsafe {
            match (camera, &amp, &cam) {
                (false, Some(a), _) => {
                    let (mut min, mut max, mut step, mut def, mut caps) = (0, 0, 0, 0, 0);
                    a.GetRange(prop, &mut min, &mut max, &mut step, &mut def, &mut caps).map_err(err)?;
                    a.Set(prop, value.clamp(min, max), flags).map_err(err)
                }
                (true, _, Some(c)) => {
                    let (mut min, mut max, mut step, mut def, mut caps) = (0, 0, 0, 0, 0);
                    c.GetRange(prop, &mut min, &mut max, &mut step, &mut def, &mut caps).map_err(err)?;
                    c.Set(prop, value.clamp(min, max), flags).map_err(err)
                }
                _ => Err(format!("control '{}' not available", set.name)),
            }
        }
    }
}

#[cfg(target_os = "linux")]
mod imp {
    //! V4L2 (`uvcvideo`). Each camera has a capture node and a metadata
    //! node; only the capture node (sysfs `index` 0) is listed.
    use std::fs::{self, File, OpenOptions};
    use std::os::fd::AsRawFd;
    use std::path::Path;

    use super::{CameraInfo, Control, SetControl};

    /// `struct v4l2_queryctrl`.
    #[repr(C)]
    #[derive(Default)]
    struct QueryCtrl {
        id: u32,
        kind: u32,
        name: [u8; 32],
        minimum: i32,
        maximum: i32,
        step: i32,
        default_value: i32,
        flags: u32,
        reserved: [u32; 2],
    }

    /// `struct v4l2_control`.
    #[repr(C)]
    #[derive(Default)]
    struct Ctrl {
        id: u32,
        value: i32,
    }

    const fn iowr(nr: u64, size: usize) -> u64 {
        (3 << 30) | ((size as u64) << 16) | ((b'V' as u64) << 8) | nr
    }
    const VIDIOC_G_CTRL: u64 = iowr(27, std::mem::size_of::<Ctrl>());
    const VIDIOC_S_CTRL: u64 = iowr(28, std::mem::size_of::<Ctrl>());
    const VIDIOC_QUERYCTRL: u64 = iowr(36, std::mem::size_of::<QueryCtrl>());
    const FLAG_DISABLED: u32 = 0x1;

    /// V4L2 `exposure_auto` menu: manual / aperture priority (auto).
    const EXPOSURE_MANUAL: i32 = 1;
    const EXPOSURE_APERTURE_PRIORITY: i32 = 3;

    /// `(name, value control, auto control)`. `exposure_auto` is a menu
    /// (manual / aperture priority); the other auto controls are booleans.
    const CONTROLS: &[(&str, u32, Option<u32>)] = &[
        ("brightness", 0x0098_0900, None),
        ("contrast", 0x0098_0901, None),
        ("saturation", 0x0098_0902, None),
        ("sharpness", 0x0098_091b, None),
        ("whiteBalance", 0x0098_091a, Some(0x0098_090c)),
        ("backlightCompensation", 0x0098_091c, None),
        ("gain", 0x0098_0913, None),
        ("pan", 0x009a_0908, None),
        ("tilt", 0x009a_0909, None),
        ("zoom", 0x009a_090d, None),
        ("exposure", 0x009a_0902, Some(EXPOSURE_AUTO)),
        ("focus", 0x009a_090a, Some(0x009a_090c)),
        ("exposurePriority", 0x009a_0903, None),
        ("powerLineFrequency", 0x0098_0918, None),
    ];
    const EXPOSURE_AUTO: u32 = 0x009a_0901;

    fn read(path: &Path) -> Option<String> {
        fs::read_to_string(path).ok().map(|s| s.trim().to_owned())
    }

    fn hex(path: &Path) -> Option<u16> {
        u16::from_str_radix(&read(path)?, 16).ok()
    }

    pub fn enumerate() -> Result<Vec<CameraInfo>, String> {
        let dir = match fs::read_dir("/sys/class/video4linux") {
            Ok(d) => d,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e.to_string()),
        };
        let mut out = Vec::new();
        for entry in dir.flatten() {
            let node = entry.path();
            let Some(dev) = node.file_name().and_then(|n| n.to_str()).map(str::to_owned) else { continue };
            if !dev.starts_with("video") || read(&node.join("index")).as_deref() != Some("0") {
                continue;
            }
            // device → USB interface; its parent is the USB device.
            let Ok(intf) = fs::canonicalize(node.join("device")) else { continue };
            let Some(usb) = intf.parent() else { continue };
            let (Some(vid), Some(pid)) = (hex(&usb.join("idVendor")), hex(&usb.join("idProduct"))) else {
                continue;
            };
            out.push(CameraInfo {
                path: format!("/dev/{dev}"),
                vid,
                pid,
                name: read(&node.join("name")).unwrap_or_default(),
                serial: read(&usb.join("serial")).unwrap_or_default(),
            });
        }
        out.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(out)
    }

    fn open(path: &str) -> Result<File, String> {
        OpenOptions::new().read(true).write(true).open(path).map_err(|e| format!("{path}: {e}"))
    }

    fn query(f: &File, id: u32) -> Option<QueryCtrl> {
        let mut q = QueryCtrl { id, ..Default::default() };
        // SAFETY: VIDIOC_QUERYCTRL fills the caller's v4l2_queryctrl.
        let r = unsafe { libc::ioctl(f.as_raw_fd(), VIDIOC_QUERYCTRL as _, &mut q) };
        (r == 0 && q.flags & FLAG_DISABLED == 0).then_some(q)
    }

    fn get(f: &File, id: u32) -> Option<i32> {
        let mut c = Ctrl { id, value: 0 };
        // SAFETY: VIDIOC_G_CTRL fills the caller's v4l2_control.
        let r = unsafe { libc::ioctl(f.as_raw_fd(), VIDIOC_G_CTRL as _, &mut c) };
        (r == 0).then_some(c.value)
    }

    fn set(f: &File, id: u32, value: i32) -> Result<(), String> {
        let mut c = Ctrl { id, value };
        // SAFETY: VIDIOC_S_CTRL reads the caller's v4l2_control.
        let r = unsafe { libc::ioctl(f.as_raw_fd(), VIDIOC_S_CTRL as _, &mut c) };
        if r == 0 { Ok(()) } else { Err(std::io::Error::last_os_error().to_string()) }
    }

    #[cfg(test)]
    pub(super) fn ioctl_numbers() -> (u64, u64, u64) {
        (VIDIOC_G_CTRL, VIDIOC_S_CTRL, VIDIOC_QUERYCTRL)
    }

    fn is_auto(id: u32, v: i32) -> bool {
        if id == EXPOSURE_AUTO { v != EXPOSURE_MANUAL } else { v != 0 }
    }

    pub fn read_controls(path: &str) -> Result<Vec<Control>, String> {
        let f = open(path)?;
        let mut out = Vec::new();
        for &(name, id, auto_id) in CONTROLS {
            let Some(q) = query(&f, id) else { continue };
            if q.maximum <= q.minimum {
                continue;
            }
            let auto = auto_id.filter(|a| query(&f, *a).is_some()).and_then(|a| Some((a, get(&f, a)?)));
            out.push(Control {
                name: name.into(),
                min: q.minimum,
                max: q.maximum,
                step: q.step.max(1),
                default: q.default_value,
                value: get(&f, id).unwrap_or(q.default_value),
                auto_supported: auto.is_some(),
                auto: auto.is_some_and(|(a, v)| is_auto(a, v)),
            });
        }
        Ok(out)
    }

    pub fn set_control(path: &str, req: &SetControl) -> Result<(), String> {
        let &(_, id, auto_id) = CONTROLS
            .iter()
            .find(|(n, _, _)| *n == req.name)
            .ok_or_else(|| format!("unknown control '{}'", req.name))?;
        let f = open(path)?;
        let q = query(&f, id).ok_or_else(|| format!("control '{}' not available", req.name))?;
        if let (Some(a), Some(on)) = (auto_id, req.auto) {
            let v = match (a == EXPOSURE_AUTO, on) {
                (true, true) => EXPOSURE_APERTURE_PRIORITY,
                (true, false) => EXPOSURE_MANUAL,
                (false, on) => i32::from(on),
            };
            set(&f, a, v)?;
            if on {
                return Ok(());
            }
        }
        set(&f, id, req.value.clamp(q.minimum, q.maximum))
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod imp {
    use super::{CameraInfo, Control, SetControl};

    pub fn enumerate() -> Result<Vec<CameraInfo>, String> {
        Ok(Vec::new())
    }

    pub fn read_controls(_path: &str) -> Result<Vec<Control>, String> {
        Err("webcam controls are not implemented on this platform".into())
    }

    pub fn set_control(_path: &str, _set: &SetControl) -> Result<(), String> {
        Err("webcam controls are not implemented on this platform".into())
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

    /// DirectShow's log2-seconds steps map onto G HUB's table both ways.
    #[test]
    fn exposure_units() {
        for (_, uvc, win) in EXPOSURE_TABLE {
            assert_eq!(exposure_to_uvc(win), uvc);
            assert_eq!(exposure_from_uvc(uvc), win, "uvc {uvc}");
        }
        assert_eq!(exposure_to_uvc(-1), 5000, "outside the table: 2^v s");
        assert_eq!(exposure_from_uvc(0), exposure_from_uvc(1), "no log of zero");
    }

    /// ioctl numbers of the V4L2 ABI.
    #[cfg(target_os = "linux")]
    #[test]
    fn v4l2_ioctls() {
        assert_eq!(imp::ioctl_numbers(), (0xC008_561B, 0xC008_561C, 0xC044_5624));
    }

    #[test]
    fn anti_flicker_values() {
        assert_eq!((anti_flicker_hz(1), anti_flicker_hz(2), anti_flicker_hz(0)), (Some(50), Some(60), None));
        assert_eq!((power_line_value(50), power_line_value(60), power_line_value(55)), (Some(1), Some(2), None));
    }

    #[test]
    fn streamcam_model() {
        assert_eq!(model(0x0893), Some(("streamcam", "StreamCam")));
        assert_eq!(model(0x1234), None);
    }
}
