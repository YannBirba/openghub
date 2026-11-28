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

/// Controls of the webcam at `path`: the standard UVC ones, then those of
/// Logitech's extension units the model has ([`Feature`]).
pub fn read_controls(path: &str) -> Result<Vec<Control>, String> {
    let mut out = imp::read_controls(path)?;
    let Some(pid) = imp::usb_pid(path) else { return Ok(out) };
    if !Feature::LISTED.iter().any(|f| f.xu(pid).is_some()) {
        return Ok(out);
    }
    let mut port = match imp::XuPort::open(path) {
        Ok(p) => p,
        Err(e) => {
            tracing::debug!("webcam extension units not reachable: {e}");
            return Ok(out);
        }
    };
    for f in Feature::LISTED {
        let Some(xu) = f.xu(pid) else { continue };
        match read_feature(&mut port, f, xu) {
            Ok(c) => out.extend(c),
            Err(e) => tracing::debug!(control = f.name(), "webcam extension control not read: {e}"),
        }
    }
    Ok(out)
}

/// Changes one control of the webcam at `path`.
pub fn set_control(path: &str, set: &SetControl) -> Result<(), String> {
    let Some(f) = Feature::by_name(&set.name) else { return imp::set_control(path, set) };
    let pid = imp::usb_pid(path).ok_or("webcam product id unknown")?;
    let xu = f.xu(pid).ok_or_else(|| format!("control '{}' not available", set.name))?;
    write_feature(&mut imp::XuPort::open(path)?, f, xu, set.value)
}

/// One extension control of the webcam at `path`; `None` when the model
/// does not have it.
pub fn read_extension(path: &str, f: Feature) -> Result<Option<Control>, String> {
    let Some(xu) = imp::usb_pid(path).and_then(|pid| f.xu(pid)) else { return Ok(None) };
    read_feature(&mut imp::XuPort::open(path)?, f, xu)
}

/// F-CAM-11: orientation of the webcam at `path`, as G HUB's
/// `Webcam.Orientation.Mode` name; `None` when the model does not report it.
pub fn read_orientation(path: &str) -> Result<Option<&'static str>, String> {
    let Some(xu) = imp::usb_pid(path).and_then(|pid| Feature::PreviewStatus.xu(pid)) else { return Ok(None) };
    let mut buf = [0u8; XU_MAX_LEN];
    let data = &mut buf[..xu.len];
    imp::XuPort::open(path)?.query(xu.unit, xu.selector, None, data)?;
    Ok(Some(orientation_of(data[1])))
}

/// Logitech's "Device Information" extension unit (v3, public GUID listed
/// by libwebcam's `logitech.xml`).
pub const XU_DEVICE_INFO: u128 = 0x6967_8ee4_410f_40db_a850_7420_d7d8_240e;
/// Selector of the extended model (colour or edition) in
/// [`XU_DEVICE_INFO`], one byte. HYPOTHESIS: G HUB's catalogue picks a
/// webcam's art by `extendedModel` (`streamcam` → `derivatives
/// [{extendedModel: 1, modelId: streamcam_ext1}]`), as `extendedModelId`
/// of HID++ 0x0003 for mice; the Device Information unit is the UVC
/// counterpart of 0x0003 (its selector 6 is VID, PID and bcdDevice). On
/// the real graphite StreamCam selector 11 reads 1, the `deviceExt` G HUB
/// recorded for that serial; no white StreamCam was read.
const DEVICE_INFO_EXTENDED_MODEL: u8 = 11;

/// The extended model of the webcam at `path` (the colour variant: `1` is
/// the graphite StreamCam); `None` when the camera does not tell.
pub fn read_extended_model(path: &str) -> Option<u32> {
    let mut port = imp::XuPort::open(path).ok()?;
    let mut buf = [0u8; 1];
    match port.query(XU_DEVICE_INFO, DEVICE_INFO_EXTENDED_MODEL, None, &mut buf) {
        Ok(()) => Some(u32::from(buf[0])),
        Err(e) => {
            tracing::debug!("webcam extended model not read: {e}");
            None
        }
    }
}

/// Logitech's "Videopipe Control" extension unit (G HUB `VideoPipeUnit`).
pub const XU_VIDEO_PIPE: u128 = 0x49e4_0215_f434_47fe_b158_0e88_5023_e51b;
/// Logitech's "Peripheral Control" extension unit (G HUB `PeripheralUnit`).
pub const XU_PERIPHERAL: u128 = 0xffe5_2d21_8030_4e2c_82d9_f587_d005_40bd;
/// Longest extension control used (the audio mode's 18 bytes).
const XU_MAX_LEN: usize = 18;

/// One extension unit control: unit GUID, selector, data length.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Xu {
    pub unit: u128,
    pub selector: u8,
    pub len: usize,
}

/// Limits a camera gives for an extension control (UVC GET_MIN, GET_MAX,
/// GET_DEF), as little-endian unsigned numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct XuRange {
    min: u32,
    max: u32,
    default: u32,
}

impl XuRange {
    /// The limits of the three raw answers; `None` unless they make a
    /// range (min < max) holding the default.
    fn parse(min: &[u8], max: &[u8], default: &[u8]) -> Option<Self> {
        let r = Self { min: le_u32(min)?, max: le_u32(max)?, default: le_u32(default)? };
        (r.min < r.max && (r.min..=r.max).contains(&r.default)).then_some(r)
    }
}

/// Little-endian unsigned value of 1 to 4 bytes.
fn le_u32(bytes: &[u8]) -> Option<u32> {
    (1..=4).contains(&bytes.len()).then(|| bytes.iter().rev().fold(0, |v, b| (v << 8) | u32::from(*b)))
}

