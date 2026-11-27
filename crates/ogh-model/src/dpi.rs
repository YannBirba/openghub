//! DPI and report-rate rules.

use crate::card::{DpiTable, MouseSettings};
use crate::device::MouseInfo;
use crate::RuleError;

/// Maximum number of DPI levels in the classic sensitivity panel and in a
/// G502 HERO onboard profile (5 entries, zero padded).
pub const MAX_DPI_LEVELS: usize = 5;

/// DPI limits of a sensor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DpiConstraints {
    /// Minimum DPI.
    pub min: u32,
    /// Maximum DPI.
    pub max: u32,
    /// Step between valid values (≥ 1).
    pub step: u32,
    /// Maximum number of levels.
    pub max_levels: usize,
}

impl DpiConstraints {
    /// G502 HERO, as reported by `GET /mouse/<id>/info`.
    pub const G502_HERO: Self = Self {
        min: 100,
        max: 25600,
        step: 50,
        max_levels: MAX_DPI_LEVELS,
    };

    /// From the device-reported limits.
    ///
    /// HYPOTHESIS: `maxLevels = 0` (as reported by the G502 HERO) means "not
    /// specified" and falls back to [`MAX_DPI_LEVELS`]; a zero step is
    /// treated as 1.
    pub fn from_mouse_info(info: &MouseInfo) -> Self {
        let r = info.dpi_info.range;
        Self {
            min: r.min,
            max: r.max,
            step: r.steps.max(1),
            max_levels: if r.max_levels == 0 {
                MAX_DPI_LEVELS
            } else {
                r.max_levels as usize
            },
        }
    }

    /// Validates one DPI value: within `[min, max]` and on the step grid.
    ///
    /// HYPOTHESIS: the grid is anchored at `min` (for the G502 HERO, 100 is
    /// itself a multiple of 50, so both readings agree).
    pub fn validate(&self, dpi: u32) -> Result<(), RuleError> {
        if dpi < self.min || dpi > self.max {
            return Err(RuleError::DpiOutOfRange {
                dpi,
                min: self.min,
                max: self.max,
            });
        }
        if !(dpi - self.min).is_multiple_of(self.step.max(1)) {
            return Err(RuleError::DpiNotOnStep {
                dpi,
                step: self.step,
            });
        }
        Ok(())
    }

    /// Clamps to the range then rounds to the nearest grid value (ties
    /// round up). The result always passes [`DpiConstraints::validate`]
    /// as long as `min <= max`.
    pub fn snap(&self, dpi: u32) -> u32 {
        let step = self.step.max(1);
        let clamped = dpi.clamp(self.min, self.max.max(self.min));
        let offset = clamped - self.min;
        let down = offset / step * step;
        let up = down.saturating_add(step);
        let snapped = if offset - down >= up - offset {
            up
        } else {
            down
        };
        let value = self.min.saturating_add(snapped);
        if value > self.max {
            // Highest grid value not above max.
            self.min + (self.max - self.min) / step * step
        } else {
            value
        }
    }

    /// Validates a whole table: 1..=`max_levels` non-zero levels, each valid;
    /// `defaultDpi` one of the levels; `shiftDpi` and `activeDpi` valid.
    ///
    /// HYPOTHESIS: `activeDpi` may be any valid value (it follows DPI up/down
    /// and DPI shift), while `defaultDpi` must be one of the levels (true for
    /// every captured table).
    pub fn validate_table(&self, table: &DpiTable) -> Result<(), RuleError> {
        if table.levels.is_empty() {
            return Err(RuleError::EmptyDpiTable);
        }
        if table.levels.len() > self.max_levels {
            return Err(RuleError::TooManyDpiLevels {
                count: table.levels.len(),
                max: self.max_levels,
            });
        }
        for &l in &table.levels {
            self.validate(l)?;
        }
        if !table.levels.contains(&table.default_dpi) {
            return Err(RuleError::DefaultDpiNotInLevels(table.default_dpi));
        }
        self.validate(table.shift_dpi)?;
        self.validate(table.active_dpi)?;
        Ok(())
    }

