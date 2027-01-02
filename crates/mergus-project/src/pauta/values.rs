//! The values that a declaration writes, by the type they have to be of
//! (`vendor/pauta/spec/types.md`, `T113`).

use super::yaml::{Node, Written};

/// The digits of a number before and after its point, without the zeros that count for nothing.
struct Digits {
    negative: bool,
    whole: String,
    fraction: String,
}

impl Digits {
    /// Those of `written`, a number with or without an exponent; `None` when it is none, or its
    /// exponent makes it longer than any type.
    fn of(written: &str) -> Option<Self> {
        let negative = written.starts_with('-');
        let unsigned = written.strip_prefix(['-', '+']).unwrap_or(written);
        let (mantissa, exponent) = unsigned.split_once(['e', 'E']).unwrap_or((unsigned, "0"));
        let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
        let all = [whole, fraction].concat();
        if all.is_empty() || !all.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let significant = all.trim_start_matches('0');
        if significant.is_empty() {
            return Some(Self {
                negative,
                whole: String::new(),
                fraction: String::new(),
            });
        }
        let exponent: i64 = exponent.parse().ok()?;
        if exponent.abs() > 1000 {
            return None;
        }
        let point = i64::try_from(whole.len()).ok()? + exponent;
        let digits = i64::try_from(all.len()).ok()?;
        let padded = if point <= 0 {
            let zeros = usize::try_from(-point).ok()?;
            (String::new(), format!("{}{all}", "0".repeat(zeros)))
        } else if point >= digits {
            let zeros = usize::try_from(point - digits).ok()?;
            (format!("{all}{}", "0".repeat(zeros)), String::new())
        } else {
            let (whole, fraction) = all.split_at(usize::try_from(point).ok()?);
            (whole.to_owned(), fraction.to_owned())
        };
        Some(Self {
            negative,
            whole: padded.0.trim_start_matches('0').to_owned(),
            fraction: padded.1.trim_end_matches('0').to_owned(),
        })
    }
}

/// Whether `node` is an integer of `bits` bits: `1.0` is one, `1.7` and `"5"` are not.
pub(super) fn is_integer(node: &Node, bits: u8) -> bool {
    let Written::Number(written) = &node.written else {
        return false;
    };
    let Some(digits) = Digits::of(written).filter(|digits| digits.fraction.is_empty()) else {
        return false;
    };
    let value = match digits.whole.as_str() {
        "" => Ok(0),
        whole => whole.parse::<i128>(),
    };
    let limit = 1_i128 << (bits - 1);
    value.is_ok_and(|value| value < limit + i128::from(digits.negative))
}

/// Whether `node` is a decimal with `digits` digits, `scale` of them decimals. With more than 15
/// digits, one with decimals goes in quotes, since many readers of YAML round it.
pub(super) fn is_decimal(node: &Node, digits: u8, scale: u8) -> bool {
    let found = match &node.written {
        Written::Number(written) => {
            Digits::of(written).filter(|found| digits <= 15 || found.fraction.is_empty())
        }
        Written::Text(written) if !written.contains(['e', 'E', '+']) => Digits::of(written),
        _ => None,
    };
    let (whole, scale) = (usize::from(digits - scale), usize::from(scale));
    found.is_some_and(|found| found.whole.len() <= whole && found.fraction.len() <= scale)
}

/// Whether `text` is bytes in hexadecimal.
pub(super) fn is_binary(text: &str) -> bool {
    text.len().is_multiple_of(2) && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Whether `text` is 32 hexadecimal digits, with or without the hyphens of a UUID.
pub(super) fn is_uuid(text: &str) -> bool {
    let digits: String = text.chars().filter(|character| *character != '-').collect();
    digits.len() == 32 && digits.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Whether `text` is `YYYY-MM-DD`, a day of the calendar.
pub(super) fn is_date(text: &str) -> bool {
    let parts: Vec<&str> = text.split('-').collect();
    let [year, month, day] = parts[..] else {
        return false;
    };
    let (Some(year), Some(month), Some(day)) = (digits(year, 4), digits(month, 2), digits(day, 2))
    else {
        return false;
    };
    let date = (i16::try_from(year), i8::try_from(month), i8::try_from(day));
    let (Ok(year), Ok(month), Ok(day)) = date else {
        return false;
    };
    year > 0 && jiff::civil::Date::new(year, month, day).is_ok()
}

/// Whether `text` is `HH:MM:SS`, with up to six decimals.
pub(super) fn is_time(text: &str) -> bool {
    let (clock, fraction) = match text.split_once('.') {
        Some((clock, fraction)) => (clock, Some(fraction)),
        None => (text, None),
    };
    let decimals = fraction.is_none_or(|fraction| {
        (1..=6).contains(&fraction.len()) && digits(fraction, fraction.len()).is_some()
    });
    let parts: Vec<&str> = clock.split(':').collect();
    let [hour, minute, second] = parts[..] else {
        return false;
    };
    decimals && below(hour, 24) && below(minute, 60) && below(second, 60)
}

/// Whether `text` is a date and a time with `T` between them.
pub(super) fn is_timestamp(text: &str) -> bool {
    let parts = text.split_once('T');
    parts.is_some_and(|(date, time)| is_date(date) && is_time(time))
}

/// Whether `text` is a timestamp and its zone, `Z` or `+HH:MM`.
pub(super) fn is_instant(text: &str) -> bool {
    if let Some(local) = text.strip_suffix('Z') {
        return is_timestamp(local);
    }
    let Some((local, zone)) = text
        .len()
        .checked_sub(6)
        .and_then(|at| text.split_at_checked(at))
    else {
        return false;
    };
    let offset = zone
        .strip_prefix(['-', '+'])
        .and_then(|zone| zone.split_once(':'));
    is_timestamp(local)
        && offset.is_some_and(|(hours, minutes)| below(hours, 24) && below(minutes, 60))
}

/// The number that the `length` digits of `text` write.
fn digits(text: &str, length: usize) -> Option<u32> {
    let all = text.len() == length && text.bytes().all(|byte| byte.is_ascii_digit());
    if all { text.parse().ok() } else { None }
}

/// Whether `text` is two digits that write a number less than `limit`.
fn below(text: &str, limit: u32) -> bool {
    digits(text, 2).is_some_and(|value| value < limit)
}
