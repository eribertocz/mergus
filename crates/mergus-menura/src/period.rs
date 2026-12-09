//! Canonical periods and the range a summary is built over (MG-REQ-0237.4, MG-REQ-0237.5).
//!
//! A period is written in the canonical form of its grain: `2026-01-15` for `day`,
//! `2026-W03` for `week` (ISO 8601), `2026-01` for `month`, `2026-Q1` for `quarter` and
//! `2026` for `year`.

/// The grain of a period.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Grain {
    /// `day`.
    Day,
    /// `week`, from Monday (ISO 8601).
    Week,
    /// `month`.
    Month,
    /// `quarter`, from January, April, July and October.
    Quarter,
    /// `year`.
    Year,
}

impl Grain {
    /// The grain named `name`, as `integrity_checks` and `catalog_state` spell it.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        Some(match name {
            "day" => Self::Day,
            "week" => Self::Week,
            "month" => Self::Month,
            "quarter" => Self::Quarter,
            "year" => Self::Year,
            _ => return None,
        })
    }

    /// Its name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Day => "day",
            Self::Week => "week",
            Self::Month => "month",
            Self::Quarter => "quarter",
            Self::Year => "year",
        }
    }

    /// Whether the periods of `coarser` are exact groups of periods of this grain (Menura
    /// SUM-3.4): `day` into every grain, `week` into `week`, `month` into `month`, `quarter`
    /// and `year`, `quarter` into `quarter` and `year`, `year` into `year`.
    #[must_use]
    pub fn groups_into(self, coarser: Self) -> bool {
        match self {
            Self::Day => true,
            Self::Week => coarser == Self::Week,
            Self::Month => matches!(coarser, Self::Month | Self::Quarter | Self::Year),
            Self::Quarter => matches!(coarser, Self::Quarter | Self::Year),
            Self::Year => coarser == Self::Year,
        }
    }

    /// The first and the last day of the period of this grain that holds `day`, in days
    /// since 1970-01-01.
    fn bounds(self, day: i64) -> (i64, i64) {
        let (year, month, _) = civil(day);
        match self {
            Self::Day => (day, day),
            Self::Week => {
                let monday = day - weekday(day);
                (monday, monday + 6)
            }
            Self::Month => months(year, month, 1),
            Self::Quarter => months(year, (month - 1) / 3 * 3 + 1, 3),
            Self::Year => months(year, 1, 12),
        }
    }

    /// The canonical form of the period of this grain that holds `day`.
    fn format(self, day: i64) -> String {
        let (year, month, date) = civil(day);
        match self {
            Self::Day => format!("{year:04}-{month:02}-{date:02}"),
            Self::Week => {
                let thursday = day - weekday(day) + 3;
                let (iso_year, _, _) = civil(thursday);
                let week = (thursday - days(iso_year, 1, 1)) / 7 + 1;
                format!("{iso_year:04}-W{week:02}")
            }
            Self::Month => format!("{year:04}-{month:02}"),
            Self::Quarter => format!("{year:04}-Q{}", (month - 1) / 3 + 1),
            Self::Year => format!("{year:04}"),
        }
    }

    /// The first day of the period `text`, when it is a real period in the canonical form
    /// of this grain.
    fn parse(self, text: &str) -> Option<i64> {
        let number = |part: &str, len: usize| {
            (part.len() == len && part.bytes().all(|byte| byte.is_ascii_digit()))
                .then(|| part.parse::<i64>().ok())
                .flatten()
        };
        let parts: Vec<&str> = text.split('-').collect();
        let year = number(parts.first()?, 4)?;
        let first = match (self, parts.as_slice()) {
            (Self::Year, [_]) => days(year, 1, 1),
            (Self::Quarter, [_, quarter]) => {
                let quarter = number(quarter.strip_prefix('Q')?, 1)?;
                (1..=4).contains(&quarter).then_some(())?;
                days(year, (quarter - 1) * 3 + 1, 1)
            }
            (Self::Month, [_, month]) => {
                let month = number(month, 2)?;
                (1..=12).contains(&month).then_some(())?;
                days(year, month, 1)
            }
            (Self::Week, [_, week]) => {
                let week = number(week.strip_prefix('W')?, 2)?;
                let fourth = days(year, 1, 4);
                fourth - weekday(fourth) + (week - 1) * 7
            }
            (Self::Day, [_, month, date]) => days(year, number(month, 2)?, number(date, 2)?),
            _ => return None,
        };
        // A period that does not round-trip is not a real one, such as `2026-02-30`.
        (self.format(first) == text).then_some(first)
    }
}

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
    #[error("the grain `{}` does not group exactly into `{}`", .grain.name(), .coverage.name())]
    Grain {
        /// The base's grain.
        grain: Grain,
        /// The coverage grain.
        coverage: Grain,
    },
    /// A period of the base is not in the canonical form of its grain.
    #[error("the period `{period}` is not a real `{}` period", .grain.name())]
    Period {
        /// The period.
        period: String,
        /// The base's grain.
        grain: Grain,
    },
}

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

/// The weekday of `day`, 0 for Monday.
fn weekday(day: i64) -> i64 {
    // 1970-01-01 was a Thursday.
    (day + 3).rem_euclid(7)
}

/// The first and the last day of `count` months from `month` of `year`.
fn months(year: i64, month: i64, count: i64) -> (i64, i64) {
    let next = month - 1 + count;
    let end = days(year + next.div_euclid(12), next.rem_euclid(12) + 1, 1);
    (days(year, month, 1), end - 1)
}

/// The days since 1970-01-01 of a civil date (proleptic Gregorian calendar).
fn days(year: i64, month: i64, date: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + date - 1;
    let of_cycle = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    era * 146_097 + of_cycle - 719_468
}

/// The civil date of `day`, days since 1970-01-01.
fn civil(day: i64) -> (i64, i64, i64) {
    let shifted = day + 719_468;
    let era = shifted.div_euclid(146_097);
    let of_era = shifted - era * 146_097;
    let of_cycle = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * of_cycle + of_cycle / 4 - of_cycle / 100);
    let shifted_month = (5 * of_year + 2) / 153;
    let date = of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = of_cycle + era * 400 + i64::from(month <= 2);
    (year, month, date)
}