    /// Snaps every value of a table and truncates it to `max_levels`;
    /// `defaultDpi` is replaced by the closest level if it is not one.
    pub fn normalize_table(&self, table: &DpiTable) -> DpiTable {
        let mut levels: Vec<u32> = table
            .levels
            .iter()
            .filter(|&&l| l != 0)
            .map(|&l| self.snap(l))
            .take(self.max_levels)
            .collect();
        if levels.is_empty() {
            levels.push(self.snap(table.default_dpi));
        }
        let default = self.snap(table.default_dpi);
        let default_dpi = levels
            .iter()
            .copied()
            .min_by_key(|l| l.abs_diff(default))
            .unwrap_or(default);
        DpiTable {
            levels,
            default_dpi,
            shift_dpi: self.snap(table.shift_dpi),
            active_dpi: self.snap(table.active_dpi),
        }
    }
}

/// Pads levels with zeros up to `n` entries, as onboard profiles store them
/// (`[800, 0, 0, 0, 0]`). Longer lists are truncated.
pub fn pad_onboard_levels(levels: &[u32], n: usize) -> Vec<u32> {
    let mut v: Vec<u32> = levels.iter().copied().take(n).collect();
    v.resize(n, 0);
    v
}

/// Removes the zero padding of onboard levels.
pub fn strip_onboard_padding(levels: &[u32]) -> Vec<u32> {
    levels.iter().copied().filter(|&l| l != 0).collect()
}

/// Validates a report rate against the device's supported list.
pub fn validate_report_rate(rate: u32, supported: &[u32]) -> Result<(), RuleError> {
    if supported.contains(&rate) {
        Ok(())
    } else {
        Err(RuleError::UnsupportedReportRate {
            rate,
            supported: supported.to_vec(),
        })
    }
}

/// Validates a whole `MOUSE_SETTINGS` body against the device limits
/// (wired rates; a non-zero `wirelessRate` must be in the wireless list).
pub fn validate_mouse_settings(
    settings: &MouseSettings,
    info: &MouseInfo,
) -> Result<(), RuleError> {
    validate_report_rate(settings.report_rate.value, &info.report_rates.rates)?;
    if let Some(rate) = settings.report_rate.wireless_rate.filter(|r| *r != 0) {
        validate_report_rate(rate, &info.report_rates.wireless_rates)?;
    }
    DpiConstraints::from_mouse_info(info).validate_table(&settings.dpi_table)
}

/// `tuning` of a [`DpiCorrection`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DpiTuning {
    /// Correction in 1/1023 of the DPI (the renderer shows
    /// `dpiCorrection / 1023 * 100` %). HYPOTHESIS: an integer.
    pub dpi_correction: i32,
}

/// A named DPI correction (`logi.protocol.mouse.Dpi.Correction`, F-DPI-16),
/// as the renderer sends it to `SET /mouse/<id>/dpi_correction`
/// (`{id, name, sourceMouseName, sourceDpi, tuning: {dpiCorrection}, delete}`).
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DpiCorrection {
    /// UUID chosen by the renderer.
    pub id: String,
    /// Unique name.
    pub name: String,
    /// Mouse the correction was measured with.
    pub source_mouse_name: String,
    /// DPI it was measured at.
    pub source_dpi: u32,
    /// Correction value.
    pub tuning: DpiTuning,
    /// Request flag (`REMOVE` carries `delete: true`); never stored.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub delete: bool,
}

/// `GET /mouse/<id>/dpi_corrections` (`logi.protocol.mouse.Dpi.Corrections`):
/// a map id → correction (the renderer stores `payload.corrections` and
/// lists `Object.values` of it).
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DpiCorrections {
    /// Corrections by id.
    pub corrections: std::collections::BTreeMap<String, DpiCorrection>,
}

