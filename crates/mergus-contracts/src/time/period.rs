//! Periods: the instants, half-open ranges and grains of a partition column (MG-REQ-0652.1),
//! and the canonical text of a period (MG-REQ-0237.4).

use std::fmt;

use super::{DAY, civil_from_days, clock_text, date_text, days_from_civil, days_of_date, number};
use crate::names::catalog::grain;

/// The first instant handled: `0001-01-01T00:00:00Z`.
const FIRST: i64 = -62_135_596_800;

/// The first instant after the last handled: `9999-01-01T00:00:00Z`, so the end of every
/// period still has a four-digit year.
const BEYOND: i64 = 253_370_764_800;

/// An instant in UTC, to the second, from `0001-01-01T00:00:00Z` to before
/// `9999-01-01T00:00:00Z`. It shows as an RFC 3339 timestamp, `YYYY-MM-DDTHH:MM:SSZ`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Instant(i64);

impl Instant {
    /// The instant `seconds` after `1970-01-01T00:00:00Z`, or `None` outside the years
    /// handled.
    ///
    /// ```
    /// use mergus_contracts::time::Instant;
    ///
    /// let instant = Instant::from_unix_seconds(60).unwrap();
    /// assert_eq!(instant.to_string(), "1970-01-01T00:01:00Z");
    /// assert!(Instant::from_unix_seconds(i64::MAX).is_none());
    /// ```
    #[must_use]
    pub fn from_unix_seconds(seconds: i64) -> Option<Self> {
        (FIRST..BEYOND).contains(&seconds).then_some(Self(seconds))
    }

    /// Midnight UTC of `year-month-day`, as a `DATE` value is read (MG-REQ-0652.1), or
    /// `None` when that is no date of the years handled.
    ///
    /// ```
    /// use mergus_contracts::time::Instant;
    ///
    /// let instant = Instant::from_date(2026, 1, 15).unwrap();
    /// assert_eq!(instant.to_string(), "2026-01-15T00:00:00Z");
    /// assert!(Instant::from_date(2026, 2, 29).is_none());
    /// ```
    #[must_use]
    pub fn from_date(year: i32, month: u32, day: u32) -> Option<Self> {
        let days = days_of_date(i64::from(year), i64::from(month), i64::from(day))?;
        Self::from_unix_seconds(days.checked_mul(DAY)?)
    }

    /// The seconds since `1970-01-01T00:00:00Z`.
    ///
    /// ```
    /// use mergus_contracts::time::Instant;
    ///
    /// assert_eq!(Instant::from_date(1970, 1, 2).unwrap().unix_seconds(), 86_400);
    /// ```
    #[must_use]
    pub fn unix_seconds(self) -> i64 {
        self.0
    }
}

impl fmt::Display for Instant {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let date = date_text(self.0.div_euclid(DAY));
        write!(formatter, "{date}T{}Z", clock_text(self.0.rem_euclid(DAY)))
    }
}

/// The half-open range `[start, end)` of instants, `start` before `end`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Range {
    start: Instant,
    end: Instant,
}

impl Range {
    /// The range `[start, end)`, or `None` when `start` is not before `end`.
    ///
    /// ```
    /// use mergus_contracts::time::{Instant, Range};
    ///
    /// let day = |day| Instant::from_date(2026, 1, day).unwrap();
    /// assert!(Range::new(day(1), day(2)).is_some());
    /// assert!(Range::new(day(2), day(2)).is_none());
    /// ```
    #[must_use]
    pub fn new(start: Instant, end: Instant) -> Option<Self> {
        (start < end).then_some(Self { start, end })
    }

    /// Its first instant.
    ///
    /// ```
    /// use mergus_contracts::time::{Instant, Range};
    ///
    /// let day = |day| Instant::from_date(2026, 1, day).unwrap();
    /// assert_eq!(Range::new(day(1), day(2)).unwrap().start(), day(1));
    /// ```
    #[must_use]
    pub fn start(self) -> Instant {
        self.start
    }

    /// The first instant after it.
    ///
    /// ```
    /// use mergus_contracts::time::{Instant, Range};
    ///
    /// let day = |day| Instant::from_date(2026, 1, day).unwrap();
    /// assert_eq!(Range::new(day(1), day(2)).unwrap().end(), day(2));
    /// ```
    #[must_use]
    pub fn end(self) -> Instant {
        self.end
    }
}

