//! Feature 0x0000 Root: `getFeature` (fn 0) and `ping`/protocol version (fn 1).
//! The root feature is always at index 0.

use super::{byte, call, FeatureEntry, FeatureFlags};
use crate::error::Result;
use crate::hidpp::{Channel, ProtocolVersion};

/// Root is always at feature index 0.
pub const INDEX: u8 = 0x00;

/// `getFeature(featureId)` → entry, or `None` when the device lacks it
/// (index 0 returned for any id other than 0x0000).
pub fn get_feature(ch: &mut Channel, feature_id: u16) -> Result<Option<FeatureEntry>> {
    let p = call(ch, INDEX, 0, &feature_id.to_be_bytes())?;
    let index = byte(&p, 0)?;
    if index == 0 && feature_id != 0 {
        return Ok(None);
    }
    Ok(Some(FeatureEntry {
        index,
        id: feature_id,
        flags: FeatureFlags(byte(&p, 1)?),
        version: byte(&p, 2)?,
    }))
}

/// `getProtocolVersion` / ping.
pub fn protocol_version(ch: &mut Channel) -> Result<ProtocolVersion> {
    ch.ping(0x5A)
}