impl DpiCorrections {
    /// Adds or replaces `c` (by id). Ids and names must be non-empty, and
    /// names unique (case-insensitive, trimmed) among the other corrections.
    pub fn upsert(&mut self, mut c: DpiCorrection) -> Result<(), RuleError> {
        let name = c.name.trim();
        if c.id.is_empty() || name.is_empty() {
            return Err(RuleError::DpiCorrectionIncomplete);
        }
        let taken = self
            .corrections
            .values()
            .any(|o| o.id != c.id && o.name.trim().eq_ignore_ascii_case(name));
        if taken {
            return Err(RuleError::DpiCorrectionNameTaken(name.to_owned()));
        }
        c.name = name.to_owned();
        c.delete = false;
        self.corrections.insert(c.id.clone(), c);
        Ok(())
    }

    /// Removes a correction; `true` when it existed.
    pub fn remove(&mut self, id: &str) -> bool {
        self.corrections.remove(id).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::ReportRate;
    use crate::device::{DpiInfo, DpiRange, ReportRates};

    const C: DpiConstraints = DpiConstraints::G502_HERO;

    fn g502_info() -> MouseInfo {
        MouseInfo {
            report_rates: ReportRates {
                rates: vec![1000, 500, 250, 125],
                wireless_rates: vec![],
            },
            dpi_info: DpiInfo {
                range: DpiRange {
                    min: 100,
                    max: 25600,
                    steps: 50,
                    max_levels: 0,
                },
                default_dpi: 1000,
                ..Default::default()
            },
            is_bunny_hopping_supported: false,
        }
    }

    #[test]
    fn single_dpi_validation() {
        assert!(C.validate(100).is_ok());
        assert!(C.validate(25600).is_ok());
        assert!(C.validate(800).is_ok());
        assert_eq!(
            C.validate(50),
            Err(RuleError::DpiOutOfRange {
                dpi: 50,
                min: 100,
                max: 25600
            })
        );
        assert!(matches!(
            C.validate(25650),
            Err(RuleError::DpiOutOfRange { .. })
        ));
        assert_eq!(
            C.validate(825),
            Err(RuleError::DpiNotOnStep { dpi: 825, step: 50 })
        );
    }

    #[test]
    fn snapping() {
        assert_eq!(C.snap(0), 100);
        assert_eq!(C.snap(99_999), 25600);
        assert_eq!(C.snap(824), 800);
        assert_eq!(C.snap(825), 850);
        assert_eq!(C.snap(826), 850);
        let odd = DpiConstraints {
            min: 100,
            max: 1010,
            step: 100,
            max_levels: 5,
        };
        assert_eq!(odd.snap(1009), 1000);
        for dpi in (0..30_000).step_by(7) {
            assert!(C.validate(C.snap(dpi)).is_ok(), "{dpi}");
            assert!(odd.validate(odd.snap(dpi)).is_ok(), "{dpi}");
        }
    }

    #[test]
    fn tables() {
        let ok = DpiTable {
            levels: vec![800, 2400, 3200, 6400],
            default_dpi: 800,
            shift_dpi: 800,
            active_dpi: 800,
        };
        assert!(C.validate_table(&ok).is_ok());
        let six = DpiTable {
            levels: vec![400, 800, 1600, 2400, 3200, 6400],
            ..ok.clone()
        };
        assert_eq!(
            C.validate_table(&six),
            Err(RuleError::TooManyDpiLevels { count: 6, max: 5 })
        );
        assert_eq!(
            C.validate_table(&DpiTable::default()),
            Err(RuleError::EmptyDpiTable)
        );
        let bad_default = DpiTable {
            default_dpi: 1000,
            ..ok.clone()
        };
        assert_eq!(
            C.validate_table(&bad_default),
            Err(RuleError::DefaultDpiNotInLevels(1000))
        );
        let padded = DpiTable {
            levels: vec![800, 0, 0, 0, 0],
            ..ok.clone()
        };
        assert!(C.validate_table(&padded).is_err());
        let norm = C.normalize_table(&DpiTable {
            levels: vec![810, 0, 2399, 3200, 6400, 12000, 16000],
            default_dpi: 1000,
            shift_dpi: 5,
            active_dpi: 30000,
        });
        assert_eq!(norm.levels, vec![800, 2400, 3200, 6400, 12000]);
        assert_eq!(
            (norm.default_dpi, norm.shift_dpi, norm.active_dpi),
            (800, 100, 25600)
        );
        assert!(C.validate_table(&norm).is_ok());
        assert_eq!(C.normalize_table(&DpiTable::default()).levels, vec![100]);
    }

    #[test]
    fn onboard_padding() {
        assert_eq!(pad_onboard_levels(&[800], 5), vec![800, 0, 0, 0, 0]);
        assert_eq!(
            pad_onboard_levels(&[1, 2, 3, 4, 5, 6], 5),
            vec![1, 2, 3, 4, 5]
        );
        assert_eq!(strip_onboard_padding(&[800, 0, 0, 0, 0]), vec![800]);
    }

    #[test]
    fn report_rates_and_settings() {
        let info = g502_info();
        assert_eq!(DpiConstraints::from_mouse_info(&info), C);
        assert!(validate_report_rate(500, &info.report_rates.rates).is_ok());
        assert!(matches!(
            validate_report_rate(2000, &info.report_rates.rates),
            Err(RuleError::UnsupportedReportRate { rate: 2000, .. })
        ));
        let mut s = MouseSettings {
            report_rate: ReportRate {
                value: 1000,
                wireless_rate: Some(0),
            },
            dpi_table: DpiTable {
                levels: vec![1200, 2400],
                default_dpi: 2400,
                shift_dpi: 1200,
                active_dpi: 2400,
            },
            ..Default::default()
        };
        assert!(validate_mouse_settings(&s, &info).is_ok());
        s.report_rate.wireless_rate = Some(1000);
        assert!(validate_mouse_settings(&s, &info).is_err());
        s.report_rate = ReportRate {
            value: 300,
            wireless_rate: Some(0),
        };
        assert!(validate_mouse_settings(&s, &info).is_err());
    }
}

#[cfg(test)]
mod advanced_tests {
    use super::{DpiCorrection, DpiCorrections, DpiTuning};
    use crate::card::{AdvancedDpiTable, Card, CardAttribute, CardBody, MouseSettings};
    use crate::device::MouseInfo;
    use crate::RuleError;
    use serde_json::json;

