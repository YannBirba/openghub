//! Feature 0x8100 OnboardProfiles.
//!
//! Functions (libratbag `CMD_ONBOARD_PROFILES_*`, Solaar `OnboardProfiles`):
//! * fn 0  `getProfilesDescription` → `memoryModel, profileFormat, macroFormat,
//!   profileCount, profileCountOOB, buttonCount, sectorCount, sectorSize(u16 BE),
//!   mechanicalLayout, variousInfo`
//! * fn 1  `setOnboardMode(mode)` / fn 2 `getOnboardMode` (1 = onboard, 2 = host)
//! * fn 3  `setCurrentProfile(u16 BE)` / fn 4 `getCurrentProfile` (u16 BE, sector-like id)
//! * fn 5  `memoryRead(sector u16, offset u16)` → 16 bytes. Reading past
//!   `sectorSize - 16` is refused by the firmware, so the last chunk is read at
//!   `sectorSize - 16` (libratbag `hidpp20_onboard_profiles_read_sector`).
//! * fn 6  `memoryAddrWrite(sector, offset, count)`, fn 7 `memoryWrite(16 bytes)`,
//!   fn 8 `memoryWriteEnd`
//! * fn 11 `getCurrentDpiIndex` / fn 12 `setCurrentDpiIndex`
//!
//! Memory map (memory model 1, "G402"): sector `0x0000` = profile directory
//! (4-byte entries `sector(u16 BE), enabled, 0`, terminated by `FF FF`, CRC at
//! the end); user profiles in sectors `0x0001..`; read-only ROM (factory)
//! profiles at `0x0100 + n`.
//!
//! Safety: [`write_sector`] refuses sector 0 unless explicitly allowed, any
//! ROM / out-of-range sector, wrong lengths and invalid CRCs.

pub mod macros;
pub mod profile;

use super::{be16, byte, call};
use crate::crc;
use crate::error::{Error, Result};
use crate::hidpp::Channel;
pub use profile::{ButtonBinding, OnboardProfile};

/// Directory sector.
pub const DIRECTORY_SECTOR: u16 = 0x0000;
/// First ROM (factory, read-only) sector.
pub const ROM_BASE: u16 = 0x0100;

/// Onboard / host mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum OnboardMode {
    NoChange,
    /// Device runs from its stored profiles.
    Onboard,
    /// Host software drives the device.
    Host,
    Other(u8),
}

impl From<u8> for OnboardMode {
    fn from(v: u8) -> Self {
        match v {
            0 => Self::NoChange,
            1 => Self::Onboard,
            2 => Self::Host,
            o => Self::Other(o),
        }
    }
}

impl From<OnboardMode> for u8 {
    fn from(m: OnboardMode) -> u8 {
        match m {
            OnboardMode::NoChange => 0,
            OnboardMode::Onboard => 1,
            OnboardMode::Host => 2,
            OnboardMode::Other(o) => o,
        }
    }
}

/// `getProfilesDescription` reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct OnboardDescription {
    pub memory_model: u8,
    pub profile_format: u8,
    pub macro_format: u8,
    pub profile_count: u8,
    /// Number of ROM ("out of the box") profiles.
    pub profile_count_oob: u8,
    pub button_count: u8,
    pub sector_count: u8,
    pub sector_size: u16,
    pub mechanical_layout: u8,
    pub various_info: u8,
}

impl OnboardDescription {
    /// Decodes the reply parameters.
    pub fn decode(p: &[u8]) -> Result<Self> {
        Ok(Self {
            memory_model: byte(p, 0)?,
            profile_format: byte(p, 1)?,
            macro_format: byte(p, 2)?,
            profile_count: byte(p, 3)?,
            profile_count_oob: byte(p, 4)?,
            button_count: byte(p, 5)?,
            sector_count: byte(p, 6)?,
            sector_size: be16(p, 7)?,
            mechanical_layout: byte(p, 9)?,
            various_info: byte(p, 10)?,
        })
    }

