//! The time window of a source: full loads and backfills start only inside it, incremental
//! loads at any time (MG-REQ-0430).

use std::cmp::Ordering;
use std::fmt;
use std::time::Duration;

use mergus_contracts::time::clock_text;
use mergus_ports::{Clock, Timestamp};
use serde_json::Value;

/// The seconds of a day.
const DAY_SECONDS: i64 = 86_400;

/// The nanoseconds of a second.
const SECOND_NANOS: i128 = 1_000_000_000;

/// A daily window `{ start = HH:MM:SS, end = HH:MM:SS }` in UTC (MG-REQ-0384.2). It opens at
/// its start and closes at its end; it spans midnight when its end is before its start, and it
/// is open all day when they are the same (MG-REQ-0430.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Window {
    /// The second of the day it opens at.
    start: i64,
    /// The second of the day it closes at.
    end: i64,
}

/// What a load of a table reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadKind {
    /// The whole table.
    Full,
    /// A past range of the table, read again.
    Backfill,
    /// The rows changed since the last mark.
    Incremental,
}

impl Window {
    /// The window of `value`, the `window` of a source file: the table of its `start` and
    /// `end`, or the deprecated text (MG-REQ-0384.4).
    #[must_use]
    pub fn of_value(value: &Value) -> Option<Self> {
        if let Value::String(text) = value {
            return Self::parse(text);
        }
        let time = |key: &str| second(value.get(key)?.as_str()?);
        Some(Self {
            start: time("start")?,
            end: time("end")?,
        })
    }

    /// The window of `text`, written `<start>-<end>`, each time `HH:MM` or `HH:MM:SS` in
    /// 24-hour time.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let (start, end) = text.split_once('-')?;
        Some(Self {
            start: second(start)?,
            end: second(end)?,
        })
    }

    /// Whether the window is open at `now`.
    #[must_use]
    pub fn contains(&self, now: Timestamp) -> bool {
        let second = second_of_day(now);
        match self.start.cmp(&self.end) {
            Ordering::Less => (self.start..self.end).contains(&second),
            Ordering::Equal => true,
            Ordering::Greater => second >= self.start || second < self.end,
        }
    }

    /// How long after `now` the window opens; zero when it is open.
    #[must_use]
    pub fn until_open(&self, now: Timestamp) -> Duration {
        if self.contains(now) {
            return Duration::ZERO;
        }
        let day = SECOND_NANOS * i128::from(DAY_SECONDS);
        let nanos = now.unix_nanos().rem_euclid(day);
        let target = i128::from(self.start) * SECOND_NANOS;
        let wait = (target - nanos).rem_euclid(day);
        Duration::from_nanos(u64::try_from(wait).unwrap_or(u64::MAX))
    }
}

/// `HH:MM-HH:MM`, with the seconds when either time has some.
impl fmt::Display for Window {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (start, end) = (clock_text(self.start), clock_text(self.end));
        match (start.strip_suffix(":00"), end.strip_suffix(":00")) {
            (Some(start), Some(end)) => write!(formatter, "{start}-{end}"),
            _ => write!(formatter, "{start}-{end}"),
        }
    }
}

/// Waits on `clock` until a load of `kind` may start: a full load or a backfill waits for
/// `window` to open, an incremental load and a source without a window start at once
/// (MG-REQ-0430). Returns how long it waited.
pub fn wait_for_window(clock: &dyn Clock, window: Option<&Window>, kind: LoadKind) -> Duration {
    let Some(window) = window else {
        return Duration::ZERO;
    };
    if kind == LoadKind::Incremental {
        return Duration::ZERO;
    }
    let wait = window.until_open(clock.now());
    if !wait.is_zero() {
        clock.sleep(wait);
    }
    wait
}

/// The second of the day of `HH:MM` or `HH:MM:SS`.
fn second(text: &str) -> Option<i64> {
    let mut parts = text.split(':');
    let mut part = |limit: i64| -> Option<i64> {
        let value = parts.next()?.parse().ok()?;
        (0..limit).contains(&value).then_some(value)
    };
    let minutes = part(24)? * 60 + part(60)?;
    let seconds = if text.matches(':').count() == 2 {
        part(60)?
    } else {
        0
    };
    parts.next().is_none().then_some(minutes * 60 + seconds)
}

/// The second of the day of `now`, in UTC.
fn second_of_day(now: Timestamp) -> i64 {
    let seconds = now.unix_nanos().div_euclid(SECOND_NANOS);
    i64::try_from(seconds.rem_euclid(i128::from(DAY_SECONDS))).unwrap_or(0)
}
