//! Feature 0x0001 FeatureSet: `getCount` (fn 0, root excluded) and
//! `getFeatureID(index)` (fn 1 → id, flags, version).

use super::{be16, byte, call, FeatureEntry, FeatureFlags};
use crate::error::Result;
use crate::hidpp::Channel;

/// Number of features, *not* counting the root feature.
pub fn count(ch: &mut Channel, idx: u8) -> Result<u8> {
    byte(&call(ch, idx, 0, &[])?, 0)
}

/// Feature at table position `index`.
pub fn feature_at(ch: &mut Channel, idx: u8, index: u8) -> Result<FeatureEntry> {
    let p = call(ch, idx, 1, &[index])?;
    Ok(FeatureEntry {
        index,
        id: be16(&p, 0)?,
        flags: FeatureFlags(byte(&p, 2)?),
        version: byte(&p, 3)?,
    })
}

/// Whole feature table, root (index 0) included.
pub fn enumerate(ch: &mut Channel, idx: u8) -> Result<Vec<FeatureEntry>> {
    let n = count(ch, idx)?;
    (0..=n).map(|i| feature_at(ch, idx, i)).collect()
}