    /// Encodes as reply parameters (used by the simulator).
    pub fn encode(&self) -> Vec<u8> {
        let [h, l] = self.sector_size.to_be_bytes();
        vec![
            self.memory_model,
            self.profile_format,
            self.macro_format,
            self.profile_count,
            self.profile_count_oob,
            self.button_count,
            self.sector_count,
            h,
            l,
            self.mechanical_layout,
            self.various_info,
        ]
    }

    /// G-Shift supported (`mechanicalLayout & 3 == 2`, libratbag).
    pub fn has_gshift(&self) -> bool {
        self.mechanical_layout & 0x03 == 0x02
    }

    /// DPI-shift button supported (`(mechanicalLayout >> 2) & 3 == 2`).
    pub fn has_dpi_shift(&self) -> bool {
        (self.mechanical_layout >> 2) & 0x03 == 0x02
    }

    /// Corded connection (`variousInfo & 7` ∈ {1, 4}).
    pub fn corded(&self) -> bool {
        matches!(self.various_info & 0x07, 1 | 4)
    }

    /// Wireless connection (`variousInfo & 7` ∈ {2, 4}).
    pub fn wireless(&self) -> bool {
        matches!(self.various_info & 0x07, 2 | 4)
    }

    /// Whether this crate understands the memory layout (model 1, formats 1–5).
    pub fn is_supported_layout(&self) -> bool {
        self.memory_model == 1
            && (1..=5).contains(&self.profile_format)
            && usize::from(self.sector_size) >= profile::MIN_SECTOR_SIZE
    }

    /// Is `sector` one of the user *profile* sectors (`1..=profile_count`)?
    pub fn is_user_profile_sector(&self, sector: u16) -> bool {
        sector >= 1
            && sector <= u16::from(self.profile_count)
            && sector < ROM_BASE
            && sector < u16::from(self.sector_count)
    }

    /// Is `sector` in the writable area after the profiles (macros, observed
    /// at sector 6 on the G502 HERO)?
    pub fn is_macro_sector(&self, sector: u16) -> bool {
        sector > u16::from(self.profile_count)
            && sector < ROM_BASE
            && sector < u16::from(self.sector_count)
    }
}

/// One profile-directory entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DirectoryEntry {
    pub sector: u16,
    pub enabled: bool,
}

/// Profile directory (sector 0).
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct ProfileDirectory {
    pub entries: Vec<DirectoryEntry>,
}

impl ProfileDirectory {
    /// Parses and CRC-checks a directory sector.
    pub fn parse(sector: &[u8]) -> Result<Self> {
        crc::check_sector(sector).map_err(|(stored, computed)| Error::Crc { stored, computed })?;
        let body = &sector[..sector.len() - 2];
        let mut entries = Vec::new();
        for c in body.as_chunks::<4>().0 {
            let s = u16::from_be_bytes([c[0], c[1]]);
            if s == 0xFFFF {
                break;
            }
            entries.push(DirectoryEntry {
                sector: s,
                enabled: c[2] != 0,
            });
        }
        Ok(Self { entries })
    }

    /// Serializes (entries, `FF FF 00 00`, `0xFF` fill, CRC), libratbag layout.
    pub fn to_sector(&self, sector_size: usize) -> Result<Vec<u8>> {
        if 4 * self.entries.len() + 4 + 2 > sector_size {
            return Err(Error::InvalidArgument(
                "directory does not fit in sector".into(),
            ));
        }
        let mut d = Vec::with_capacity(sector_size);
        for e in &self.entries {
            let [h, l] = e.sector.to_be_bytes();
            d.extend_from_slice(&[h, l, u8::from(e.enabled), 0]);
        }
        d.extend_from_slice(&[0xFF, 0xFF, 0x00, 0x00]);
        d.resize(sector_size, 0xFF);
        crc::seal_sector(&mut d);
        Ok(d)
    }
}

/// `getProfilesDescription`.
pub fn description(ch: &mut Channel, idx: u8) -> Result<OnboardDescription> {
    OnboardDescription::decode(&call(ch, idx, 0, &[])?)
}

/// `getOnboardMode`.
pub fn get_mode(ch: &mut Channel, idx: u8) -> Result<OnboardMode> {
    Ok(byte(&call(ch, idx, 2, &[])?, 0)?.into())
}