    /// A G HUB `MOUSE_SETTINGS_ADVANCED` preset (shape built by the
    /// renderer's DPI canvas) parses, keeps X/Y/LOD and serialises back
    /// to the same JSON.
    #[test]
    fn advanced_preset_round_trip() {
        let v = json!({
            "id": "p1", "name": "Mine", "attribute": "MOUSE_SETTINGS_ADVANCED", "category": "custom",
            "mouseSettings": {
                "reportRate": {"value": 1000},
                "dpiTable": {"levels": [], "defaultDpi": 0, "shiftDpi": 0, "activeDpi": 0},
                "advancedDpiTable": {
                    "advancedEnabled": true, "defaultIndex": 2, "shiftIndex": 1,
                    "entries": {
                        "1": {"dpi": 400, "dpiX": 400, "dpiY": 400, "asymmetric": false, "lod": 1, "disabled": false},
                        "2": {"dpi": 1600, "dpiX": 1600, "dpiY": 800, "asymmetric": true, "lod": 3, "disabled": false},
                        "3": {"dpi": 3200, "dpiX": 3200, "dpiY": 3200, "asymmetric": false, "lod": 2, "disabled": true}
                    }
                },
                "correctionId": "c-1"
            }
        });
        let card: Card = serde_json::from_value(v.clone()).unwrap();
        assert_eq!(card.attribute, CardAttribute::MouseSettingsAdvanced);
        let CardBody::MouseSettings(ms) = card.body() else { panic!("body") };
        let t = ms.advanced_dpi_table.as_ref().unwrap();
        assert_eq!(t.levels().count(), 2, "disabled level skipped");
        assert_eq!(t.level(2).unwrap().xy(true), (1600, 800));
        assert_eq!(t.level(2).unwrap().xy(false), (1600, 1600));
        assert_eq!(t.level(3).unwrap().dpi, 1600, "disabled index falls back to the default");
        let plain = t.to_dpi_table();
        assert_eq!((plain.levels, plain.default_dpi, plain.shift_dpi), (vec![400, 1600], 1600, 400));
        assert_eq!(ms.correction_id.as_deref(), Some("c-1"));
        assert_eq!(serde_json::to_value(&card).unwrap()["mouseSettings"], v["mouseSettings"]);
    }

