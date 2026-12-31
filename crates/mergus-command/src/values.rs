//! The form of the values the options take: the run limits (MG-REQ-0718.1), the counts, the time
//! of `audit --at` (MG-REQ-1123.1) and the reason of `--reason` (MG-REQ-0233.1).

use mergus_contracts::time::parse_rfc3339;
use mergus_project::{VersionName, parse_positive as positive, parse_wall_time as wall_time};

use crate::UsageError;
use crate::args::Invocation;
use crate::table::{
    BASE, Command, FORCE_SCHEMA, LIMIT, LIMITS, OFFSET, PORT, REASON, RETRIES_LEFT, WITHOUT,
};

/// Fails when `value`, given to the limit option `name`, is not in its format.
///
/// # Errors
///
/// Fails with [`UsageError::InvalidLimit`], an invalid command line (MG-REQ-0297).
pub fn limit(name: &'static str, value: &str) -> Result<(), UsageError> {
    let valid = if [RETRIES_LEFT, LIMIT, OFFSET].contains(&name) {
        count(value).is_some()
    } else if name == LIMITS[0] {
        wall_time(value).is_some()
    } else if LIMITS.contains(&name) {
        positive(value).is_some()
    } else if name == PORT {
        port(value).is_some()
    } else if name == BASE {
        is_base(value)
    } else {
        true
    };
    if valid {
        Ok(())
    } else {
        Err(UsageError::InvalidLimit {
            option: name,
            given: value.to_owned(),
        })
    }
}

/// The value of `--retries-left` (MG-REQ-0736.2), `--limit` or `--offset` (MG-REQ-0680.1): an
/// integer from 0, in decimal digits.
#[must_use]
pub fn count(value: &str) -> Option<u64> {
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    value.parse().ok()
}

/// The value of `--port`: 1 to 65535, in decimal digits (MG-REQ-1430.1).
#[must_use]
pub fn port(value: &str) -> Option<u16> {
    let port = u16::try_from(count(value)?).ok()?;
    (port > 0).then_some(port)
}

/// Whether `value` is an address `https://<host>[:<port>][/<path>]`, which holds no account, no
/// query and no fragment (MG-REQ-1440).
fn is_base(value: &str) -> bool {
    let rest = value.strip_prefix("https://").unwrap_or_default();
    let host = rest.split('/').next().unwrap_or_default();
    let allowed = |byte: u8| byte.is_ascii_alphanumeric() || b"-._~:/%[]".contains(&byte);
    !host.is_empty() && !host.starts_with(':') && rest.bytes().all(allowed)
}

/// The most characters a reason may have (MG-REQ-0233.1).
const MAX_REASON: usize = 500;

/// Fails when `invocation` gives `--force-schema` without `--reason`, `--reason` without what it is
/// for, `--force-schema` or `--without`, or a reason that is empty, only white space or longer than
/// 500 characters (MG-REQ-0233.1, MG-REQ-0755.1). Only `run` takes them, which the table of commands enforces.
///
/// # Errors
///
/// Fails with [`UsageError::MissingArgument`] or [`UsageError::InvalidReason`], an invalid
/// command line (MG-REQ-0297).
pub fn forced(invocation: &Invocation) -> Result<(), UsageError> {
    let missing = |argument| UsageError::MissingArgument {
        argument,
        command: Command::Run.name(),
    };
    let without = invocation.value(WITHOUT).is_some();
    match (invocation.flag(FORCE_SCHEMA), invocation.value(REASON)) {
        (false, None) => Ok(()),
        (true, None) => Err(missing(REASON)),
        (false, Some(_)) if !without => Err(missing(FORCE_SCHEMA)),
        (_, Some(reason)) => {
            if reason.trim().is_empty() || reason.chars().count() > MAX_REASON {
                Err(UsageError::InvalidReason { limit: MAX_REASON })
            } else {
                Ok(())
            }
        }
    }
}

/// The version that `text` names: a number, a date or a time of RFC 3339; `None` for another text.
#[must_use]
pub fn version(text: &str) -> Option<VersionName> {
    if let Some(number) = count(text) {
        return i64::try_from(number).ok().map(VersionName::Number);
    }
    if parse_rfc3339(&format!("{text}T00:00:00Z")).is_some() {
        return Some(VersionName::Day(text.to_owned()));
    }
    instant(text).map(VersionName::Instant)
}

/// The instant `text` names, in nanoseconds since the epoch, when it is RFC 3339 with an offset, `Z` or `±HH:MM`, such as
/// `2026-11-22T10:00:00+01:00`; `None` otherwise (MG-REQ-1123.1).
#[must_use]
pub fn instant(text: &str) -> Option<i128> {
    let (local, offset_nanos) = if let Some(local) = text.strip_suffix(['Z', 'z']) {
        (local, 0)
    } else {
        let split = text.len().checked_sub(6)?;
        let (local, offset) = (text.get(..split)?, text.get(split..)?);
        let sign = match offset.as_bytes().first() {
            Some(b'+') => 1,
            Some(b'-') => -1,
            _ => return None,
        };
        let (hours, minutes) = offset.get(1..)?.split_once(':')?;
        let number = |part: &str, max: i128| {
            let digits = part.len() == 2 && part.bytes().all(|byte| byte.is_ascii_digit());
            digits
                .then(|| part.parse::<i128>().ok())
                .flatten()
                .filter(|value| *value <= max)
        };
        let seconds = number(hours, 23)? * 3_600 + number(minutes, 59)? * 60;
        (local, sign * seconds * 1_000_000_000)
    };
    let local = local.replacen('t', "T", 1);
    Some(parse_rfc3339(&format!("{local}Z"))? - offset_nanos)
}

#[cfg(test)]
mod tests {
    use crate::UsageError;
    use crate::table::{AT, LIMIT, LIMITS, OFFSET, RETRIES_LEFT};

    #[test]
    fn mg_req_0718_1_the_hint_of_a_limit_says_what_it_takes() {
        let options = [
            (LIMITS[0], "`30m`"),
            (LIMITS[1], "`1000`"),
            (LIMITS[2], "`1000`"),
            (RETRIES_LEFT, "from 0"),
            (LIMIT, "from 0"),
            (OFFSET, "from 0"),
            (AT, "RFC 3339"),
        ];
        for (option, part) in options {
            let error = UsageError::InvalidLimit {
                option,
                given: "x".to_owned(),
            };
            let hint = error.hint().to_string();
            assert!(hint.contains(part), "{option}: {hint}");
        }
    }
}