/// `setOnboardMode`.
pub fn set_mode(ch: &mut Channel, idx: u8, mode: OnboardMode) -> Result<()> {
    call(ch, idx, 1, &[mode.into()]).map(|_| ())
}

/// `getCurrentProfile` (sector-like id: `0x0001..` user, `0x0101..` ROM).
pub fn get_current_profile(ch: &mut Channel, idx: u8) -> Result<u16> {
    be16(&call(ch, idx, 4, &[])?, 0)
}

/// `setCurrentProfile`.
pub fn set_current_profile(ch: &mut Channel, idx: u8, profile: u16) -> Result<()> {
    call(ch, idx, 3, &profile.to_be_bytes()).map(|_| ())
}

/// `getCurrentDpiIndex`.
pub fn get_current_dpi_index(ch: &mut Channel, idx: u8) -> Result<u8> {
    byte(&call(ch, idx, 11, &[])?, 0)
}

/// `setCurrentDpiIndex` (0..=4).
pub fn set_current_dpi_index(ch: &mut Channel, idx: u8, level: u8) -> Result<()> {
    if usize::from(level) >= profile::DPI_LEVELS {
        return Err(Error::InvalidArgument(format!("DPI index {level} > 4")));
    }
    call(ch, idx, 12, &[level]).map(|_| ())
}

/// `memoryRead` of 16 bytes.
pub fn memory_read(ch: &mut Channel, idx: u8, sector: u16, offset: u16) -> Result<[u8; 16]> {
    let [sh, sl] = sector.to_be_bytes();
    let [oh, ol] = offset.to_be_bytes();
    let p = call(ch, idx, 5, &[sh, sl, oh, ol])?;
    let mut out = [0u8; 16];
    let src = p
        .get(..16)
        .ok_or_else(|| Error::Protocol("memoryRead reply is not a long report".into()))?;
    out.copy_from_slice(src);
    Ok(out)
}

/// Reads a whole sector of `size` bytes (handles the unaligned last chunk).
pub fn read_sector(ch: &mut Channel, idx: u8, sector: u16, size: u16) -> Result<Vec<u8>> {
    let size = usize::from(size);
    if size < 16 {
        return Err(Error::InvalidArgument(format!("sector size {size} < 16")));
    }
    let mut data = vec![0u8; size];
    let mut off = 0usize;
    while off < size {
        let at = off.min(size - 16);
        let chunk = memory_read(ch, idx, sector, at as u16)?;
        data[at..at + 16].copy_from_slice(&chunk);
        off = at + 16;
    }
    Ok(data)
}

/// Options for [`write_sector`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WriteOptions {
    /// Allow writing the profile directory (sector 0). Off by default.
    pub allow_directory: bool,
    /// Allow writing sectors after the profiles (macro area). Off by default.
    pub allow_macro_sectors: bool,
}

/// Writes a whole sector after safety checks:
/// * `data.len() == sector_size` and its trailing CRC is valid,
/// * never a ROM sector (`>= 0x0100`) nor beyond `sector_count`,
/// * sector 0 only with [`WriteOptions::allow_directory`], and only if it
///   parses as a directory pointing at user profile sectors,
/// * macro-area sectors only with [`WriteOptions::allow_macro_sectors`].
pub fn write_sector(
    ch: &mut Channel,
    idx: u8,
    desc: &OnboardDescription,
    sector: u16,
    data: &[u8],
    opts: WriteOptions,
) -> Result<()> {
    check_write(desc, sector, data, opts)?;
    let len = u16::try_from(data.len()).map_err(|_| Error::InvalidArgument("too long".into()))?;
    let [sh, sl] = sector.to_be_bytes();
    let [lh, ll] = len.to_be_bytes();
    call(ch, idx, 6, &[sh, sl, 0, 0, lh, ll])?;
    for chunk in data.chunks(16) {
        let mut buf = [0u8; 16];
        buf[..chunk.len()].copy_from_slice(chunk);
        call(ch, idx, 7, &buf)?;
    }
    call(ch, idx, 8, &[]).map(|_| ())
}