    /// Plain G HUB cards stay unchanged: no `advancedDpiTable` / `correctionId`
    /// is added on the way back.
    #[test]
    fn plain_card_is_unchanged() {
        let v = json!({"reportRate": {"value": 500}, "dpiTable": {"levels": [800], "defaultDpi": 800, "shiftDpi": 400, "activeDpi": 800}});
        let ms: MouseSettings = serde_json::from_value(v.clone()).unwrap();
        assert!(ms.advanced_dpi_table.is_none() && ms.correction_id.is_none());
        assert_eq!(serde_json::to_value(&ms).unwrap(), v);
        assert_eq!(AdvancedDpiTable::default().level(1), None);
    }

    /// `dpiInfo.ranges / supportsAsymmetric / supportsLod` as the renderer reads them.
    #[test]
    fn mouse_info_advanced_capabilities() {
        let v = json!({
            "reportRates": {"rates": [1000]},
            "dpiInfo": {
                "range": {"min": 100, "max": 25600, "steps": 50},
                "defaultDpi": 1000,
                "ranges": {"rangesX": {"1": {"min": 100, "max": 25600, "steps": 50}}, "rangesY": {"1": {"min": 100, "max": 25600, "steps": 50}}},
                "supportsAsymmetric": {"value": true},
                "supportsLod": {"value": true}
            }
        });
        let info: MouseInfo = serde_json::from_value(v).unwrap();
        assert!(info.dpi_info.asymmetric() && info.dpi_info.lod());
        assert_eq!(info.dpi_info.ranges.as_ref().unwrap().ranges_y[&1].max, 25600);
        let back = serde_json::to_value(&info).unwrap();
        assert_eq!(back["dpiInfo"]["supportsLod"], json!({"value": true}));
        let plain: MouseInfo = serde_json::from_value(json!({"dpiInfo": {"defaultDpi": 1000}})).unwrap();
        assert!(!plain.dpi_info.asymmetric() && !plain.dpi_info.lod());
        assert!(serde_json::to_value(&plain).unwrap()["dpiInfo"].get("ranges").is_none());
    }

    #[test]
    fn corrections_names_are_unique() {
        let c = |id: &str, name: &str| DpiCorrection {
            id: id.into(),
            name: name.into(),
            source_dpi: 800,
            tuning: DpiTuning { dpi_correction: 12 },
            ..Default::default()
        };
        let mut all = DpiCorrections::default();
        all.upsert(c("a", " Pad ")).unwrap();
        assert_eq!(all.corrections["a"].name, "Pad");
        assert_eq!(all.upsert(c("b", "pad")), Err(RuleError::DpiCorrectionNameTaken("pad".into())));
        assert_eq!(all.upsert(c("b", "  ")), Err(RuleError::DpiCorrectionIncomplete));
        all.upsert(c("a", "Pad 2")).unwrap();
        all.upsert(c("b", "Pad")).unwrap();
        let v = serde_json::to_value(&all).unwrap();
        assert_eq!(v["corrections"]["a"]["tuning"]["dpiCorrection"], 12);
        assert!(v["corrections"]["a"].get("delete").is_none());
        assert_eq!(serde_json::from_value::<DpiCorrections>(v).unwrap(), all);
        assert!(all.remove("a") && !all.remove("a"));
    }
}
