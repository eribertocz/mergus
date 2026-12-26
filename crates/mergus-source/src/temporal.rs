//! The text of incremental values: the text DuckDB gives for `CAST(value AS VARCHAR)`
//! (MG-REQ-0413), and the overlap subtracted from `DATE`, `TIMESTAMP` and `TIMESTAMPTZ`
//! columns (MG-REQ-0412.2).

use std::time::Duration;

use mergus_contracts::time::{clock_text, date_text, days_of_date};

/// Microseconds in a day.
const DAY: i64 = 86_400_000_000;

/// An incremental column the overlap is subtracted from (MG-REQ-0412.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Temporal {
    /// `DATE`.
    Date,
    /// `TIMESTAMP`, read as UTC.
    Timestamp,
    /// `TIMESTAMPTZ`.
    TimestampTz,
}

impl Temporal {
    /// The temporal kind of the DuckDB type `column_type`, as `DESCRIBE` names it; `None`
    /// for any other type, which is read from `>= watermark` (MG-REQ-0412.2).
    #[must_use]
    pub fn of(column_type: &str) -> Option<Self> {
        match column_type.trim().to_ascii_uppercase().as_str() {
            "DATE" => Some(Self::Date),
            "TIMESTAMP" => Some(Self::Timestamp),
            "TIMESTAMP WITH TIME ZONE" | "TIMESTAMPTZ" => Some(Self::TimestampTz),
            _ => None,
        }
    }

    /// The microseconds since the epoch, in UTC, of the DuckDB text `text` of a value of this
    /// kind; `None` when it is not such a text.
    #[must_use]
    pub fn parse(self, text: &str) -> Option<i64> {
        let text = text.trim();
        let (date, rest) = text.split_at_checked(10)?;
        let day = parse_date(date)?;
        if self == Self::Date {
            return rest.is_empty().then_some(day * DAY);
        }
        let rest = rest.strip_prefix([' ', 'T'])?;
        let (time, offset) = match rest.find(['+', '-', 'Z']) {
            Some(at) => rest.split_at(at),
            None => (rest, ""),
        };
        let offset = parse_offset(offset)?;
        Some(day * DAY + parse_time(time)? - offset)
    }

    /// The DuckDB text of `micros`, microseconds since the epoch in UTC, as a value of this
    /// kind: `2026-01-02`, `2026-01-02 03:04:05.5` or `2026-01-02 03:04:05.5+00`.
    #[must_use]
    pub fn format(self, micros: i64) -> String {
        let day = micros.div_euclid(DAY);
        let day_text = date_text(day);
        if self == Self::Date {
            return day_text;
        }
        let time = micros.rem_euclid(DAY);
        let mut text = format!("{day_text} {}", clock_text(time / 1_000_000));
        let fraction = time % 1_000_000;
        if fraction != 0 {
            let digits = format!("{fraction:06}");
            text.push('.');
            text.push_str(digits.trim_end_matches('0'));
        }
        if self == Self::TimestampTz {
            text.push_str("+00");
        }
        text
    }

    /// The text of `watermark − overlap` for a column of this kind (MG-REQ-0412.2). From a
    /// `DATE` the overlap is subtracted as whole days, rounded up to the next day. `None` when
    /// `watermark` is not a text of this kind.
    #[must_use]
    pub fn minus(self, watermark: &str, overlap: Duration) -> Option<String> {
        let mut overlap = i64::try_from(overlap.as_micros()).ok()?;
        if self == Self::Date {
            overlap = overlap.div_euclid(DAY) + i64::from(overlap.rem_euclid(DAY) != 0);
            overlap = overlap.checked_mul(DAY)?;
        }
        Some(self.format(self.parse(watermark)?.checked_sub(overlap)?))
    }
}

/// The days since the epoch of `YYYY-MM-DD`; `None` when there is no such date.
fn parse_date(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    if bytes.get(4) != Some(&b'-') || bytes.get(7) != Some(&b'-') {
        return None;
    }
    let year: i64 = text.get(..4)?.parse().ok()?;
    let month: i64 = text.get(5..7)?.parse().ok()?;
    let day: i64 = text.get(8..10)?.parse().ok()?;
    days_of_date(year, month, day)
}

/// The microseconds of `HH:MM:SS[.ffffff]`.
fn parse_time(text: &str) -> Option<i64> {
    let (clock, fraction) = text.split_once('.').unwrap_or((text, ""));
    let mut parts = clock.split(':');
    let hours: i64 = parts.next()?.parse().ok()?;
    let minutes: i64 = parts.next()?.parse().ok()?;
    let seconds: i64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || fraction.len() > 6 || !fraction.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let micros: i64 = format!("{fraction:0<6}").parse().ok()?;
    Some(((hours * 60 + minutes) * 60 + seconds) * 1_000_000 + micros)
}

/// The microseconds east of UTC of an offset `+HH`, `-HH:MM`, `+HH:MM:SS` or `Z`; zero when
/// there is none.
fn parse_offset(text: &str) -> Option<i64> {
    if text.is_empty() || text == "Z" {
        return Some(0);
    }
    let (sign, rest) = match text.split_at_checked(1)? {
        ("+", rest) => (1, rest),
        ("-", rest) => (-1, rest),
        _ => return None,
    };
    let mut seconds = 0;
    for (index, part) in rest.split(':').enumerate() {
        let value: i64 = part.parse().ok()?;
        let unit = match index {
            0 => 3_600,
            1 => 60,
            2 => 1,
            _ => return None,
        };
        seconds += value * unit;
    }
    Some(sign * seconds * 1_000_000)
}

#[cfg(test)]
mod tests {
    use super::Temporal;

    #[test]
    fn mg_req_0461_4_a_day_that_does_not_exist_is_no_date() {
        for day in [
            "2026-02-31",
            "2026-02-29",
            "2026-04-31",
            "2026-13-01",
            "2026-01-00",
        ] {
            assert_eq!(Temporal::Date.parse(day), None, "{day}");
        }
        assert!(Temporal::Date.parse("2028-02-29").is_some());
    }
}