/// Pure validation used by [`write_sector`] (exposed for tests / dry runs).
pub fn check_write(
    desc: &OnboardDescription,
    sector: u16,
    data: &[u8],
    opts: WriteOptions,
) -> Result<()> {
    if data.len() != usize::from(desc.sector_size) {
        return Err(Error::Unsafe(format!(
            "data length {} != sector size {}",
            data.len(),
            desc.sector_size
        )));
    }
    crc::check_sector(data).map_err(|(stored, computed)| Error::Crc { stored, computed })?;
    if sector >= ROM_BASE || sector >= u16::from(desc.sector_count) {
        return Err(Error::Unsafe(format!(
            "sector 0x{sector:04X} is not writable"
        )));
    }
    if sector == DIRECTORY_SECTOR {
        if !opts.allow_directory {
            return Err(Error::Unsafe(
                "refusing to write the profile directory (sector 0)".into(),
            ));
        }
        let dir = ProfileDirectory::parse(data)?;
        if dir.entries.is_empty()
            || dir
                .entries
                .iter()
                .any(|e| !desc.is_user_profile_sector(e.sector))
        {
            return Err(Error::Unsafe(
                "directory references non-user sectors".into(),
            ));
        }
    } else if desc.is_user_profile_sector(sector) {
        OnboardProfile::parse(data)?;
    } else if !opts.allow_macro_sectors {
        return Err(Error::Unsafe(format!(
            "sector 0x{sector:04X} is in the macro area (not allowed)"
        )));
    }
    Ok(())
}

/// One step of a defragmentation: the profile stored in sector `from` is
/// copied to sector `to`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DefragMove {
    pub from: u16,
    pub to: u16,
}

/// Outcome of a defragmentation.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct DefragReport {
    /// Copies made (empty: the profiles were already contiguous).
    pub moves: Vec<DefragMove>,
    /// Current profile `(before, after)` when it had to follow its sector.
    pub current: Option<(u16, u16)>,
}

/// Plan of a defragmentation of the profile area (F-ONB-07): directory entry
/// `n` (0-based) gets user sector `n + 1`, in directory order, so the
/// profiles in use occupy contiguous sectors from sector 1. Returns the
/// copies to make (entries already in place are not copied) and the new
/// directory (same order, same enabled flags).
///
/// The macro area is not touched: buttons address macros by absolute
/// `sector:offset`, which stay valid. HYPOTHESIS: G HUB's
/// `MemoryManager::defragment` (devices with a file system) is not
/// observed; this is the closest operation on the 0x8100 layout.
pub fn defragment_plan(
    desc: &OnboardDescription,
    dir: &ProfileDirectory,
) -> Result<(Vec<DefragMove>, ProfileDirectory)> {
    let mut moves = Vec::new();
    let mut entries = Vec::with_capacity(dir.entries.len());
    for (n, e) in dir.entries.iter().enumerate() {
        let to = u16::try_from(n + 1).map_err(|_| Error::Unsafe("directory too long".into()))?;
        if !desc.is_user_profile_sector(to) {
            return Err(Error::Unsafe(format!(
                "directory entry {} has no user profile sector to move to",
                n + 1
            )));
        }
        if !desc.is_user_profile_sector(e.sector) {
            return Err(Error::Unsafe(format!(
                "directory entry {} points at sector 0x{:04X}, not a user profile sector",
                n + 1,
                e.sector
            )));
        }
        if e.sector != to {
            moves.push(DefragMove { from: e.sector, to });
        }
        entries.push(DirectoryEntry { sector: to, enabled: e.enabled });
    }
    Ok((moves, ProfileDirectory { entries }))
}

/// One profile slot as read from the device.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ProfileSlot {
    /// 1-based slot number.
    pub slot: u8,
    /// User sector of this slot.
    pub sector: u16,
    pub enabled: bool,
    /// Sector the data was actually read from (ROM when the user one was invalid).
    pub source_sector: u16,
    pub from_rom: bool,
    /// Bytes of the user sector that differ from erased flash (0xFF); 0 for
    /// a ROM fallback. Used for the per-slot occupancy.
    pub used_bytes: u16,
    pub profile: OnboardProfile,
}

