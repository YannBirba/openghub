//! Feature 0x0005 DeviceName/Type: `getDeviceNameCount` (fn 0),
//! `getDeviceName(charIndex)` (fn 1, returns a chunk of ASCII/UTF-8),
//! `getDeviceType` (fn 2).

use super::{byte, call};
use crate::error::Result;
use crate::hidpp::Channel;

/// Device type codes of feature 0x0005 (HID++ 2.0 spec; Solaar `DEVICE_KIND`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum DeviceKind {
    Keyboard,
    RemoteControl,
    Numpad,
    Mouse,
    Trackpad,
    Trackball,
    Presenter,
    Receiver,
    Headset,
    Webcam,
    SteeringWheel,
    Joystick,
    Gamepad,
    Dock,
    Speaker,
    Microphone,
    IlluminationLight,
    ProgrammableController,
    CarSimPedals,
    Adapter,
    Other(u8),
}

impl From<u8> for DeviceKind {
    fn from(v: u8) -> Self {
        use DeviceKind::*;
        match v {
            0 => Keyboard,
            1 => RemoteControl,
            2 => Numpad,
            3 => Mouse,
            4 => Trackpad,
            5 => Trackball,
            6 => Presenter,
            7 => Receiver,
            8 => Headset,
            9 => Webcam,
            10 => SteeringWheel,
            11 => Joystick,
            12 => Gamepad,
            13 => Dock,
            14 => Speaker,
            15 => Microphone,
            16 => IlluminationLight,
            17 => ProgrammableController,
            18 => CarSimPedals,
            19 => Adapter,
            o => Other(o),
        }
    }
}

/// Name length in bytes.
pub fn name_len(ch: &mut Channel, idx: u8) -> Result<u8> {
    byte(&call(ch, idx, 0, &[])?, 0)
}

/// Full marketing name, assembled chunk by chunk.
pub fn name(ch: &mut Channel, idx: u8) -> Result<String> {
    let len = usize::from(name_len(ch, idx)?);
    let mut bytes = Vec::with_capacity(len);
    while bytes.len() < len {
        let off = u8::try_from(bytes.len()).unwrap_or(u8::MAX);
        let chunk = call(ch, idx, 1, &[off])?;
        let take = (len - bytes.len()).min(chunk.len());
        if take == 0 {
            break;
        }
        bytes.extend_from_slice(&chunk[..take]);
    }
    let s = String::from_utf8_lossy(&bytes);
    Ok(s.trim_end_matches('\0').to_string())
}

/// Device type.
pub fn kind(ch: &mut Channel, idx: u8) -> Result<DeviceKind> {
    Ok(byte(&call(ch, idx, 2, &[])?, 0)?.into())
}
