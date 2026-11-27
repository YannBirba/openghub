//! Features 0x40A0 FnInversion, 0x40A2 NewFnInversion and 0x40A3
//! FnInversion (multi-host): which of the F1…F12 functions and the
//! special (media) functions a key sends without Fn.
//!
//! * 0x40A0: fn 0 `getFnInversion` → `state` (bit 0); fn 1
//!   `setFnInversion(state)`.
//! * 0x40A2: fn 0 `getGlobalFnInversion` → `state, defaultState` (bit 0
//!   each); fn 1 `setGlobalFnInversion(state)`.
//! * 0x40A3: fn 0 `getGlobalFnInversion(host)` → `host, state, …`; fn 1
//!   `setGlobalFnInversion(host, state)`. The host is the current host of
//!   0x1815 HostsInfo (`getHostInfo` byte 3), else `0xFF`.
//!
//! Sources: Solaar `settings_templates.py` (`FnSwap`, `NewFnSwap`,
//! `K375sFnSwap`: read fn 0x00, write fn 0x10, `true_value` 0x01,
//! `read_skip_byte_count` 1 and the HostsInfo host prefix for 0x40A3) and
//! `hidpp20.py` (`get_new_fn_inversion`: bytes `inverted, default`).
//! HYPOTHESIS: byte 2 of the 0x40A3 reply is the default state (G HUB's
//! `keyboard.FnInverted` carries `defaultState` and `hostIndex`; Solaar
//! does not read it).

use super::{byte, call, ids};
use crate::error::{Error, Result};
use crate::hidpp::Channel;

/// Host index meaning "the host in use" for 0x40A3.
pub const CURRENT_HOST: u8 = 0xFF;

/// Which of the three features a device has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    /// 0x40A0.
    Legacy,
    /// 0x40A2.
    Global,
    /// 0x40A3, per host.
    MultiHost,
}

impl Variant {
    /// Every variant, in the order a device is searched for them.
    pub const ALL: [Variant; 3] = [Variant::Global, Variant::MultiHost, Variant::Legacy];

    /// Feature id.
    pub fn feature(self) -> u16 {
        match self {
            Variant::Legacy => ids::FN_INVERSION,
            Variant::Global => ids::NEW_FN_INVERSION,
            Variant::MultiHost => ids::MULTI_HOST_FN_INVERSION,
        }
    }

    /// Variant of a feature id.
    pub fn of(feature: u16) -> Option<Variant> {
        Variant::ALL.into_iter().find(|v| v.feature() == feature)
    }
}

/// State read from the device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FnInversion {
    /// The special functions are sent without Fn (Solaar: "fn-swap" set).
    pub inverted: bool,
    /// Factory state (0x40A2 / 0x40A3 only).
    pub default_inverted: Option<bool>,
    /// Host the state belongs to (0x40A3 only).
    pub host: Option<u8>,
}

/// Parameters of `get…` (`host` only for 0x40A3).
pub fn get_params(v: Variant, host: u8) -> ([u8; 1], usize) {
    match v {
        Variant::MultiHost => ([host], 1),
        _ => ([0], 0),
    }
}

/// Decodes the `get…` reply.
pub fn parse(v: Variant, p: &[u8]) -> Result<FnInversion> {
    let bit = |i| byte(p, i).map(|b| b & 0x01 != 0);
    Ok(match v {
        Variant::Legacy => FnInversion { inverted: bit(0)?, ..FnInversion::default() },
        Variant::Global => FnInversion { inverted: bit(0)?, default_inverted: Some(bit(1)?), host: None },
        Variant::MultiHost => FnInversion {
            inverted: bit(1)?,
            default_inverted: bit(2).ok(),
            host: Some(byte(p, 0)?),
        },
    })
}

/// Parameters of `set…`.
pub fn set_params(v: Variant, host: u8, inverted: bool) -> ([u8; 2], usize) {
    let s = u8::from(inverted);
    match v {
        Variant::MultiHost => ([host, s], 2),
        _ => ([s, 0], 1),
    }
}

/// Host index to address with 0x40A3: the current host of 0x1815
/// HostsInfo (`hosts_info` = its feature index), else [`CURRENT_HOST`].
pub fn current_host(ch: &mut Channel, hosts_info: Option<u8>) -> u8 {
    hosts_info
        .and_then(|i| call(ch, i, 0, &[]).ok())
        .and_then(|r| r.params().get(3).copied())
        .unwrap_or(CURRENT_HOST)
}

/// Reads the state.
pub fn get(ch: &mut Channel, idx: u8, v: Variant, host: u8) -> Result<FnInversion> {
    let (params, n) = get_params(v, host);
    let r = call(ch, idx, 0, &params[..n])?;
    parse(v, r.params())
}

/// Writes the state.
pub fn set(ch: &mut Channel, idx: u8, v: Variant, host: u8, inverted: bool) -> Result<()> {
    let (params, n) = set_params(v, host, inverted);
    call(ch, idx, 1, &params[..n]).map(|_| ())
}

/// The variant a feature table announces (first of [`Variant::ALL`]).
pub fn variant_in(features: impl Fn(u16) -> bool) -> Result<Variant> {
    Variant::ALL
        .into_iter()
        .find(|v| features(v.feature()))
        .ok_or(Error::FeatureNotSupported(ids::FN_INVERSION))
}

#[cfg(test)]
mod tests {
    use super::{get_params, parse, set_params, Variant, CURRENT_HOST};

    #[test]
    fn encodes_each_variant() {
        assert_eq!(get_params(Variant::Legacy, CURRENT_HOST).1, 0);
        assert_eq!(get_params(Variant::MultiHost, 2), ([2], 1));
        assert_eq!(set_params(Variant::Legacy, CURRENT_HOST, true), ([1, 0], 1));
        assert_eq!(set_params(Variant::Global, CURRENT_HOST, false), ([0, 0], 1));
        assert_eq!(set_params(Variant::MultiHost, 1, true), ([1, 1], 2));
    }

    #[test]
    fn decodes_each_variant() {
        let l = parse(Variant::Legacy, &[0x01]).unwrap();
        assert!(l.inverted && l.default_inverted.is_none() && l.host.is_none());
        let g = parse(Variant::Global, &[0x00, 0x01]).unwrap();
        assert!(!g.inverted);
        assert_eq!(g.default_inverted, Some(true));
        let m = parse(Variant::MultiHost, &[0x02, 0x01, 0x00]).unwrap();
        assert!(m.inverted);
        assert_eq!((m.host, m.default_inverted), (Some(2), Some(false)));
        // Only bit 0 counts; a short reply is an error.
        assert!(!parse(Variant::Legacy, &[0x02]).unwrap().inverted);
        assert!(parse(Variant::Global, &[0x01]).is_err());
    }

    #[test]
    fn variants_map_to_features() {
        for v in Variant::ALL {
            assert_eq!(Variant::of(v.feature()), Some(v));
        }
        assert_eq!(Variant::of(0x4521), None);
    }
}