/// Access to a camera's extension controls: the platform's port, or a
/// test camera.
trait XuIo {
    /// GET_CUR of `xu` into `buf` (`xu.len` bytes).
    fn get(&mut self, xu: Xu, buf: &mut [u8]) -> Result<(), String>;
    /// SET_CUR of `xu` to `data` (`xu.len` bytes).
    fn set(&mut self, xu: Xu, data: &[u8]) -> Result<(), String>;
    /// GET_MIN, GET_MAX and GET_DEF of `xu`.
    fn range(&mut self, xu: Xu) -> Result<XuRange, String>;
}

impl XuIo for imp::XuPort {
    fn get(&mut self, xu: Xu, buf: &mut [u8]) -> Result<(), String> {
        self.query(xu.unit, xu.selector, None, buf)
    }

    fn set(&mut self, xu: Xu, data: &[u8]) -> Result<(), String> {
        let mut scratch = [0u8; XU_MAX_LEN];
        self.query(xu.unit, xu.selector, Some(data), &mut scratch[..xu.len])
    }

    fn range(&mut self, xu: Xu) -> Result<XuRange, String> {
        let mut buf = [0u8; 3 * XU_MAX_LEN];
        let (min, rest) = buf.split_at_mut(XU_MAX_LEN);
        let (max, default) = rest.split_at_mut(XU_MAX_LEN);
        let (min, max, default) = (&mut min[..xu.len], &mut max[..xu.len], &mut default[..xu.len]);
        self.limits(xu.unit, xu.selector, min, max, default)?;
        XuRange::parse(min, max, default).ok_or_else(|| "no usable range given".into())
    }
}

/// Feature `f` (control `xu`) of the camera behind `port`. A feature that
/// needs the camera's limits ([`Feature::ranged`]) is not read when the
/// camera does not give them.
fn read_feature(port: &mut impl XuIo, f: Feature, xu: Xu) -> Result<Option<Control>, String> {
    let range = if f.ranged() { Some(port.range(xu)?) } else { None };
    let mut buf = [0u8; XU_MAX_LEN];
    let data = &mut buf[..xu.len];
    port.get(xu, data)?;
    Ok(f.control(data, range))
}

/// Writes `value` (control units) to feature `f` (control `xu`). A block
/// holding more than the feature ([`Feature::read_before_write`]) is read
/// first and written back with only the feature changed; a ranged value is
/// clamped to the camera's limits. Nothing is written when a read fails.
fn write_feature(port: &mut impl XuIo, f: Feature, xu: Xu, value: i32) -> Result<(), String> {
    let range = if f.ranged() { Some(port.range(xu)?) } else { None };
    let mut buf = [0u8; XU_MAX_LEN];
    let data = &mut buf[..xu.len];
    if f.read_before_write() {
        port.get(xu, data)?;
    }
    f.encode(value, data, range).ok_or_else(|| format!("{} {value} is not supported", f.name()))?;
    port.set(xu, data)
}

/// Webcam settings that go through Logitech extension units. Which model
/// has which, and their selectors, are G HUB's per-product tables
/// (`ExtensionControlsHolder<VideoPipeUnit::ControlID>` and the peripheral
/// unit's), decoded from its agent; value layouts from its unit getters.
///
/// Video pipe control ids (argument of `VideoPipeUnitImpl`'s getters and
/// setters): 0 field of view, 1 document mode, 2 tint, 3 vibrance, 4
/// exposure compensation, 5 white balance compensation, 6 EIS, 7 preview
/// status. G HUB's tables give each model `(id, selector)` pairs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Feature {
    /// F-CAM-08: field of view, 1 byte: 0 = 90°, 1 = 78°, 2 = 65°.
    Fov,
    /// F-CAM-11: "preview status" (orientation), 2 bytes, state in byte 1.
    PreviewStatus,
    /// F-CAM-09: audio mode, 18 bytes, u16 LE at byte 2: 0 mono, 1 stereo.
    /// HYPOTHESIS: the other bytes hold other peripheral settings, so they
    /// are written back as read.
    AudioMode,
    /// F-CAM-09: built-in microphone on (≠ 0) or off, 1 byte.
    Microphone,
    /// F-CAM-18: tint (green ↔ magenta), 1 byte (G HUB's `tint`).
    Tint,
    /// F-CAM-18: vibrance, 1 byte (G HUB's `vibrance`).
    Vibrance,
    /// F-CAM-18: exposure compensation of the automatic exposure, 1 byte
    /// (G HUB's `exposureCompensation`).
    ExposureCompensation,
    /// F-CAM-18: white balance compensation of the automatic white balance,
    /// 1 byte (G HUB's `temperatureCompensation`).
    TemperatureCompensation,
}

/// The models with a field of view choice (BRIO, Brio 100 / 300 / 500,
/// and the two models with the "pro" controls).
const FOV_PIDS: [u16; 7] = [0x085E, 0x086B, 0x0919, 0x0943, 0x0946, 0x091D, 0x0944];
/// F-CAM-18: the models with tint, vibrance and the two compensations
/// (G HUB's table shared by 0x091D and 0x0944: selectors 0x12, 0x14,
/// 0x13, 0x15; the field of view at 5 as on the BRIO family).
const PRO_PIDS: [u16; 2] = [0x091D, 0x0944];
/// The models that can switch their microphone off.
const MICROPHONE_PIDS: [u16; 6] = [0x085E, 0x0919, 0x0943, 0x0946, 0x0944, 0x091D];

/// F-CAM-08: field of view choices offered (MP §4.6 `fov: 78 | 90`).
pub const FOV_CHOICES: [u32; 2] = [78, 90];
/// Field of view of each raw value of the video pipe control.
const FOV_DEGREES: [u32; 3] = [90, 78, 65];

