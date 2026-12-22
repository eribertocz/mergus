//! The one module that computes civil time (MG-REQ-0154).

use mergus_contracts::time::{
    Grain, Instant, civil_from_days, days_from_civil, days_of_date, is_rfc3339_millis,
    parse_rfc3339, rfc3339, utc_day,
};

const GRAINS: [Grain; 5] = [
    Grain::Day,
    Grain::Week,
    Grain::Month,
    Grain::Quarter,
    Grain::Year,
];

#[test]
fn mg_req_0154_every_day_of_a_400_year_cycle_follows_the_one_before() {
    let first = days_of_date(1900, 1, 1).unwrap();
    let (mut year, mut month, mut day) = (1900, 1, 1);
    for days in first..=first + 146_097 {
        assert_eq!(civil_from_days(days), (year, month, day));
        assert_eq!(days_from_civil(year, month, day), days);
        assert_eq!(days_of_date(year, month, day), Some(days));
        if days_of_date(year, month, day + 1).is_some() {
            day += 1;
        } else if month < 12 {
            (month, day) = (month + 1, 1);
        } else {
            (year, month, day) = (year + 1, 1, 1);
        }
    }
    assert_eq!((year, month, day), (2300, 1, 2));
}

#[test]
fn mg_req_0154_only_real_dates_have_a_day() {
    for (year, month, day) in [(2024, 2, 29), (2000, 2, 29), (0, 2, 29), (2026, 12, 31)] {
        assert!(days_of_date(year, month, day).is_some());
    }
    for (year, month, day) in [
        (2026, 2, 29),
        (1900, 2, 29),
        (2026, 4, 31),
        (2026, 1, 0),
        (2026, 0, 1),
        (2026, 13, 1),
    ] {
        assert_eq!(days_of_date(year, month, day), None);
    }
}

#[test]
fn mg_req_0154_timestamps_are_utc_with_milliseconds() {
    assert_eq!(rfc3339(0), "1970-01-01T00:00:00.000Z");
    assert_eq!(
        rfc3339(1_795_389_314_123_999_999),
        "2026-11-22T23:15:14.123Z"
    );
    assert_eq!(rfc3339(951_782_400_000_000_000), "2000-02-29T00:00:00.000Z");
    assert_eq!(rfc3339(-1), "1969-12-31T23:59:59.999Z");
    assert_eq!(utc_day(-1), "1969-12-31");
    // The ends of the range are years without meaning, but never a panic.
    assert!(rfc3339(i128::MAX).ends_with('Z'));
    assert!(rfc3339(i128::MIN).ends_with('Z'));
}

#[test]
fn mg_req_0154_reads_back_what_it_writes() {
    for nanos in [0, -1_000_000, 951_782_400_000_000_000] {
        assert_eq!(parse_rfc3339(&rfc3339(nanos)), Some(nanos));
        assert!(is_rfc3339_millis(&rfc3339(nanos)));
    }
    assert_eq!(parse_rfc3339("1970-01-01T00:00:01Z"), Some(1_000_000_000));
    assert_eq!(parse_rfc3339("1970-01-01T00:00:00.000000001Z"), Some(1));
    for text in [
        "1970-01-01T00:00:00",
        "1970-01-01 00:00:00Z",
        "1970-02-30T00:00:00Z",
        "1970-01-01T24:00:00Z",
        "1970-01-01T00:60:00Z",
        "1970-01-01T00:00:60Z",
        "1970-01-01T00:00:00.0000000001Z",
        "1970-1-01T00:00:00Z",
        "+970-01-01T00:00:00Z",
    ] {
        assert_eq!(parse_rfc3339(text), None, "{text}");
    }
}

#[test]
fn mg_req_0154_a_document_time_has_exactly_three_digits_of_fraction() {
    assert!(is_rfc3339_millis("2026-11-22T23:15:14.123Z"));
    assert!(is_rfc3339_millis("2016-12-31T23:59:60.000Z"));
    for text in [
        "2026-11-22T23:15:14Z",
        "2026-11-22T23:15:14.12Z",
        "2026-11-22T23:15:14.1234Z",
        "2026-13-22T23:15:14.123Z",
        "2026-02-29T23:15:14.123Z",
        "2026-11-22T23:15:61.123Z",
        "yesterday",
    ] {
        assert!(!is_rfc3339_millis(text), "{text}");
    }
}

#[test]
fn mg_req_0154_periods_have_one_canonical_form() {
    let day = days_of_date(2025, 12, 31).unwrap();
    let written: Vec<String> = GRAINS.iter().map(|grain| grain.format(day)).collect();
    assert_eq!(
        written,
        ["2025-12-31", "2026-W01", "2025-12", "2025-Q4", "2025"]
    );
    for (grain, text) in GRAINS.into_iter().zip(&written) {
        assert_eq!(Grain::of_shape(text), Some(grain));
        assert_eq!(grain.parse(text), Some(grain.bounds(day).0));
        assert_eq!(Grain::named(grain.name()), Some(grain));
    }
    for (grain, text) in [
        (Grain::Day, "2026-02-30"),
        (Grain::Day, "2026-1-01"),
        (Grain::Week, "2026-W00"),
        (Grain::Week, "2025-W53"),
        (Grain::Week, "0000-W53"),
        (Grain::Month, "2026-13"),
        (Grain::Quarter, "2026-Q0"),
        (Grain::Quarter, "2026-Q5"),
        (Grain::Year, "026"),
        (Grain::Year, "2026-01"),
    ] {
        assert_eq!(grain.parse(text), None, "{text}");
    }
    assert!(Grain::Week.parse("2020-W53").is_some());
    assert_eq!(Grain::named("hour"), None);
}

#[test]
fn mg_req_0154_a_period_is_the_range_of_its_days() {
    let at = Instant::from_date(2024, 2, 29).unwrap();
    for grain in GRAINS {
        let (first, last) = grain.bounds(at.unix_seconds() / 86_400);
        let period = grain.period(at);
        assert_eq!(period.start().unix_seconds(), first * 86_400);
        assert_eq!(period.end().unix_seconds(), (last + 1) * 86_400);
    }
    assert_eq!(at.to_string(), "2024-02-29T00:00:00Z");
}
