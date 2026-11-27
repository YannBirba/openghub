//! F-DPI-12 advanced DPI: per-level Y DPI and lift-off distance next to the
//! level values (X), and local sensitivity presets.
//!
//! The level values of [`MouseSettings::dpi_levels`] are the X axis; the
//! extra columns live in [`AdvancedDpi::rows`], one per level, kept aligned
//! with the levels when they are added, removed or sorted. The table goes
//! to the agent as the card's `advancedDpiTable` (G HUB renderer shape:
//! `entries {"1": {dpi, dpiX, dpiY, asymmetric, lod, disabled}}`).
//!
//! Presets follow G HUB's naming rules (`ADVANCED_DPI_NEW_PRESET_NAME N`,
//! `ADVANCED_DPI_PRESET_COPY_PREFIX name N`). HYPOTHESIS: they are kept by
//! the UI for the session only (G HUB stores them as
//! `MOUSE_SETTINGS_ADVANCED` cards; not done here).

use serde_json::{json, Map, Value};

use crate::mock::{DpiCaps, MouseSettings};

/// LOD values of the cards (`ADVANCED_DPI_CANVAS_ADVANCED_LOD_VALUE_<lod-1>`).
pub const LOD_LOW: u8 = 1;
pub const LOD_MEDIUM: u8 = 2;
pub const LOD_HIGH: u8 = 3;

/// What the sensor offers (`dpiInfo.supportsAsymmetric / supportsLod`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AdvancedDpiCaps {
    pub asymmetric: bool,
    pub lod: bool,
}

/// Extra columns of one level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AdvancedRow {
    /// Y DPI; `None`: same as X.
    pub y: Option<u32>,
    /// `LOD_LOW..=LOD_HIGH`.
    pub lod: u8,
}

impl Default for AdvancedRow {
    fn default() -> Self {
        Self { y: None, lod: LOD_MEDIUM }
    }
}

/// Advanced part of the mouse settings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AdvancedDpi {
    /// X/Y and LOD in use (G HUB `advancedEnabled`).
    pub enabled: bool,
    /// One row per level.
    pub rows: Vec<AdvancedRow>,
}

impl AdvancedDpi {
    /// Rows resized to `n` levels (new rows: Y = X, medium LOD).
    pub fn fit(&mut self, n: usize) {
        self.rows.resize(n, AdvancedRow::default());
    }
}

/// Y of level `i` (X when not set separately).
pub fn level_y(m: &MouseSettings, i: usize) -> u32 {
    let x = m.dpi_levels.get(i).copied().unwrap_or(0);
    m.advanced.as_ref().and_then(|a| a.rows.get(i)).and_then(|r| r.y).unwrap_or(x)
}

/// LOD of level `i`.
pub fn level_lod(m: &MouseSettings, i: usize) -> u8 {
    m.advanced.as_ref().and_then(|a| a.rows.get(i)).map_or(LOD_MEDIUM, |r| r.lod)
}

/// A level was appended.
pub fn on_level_added(m: &mut MouseSettings) {
    let n = m.dpi_levels.len();
    if let Some(a) = m.advanced.as_mut() {
        a.fit(n);
    }
}

/// Level `i` was removed.
pub fn on_level_removed(m: &mut MouseSettings, i: usize) {
    if let Some(a) = m.advanced.as_mut() {
        if i < a.rows.len() {
            a.rows.remove(i);
        }
    }
}

/// Moves level `i`'s Y by `dir` steps (snapped to the grid); setting Y
/// back to X makes the level symmetric again. `false` at the range edge.
pub fn step_y(m: &mut MouseSettings, i: usize, dir: i32, caps: &DpiCaps) -> bool {
    let Some(x) = m.dpi_levels.get(i).copied() else { return false };
    let y = level_y(m, i);
    let next = crate::mock::snap_dpi(y as f32 + dir as f32 * caps.step.max(1) as f32, caps);
    if next == y {
        return false;
    }
    let n = m.dpi_levels.len();
    let a = m.advanced.get_or_insert_with(AdvancedDpi::default);
    a.fit(n);
    a.rows[i].y = (next != x).then_some(next);
    true
}

/// Sets level `i`'s LOD (clamped to low..=high).
pub fn set_lod(m: &mut MouseSettings, i: usize, lod: u8) {
    let n = m.dpi_levels.len();
    let a = m.advanced.get_or_insert_with(AdvancedDpi::default);
    a.fit(n);
    if let Some(r) = a.rows.get_mut(i) {
        r.lod = lod.clamp(LOD_LOW, LOD_HIGH);
    }
}

/// Reorders the rows the way the levels were sorted: `order[k]` is the
/// former index of the level now at `k`.
pub fn permute_rows(m: &mut MouseSettings, order: &[usize]) {
    if let Some(a) = m.advanced.as_mut() {
        let old = std::mem::take(&mut a.rows);
        a.rows = order.iter().map(|&j| old.get(j).copied().unwrap_or_default()).collect();
    }
}

