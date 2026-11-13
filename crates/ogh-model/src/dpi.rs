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