impl Feature {
    /// The features listed among a camera's controls (the preview status is
    /// read on its own, F-CAM-11).
    pub const LISTED: [Self; 7] = [
        Self::Fov,
        Self::AudioMode,
        Self::Microphone,
        Self::Tint,
        Self::Vibrance,
        Self::ExposureCompensation,
        Self::TemperatureCompensation,
    ];

    /// Control name in `/webcam/<id>/controls` (the card member name).
    pub const fn name(self) -> &'static str {
        match self {
            Self::Fov => "fov",
            Self::PreviewStatus => "previewStatus",
            Self::AudioMode => "audioMode",
            Self::Microphone => "microphoneEnabled",
            Self::Tint => "tint",
            Self::Vibrance => "vibrance",
            Self::ExposureCompensation => "exposureCompensation",
            Self::TemperatureCompensation => "temperatureCompensation",
        }
    }

    fn by_name(name: &str) -> Option<Self> {
        Self::LISTED.into_iter().find(|f| f.name() == name)
    }

    /// F-CAM-16: writing this feature restarts the camera (G HUB's
    /// microphone switch: "the camera will reboot to apply").
    pub const fn restarts_camera(self) -> bool {
        matches!(self, Self::Microphone)
    }

    /// F-CAM-18: the "pro" controls, whose range is the camera's (GET_MIN,
    /// GET_MAX, GET_DEF, as G HUB's `*_capability` getters ask it); card
    /// units are the raw byte. Without that answer they are left alone.
    const fn ranged(self) -> bool {
        matches!(self, Self::Tint | Self::Vibrance | Self::ExposureCompensation | Self::TemperatureCompensation)
    }

    /// Whether the control's block holds more than this feature, so a write
    /// starts from the camera's current block.
    const fn read_before_write(self) -> bool {
        matches!(self, Self::AudioMode)
    }

    /// The extension control of this feature on product `pid`.
    pub fn xu(self, pid: u16) -> Option<Xu> {
        let (unit, selector, len) = match self {
            Self::Fov if FOV_PIDS.contains(&pid) => (XU_VIDEO_PIPE, 5, 1),
            // 0x0893 StreamCam.
            Self::PreviewStatus if pid == 0x0893 => (XU_VIDEO_PIPE, 5, 2),
            Self::AudioMode if pid == 0x0893 => (XU_PERIPHERAL, 0x0F, 18),
            Self::Microphone if MICROPHONE_PIDS.contains(&pid) => (XU_PERIPHERAL, 0x10, 1),
            Self::Tint if PRO_PIDS.contains(&pid) => (XU_VIDEO_PIPE, 0x12, 1),
            Self::Vibrance if PRO_PIDS.contains(&pid) => (XU_VIDEO_PIPE, 0x14, 1),
            Self::ExposureCompensation if PRO_PIDS.contains(&pid) => (XU_VIDEO_PIPE, 0x13, 1),
            Self::TemperatureCompensation if PRO_PIDS.contains(&pid) => (XU_VIDEO_PIPE, 0x15, 1),
            _ => return None,
        };
        Some(Xu { unit, selector, len })
    }

    /// The control read from `data`, `None` for an unknown value or a
    /// ranged feature without the camera's `range`.
    fn control(self, data: &[u8], range: Option<XuRange>) -> Option<Control> {
        let mut step = None;
        let (min, max, value, default) = match self {
            Self::Fov => {
                let deg = *FOV_DEGREES.get(usize::from(*data.first()?))?;
                (FOV_CHOICES[0], FOV_CHOICES[FOV_CHOICES.len() - 1], deg, 90)
            }
            Self::AudioMode => {
                let raw = u16::from_le_bytes([*data.get(2)?, *data.get(3)?]);
                (AUDIO_MONO, AUDIO_STEREO, audio_mode_of(raw)?, AUDIO_STEREO)
            }
            Self::Microphone => (0, 1, u32::from(*data.first()? != 0), 1),
            Self::PreviewStatus => return None,
            Self::Tint | Self::Vibrance | Self::ExposureCompensation | Self::TemperatureCompensation => {
                let r = range?;
                step = Some(1);
                (r.min, r.max, le_u32(data)?, r.default)
            }
        };
        let int = |v: u32| i32::try_from(v).unwrap_or(i32::MAX);
        Some(Control {
            name: self.name().into(),
            min: int(min),
            max: int(max),
            step: step.unwrap_or_else(|| int(max - min).max(1)),
            default: int(default),
            value: int(value),
            auto_supported: false,
            auto: false,
        })
    }

    /// Writes `value` (control units) into `data`, which holds the
    /// camera's current block for [`Self::read_before_write`]; a ranged
    /// value is clamped to `range`. `None` if not allowed.
    fn encode(self, value: i32, data: &mut [u8], range: Option<XuRange>) -> Option<()> {
        match self {
            Self::Fov => {
                let deg = u32::try_from(value).ok().filter(|d| FOV_CHOICES.contains(d))?;
                *data.first_mut()? = fov_raw(deg)?;
            }
            // Only the mode (u16 at byte 2) changes.
            Self::AudioMode => {
                let raw = audio_raw(u32::try_from(value).ok()?)?;
                data.get_mut(2..4)?.copy_from_slice(&raw.to_le_bytes());
            }
            Self::Microphone => *data.first_mut()? = u8::from(value != 0),
            Self::PreviewStatus => return None,
            Self::Tint | Self::Vibrance | Self::ExposureCompensation | Self::TemperatureCompensation => {
                let r = range?;
                // The limits have the control's length: `v` fits in it.
                let v = u32::try_from(value.max(0)).ok()?.clamp(r.min, r.max);
                data.copy_from_slice(v.to_le_bytes().get(..data.len())?);
            }
        }
        Some(())
    }
}