/// `advancedDpiTable` of the card written for `m` (`None` without the
/// advanced part). The shift level is the one holding `shift_dpi`, else
/// the default level (HYPOTHESIS: the simple editor's free shift value has
/// no slot in G HUB's table).
pub fn advanced_table_json(m: &MouseSettings) -> Option<Value> {
    let a = m.advanced.as_ref()?;
    let mut entries = Map::new();
    for (i, x) in m.dpi_levels.iter().enumerate() {
        let y = level_y(m, i);
        entries.insert(
            (i + 1).to_string(),
            json!({
                "dpi": x, "dpiX": x, "dpiY": y, "asymmetric": y != *x,
                "lod": level_lod(m, i), "disabled": false
            }),
        );
    }
    let shift = m.dpi_levels.iter().position(|v| *v == m.shift_dpi).unwrap_or(m.default_index);
    Some(json!({
        "advancedEnabled": a.enabled,
        "defaultIndex": m.default_index + 1,
        "shiftIndex": shift + 1,
        "entries": entries
    }))
}

/// Reads a card's `advancedDpiTable` back: X levels, default index and the
/// advanced rows (disabled levels dropped). `None` when it has no level.
pub fn from_card(t: &ogh_model::AdvancedDpiTable) -> Option<(Vec<u32>, usize, AdvancedDpi)> {
    let mut levels = Vec::new();
    let mut rows = Vec::new();
    let mut default_index = 0;
    for (index, e) in t.levels() {
        let (x, y) = e.xy(true);
        if index == t.default_index {
            default_index = levels.len();
        }
        levels.push(x);
        rows.push(AdvancedRow {
            y: (y != x).then_some(y),
            lod: u8::try_from(e.lod).ok().filter(|l| (LOD_LOW..=LOD_HIGH).contains(l)).unwrap_or(LOD_MEDIUM),
        });
    }
    (!levels.is_empty()).then_some((levels, default_index, AdvancedDpi { enabled: t.advanced_enabled, rows }))
}

/// Colour of level `i` (no `dpiIndicatorLed` palette is known for Open G
/// HUB's devices: HYPOTHESIS, a fixed palette in level order).
pub fn level_hue(i: usize) -> f32 {
    const HUES: [f32; 5] = [172.0, 205.0, 265.0, 320.0, 35.0];
    HUES[i % HUES.len()]
}

// ---------------------------------------------------------------- presets

/// A local sensitivity preset.
#[derive(Clone, Debug, PartialEq)]
pub struct DpiPreset {
    pub name: String,
    pub settings: MouseSettings,
}

/// Why a preset name is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresetNameError {
    Empty,
    Taken,
}

/// `name` without a trailing ` <number>`.
fn base_name(name: &str) -> &str {
    match name.rsplit_once(' ') {
        Some((base, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => base,
        _ => name,
    }
}

/// Highest ` <number>` suffix among presets named `base` or `base N`
/// (a bare `base` counts as 1, as in G HUB); 0 when none.
fn highest_suffix(presets: &[DpiPreset], base: &str) -> u32 {
    presets
        .iter()
        .filter(|p| base_name(&p.name) == base)
        .map(|p| match p.name.rsplit_once(' ') {
            Some((b, n)) if b == base => n.parse().unwrap_or(1),
            _ => 1,
        })
        .max()
        .unwrap_or(0)
}

/// Name of a new preset: `<new> N+1` (G HUB always numbers new presets).
pub fn new_preset_name(presets: &[DpiPreset], new: &str) -> String {
    format!("{new} {}", highest_suffix(presets, new) + 1)
}

/// Name of a copy of `name`: `<prefix> <name>` (number dropped), numbered
/// when that name is already used.
pub fn copy_preset_name(presets: &[DpiPreset], name: &str, prefix: &str) -> String {
    let mut base = base_name(name).to_string();
    if !base.starts_with(prefix) {
        base = format!("{prefix} {base}");
    }
    match highest_suffix(presets, &base) {
        0 => base,
        n => format!("{base} {}", n + 1),
    }
}

/// Renames preset `i` (trimmed; unique, case-insensitive).
pub fn rename_preset(presets: &mut [DpiPreset], i: usize, name: &str) -> Result<(), PresetNameError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(PresetNameError::Empty);
    }
    if presets.iter().enumerate().any(|(j, p)| j != i && p.name.eq_ignore_ascii_case(name)) {
        return Err(PresetNameError::Taken);
    }
    if let Some(p) = presets.get_mut(i) {
        p.name = name.to_string();
    }
    Ok(())
}

/// Deletes preset `i`; returns the preset selected next (the previous
/// one, or the new first one when the first is deleted), as G HUB does.
pub fn delete_preset(presets: &mut Vec<DpiPreset>, i: usize) -> Option<usize> {
    if i >= presets.len() {
        return None;
    }
    presets.remove(i);
    (!presets.is_empty()).then(|| i.saturating_sub(1))
}

#[cfg(test)]
mod tests {
    use super::{
        AdvancedDpi, AdvancedRow, DpiPreset, PresetNameError, LOD_HIGH, LOD_LOW, LOD_MEDIUM, advanced_table_json,
        copy_preset_name, delete_preset, from_card, level_lod, level_y, new_preset_name, on_level_added,
        on_level_removed, permute_rows, rename_preset, set_lod, step_y,
    };
    use crate::mock::{DpiCaps, MouseSettings};
    use serde_json::json;

