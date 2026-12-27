//! The range a summary is built over (MG-REQ-0237.4, MG-REQ-0237.5), its periods in the
//! canonical form of their [`Grain`].

pub use mergus_contracts::time::Grain;
use mergus_contracts::{Text, Told, displayed, text};

/// The range a summary is built over (MG-REQ-0237.4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SummaryRange {
    /// `period_from`: the first period at the base's grain, in its canonical form.
    pub period_from: String,
    /// `period_to`: the last period at the base's grain, in its canonical form.
    pub period_to: String,
    /// `coverage.from`: the earliest period at the coverage grain.
    pub coverage_from: String,
    /// `coverage.to`: the latest period at the coverage grain.
    pub coverage_to: String,
}

/// Why the range of a summary cannot be computed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RangeError {
    /// The coverage grain is not made of whole periods of the base's grain (MG-REQ-0237.5).
    Grain {
        /// The base's grain.
        grain: Grain,
        /// The coverage grain.
        coverage: Grain,
    },
    /// A period of the base is not in the canonical form of its grain.
    Period {
        /// The period.
        period: String,
        /// The base's grain.
        grain: Grain,
    },
}

impl Told for RangeError {
    fn text(&self) -> Text {
        match self {
            Self::Grain { grain, coverage } => text!(
                "menura-grain",
                grain = grain.name(),
                coverage = coverage.name()
            ),
            Self::Period { period, grain } => {
                text!("menura-range-period", period, grain = grain.name())
            }
        }
    }
}

displayed!(RangeError);

/// The range of a summary whose base has `periods` at `grain` and whose coverage grain is
/// `coverage` (MG-REQ-0237.4): from the first period at `grain` of the earliest period at
/// `coverage` that holds one of `periods`, to the last period at `grain` of the latest one.
/// `None` when `periods` is empty.
///
/// # Errors
///
/// Fails with [`RangeError::Grain`] when `coverage` is not made of whole periods of `grain`,
/// and with [`RangeError::Period`] when a period is not a real one of `grain`.
pub fn summary_range<'p>(
    grain: Grain,
    coverage: Grain,
    periods: impl IntoIterator<Item = &'p str>,
) -> Result<Option<SummaryRange>, RangeError> {
    if !grain.groups_into(coverage) {
        return Err(RangeError::Grain { grain, coverage });
    }
    let mut span: Option<(i64, i64)> = None;
    for period in periods {
        let first = grain.parse(period).ok_or_else(|| RangeError::Period {
            period: period.to_owned(),
            grain,
        })?;
        let (start, end) = coverage.bounds(first);
        span = Some(match span {
            None => (start, end),
            Some((low, high)) => (low.min(start), high.max(end)),
        });
    }
    Ok(span.map(|(start, end)| SummaryRange {
        period_from: grain.format(start),
        period_to: grain.format(end),
        coverage_from: coverage.format(start),
        coverage_to: coverage.format(end),
    }))
}