/// Snapshot of the onboard memory.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct OnboardProfiles {
    pub description: OnboardDescription,
    pub mode: OnboardMode,
    /// `getCurrentProfile` value.
    pub active: u16,
    pub directory_valid: bool,
    pub slots: Vec<ProfileSlot>,
    /// Share of the user profile and macro sectors that holds data, in
    /// percent. HYPOTHESIS: G HUB's own "% used" formula is not observed.
    pub storage_used_percent: u8,
}

/// Bytes of a sector that differ from erased flash.
fn used_count(sector: &[u8]) -> u16 {
    u16::try_from(sector.iter().filter(|b| **b != 0xFF).count()).unwrap_or(u16::MAX)
}

/// Reads description, mode, directory and every profile (read-only).
/// Invalid user sectors fall back to ROM profiles like libratbag does.
pub fn read_all(ch: &mut Channel, idx: u8) -> Result<OnboardProfiles> {
    let desc = description(ch, idx)?;
    if !desc.is_supported_layout() {
        return Err(Error::Protocol(format!(
            "unsupported onboard memory layout (model {}, format {}, sector size {})",
            desc.memory_model, desc.profile_format, desc.sector_size
        )));
    }
    let mode = get_mode(ch, idx)?;
    let active = get_current_profile(ch, idx)?;
    let dir_raw = read_sector(ch, idx, DIRECTORY_SECTOR, desc.sector_size)?;
    let dir = ProfileDirectory::parse(&dir_raw).ok();
    let directory_valid = dir.is_some();
    let entries: Vec<DirectoryEntry> = match dir {
        Some(d) => d
            .entries
            .into_iter()
            .take(usize::from(desc.profile_count))
            .collect(),
        None => (1..=u16::from(desc.profile_count))
            .map(|s| DirectoryEntry {
                sector: s,
                enabled: s == 1,
            })
            .collect(),
    };
    let rom_count = u16::from(desc.profile_count_oob.max(1));
    let mut slots = Vec::with_capacity(entries.len());
    for (i, e) in entries.iter().enumerate() {
        let n = u16::try_from(i).unwrap_or(0);
        let mut used_bytes = 0;
        let user = if directory_valid && desc.is_user_profile_sector(e.sector) {
            read_sector(ch, idx, e.sector, desc.sector_size)
                .ok()
                .and_then(|d| {
                    used_bytes = used_count(&d);
                    OnboardProfile::parse(&d).ok()
                })
        } else {
            None
        };
        let (profile, source, from_rom) = match user {
            Some(p) => (p, e.sector, false),
            None => {
                let rom = ROM_BASE + 1 + n.min(rom_count - 1);
                let d = read_sector(ch, idx, rom, desc.sector_size)?;
                (OnboardProfile::parse_unchecked(&d)?, rom, true)
            }
        };
        slots.push(ProfileSlot {
            slot: u8::try_from(i + 1).unwrap_or(u8::MAX),
            sector: e.sector,
            enabled: e.enabled,
            source_sector: source,
            from_rom,
            used_bytes: if from_rom { 0 } else { used_bytes },
            profile,
        });
    }
    let (mut used, mut total) = (0u64, 0u64);
    for sector in 1..u16::from(desc.sector_count) {
        if !(desc.is_user_profile_sector(sector) || desc.is_macro_sector(sector)) {
            continue;
        }
        if let Ok(d) = read_sector(ch, idx, sector, desc.sector_size) {
            used += u64::from(used_count(&d));
            total += d.len() as u64;
        }
    }
    let storage_used_percent =
        (used * 100 + total / 2).checked_div(total).map_or(0, |p| u8::try_from(p).unwrap_or(100));
    Ok(OnboardProfiles {
        description: desc,
        mode,
        active,
        directory_valid,
        slots,
        storage_used_percent,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn desc() -> OnboardDescription {
        OnboardDescription {
            memory_model: 1,
            profile_format: 2,
            macro_format: 1,
            profile_count: 5,
            profile_count_oob: 1,
            button_count: 11,
            sector_count: 16,
            sector_size: 255,
            mechanical_layout: 0x0A,
            various_info: 0x01,
        }
    }

    #[test]
    fn defragment_plan_compacts_in_directory_order() {
        let d = desc();
        let e = |sector, enabled| DirectoryEntry { sector, enabled };
        let dir = ProfileDirectory { entries: vec![e(4, true), e(2, false), e(5, true)] };
        let (moves, out) = defragment_plan(&d, &dir).unwrap();
        assert_eq!(moves, vec![DefragMove { from: 4, to: 1 }, DefragMove { from: 5, to: 3 }]);
        assert_eq!(out.entries, vec![e(1, true), e(2, false), e(3, true)]);
        // Already contiguous: nothing to copy.
        let (moves, again) = defragment_plan(&d, &out).unwrap();
        assert!(moves.is_empty());
        assert_eq!(again, out);
        // Never from or to a non-user sector.
        let rom = ProfileDirectory { entries: vec![e(0x0101, true)] };
        assert!(matches!(defragment_plan(&d, &rom), Err(Error::Unsafe(_))));
        let long = ProfileDirectory { entries: (1..=6).map(|s| e(s.min(5), true)).collect() };
        assert!(matches!(defragment_plan(&d, &long), Err(Error::Unsafe(_))));
    }

    #[test]
    fn description_roundtrip() {
        let d = desc();
        assert_eq!(OnboardDescription::decode(&d.encode()).unwrap(), d);
        assert!(d.has_gshift() && d.has_dpi_shift() && d.corded() && !d.wireless());
        assert!(d.is_supported_layout());
    }

    #[test]
    fn directory_roundtrip() {
        let dir = ProfileDirectory {
            entries: (1..=5)
                .map(|s| DirectoryEntry {
                    sector: s,
                    enabled: s <= 3,
                })
                .collect(),
        };
        let raw = dir.to_sector(255).unwrap();
        assert_eq!(&raw[..8], &[0, 1, 1, 0, 0, 2, 1, 0]);
        assert_eq!(&raw[20..24], &[0xFF, 0xFF, 0, 0]);
        assert_eq!(ProfileDirectory::parse(&raw).unwrap(), dir);
    }

    #[test]
    fn write_safety() {
        let d = desc();
        let prof = OnboardProfile::blank().to_sector(255).unwrap();
        let o = WriteOptions::default();
        assert!(check_write(&d, 1, &prof, o).is_ok());
        assert!(matches!(
            check_write(&d, 0, &prof, o),
            Err(Error::Unsafe(_))
        ));
        assert!(matches!(
            check_write(&d, 0x0101, &prof, o),
            Err(Error::Unsafe(_))
        ));
        assert!(matches!(
            check_write(&d, 16, &prof, o),
            Err(Error::Unsafe(_))
        ));
        assert!(matches!(
            check_write(&d, 1, &prof[..254], o),
            Err(Error::Unsafe(_))
        ));
        let mut bad = prof.clone();
        bad[3] ^= 1;
        assert!(matches!(
            check_write(&d, 1, &bad, o),
            Err(Error::Crc { .. })
        ));
        let dir = ProfileDirectory {
            entries: vec![DirectoryEntry {
                sector: 1,
                enabled: true,
            }],
        }
        .to_sector(255)
        .unwrap();
        let allow = WriteOptions {
            allow_directory: true,
            ..WriteOptions::default()
        };
        assert!(matches!(
            check_write(&d, 6, &prof, o),
            Err(Error::Unsafe(_))
        ));
        let macros = WriteOptions {
            allow_macro_sectors: true,
            ..WriteOptions::default()
        };
        assert!(check_write(&d, 6, &prof, macros).is_ok());
        assert!(check_write(&d, 0, &dir, allow).is_ok());
        let evil = ProfileDirectory {
            entries: vec![DirectoryEntry {
                sector: 0x0101,
                enabled: true,
            }],
        }
        .to_sector(255)
        .unwrap();
        assert!(check_write(&d, 0, &evil, allow).is_err());
    }
}