    fn caps() -> DpiCaps {
        DpiCaps { min: 100, max: 25600, step: 50, default_dpi: 1000, report_rates: vec![1000], max_levels: 5, advanced: None }
    }

    fn mouse() -> MouseSettings {
        MouseSettings {
            report_rate: 1000,
            dpi_levels: vec![400, 800, 1600],
            default_index: 1,
            shift_dpi: 400,
            advanced: Some(AdvancedDpi { enabled: true, rows: vec![AdvancedRow::default(); 3] }),
        }
    }

    #[test]
    fn y_follows_x_until_it_is_moved() {
        let mut m = mouse();
        assert_eq!(level_y(&m, 1), 800);
        assert!(step_y(&mut m, 1, -1, &caps()));
        assert_eq!(level_y(&m, 1), 750);
        assert!(step_y(&mut m, 1, 1, &caps()));
        assert_eq!(m.advanced.as_ref().unwrap().rows[1].y, None, "back on X: symmetric");
        m.dpi_levels[0] = 100;
        assert!(!step_y(&mut m, 0, -1, &caps()), "range edge");
        set_lod(&mut m, 2, 9);
        assert_eq!(level_lod(&m, 2), LOD_HIGH);
        set_lod(&mut m, 2, 0);
        assert_eq!(level_lod(&m, 2), LOD_LOW);
    }

    #[test]
    fn rows_stay_aligned_with_levels() {
        let mut m = mouse();
        set_lod(&mut m, 0, LOD_HIGH);
        step_y(&mut m, 2, 2, &caps());
        m.dpi_levels.push(3200);
        on_level_added(&mut m);
        assert_eq!(m.advanced.as_ref().unwrap().rows.len(), 4);
        m.dpi_levels.remove(0);
        on_level_removed(&mut m, 0);
        assert_eq!(level_lod(&m, 0), LOD_MEDIUM);
        assert_eq!(level_y(&m, 1), 1700);
        // Levels sorted as [3200, 800, 1700→1600]: order maps new → old.
        m.dpi_levels = vec![800, 1600, 3200];
        permute_rows(&mut m, &[0, 1, 2]);
        assert_eq!(level_y(&m, 1), 1700);
        permute_rows(&mut m, &[1, 0, 2]);
        assert_eq!(level_y(&m, 0), 1700, "row moved with its level (stored Y kept)");
        assert_eq!(level_y(&m, 1), 1600, "Y = X again");
    }

    #[test]
    fn card_table_round_trip() {
        let mut m = mouse();
        step_y(&mut m, 2, -16, &caps());
        set_lod(&mut m, 2, LOD_HIGH);
        let v = advanced_table_json(&m).unwrap();
        assert_eq!(v["defaultIndex"], 2);
        assert_eq!(v["shiftIndex"], 1);
        assert_eq!(v["entries"]["3"], json!({"dpi": 1600, "dpiX": 1600, "dpiY": 800, "asymmetric": true, "lod": 3, "disabled": false}));
        let t: ogh_model::AdvancedDpiTable = serde_json::from_value(v).unwrap();
        let (levels, default, adv) = from_card(&t).unwrap();
        assert_eq!((levels, default), (vec![400, 800, 1600], 1));
        assert_eq!(adv, m.advanced.clone().unwrap());
        let plain = MouseSettings { advanced: None, ..m };
        assert!(advanced_table_json(&plain).is_none());
        assert!(from_card(&ogh_model::AdvancedDpiTable::default()).is_none());
    }

    #[test]
    fn preset_names_follow_ghub() {
        let p = |name: &str| DpiPreset { name: name.into(), settings: mouse() };
        let mut all: Vec<DpiPreset> = Vec::new();
        assert_eq!(new_preset_name(&all, "New"), "New 1");
        all.push(p("New 1"));
        all.push(p("New 3"));
        assert_eq!(new_preset_name(&all, "New"), "New 4");
        assert_eq!(copy_preset_name(&all, "New 3", "Copy of"), "Copy of New");
        all.push(p("Copy of New"));
        assert_eq!(copy_preset_name(&all, "Copy of New", "Copy of"), "Copy of New 2");
        assert_eq!(rename_preset(&mut all, 0, "  "), Err(PresetNameError::Empty));
        assert_eq!(rename_preset(&mut all, 0, "new 3"), Err(PresetNameError::Taken));
        assert_eq!(rename_preset(&mut all, 0, " Mine "), Ok(()));
        assert_eq!(all[0].name, "Mine");
        assert_eq!(rename_preset(&mut all, 0, "mine"), Ok(()), "own name may change case");
        assert_eq!(delete_preset(&mut all, 0), Some(0));
        assert_eq!(delete_preset(&mut all, 1), Some(0));
        assert_eq!(delete_preset(&mut all, 5), None);
        assert_eq!(delete_preset(&mut all, 0), None);
        assert!(all.is_empty());
        assert_eq!(LOD_MEDIUM, 2);
    }
}
