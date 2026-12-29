//! Durations of project files: a DuckDB interval text such as `1 day 12 hours`
//! (MG-REQ-0384.1). Its compact form `<n>s|m|h|d`, such as `36h`, is that of a flag such as
//! `--timeout` and of `fresh` in a manifest, never of a project file.

use std::fmt;
use std::time::Duration;

/// Microseconds per second, the unit in which DuckDB keeps the time of an `INTERVAL`.
const MICROS_PER_SECOND: u64 = 1_000_000;

/// A unit of a duration, from the shortest to the longest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Unit {
    /// `second`, or `s`.
    Second,
    /// `minute`, or `m`.
    Minute,
    /// `hour`, or `h`.
    Hour,
    /// `day`, or `d`: 24 hours.
    Day,
}

impl Unit {
    /// Its seconds.
    ///
    /// ```
    /// use mergus_contracts::time::Unit;
    ///
    /// assert_eq!(Unit::Hour.seconds(), 3_600);
    /// ```
    #[must_use]
    pub fn seconds(self) -> u64 {
        match self {
            Self::Second => 1,
            Self::Minute => 60,
            Self::Hour => 3_600,
            Self::Day => 86_400,
        }
    }

    /// Its name in an interval text, in the singular.
    fn name(self) -> &'static str {
        match self {
            Self::Second => "second",
            Self::Minute => "minute",
            Self::Hour => "hour",
            Self::Day => "day",
        }
    }

    /// Its letter in the compact form.
    fn letter(self) -> char {
        match self {
            Self::Second => 's',
            Self::Minute => 'm',
            Self::Hour => 'h',
            Self::Day => 'd',
        }
    }

    /// The unit `text` names, in the singular or the plural.
    fn named(text: &str) -> Option<Self> {
        let name = text.strip_suffix('s').unwrap_or(text);
        [Self::Second, Self::Minute, Self::Hour, Self::Day]
            .into_iter()
            .find(|unit| unit.name() == name)
    }

    /// The unit of the letter `letter`.
    fn of_letter(letter: char) -> Option<Self> {
        [Self::Second, Self::Minute, Self::Hour, Self::Day]
            .into_iter()
            .find(|unit| unit.letter() == letter)
    }
}

/// A duration longer than zero. It shows as an interval text, whichever form it was read from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Interval {
    /// Its parts, as written: at least one, each count from 1.
    parts: Vec<(u64, Unit)>,
    /// Its seconds.
    seconds: u64,
}

impl Interval {
    /// Reads the interval text `text`: one or more parts `<count> <unit>`, each count a positive
    /// integer, separated by one space. `None` for any other text, and for a sum that DuckDB's
    /// cast to `INTERVAL` refuses: it keeps the days in 32 bits and the rest, in microseconds,
    /// in 64.
    ///
    /// ```
    /// use mergus_contracts::time::Interval;
    ///
    /// let interval = Interval::parse("1 day 12 hours").unwrap();
    /// assert_eq!(interval.to_string(), "1 day 12 hours");
    /// assert!(Interval::parse("36h").is_none());
    /// ```
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let mut words = text.split(' ');
        let mut parts = Vec::new();
        while let Some(count) = words.next() {
            parts.push((positive(count)?, Unit::named(words.next()?)?));
        }
        let (mut days, mut seconds) = (0_u64, 0_u64);
        for (count, unit) in &parts {
            if *unit == Unit::Day {
                days = days.checked_add(*count)?;
            } else {
                seconds = seconds.checked_add(count.checked_mul(unit.seconds())?)?;
            }
        }
        i32::try_from(days).ok()?;
        i64::try_from(seconds.checked_mul(MICROS_PER_SECOND)?).ok()?;
        Some(Self {
            parts,
            seconds: days
                .checked_mul(Unit::Day.seconds())?
                .checked_add(seconds)?,
        })
    }

    /// Reads the compact form `<n>s|m|h|d`, what [`Interval::compact`] writes.
    ///
    /// ```
    /// use mergus_contracts::time::Interval;
    ///
    /// assert_eq!(Interval::from_compact("36h").unwrap().to_string(), "36 hours");
    /// assert!(Interval::from_compact("36 hours").is_none());
    /// ```
    #[must_use]
    pub fn from_compact(text: &str) -> Option<Self> {
        let unit = Unit::of_letter(text.chars().last()?)?;
        let count = positive(text.get(..text.len() - 1)?)?;
        Some(Self {
            parts: vec![(count, unit)],
            seconds: count.checked_mul(unit.seconds())?,
        })
    }

    /// How long it is.
    ///
    /// ```
    /// use std::time::Duration;
    ///
    /// use mergus_contracts::time::Interval;
    ///
    /// let interval = Interval::parse("2 minutes").unwrap();
    /// assert_eq!(interval.duration(), Duration::from_secs(120));
    /// ```
    #[must_use]
    pub fn duration(&self) -> Duration {
        Duration::from_secs(self.seconds)
    }

    /// The shortest unit it is written with.
    ///
    /// ```
    /// use mergus_contracts::time::{Interval, Unit};
    ///
    /// let interval = Interval::parse("1 day 12 hours").unwrap();
    /// assert_eq!(interval.shortest_unit(), Unit::Hour);
    /// ```
    #[must_use]
    pub fn shortest_unit(&self) -> Unit {
        let units = self.parts.iter().map(|(_, unit)| *unit);
        units.min().unwrap_or(Unit::Second)
    }

    /// Writes it as `<n>s|m|h|d` in its shortest unit, the form of `fresh` in a manifest:
    /// `1 day 12 hours` is `36h`.
    ///
    /// ```
    /// use mergus_contracts::time::Interval;
    ///
    /// assert_eq!(Interval::parse("1 day 12 hours").unwrap().compact(), "36h");
    /// ```
    #[must_use]
    pub fn compact(&self) -> String {
        let unit = self.shortest_unit();
        format!("{}{}", self.seconds / unit.seconds(), unit.letter())
    }
}

impl fmt::Display for Interval {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, (count, unit)) in self.parts.iter().enumerate() {
            let space = if index == 0 { "" } else { " " };
            let plural = if *count == 1 { "" } else { "s" };
            write!(formatter, "{space}{count} {}{plural}", unit.name())?;
        }
        Ok(())
    }
}

/// The positive integer `text` writes in decimal digits only.
fn positive(text: &str) -> Option<u64> {
    let digits = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    digits
        .then(|| text.parse().ok())
        .flatten()
        .filter(|count| *count > 0)
}
