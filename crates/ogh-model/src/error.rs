//! Business-rule errors.

/// Violation of a business rule.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RuleError {
    /// DPI outside the sensor range.
    #[error("DPI {dpi} outside [{min}, {max}]")]
    DpiOutOfRange {
        /// Value.
        dpi: u32,
        /// Minimum.
        min: u32,
        /// Maximum.
        max: u32,
    },
    /// DPI not on the step grid.
    #[error("DPI {dpi} is not a multiple of the {step} step")]
    DpiNotOnStep {
        /// Value.
        dpi: u32,
        /// Step.
        step: u32,
    },
    /// Too many DPI levels.
    #[error("{count} DPI levels, at most {max} allowed")]
    TooManyDpiLevels {
        /// Levels given.
        count: usize,
        /// Maximum.
        max: usize,
    },
    /// No DPI level.
    #[error("DPI table has no level")]
    EmptyDpiTable,
    /// `defaultDpi` is not one of the levels.
    #[error("default DPI {0} is not one of the levels")]
    DefaultDpiNotInLevels(u32),
    /// Report rate not supported by the device.
    #[error("report rate {rate} Hz not supported (supported: {supported:?})")]
    UnsupportedReportRate {
        /// Rate requested.
        rate: u32,
        /// Supported rates.
        supported: Vec<u32>,
    },
    /// DPI correction without id or name.
    #[error("DPI correction needs an id and a name")]
    DpiCorrectionIncomplete,
    /// DPI correction name already used by another correction.
    #[error("DPI correction name '{0}' already used")]
    DpiCorrectionNameTaken(String),
}