/// The ranges of `ranges`, those that overlap or touch merged, sorted by start
/// (MG-REQ-0652.3).
///
/// ```
/// use mergus_contracts::time::{Instant, Range, merge};
///
/// let day = |day| Instant::from_date(2026, 1, day).unwrap();
/// let range = |start, end| Range::new(day(start), day(end)).unwrap();
/// assert_eq!(
///     merge(vec![range(5, 6), range(2, 3), range(1, 2)]),
///     [range(1, 3), range(5, 6)]
/// );
/// ```
#[must_use]
pub fn merge(mut ranges: Vec<Range>) -> Vec<Range> {
    ranges.sort();
    let mut merged: Vec<Range> = Vec::new();
    for range in ranges {
        match merged.last_mut() {
            Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
            _ => merged.push(range),
        }
    }
    merged
}

/// The grain of a partition column (MG-REQ-0366.4), from the finest to the coarsest.
///
/// The canonical form of a period is `2026-01-15` for `day`, `2026-W03` for `week` (ISO
/// 8601), `2026-01` for `month`, `2026-Q1` for `quarter` and `2026` for `year`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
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
    /// The grain named `name`, as `partition_by`, `integrity_checks` and `catalog_state`
    /// spell it.
    ///
    /// ```
    /// use mergus_contracts::time::Grain;
    ///
    /// assert_eq!(Grain::named("month"), Some(Grain::Month));
    /// assert_eq!(Grain::named("decade"), None);
    /// ```
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        match name {
            grain::DAY => Some(Self::Day),
            grain::WEEK => Some(Self::Week),
            grain::MONTH => Some(Self::Month),
            grain::QUARTER => Some(Self::Quarter),
            grain::YEAR => Some(Self::Year),
            _ => None,
        }
    }

    /// Its name.
    ///
    /// ```
    /// use mergus_contracts::time::Grain;
    ///
    /// assert_eq!(Grain::Quarter.name(), "quarter");
    /// ```
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Day => grain::DAY,
            Self::Week => grain::WEEK,
            Self::Month => grain::MONTH,
            Self::Quarter => grain::QUARTER,
            Self::Year => grain::YEAR,
        }
    }

    /// The grain the shape of the text `period` denotes: `YYYY`, `YYYY-Qn`, `YYYY-MM`,
    /// `YYYY-Www` or `YYYY-MM-DD`.
    ///
    /// ```
    /// use mergus_contracts::time::Grain;
    ///
    /// assert_eq!(Grain::of_shape("2026-W03"), Some(Grain::Week));
    /// assert_eq!(Grain::of_shape("2026-01"), Some(Grain::Month));
    /// assert_eq!(Grain::of_shape("soon!"), None);
    /// ```
    #[must_use]
    pub fn of_shape(period: &str) -> Option<Self> {
        match (period.len(), period.as_bytes().get(5)) {
            (4, _) => Some(Self::Year),
            (7, Some(b'Q')) => Some(Self::Quarter),
            (8, Some(b'W')) => Some(Self::Week),
            (7, _) => Some(Self::Month),
            (10, _) => Some(Self::Day),
            _ => None,
        }
    }

    /// Whether the periods of `coarser` are exact groups of periods of this grain (Menura
    /// SUM-3.4): `day` into every grain, `week` into `week`, `month` into `month`, `quarter`
    /// and `year`, `quarter` into `quarter` and `year`, `year` into `year`.
    ///
    /// ```
    /// use mergus_contracts::time::Grain;
    ///
    /// assert!(Grain::Month.groups_into(Grain::Year));
    /// assert!(!Grain::Week.groups_into(Grain::Month));
    /// ```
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
    ///
    /// ```
    /// use mergus_contracts::time::Grain;
    ///
    /// let day = Grain::Day.parse("2026-01-15").unwrap();
    /// let (first, last) = Grain::Month.bounds(day);
    /// assert_eq!(Grain::Day.format(first), "2026-01-01");
    /// assert_eq!(Grain::Day.format(last), "2026-01-31");
    /// ```
    #[must_use]
    pub fn bounds(self, day: i64) -> (i64, i64) {
        let (year, month, _) = civil_from_days(day);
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

    /// The period of this grain that holds `at` (MG-REQ-0652.1).
    ///
    /// ```
    /// use mergus_contracts::time::{Grain, Instant};
    ///
    /// let period = Grain::Quarter.period(Instant::from_date(2026, 2, 10).unwrap());
    /// assert_eq!(period.start(), Instant::from_date(2026, 1, 1).unwrap());
    /// assert_eq!(period.end(), Instant::from_date(2026, 4, 1).unwrap());
    /// ```
    #[must_use]
    pub fn period(self, at: Instant) -> Range {
        let (first, last) = self.bounds(at.0.div_euclid(DAY));
        Range {
            start: Instant(first * DAY),
            end: Instant((last + 1) * DAY),
        }
    }

    /// The last `count` periods of this grain, ending with the one that holds `at`, as one
    /// range (MG-REQ-0655.1); `None` when `count` is zero. Periods before the first instant
    /// handled are left out.
    ///
    /// ```
    /// use mergus_contracts::time::{Grain, Instant};
    ///
    /// let at = Instant::from_date(2026, 2, 10).unwrap();
    /// let range = Grain::Month.last(at, 3).unwrap();
    /// assert_eq!(range.start(), Instant::from_date(2025, 12, 1).unwrap());
    /// assert_eq!(range.end(), Instant::from_date(2026, 3, 1).unwrap());
    /// assert!(Grain::Month.last(at, 0).is_none());
    /// ```
    #[must_use]
    pub fn last(self, at: Instant, count: u64) -> Option<Range> {
        let current = self.period(at);
        let mut first = current;
        for _ in 1..count {
            match Instant::from_unix_seconds(first.start.0 - 1) {
                Some(before) => first = self.period(before),
                None => break,
            }
        }
        (count > 0).then_some(Range {
            start: first.start,
            end: current.end,
        })
    }

    /// The canonical form of the period of this grain that holds `day`, in days since
    /// 1970-01-01.
    ///
    /// ```
    /// use mergus_contracts::time::Grain;
    ///
    /// let day = Grain::Day.parse("2026-01-15").unwrap();
    /// assert_eq!(Grain::Week.format(day), "2026-W03");
    /// assert_eq!(Grain::Quarter.format(day), "2026-Q1");
    /// ```
    #[must_use]
    pub fn format(self, day: i64) -> String {
        let (year, month, _) = civil_from_days(day);
        match self {
            Self::Day => date_text(day),
            Self::Week => {
                let thursday = day - weekday(day) + 3;
                let (iso_year, _, _) = civil_from_days(thursday);
                let week = (thursday - days_from_civil(iso_year, 1, 1)) / 7 + 1;
                format!("{iso_year:04}-W{week:02}")
            }
            Self::Month => format!("{year:04}-{month:02}"),
            Self::Quarter => format!("{year:04}-Q{}", (month - 1) / 3 + 1),
            Self::Year => format!("{year:04}"),
        }
    }

    /// The first day of the period `text`, in days since 1970-01-01, when it is a real period
    /// in the canonical form of this grain.
    ///
    /// ```
    /// use mergus_contracts::time::Grain;
    ///
    /// let first = Grain::Quarter.parse("2026-Q2").unwrap();
    /// assert_eq!(Grain::Day.format(first), "2026-04-01");
    /// assert_eq!(Grain::Month.parse("2026-Q2"), None);
    /// ```
    #[must_use]
    pub fn parse(self, text: &str) -> Option<i64> {
        let parts: Vec<&str> = text.split('-').collect();
        let year = number(parts.first()?, 4)?;
        match (self, parts.as_slice()) {
            (Self::Year, [_]) => days_of_date(year, 1, 1),
            (Self::Quarter, [_, quarter]) => {
                let quarter = number(quarter.strip_prefix('Q')?, 1)?;
                days_of_date(year, quarter * 3 - 2, 1)
            }
            (Self::Month, [_, month]) => days_of_date(year, number(month, 2)?, 1),
            (Self::Week, [_, week]) => {
                let week = number(week.strip_prefix('W')?, 2)?;
                let fourth = days_from_civil(year, 1, 4);
                let monday = fourth - weekday(fourth) + (week - 1) * 7;
                // Week 0, or 53 of a year of 52, is a week of another year.
                (self.format(monday) == text).then_some(monday)
            }
            (Self::Day, [_, month, day]) => days_of_date(year, number(month, 2)?, number(day, 2)?),
            _ => None,
        }
    }
}

/// The weekday of `day`, 0 for Monday.
fn weekday(day: i64) -> i64 {
    // 1970-01-01 was a Thursday.
    (day + 3).rem_euclid(7)
}

/// The first and the last day of `count` months from `month` of `year`.
fn months(year: i64, month: i64, count: i64) -> (i64, i64) {
    let after = month - 1 + count;
    let end = days_from_civil(year + after / 12, after % 12 + 1, 1);
    (days_from_civil(year, month, 1), end - 1)
}
