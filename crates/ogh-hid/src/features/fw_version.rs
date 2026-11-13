//! Feature 0x0003 DeviceFwVersion: `getEntityCount` (fn 0) and
//! `getFwInfo(entity)` (fn 1).
//!
//! fn 0 reply: `count, unitId[4], transport[2], modelId[6], extendedModelId`.
//! fn 1 reply: `type, prefix[3] (ASCII), number (BCD), revision (BCD),
//! build (u16 BE), active flag, transport PID (u16 BE), extra[5]`.
//! Layout as decoded by Solaar (`hidpp20.get_firmware`, struct `!B3sBBH`).

use super::{be16, byte, call};
use crate::error::Result;
use crate::hidpp::Channel;

/// Kind of firmware entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum FirmwareKind {
    MainApplication,
    Bootloader,
    Hardware,
    Touchpad,
    OpticalSensor,
    Softdevice,
    RfCompanion,
    FactoryApplication,
    RgbCustomEffect,
    MotorDrive,
    Other(u8),
}

impl From<u8> for FirmwareKind {
    fn from(v: u8) -> Self {
        match v & 0x0F {
            0 => Self::MainApplication,
            1 => Self::Bootloader,
            2 => Self::Hardware,
            3 => Self::Touchpad,
            4 => Self::OpticalSensor,
            5 => Self::Softdevice,
            6 => Self::RfCompanion,
            7 => Self::FactoryApplication,
            8 => Self::RgbCustomEffect,
            9 => Self::MotorDrive,
            o => Self::Other(o),
        }
    }
}

/// Entity count + identifiers.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FwSummary {
    pub entity_count: u8,
    /// Unit id as hex string (8 digits), empty when the reply is short.
    pub unit_id: String,
    /// Model id as hex string (12 digits).
    pub model_id: String,
}

/// One firmware entity.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FirmwareInfo {
    pub kind: FirmwareKind,
    pub prefix: String,
    pub number: u8,
    pub revision: u8,
    pub build: u16,
    pub active: bool,
    pub transport_pid: u16,
}

impl FirmwareInfo {
    /// Version string in the usual Logitech form, e.g. `U1 08.03.B0017`.
    pub fn version_string(&self) -> String {
        format!(
            "{} {:02X}.{:02X}.B{:04X}",
            self.prefix.trim_end(),
            self.number,
            self.revision,
            self.build
        )
    }

    /// Decodes a `getFwInfo` reply.
    pub fn decode(p: &[u8]) -> Result<Self> {
        let prefix = p
            .get(1..4)
            .map(|b| {
                b.iter()
                    .filter(|c| c.is_ascii_graphic() || **c == b' ')
                    .map(|c| char::from(*c))
                    .collect()
            })
            .unwrap_or_default();
        Ok(Self {
            kind: byte(p, 0)?.into(),
            prefix,
            number: byte(p, 4)?,
            revision: byte(p, 5)?,
            build: be16(p, 6)?,
            active: p.get(8).is_some_and(|b| b & 1 != 0),
            transport_pid: be16(p, 9).unwrap_or(0),
        })
    }
}

fn hexs(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect()
}

/// `getEntityCount`.
pub fn summary(ch: &mut Channel, idx: u8) -> Result<FwSummary> {
    let p = call(ch, idx, 0, &[])?;
    Ok(FwSummary {
        entity_count: byte(&p, 0)?,
        unit_id: p.get(1..5).map(hexs).unwrap_or_default(),
        model_id: p.get(7..13).map(hexs).unwrap_or_default(),
    })
}

/// `getFwInfo(entity)`.
pub fn info(ch: &mut Channel, idx: u8, entity: u8) -> Result<FirmwareInfo> {
    FirmwareInfo::decode(&call(ch, idx, 1, &[entity])?)
}

/// All entities.
pub fn all(ch: &mut Channel, idx: u8) -> Result<(FwSummary, Vec<FirmwareInfo>)> {
    let s = summary(ch, idx)?;
    let list = (0..s.entity_count)
        .map(|e| info(ch, idx, e))
        .collect::<Result<Vec<_>>>()?;
    Ok((s, list))
}
