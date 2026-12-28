//! The one reader of durations (MG-REQ-0384), checked against the cast of a real DuckDB.

use mergus_contracts::time::{Interval, Unit};
use mergus_ports::real::RealDatabase;
use mergus_ports::{Database, DatabaseConnection, DatabaseLocation, SqlValue, sql};
use proptest::prelude::*;

/// Whether DuckDB casts `text` to an `INTERVAL` of `seconds`: the row it inserts then.
#[cfg(test)]
fn duckdb(connection: &mut dyn DatabaseConnection, text: &str, seconds: i64) -> bool {
    let sql = sql!("INSERT INTO read SELECT 1 WHERE epoch(CAST(? AS INTERVAL)) = ?");
    let values = [SqlValue::Text(text.to_owned()), SqlValue::Integer(seconds)];
    connection.execute(&sql, &values).unwrap() == 1
}

#[test]
fn mg_req_0384_standard_values() {
    intervals_are_those_of_duckdb();
    compact_forms_are_the_same_durations();
    other_texts_are_refused();
}

/// Every duration Mergus reads is the one DuckDB reads.
#[cfg(test)]
fn intervals_are_those_of_duckdb() {
    let cache = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("interval-cache");
    let database = RealDatabase::new(&cache);
    let mut connection = database.connect(&DatabaseLocation::InMemory).unwrap();
    connection
        .execute(&sql!("CREATE TABLE read (found INTEGER)"), &[])
        .unwrap();
    for (text, seconds, compact) in [
        ("6 hours", 21_600, "6h"),
        ("30 minutes", 1_800, "30m"),
        ("1 day", 86_400, "1d"),
        ("1 day 12 hours", 129_600, "36h"),
        ("1 hour 30 minutes", 5_400, "90m"),
        ("45 seconds", 45, "45s"),
        ("1 hours 2 minute", 3_720, "62m"),
        ("2147483647 days", 185_542_587_100_800, "2147483647d"),
    ] {
        let read = Interval::parse(text).unwrap();
        assert_eq!(read.duration().as_secs(), seconds, "{text}");
        assert_eq!(read.compact(), compact, "{text}");
        let seconds = i64::try_from(seconds).unwrap();
        assert!(duckdb(connection.as_mut(), text, seconds), "{text}");
        assert!(!duckdb(connection.as_mut(), text, seconds + 1), "{text}");
    }
    assert_eq!(
        Interval::parse("1 day 2 hours").unwrap().shortest_unit(),
        Unit::Hour
    );
}

/// The compact form is the same duration, shows as the interval, and is no interval text.
#[cfg(test)]
fn compact_forms_are_the_same_durations() {
    for (text, interval) in [
        ("6h", "6 hours"),
        ("1m", "1 minute"),
        ("90s", "90 seconds"),
        ("2d", "2 days"),
        ("045s", "45 seconds"),
    ] {
        assert_eq!(Interval::parse(text), None, "{text}");
        let read = Interval::from_compact(text).unwrap();
        assert_eq!(read.to_string(), interval);
        let new = Interval::parse(interval).unwrap();
        assert_eq!(new.duration(), read.duration(), "{text}");
        assert_eq!(Interval::from_compact(interval), None, "{interval}");
    }
}

#[cfg(test)]
fn other_texts_are_refused() {
    for text in [
        "",
        " ",
        "6",
        "h",
        "0h",
        "0 hours",
        "-1 hours",
        "6  hours",
        " 6 hours",
        "6 hours ",
        "6 hour s",
        "1.5 hours",
        "6 Hours",
        "6 weeks",
        "6 months",
        "hours",
        "6hours",
        "1h30m",
        "6 hours 30",
        "+6 hours",
        "2147483648 days",
        "9223372036855 seconds",
        "18446744073709551616 seconds",
        "6é",
    ] {
        assert_eq!(Interval::parse(text), None, "{text:?}");
        assert_eq!(Interval::from_compact(text), None, "{text:?}");
    }
}

/// The names of a unit, in the singular.
const UNITS: [&str; 4] = ["second", "minute", "hour", "day"];

proptest! {
    /// Any interval text shows as a text that is read as the same duration, and its compact
    /// form too.
    #[test]
    fn mg_req_0157_intervals_round_trip(
        parts in prop::collection::vec((1..100_000_u64, 0..4_usize, any::<bool>()), 1..5),
    ) {
        let parts: Vec<String> = parts
            .into_iter()
            .map(|(count, unit, plural)| {
                format!("{count} {}{}", UNITS[unit], if plural { "s" } else { "" })
            })
            .collect();
        let read = Interval::parse(&parts.join(" ")).unwrap();
        let again = Interval::parse(&read.to_string());
        prop_assert_eq!(again.as_ref(), Some(&read));
        let compact = Interval::from_compact(&read.compact()).unwrap();
        prop_assert_eq!(compact.duration(), read.duration());
    }

    /// No text makes the reader panic.
    #[test]
    fn mg_req_0157_any_text_is_read_or_refused(text in ".{0,24}") {
        let _ = (Interval::parse(&text), Interval::from_compact(&text));
    }
}