/// F-CAM-16: whether writing control `name` restarts the camera.
pub fn restarts_camera(name: &str) -> bool {
    Feature::by_name(name).is_some_and(Feature::restarts_camera)
}

/// Raw field of view value of `degrees`.
pub fn fov_raw(degrees: u32) -> Option<u8> {
    FOV_DEGREES.iter().position(|d| *d == degrees).and_then(|i| u8::try_from(i).ok())
}

/// G HUB's `Webcam.AudioMode` values (`MONO`, `STEREO`).
pub const AUDIO_MONO: u32 = 1;
pub const AUDIO_STEREO: u32 = 2;

/// `Webcam.AudioMode` of the peripheral unit's raw audio mode.
fn audio_mode_of(raw: u16) -> Option<u32> {
    match raw {
        0 => Some(AUDIO_MONO),
        1 => Some(AUDIO_STEREO),
        _ => None,
    }
}

/// Raw audio mode of a `Webcam.AudioMode` value.
fn audio_raw(mode: u32) -> Option<u16> {
    match mode {
        AUDIO_MONO => Some(0),
        AUDIO_STEREO => Some(1),
        _ => None,
    }
}

/// G HUB's audio mode name (`audioMode` of `webcamMicrophoneSettings`).
pub fn audio_mode_name(mode: u32) -> Option<&'static str> {
    match mode {
        AUDIO_MONO => Some("MONO"),
        AUDIO_STEREO => Some("STEREO"),
        _ => None,
    }
}

/// `Webcam.AudioMode` value of a name or number, as G HUB's JSON accepts.
pub fn audio_mode_value(v: &serde_json::Value) -> Option<u32> {
    match v {
        serde_json::Value::String(s) if s == "MONO" => Some(AUDIO_MONO),
        serde_json::Value::String(s) if s == "STEREO" => Some(AUDIO_STEREO),
        serde_json::Value::Number(n) => n.as_u64().and_then(|n| u32::try_from(n).ok()).filter(|n| audio_raw(*n).is_some()),
        _ => None,
    }
}

/// `Webcam.Orientation.Mode` of a preview status (G HUB's mapping).
pub fn orientation_of(status: u8) -> &'static str {
    match status {
        0 => "LANDSCAPE_RIGHT",
        1 => "LANDSCAPE_LEFT",
        2 => "PORTRAIT_UP",
        3 => "PORTRAIT_DOWN",
        _ => "INVALID_ORIENTATION",
    }
}

/// Bytes of a GUID as USB descriptors and Windows store it (first three
/// fields little-endian).
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
fn guid_bytes(guid: u128) -> [u8; 16] {
    let b = guid.to_be_bytes();
    [b[3], b[2], b[1], b[0], b[5], b[4], b[7], b[6], b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]]
}

