//! The `cron` of a trigger: the five fields of POSIX `crontab`, with the steps and the Sunday
//! `7` of cron(5) (MG-REQ-0733.2), and the minutes it fires at in a time zone
//! (MG-REQ-0733.3).

use jiff::civil::DateTime;
use jiff::tz::TimeZone;

/// The bounds of the five fields, in order: minute, hour, day of month, month, day of week.
const FIELDS: [(&str, u8, u8); 5] = [
    ("minute", 0, 59),
    ("hour", 0, 23),
    ("day of month", 1, 31),
    ("month", 1, 12),
    ("day of week", 0, 7),
];

/// A valid cron expression.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cron {
    /// Bit `v` set when the value `v` of each field matches; Sunday is `0` in the day of week.
    fields: [u64; 5],
    /// Whether the day of month field starts with a character other than `*`.
    day_restricted: bool,
    /// Whether the day of week field starts with a character other than `*`.
    weekday_restricted: bool,
}

impl Cron {
    /// Parses `text`.
    ///
    /// # Errors
    ///
    /// Fails with what is wrong, in a sentence that says what to change.
    pub fn parse(text: &str) -> Result<Self, String> {
        let parts: Vec<&str> = text.split(' ').collect();
        if parts.len() != 5 {
            return Err(format!(
                "`{text}` is not five fields separated by one space: minute, hour, day of \
                 month, month and day of week, such as `0 6 * * 1-5`"
            ));
        }
        let mut fields = [0_u64; 5];
        for (index, (part, (name, low, high))) in parts.iter().zip(FIELDS).enumerate() {
            let bits = field(part, low, high).map_err(|problem| {
                format!("the {name} field `{part}` {problem}; write `*`, `*/n`, a number from {low} to {high}, `a-b` or `a-b/n`, or a comma list of them")
            })?;
            if let Some(slot) = fields.get_mut(index) {
                *slot = bits;
            }
        }
        // cron(5): `7` is Sunday too.
        if let Some(weekday) = fields.get_mut(4)
            && *weekday & (1 << 7) != 0
        {
            *weekday = (*weekday | 1) & !(1 << 7);
        }
        Ok(Self {
            fields,
            day_restricted: !parts.get(2).is_some_and(|part| part.starts_with('*')),
            weekday_restricted: !parts.get(4).is_some_and(|part| part.starts_with('*')),
        })
    }

    /// Whether the wall-clock minute `time` matches.
    #[must_use]
    pub fn matches(&self, time: DateTime) -> bool {
        let has = |index: usize, value: i8| {
            u32::try_from(value).is_ok_and(|value| {
                self.fields
                    .get(index)
                    .is_some_and(|bits| value < 64 && bits & (1 << value) != 0)
            })
        };
        let weekday = time.weekday().to_sunday_zero_offset();
        let day = has(2, time.day());
        let week = has(4, weekday);
        let days = if self.day_restricted && self.weekday_restricted {
            day || week
        } else {
            day && week
        };
        has(0, time.minute()) && has(1, time.hour()) && has(3, time.month()) && days
    }

    /// Whether the trigger fires at the minute that starts at `unix_minute` minutes after the
    /// Unix epoch, reading its fields as wall-clock time in `zone`: a local minute skipped
    /// by a daylight-saving change never fires, and a repeated one fires at its first
    /// occurrence only (MG-REQ-0733.3).
    #[must_use]
    pub fn fires_at(&self, unix_minute: i64, zone: &TimeZone) -> bool {
        let Some(seconds) = unix_minute.checked_mul(60) else {
            return false;
        };
        let Ok(instant) = jiff::Timestamp::from_second(seconds) else {
            return false;
        };
        let local = zone.to_datetime(instant);
        if !self.matches(local) {
            return false;
        }
        zone.to_ambiguous_timestamp(local)
            .earlier()
            .is_ok_and(|first| first == instant)
    }
}

/// The bits of one field, or what is wrong with it.
fn field(text: &str, low: u8, high: u8) -> Result<u64, String> {
    if let Some(step) = text.strip_prefix("*/") {
        return Ok(stepped(low, high, step_of(step)?));
    }
    if text == "*" {
        return Ok(stepped(low, high, 1));
    }
    let mut bits = 0;
    for item in text.split(',') {
        let (range, step) = match item.split_once('/') {
            Some((range, step)) => (range, Some(step_of(step)?)),
            None => (item, None),
        };
        let (first, last) = match range.split_once('-') {
            Some((first, last)) => (number(first, low, high)?, number(last, low, high)?),
            None if step.is_none() => {
                let value = number(range, low, high)?;
                (value, value)
            }
            None => return Err(format!("has a step after `{range}`, which is not a range")),
        };
        if first > last {
            return Err(format!(
                "has the range `{range}`, whose start is above its end"
            ));
        }
        bits |= stepped(first, last, step.unwrap_or(1));
    }
    Ok(bits)
}

/// The bits from `first` to `last`, every `step`.
fn stepped(first: u8, last: u8, step: u8) -> u64 {
    (first..=last)
        .step_by(usize::from(step.max(1)))
        .fold(0, |bits, value| bits | (1 << value))
}

/// A step: a number from 1.
fn step_of(text: &str) -> Result<u8, String> {
    digits(text)
        .filter(|step| *step >= 1)
        .ok_or_else(|| format!("has the step `{text}`, which is not a number from 1"))
}

/// A number of the field, from `low` to `high`.
fn number(text: &str, low: u8, high: u8) -> Result<u8, String> {
    digits(text)
        .filter(|value| (low..=high).contains(value))
        .ok_or_else(|| format!("has `{text}`, which is not a number from {low} to {high}"))
}

/// Decimal digits only, as a number.
fn digits(text: &str) -> Option<u8> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse::<u64>()
        .ok()
        .and_then(|value| u8::try_from(value.min(255)).ok())
}