/// Unit id of the extension unit `guid` in a USB device's raw descriptors
/// (sysfs `descriptors`): a UVC `VC_EXTENSION_UNIT` of a video control
/// interface.
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
fn xu_unit_id(descriptors: &[u8], guid: u128) -> Option<u8> {
    const INTERFACE: u8 = 0x04;
    const CS_INTERFACE: u8 = 0x24;
    const VC_EXTENSION_UNIT: u8 = 0x06;
    let want = guid_bytes(guid);
    let mut video_control = false;
    let mut rest = descriptors;
    while let [len, kind, ..] = *rest {
        let len = usize::from(len);
        if len < 2 || len > rest.len() {
            break;
        }
        let d = &rest[..len];
        match kind {
            // bInterfaceClass video (0x0E), subclass video control (0x01).
            INTERFACE => video_control = d.len() >= 7 && d[5] == 0x0E && d[6] == 0x01,
            CS_INTERFACE if video_control && d.len() >= 20 && d[2] == VC_EXTENSION_UNIT && d[4..20] == want => {
                return Some(d[3]);
            }
            _ => {}
        }
        rest = &rest[len..];
    }
    None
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
        IKsTopologyInfo, KSNODETYPE_DEV_SPECIFIC, KSNODETYPE_VIDEO_PROCESSING, KSPROPERTY_CAMERACONTROL_S, KSPROPERTY_DESCRIPTION,
        KSPROPERTY_MEMBERSHEADER, KSPROPERTY_TYPE_BASICSUPPORT, KSPROPERTY_TYPE_DEFAULTVALUES, KSPROPERTY_TYPE_GET, KSPROPERTY_TYPE_SET,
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

    /// USB product id of the camera at `path` (in its device path).
    pub fn usb_pid(path: &str) -> Option<u16> {
        super::usb_ids(path).map(|(_, pid)| pid)
    }

    /// Logitech extension units of a camera, through kernel streaming:
    /// an extension unit is a `KSNODETYPE_DEV_SPECIFIC` node whose property
    /// set is the unit's GUID and property ids its selectors.
    pub struct XuPort {
        ks: IKsControl,
        /// Device-specific nodes, each with the unit found there (0 =
        /// not tried yet).
        nodes: Vec<(u32, u128)>,
    }

    impl XuPort {
        pub fn open(path: &str) -> Result<Self, String> {
            let (amp, cam) = open(path)?;
            let ks = amp
                .as_ref()
                .and_then(|a| a.cast::<IKsControl>().ok())
                .or_else(|| cam.as_ref().and_then(|c| c.cast::<IKsControl>().ok()))
                .ok_or("no kernel-streaming control")?;
            let topo = ks.cast::<IKsTopologyInfo>().map_err(err)?;
            // SAFETY: plain calls on a live interface.
            let nodes = unsafe {
                let n = topo.NumNodes().map_err(err)?;
                (0..n)
                    .filter(|i| topo.get_NodeType(*i).is_ok_and(|t| t == KSNODETYPE_DEV_SPECIFIC))
                    .map(|i| (i, 0))
                    .collect()
            };
            Ok(Self { ks, nodes })
        }

        /// Reads (`set: None`, into `buf`) or writes extension control
        /// `selector` of unit `unit`. The unit's node is searched once.
        pub fn query(&mut self, unit: u128, selector: u8, set: Option<&[u8]>, buf: &mut [u8]) -> Result<(), String> {
            if let Some(data) = set {
                buf.copy_from_slice(data);
            }
            let kind = if set.is_some() { KSPROPERTY_TYPE_SET } else { KSPROPERTY_TYPE_GET };
            if let Some(node) = self.node_of(unit) {
                return self.property(node, unit, selector, kind, buf).map(|_| ()).map_err(err);
            }
            let mut last = String::from("extension unit not found");
            for i in 0..self.nodes.len() {
                let (node, found) = self.nodes[i];
                if found != 0 {
                    continue;
                }
                match self.property(node, unit, selector, kind, buf) {
                    Ok(_) => {
                        self.nodes[i].1 = unit;
                        return Ok(());
                    }
                    Err(e) => last = e.message(),
                }
            }
            Err(last)
        }

        /// GET_MIN, GET_MAX and GET_DEF of extension control `selector`
        /// of unit `unit`, each `min.len()` bytes. HYPOTHESIS (Microsoft's
        /// UVC driver, as librealsense reads it; not observed on a Logitech
        /// camera): the basic support answer is a `KSPROPERTY_DESCRIPTION`
        /// and a `KSPROPERTY_MEMBERSHEADER` followed by GET_RES, GET_MIN
        /// and GET_MAX; the default values answer has GET_DEF there.
        pub fn limits(&mut self, unit: u128, selector: u8, min: &mut [u8], max: &mut [u8], def: &mut [u8]) -> Result<(), String> {
            const HEADER: usize = std::mem::size_of::<KSPROPERTY_DESCRIPTION>() + std::mem::size_of::<KSPROPERTY_MEMBERSHEADER>();
            let node = match self.node_of(unit) {
                Some(node) => node,
                // Finds the unit's node.
                None => {
                    self.query(unit, selector, None, def)?;
                    self.node_of(unit).ok_or("extension unit not found")?
                }
            };
            let len = min.len();
            let mut buf = [0u8; HEADER + 3 * super::XU_MAX_LEN];
            let n = self.property(node, unit, selector, KSPROPERTY_TYPE_BASICSUPPORT, &mut buf).map_err(err)?;
            if (n as usize) < HEADER + 3 * len {
                return Err("short range answer".into());
            }
            min.copy_from_slice(&buf[HEADER + len..HEADER + 2 * len]);
            max.copy_from_slice(&buf[HEADER + 2 * len..HEADER + 3 * len]);
            let n = self.property(node, unit, selector, KSPROPERTY_TYPE_DEFAULTVALUES, &mut buf).map_err(err)?;
            if (n as usize) < HEADER + len {
                return Err("short default answer".into());
            }
            def.copy_from_slice(&buf[HEADER..HEADER + len]);
            Ok(())
        }

        /// The node where unit `unit` was found.
        fn node_of(&self, unit: u128) -> Option<u32> {
            self.nodes.iter().find(|(_, u)| *u == unit).map(|&(node, _)| node)
        }

        /// One `kind` request (`KSPROPERTY_TYPE_*`) to the control at
        /// `node`; the bytes returned in `buf`.
        fn property(&self, node: u32, unit: u128, selector: u8, kind: u32, buf: &mut [u8]) -> windows::core::Result<u32> {
            let flags = kind | KSPROPERTY_TYPE_TOPOLOGY;
            let prop = KSP_NODE {
                Property: KSIDENTIFIER {
                    Anonymous: KSIDENTIFIER_0 {
                        Anonymous: KSIDENTIFIER_0_0 { Set: GUID::from_u128(unit), Id: u32::from(selector), Flags: flags },
                    },
                },
                NodeId: node,
                Reserved: 0,
            };
            let mut returned = 0u32;
            // SAFETY: `prop` is a live KSP_NODE of the stated size and `buf`
            // a live buffer of the stated length.
            unsafe {
                self.ks.KsProperty(
                    &raw const prop.Property,
                    std::mem::size_of::<KSP_NODE>() as u32,
                    buf.as_mut_ptr().cast(),
                    buf.len() as u32,
                    &mut returned,
                )?;
            }
            Ok(returned)
        }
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

    /// sysfs directory of the USB device owning node `path` (`/dev/videoN`).
    fn usb_dir(path: &str) -> Option<std::path::PathBuf> {
        let dev = Path::new(path).file_name()?.to_str()?;
        let intf = fs::canonicalize(Path::new("/sys/class/video4linux").join(dev).join("device")).ok()?;
        intf.parent().map(Path::to_path_buf)
    }

    /// USB product id of the camera at `path`.
    pub fn usb_pid(path: &str) -> Option<u16> {
        hex(&usb_dir(path)?.join("idProduct"))
    }

    /// `struct uvc_xu_control_query`.
    #[repr(C)]
    struct XuQuery {
        unit: u8,
        selector: u8,
        query: u8,
        size: u16,
        data: *mut u8,
    }

    /// `UVCIOC_CTRL_QUERY` (`_IOWR('u', 0x21, struct uvc_xu_control_query)`).
    const UVCIOC_CTRL_QUERY: u64 =
        (3 << 30) | ((std::mem::size_of::<XuQuery>() as u64) << 16) | ((b'u' as u64) << 8) | 0x21;
    const UVC_SET_CUR: u8 = 0x01;
    const UVC_GET_CUR: u8 = 0x81;
    const UVC_GET_MIN: u8 = 0x82;
    const UVC_GET_MAX: u8 = 0x83;
    const UVC_GET_DEF: u8 = 0x87;

    #[cfg(test)]
    pub(super) fn xu_ioctl() -> u64 {
        UVCIOC_CTRL_QUERY
    }

    /// Logitech extension units of a camera, through `uvcvideo`'s
    /// `UVCIOC_CTRL_QUERY` (unit ids from the USB descriptors).
    pub struct XuPort {
        file: File,
        descriptors: Vec<u8>,
    }

    impl XuPort {
        pub fn open(path: &str) -> Result<Self, String> {
            let descriptors = usb_dir(path)
                .and_then(|d| fs::read(d.join("descriptors")).ok())
                .ok_or("USB descriptors not readable")?;
            Ok(Self { file: open(path)?, descriptors })
        }

        /// Reads (`set: None`, into `buf`) or writes extension control
        /// `selector` of unit `unit`.
        pub fn query(&mut self, unit: u128, selector: u8, set: Option<&[u8]>, buf: &mut [u8]) -> Result<(), String> {
            if let Some(data) = set {
                buf.copy_from_slice(data);
            }
            self.request(unit, selector, if set.is_some() { UVC_SET_CUR } else { UVC_GET_CUR }, buf)
        }

        /// GET_MIN, GET_MAX and GET_DEF of extension control `selector`
        /// of unit `unit`.
        pub fn limits(&mut self, unit: u128, selector: u8, min: &mut [u8], max: &mut [u8], def: &mut [u8]) -> Result<(), String> {
            self.request(unit, selector, UVC_GET_MIN, min)?;
            self.request(unit, selector, UVC_GET_MAX, max)?;
            self.request(unit, selector, UVC_GET_DEF, def)
        }

        /// One UVC request (`UVC_*`) on `buf`.
        fn request(&self, unit: u128, selector: u8, query: u8, buf: &mut [u8]) -> Result<(), String> {
            let id = super::xu_unit_id(&self.descriptors, unit).ok_or("extension unit not found")?;
            let mut q = XuQuery {
                unit: id,
                selector,
                query,
                size: u16::try_from(buf.len()).map_err(|e| e.to_string())?,
                data: buf.as_mut_ptr(),
            };
            // SAFETY: the query points at `buf`, live for the call, of the
            // stated size.
            let r = unsafe { libc::ioctl(self.file.as_raw_fd(), UVCIOC_CTRL_QUERY as _, &mut q) };
            if r == 0 { Ok(()) } else { Err(std::io::Error::last_os_error().to_string()) }
        }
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

    pub fn usb_pid(_path: &str) -> Option<u16> {
        None
    }

    pub struct XuPort;

    impl XuPort {
        pub fn open(_path: &str) -> Result<Self, String> {
            Err("webcam controls are not implemented on this platform".into())
        }

        pub fn query(&mut self, _unit: u128, _selector: u8, _set: Option<&[u8]>, _buf: &mut [u8]) -> Result<(), String> {
            Err("webcam controls are not implemented on this platform".into())
        }

        pub fn limits(&mut self, _unit: u128, _selector: u8, _min: &mut [u8], _max: &mut [u8], _def: &mut [u8]) -> Result<(), String> {
            Err("webcam controls are not implemented on this platform".into())
        }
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

    /// GUIDs are laid out as in USB descriptors (`guidExtensionCode`).
    #[test]
    fn guid_layout() {
        assert_eq!(
            guid_bytes(XU_VIDEO_PIPE),
            [0x15, 0x02, 0xE4, 0x49, 0x34, 0xF4, 0xFE, 0x47, 0xB1, 0x58, 0x0E, 0x88, 0x50, 0x23, 0xE5, 0x1B]
        );
    }

    /// The unit id comes from the video control interface's extension unit
    /// descriptor; a streaming interface's subtype 6 (MJPEG format) is not
    /// one.
    #[test]
    fn extension_unit_ids() {
        let xu = |id: u8, guid: u128| {
            let mut d = vec![0x1B, 0x24, 0x06, id];
            d.extend_from_slice(&guid_bytes(guid));
            d.extend_from_slice(&[0x08, 0x01, 0x03, 0x02, 0xFF, 0x00, 0x00]);
            d
        };
        let interface = |class: u8, sub: u8| vec![9, 0x04, 0, 0, 1, class, sub, 0, 0];
        let mut desc = vec![18, 0x01, 0, 2, 0xEF, 2, 1, 64, 0x6D, 0x04, 0x93, 0x08, 0, 0, 1, 2, 3, 1];
        desc.extend(interface(0x0E, 0x02));
        desc.extend(xu(9, XU_PERIPHERAL)); // streaming interface: ignored
        desc.extend(interface(0x0E, 0x01));
        desc.extend(xu(6, XU_VIDEO_PIPE));
        desc.extend(xu(11, XU_PERIPHERAL));
        assert_eq!(xu_unit_id(&desc, XU_VIDEO_PIPE), Some(6));
        assert_eq!(xu_unit_id(&desc, XU_PERIPHERAL), Some(11));
        assert_eq!(xu_unit_id(&desc, 0x1234), None);
        assert_eq!(xu_unit_id(&[5, 0x24, 6], XU_VIDEO_PIPE), None, "truncated");
    }

    /// `uvc_xu_control_query` ioctl of the uvcvideo ABI.
    #[cfg(target_os = "linux")]
    #[test]
    fn uvc_xu_ioctl() {
        assert_eq!(imp::xu_ioctl(), 0xC010_7521);
    }

    /// G HUB's per-model tables: the BRIO family has the field of view,
    /// the StreamCam its orientation and audio mode, not the reverse.
    #[test]
    fn extension_controls_by_model() {
        let brio = 0x085E;
        let streamcam = 0x0893;
        assert_eq!(Feature::Fov.xu(brio), Some(Xu { unit: XU_VIDEO_PIPE, selector: 5, len: 1 }));
        assert_eq!(Feature::Fov.xu(streamcam), None);
        assert_eq!(Feature::PreviewStatus.xu(streamcam), Some(Xu { unit: XU_VIDEO_PIPE, selector: 5, len: 2 }));
        assert_eq!(Feature::AudioMode.xu(streamcam), Some(Xu { unit: XU_PERIPHERAL, selector: 0x0F, len: 18 }));
        assert_eq!(Feature::AudioMode.xu(0x0948), None, "not in G HUB's tables");
        assert_eq!(Feature::Microphone.xu(streamcam), None, "the StreamCam cannot switch its microphone off");
        assert_eq!(Feature::Microphone.xu(brio), Some(Xu { unit: XU_PERIPHERAL, selector: 0x10, len: 1 }));
    }

    /// Values read from and written to the extension controls.
    #[test]
    fn extension_values() {
        let fov = Feature::Fov.control(&[1], None).unwrap();
        assert_eq!((fov.name.as_str(), fov.value, fov.min, fov.max), ("fov", 78, 78, 90));
        assert_eq!(Feature::Fov.control(&[0], None).unwrap().value, 90);
        assert_eq!(Feature::Fov.control(&[2], None).unwrap().value, 65, "set by other software");
        assert_eq!(Feature::Fov.control(&[3], None), None);
        let mut b = [9u8];
        assert_eq!(Feature::Fov.encode(90, &mut b, None), Some(()));
        assert_eq!(b, [0]);
        assert_eq!(Feature::Fov.encode(65, &mut b, None), None, "not offered");

        let mut audio = [0u8; 18];
        audio[2] = 1;
        assert_eq!(Feature::AudioMode.control(&audio, None).unwrap().value, 2, "stereo");
        audio[2] = 0;
        assert_eq!(Feature::AudioMode.control(&audio, None).unwrap().value, 1, "mono");
        audio[3] = 1;
        assert_eq!(Feature::AudioMode.control(&audio, None), None, "256: unknown");
        let mut out = [7u8; 18];
        assert_eq!(Feature::AudioMode.encode(2, &mut out, None), Some(()));
        assert_eq!(out[..5], [7, 7, 1, 0, 7], "only the mode changes");
        assert_eq!(Feature::AudioMode.encode(3, &mut out, None), None);

        assert_eq!(Feature::Microphone.control(&[1], None).unwrap().value, 1);
        let mut m = [1u8];
        assert_eq!(Feature::Microphone.encode(0, &mut m, None), Some(()));
        assert_eq!(m, [0]);
    }

    /// A camera's extension controls: one block, its limits when it gives
    /// them, and what was last written.
    struct TestCam {
        block: [u8; XU_MAX_LEN],
        readable: bool,
        range: Option<XuRange>,
        written: Option<Vec<u8>>,
    }

    impl TestCam {
        fn new(block: [u8; XU_MAX_LEN], range: Option<XuRange>) -> Self {
            Self { block, readable: true, range, written: None }
        }
    }

    impl XuIo for TestCam {
        fn get(&mut self, xu: Xu, buf: &mut [u8]) -> Result<(), String> {
            if !self.readable {
                return Err("no answer".into());
            }
            buf.copy_from_slice(&self.block[..xu.len]);
            Ok(())
        }

        fn set(&mut self, _xu: Xu, data: &[u8]) -> Result<(), String> {
            self.written = Some(data.to_vec());
            Ok(())
        }

        fn range(&mut self, _xu: Xu) -> Result<XuRange, String> {
            self.range.ok_or_else(|| "no answer".into())
        }
    }

    /// F-CAM-09: the audio mode is written over the camera's own block,
    /// never over zeros; nothing is written when the block cannot be read.
    #[test]
    fn audio_mode_writes_keep_the_block() {
        let xu = Feature::AudioMode.xu(0x0893).unwrap();
        let mut block = [0u8; XU_MAX_LEN];
        for (i, b) in block.iter_mut().enumerate() {
            *b = 0xA0 | u8::try_from(i).unwrap();
        }
        block[2..4].copy_from_slice(&[1, 0]);
        let mut cam = TestCam::new(block, None);
        write_feature(&mut cam, Feature::AudioMode, xu, i32::try_from(AUDIO_MONO).unwrap()).unwrap();
        let mut want = block;
        want[2..4].copy_from_slice(&[0, 0]);
        assert_eq!(cam.written.as_deref(), Some(&want[..]));

        cam.readable = false;
        cam.written = None;
        assert!(write_feature(&mut cam, Feature::AudioMode, xu, i32::try_from(AUDIO_STEREO).unwrap()).is_err());
        assert_eq!(cam.written, None, "unread block: no write");
    }

    /// F-CAM-18: the "pro" controls take the camera's limits; without them
    /// they are neither listed nor written.
    #[test]
    fn pro_controls_need_the_camera_range() {
        let xu = Feature::Tint.xu(0x0944).unwrap();
        let mut block = [0u8; XU_MAX_LEN];
        block[0] = 12;
        let mut cam = TestCam::new(block, None);
        assert!(read_feature(&mut cam, Feature::Tint, xu).is_err());
        assert!(write_feature(&mut cam, Feature::Tint, xu, 10).is_err());
        assert_eq!(cam.written, None);

        cam.range = Some(XuRange { min: 2, max: 20, default: 11 });
        let c = read_feature(&mut cam, Feature::Tint, xu).unwrap().unwrap();
        assert_eq!((c.min, c.max, c.default, c.value, c.step), (2, 20, 11, 12, 1));
        for (value, raw) in [(15, 15), (60, 20), (0, 2), (-5, 2)] {
            write_feature(&mut cam, Feature::Tint, xu, value).unwrap();
            assert_eq!(cam.written.as_deref(), Some(&[raw][..]), "{value}");
        }
    }

    /// GET_MIN / GET_MAX / GET_DEF answers make a range only when coherent.
    #[test]
    fn camera_ranges() {
        assert_eq!(XuRange::parse(&[0], &[100], &[50]), Some(XuRange { min: 0, max: 100, default: 50 }));
        assert_eq!(XuRange::parse(&[0x10, 0], &[0, 1], &[0x80, 0]), Some(XuRange { min: 16, max: 256, default: 128 }));
        assert_eq!(XuRange::parse(&[5], &[5], &[5]), None, "empty");
        assert_eq!(XuRange::parse(&[9], &[1], &[5]), None, "reversed");
        assert_eq!(XuRange::parse(&[0], &[10], &[11]), None, "default outside");
        assert_eq!(XuRange::parse(&[], &[], &[]), None);
        assert_eq!(XuRange::parse(&[0; 5], &[1; 5], &[0; 5]), None, "longer than a u32");
    }

    #[test]
    fn audio_mode_names() {
        assert_eq!(audio_mode_value(&serde_json::json!("MONO")), Some(AUDIO_MONO));
        assert_eq!(audio_mode_value(&serde_json::json!(2)), Some(AUDIO_STEREO));
        assert_eq!(audio_mode_value(&serde_json::json!("INVALID_MODE")), None);
        assert_eq!(audio_mode_value(&serde_json::json!(0)), None);
        assert_eq!(audio_mode_name(AUDIO_STEREO), Some("STEREO"));
    }

    /// G HUB's preview status → `Webcam.Orientation.Mode`.
    #[test]
    fn orientations() {
        let names: Vec<_> = (0..5).map(orientation_of).collect();
        assert_eq!(names, ["LANDSCAPE_RIGHT", "LANDSCAPE_LEFT", "PORTRAIT_UP", "PORTRAIT_DOWN", "INVALID_ORIENTATION"]);
    }

    /// F-CAM-18: G HUB's table of 0x091D / 0x0944 (video pipe ids 2…5 at
    /// selectors 0x12, 0x14, 0x13, 0x15, one byte each); nothing on the
    /// StreamCam or the BRIO.
    #[test]
    fn pro_controls_by_model() {
        let pro = 0x0944;
        let want = [
            (Feature::Tint, 0x12),
            (Feature::Vibrance, 0x14),
            (Feature::ExposureCompensation, 0x13),
            (Feature::TemperatureCompensation, 0x15),
        ];
        for (f, selector) in want {
            assert_eq!(f.xu(pro), Some(Xu { unit: XU_VIDEO_PIPE, selector, len: 1 }), "{f:?}");
            assert_eq!(f.xu(0x091D), f.xu(pro));
            assert_eq!(f.xu(0x0893), None, "StreamCam: {f:?}");
            assert_eq!(f.xu(0x085E), None, "BRIO: {f:?}");
        }
        assert_eq!(Feature::Fov.xu(pro), Some(Xu { unit: XU_VIDEO_PIPE, selector: 5, len: 1 }));
        assert!(Feature::LISTED.iter().all(|f| Feature::by_name(f.name()) == Some(*f)));
    }

    /// The raw byte is the card value; writes are clamped to the camera's
    /// range, and refused without one.
    #[test]
    fn pro_control_values() {
        let range = Some(XuRange { min: 0, max: 100, default: 50 });
        let tint = Feature::Tint.control(&[60], range).unwrap();
        assert_eq!(
            (tint.name.as_str(), tint.min, tint.max, tint.default, tint.value, tint.step),
            ("tint", 0, 100, 50, 60, 1)
        );
        assert_eq!(Feature::Tint.control(&[60], None), None, "no range: not listed");
        let wide = Some(XuRange { min: 0, max: 255, default: 128 });
        let ec = Feature::ExposureCompensation.control(&[200], wide).unwrap();
        assert_eq!((ec.name.as_str(), ec.max, ec.default, ec.value), ("exposureCompensation", 255, 128, 200));
        let mut b = [0u8];
        assert_eq!(Feature::TemperatureCompensation.encode(75, &mut b, range), Some(()));
        assert_eq!(b, [75]);
        assert_eq!(Feature::Vibrance.encode(101, &mut b, range), Some(()));
        assert_eq!(b, [100], "clamped to the camera's maximum");
        assert_eq!(Feature::Tint.encode(-1, &mut b, range), Some(()));
        assert_eq!(b, [0]);
        assert_eq!(Feature::ExposureCompensation.encode(255, &mut b, wide), Some(()));
        assert_eq!(b, [255]);
        assert_eq!(Feature::Tint.encode(10, &mut b, None), None, "no range: not written");
    }

    /// F-CAM-16: only the microphone switch restarts the camera.
    #[test]
    fn restarting_controls() {
        assert!(restarts_camera("microphoneEnabled"));
        for name in ["fov", "audioMode", "tint", "brightness", "unknown"] {
            assert!(!restarts_camera(name), "{name}");
        }
    }

    #[test]
    fn streamcam_model() {
        assert_eq!(model(0x0893), Some(("streamcam", "StreamCam")));
        assert_eq!(model(0x1234), None);
    }
}
